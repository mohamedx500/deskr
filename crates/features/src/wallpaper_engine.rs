//! Event-driven local `IDesktopWallpaper` engine, auto-pause state machine, and transactional journal sync (`M2.2`).

use std::path::PathBuf;
use std::time::Duration;

use deskr_anim::SpringParams;
use deskr_core::{LocalWallTime, SlideshowSchedule, StateJournal, WallpaperConfig, WallpaperMode};
use deskr_platform::{JournalStore, WallpaperManager};
use deskr_ui_kit::LayoutDirection;

pub use crate::wallpaper_engine_sources::{
    WallpaperPauseReason, WallpaperRuntimeEnv, discover_slideshow_candidates,
    evaluate_pause_reason, import_wallpaper_paths, restore_journaled_wallpaper,
};
use crate::wallpaper_engine_sources::{
    apply_day_night_wallpaper, apply_live_poster_fallback, apply_static_wallpapers,
    ensure_baseline_journaled, has_applicable_static_image, resolve_day_night_path,
};
use crate::{Feature, FeatureError, FeatureId, FeatureManifest, FeatureState};

/// Event-driven coordinator implementing [`Feature`] for local `IDesktopWallpaper` management.
#[derive(Debug)]
pub struct WallpaperEngine {
    manifest: FeatureManifest,
    state: FeatureState,
    applied_cfg: Option<WallpaperConfig>,
    candidates: Vec<PathBuf>,
    slide_index: usize,
    login_applied: bool,
    last_applied_mono: Option<Duration>,
    last_daytime: Option<bool>,
    last_tod_hour: Option<u8>,
    due_while_paused: bool,
    pause_reason: Option<WallpaperPauseReason>,
    active_monitors: Vec<(String, String)>,
}

impl Default for WallpaperEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl WallpaperEngine {
    /// Creates an uninitialized disabled wallpaper engine (`0` heap buffers, `0` timers).
    #[must_use]
    pub fn new() -> Self {
        Self {
            manifest: FeatureManifest {
                id: FeatureId("deskr.wallpaper".to_owned()),
                motion: SpringParams::default(),
                direction: LayoutDirection::Ltr,
            },
            state: FeatureState::Disabled,
            applied_cfg: None,
            candidates: Vec::new(),
            slide_index: 0,
            login_applied: false,
            last_applied_mono: None,
            last_daytime: None,
            last_tod_hour: None,
            due_while_paused: false,
            pause_reason: None,
            active_monitors: Vec::new(),
        }
    }

    /// Current feature lifecycle state (`Disabled`, `Enabled`, or `Suspended`).
    #[must_use]
    pub const fn state(&self) -> FeatureState {
        self.state
    }

    /// Current active pause reason, if paused.
    #[must_use]
    pub const fn pause_reason(&self) -> Option<WallpaperPauseReason> {
        self.pause_reason
    }

    /// Number of discovered local slideshow candidates.
    #[must_use]
    pub fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    /// Last applied `(monitor_id_or_all, path)` pairs.
    #[must_use]
    pub fn active_monitors(&self) -> &[(String, String)] {
        &self.active_monitors
    }

    /// Marks `StaticPerMonitor` dirty on monitor hotplug/topology change so new displays receive wallpaper.
    pub fn mark_topology_dirty(&mut self) {
        if self
            .applied_cfg
            .as_ref()
            .is_some_and(|c| c.mode == WallpaperMode::StaticPerMonitor)
        {
            self.last_applied_mono = None;
        }
    }

    /// Synchronizes config/pause state and applies due transitions via `mgr` (journaling first).
    pub fn sync_and_step(
        &mut self,
        cfg: &WallpaperConfig,
        env: &WallpaperRuntimeEnv,
        now_mono: Duration,
        mgr: &mut dyn WallpaperManager,
        journal_store: &dyn JournalStore,
        journal: &mut StateJournal,
    ) -> Result<bool, FeatureError> {
        if cfg.mode == WallpaperMode::Disabled {
            return self.disable_and_restore(mgr, journal_store, journal);
        }
        let cfg_changed = self.applied_cfg.as_ref() != Some(cfg);
        if cfg_changed {
            self.candidates = discover_slideshow_candidates(cfg);
            if !self.candidates.is_empty() {
                self.slide_index %= self.candidates.len();
            }
            self.applied_cfg = Some(cfg.clone());
        }
        let next_pause = evaluate_pause_reason(&cfg.auto_pause, env);
        let resumed = self.pause_reason.is_some() && next_pause.is_none();
        self.pause_reason = next_pause;
        // Explicit user selections (static wallpaper or live poster fallback) must apply immediately
        // even when Control Center covers the desktop; auto-pause only gates live video & schedules.
        if cfg_changed && should_apply_immediate_selection(cfg, env) {
            self.state = if self.pause_reason.is_some() {
                FeatureState::Suspended
            } else {
                FeatureState::Enabled
            };
            self.due_while_paused = false;
            return self.apply_now(cfg, now_mono, false, mgr, journal_store, journal);
        }
        if self.pause_reason.is_some() {
            self.state = FeatureState::Suspended;
            if cfg_changed || self.is_transition_due(cfg, now_mono, mgr.local_wall_time()) {
                self.due_while_paused = true;
            }
            return Ok(false);
        }
        self.state = FeatureState::Enabled;
        if cfg_changed
            || self.due_while_paused
            || (resumed && self.last_applied_mono.is_none())
            || self.is_transition_due(cfg, now_mono, mgr.local_wall_time())
        {
            let advance = !cfg_changed && self.last_applied_mono.is_some();
            self.due_while_paused = false;
            return self.apply_now(cfg, now_mono, advance, mgr, journal_store, journal);
        }
        Ok(false)
    }

    /// Manually advances to the next slideshow wallpaper (`IpcRequest::NextWallpaperSlide`).
    pub fn advance_next_slide(
        &mut self,
        cfg: &WallpaperConfig,
        now_mono: Duration,
        mgr: &mut dyn WallpaperManager,
        journal_store: &dyn JournalStore,
        journal: &mut StateJournal,
    ) -> Result<bool, FeatureError> {
        if cfg.mode != WallpaperMode::Slideshow {
            return Ok(false);
        }
        self.candidates = discover_slideshow_candidates(cfg);
        if self.candidates.is_empty() {
            return Ok(false);
        }
        self.apply_now(cfg, now_mono, true, mgr, journal_store, journal)
    }

    /// Coalesced wait deadline in milliseconds (`None` when disabled, static, on-login, or paused).
    #[must_use]
    pub fn next_deadline_ms(
        &self,
        cfg: &WallpaperConfig,
        now_mono: Duration,
        wall_time: LocalWallTime,
    ) -> Option<u32> {
        if self.pause_reason.is_some() {
            return None;
        }
        let secs = match cfg.mode {
            WallpaperMode::Disabled
            | WallpaperMode::StaticPerMonitor
            | WallpaperMode::LiveVideo => return None,
            WallpaperMode::DayNight => {
                if cfg.day_image.is_none() && cfg.night_image.is_none() {
                    return None;
                }
                wall_time.secs_until_next_hour_in(&[cfg.day_start_hour, cfg.night_start_hour])?
            }
            WallpaperMode::Slideshow => {
                if self.candidates.is_empty() {
                    return None;
                }
                match &cfg.schedule {
                    SlideshowSchedule::OnLogin => return None,
                    SlideshowSchedule::TimeOfDayHours(hours) => {
                        wall_time.secs_until_next_hour_in(hours)?
                    }
                    SlideshowSchedule::IntervalSecs(interval) => {
                        let Some(last) = self.last_applied_mono else {
                            return Some(1);
                        };
                        interval
                            .saturating_sub(now_mono.saturating_sub(last).as_secs())
                            .max(1)
                    }
                }
            }
        };
        Some(secs.saturating_mul(1000).min(u64::from(u32::MAX)) as u32)
    }

    fn is_transition_due(
        &self,
        cfg: &WallpaperConfig,
        now_mono: Duration,
        wt: LocalWallTime,
    ) -> bool {
        match cfg.mode {
            WallpaperMode::Disabled => false,
            WallpaperMode::StaticPerMonitor | WallpaperMode::LiveVideo => {
                self.last_applied_mono.is_none()
            }
            WallpaperMode::DayNight => {
                self.last_daytime != Some(wt.is_daytime(cfg.day_start_hour, cfg.night_start_hour))
            }
            WallpaperMode::Slideshow => match &cfg.schedule {
                SlideshowSchedule::OnLogin => !self.login_applied,
                SlideshowSchedule::IntervalSecs(secs) => self
                    .last_applied_mono
                    .is_none_or(|t| now_mono.saturating_sub(t).as_secs() >= *secs),
                SlideshowSchedule::TimeOfDayHours(hours) => {
                    let Some(last) = self.last_applied_mono else {
                        return true;
                    };
                    hours.contains(&wt.hour)
                        && (self.last_tod_hour != Some(wt.hour)
                            || now_mono.saturating_sub(last) >= Duration::from_secs(3600))
                }
            },
        }
    }

    fn apply_now(
        &mut self,
        cfg: &WallpaperConfig,
        now_mono: Duration,
        advance_slide: bool,
        mgr: &mut dyn WallpaperManager,
        journal_store: &dyn JournalStore,
        journal: &mut StateJournal,
    ) -> Result<bool, FeatureError> {
        let wt = mgr.local_wall_time();
        let has_image = match cfg.mode {
            WallpaperMode::Disabled => false,
            WallpaperMode::StaticPerMonitor => has_applicable_static_image(cfg),
            WallpaperMode::Slideshow => !self.candidates.is_empty(),
            WallpaperMode::DayNight => resolve_day_night_path(cfg, wt).is_some(),
            WallpaperMode::LiveVideo => cfg
                .live_video_path
                .as_deref()
                .is_some_and(|p| PathBuf::from(p).is_file()),
        };
        if !has_image {
            return Ok(false);
        }
        ensure_baseline_journaled(mgr, journal_store, journal)?;
        mgr.set_background_color(cfg.background_rgb)?;
        mgr.set_position(cfg.fit)?;
        let applied = match cfg.mode {
            WallpaperMode::Disabled => false,
            WallpaperMode::StaticPerMonitor => {
                apply_static_wallpapers(cfg, mgr, &mut self.active_monitors)?
            }
            WallpaperMode::Slideshow => self.apply_slideshow_mode(advance_slide, wt, mgr)?,
            WallpaperMode::DayNight => apply_day_night_wallpaper(
                cfg,
                wt,
                mgr,
                &mut self.last_daytime,
                &mut self.active_monitors,
            )?,
            WallpaperMode::LiveVideo => {
                apply_live_poster_fallback(cfg, mgr, &mut self.active_monitors)?
            }
        };
        if applied {
            self.last_applied_mono = Some(now_mono);
        }
        Ok(applied)
    }

    fn apply_slideshow_mode(
        &mut self,
        advance: bool,
        wt: LocalWallTime,
        mgr: &mut dyn WallpaperManager,
    ) -> Result<bool, FeatureError> {
        if self.candidates.is_empty() {
            return Ok(false);
        }
        if advance {
            self.slide_index = (self.slide_index + 1) % self.candidates.len();
        }
        let chosen = self.candidates[self.slide_index].clone();
        mgr.set_wallpaper(None, &chosen)?;
        self.login_applied = true;
        self.last_tod_hour = Some(wt.hour);
        self.active_monitors = vec![("*".to_owned(), chosen.to_string_lossy().into_owned())];
        Ok(true)
    }

    fn disable_and_restore(
        &mut self,
        mgr: &mut dyn WallpaperManager,
        journal_store: &dyn JournalStore,
        journal: &mut StateJournal,
    ) -> Result<bool, FeatureError> {
        let was_active = self.state != FeatureState::Disabled;
        self.state = FeatureState::Disabled;
        self.applied_cfg = None;
        self.candidates.clear();
        self.active_monitors.clear();
        self.pause_reason = None;
        self.last_applied_mono = None;
        self.last_daytime = None;
        self.due_while_paused = false;
        let restored = restore_journaled_wallpaper(mgr, journal_store, journal)?;
        Ok(was_active || restored)
    }
}

fn should_apply_immediate_selection(cfg: &WallpaperConfig, env: &WallpaperRuntimeEnv) -> bool {
    matches!(
        cfg.mode,
        WallpaperMode::StaticPerMonitor | WallpaperMode::LiveVideo
    ) && !env.safe_mode
        && !env.session_locked
        && !env.suspended
        && !env.in_secure_desktop
}

impl Feature for WallpaperEngine {
    fn manifest(&self) -> &FeatureManifest {
        &self.manifest
    }
    fn init(&mut self) -> Result<(), FeatureError> {
        Ok(())
    }
    fn enable(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Enabled;
        Ok(())
    }
    fn disable(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Disabled;
        self.candidates.clear();
        self.active_monitors.clear();
        self.pause_reason = None;
        Ok(())
    }
    fn suspend(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Suspended;
        Ok(())
    }
    fn resume(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Enabled;
        Ok(())
    }
}

#[cfg(test)]
#[path = "wallpaper_engine_tests.rs"]
mod tests;
