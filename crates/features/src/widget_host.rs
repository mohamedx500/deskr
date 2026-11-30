//! Single-process `WidgetHost` (`Feature` impl), ref-counted providers, minute-boundary scheduling, and `.ics` import (`M3`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use deskr_anim::SpringParams;
use deskr_core::{
    CalendarEvent, LocalWallTime, MAX_ICS_BYTES, PomodoroPhase, WidgetId, WidgetKind,
    WidgetsConfig, parse_ics_events,
};
use deskr_platform::PlatformError;
use deskr_ui_kit::LayoutDirection;

use crate::{Feature, FeatureError, FeatureId, FeatureManifest, FeatureState};

/// Active ref-counts of shared data providers across enabled desktop widgets (`prompt.md` §5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProviderRefCounts {
    /// Active widgets bound to minute-boundary wall-clock updates (`Clock`, `DateCalendar`).
    pub wall_clock_minute: usize,
    /// Active widgets explicitly requesting 1 Hz wall-clock updates (`Clock` with `show_seconds = true`).
    pub wall_clock_second: usize,
    /// Active `DateCalendar` widgets consuming imported `.ics` agendas.
    pub calendar_agenda: usize,
    /// Active `Notes` widgets.
    pub notes_text: usize,
    /// Active `Pomodoro` widgets currently ticking (`running == true`).
    pub pomodoro_running: usize,
}

/// Interactive Pomodoro control actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroControlOp {
    /// Start or pause countdown.
    ToggleRun,
    /// Pause and reset `remaining_secs` to current phase duration.
    Reset,
    /// Advance immediately to the next phase (`Focus <-> ShortBreak`).
    SkipPhase,
}

#[derive(Debug, Clone, Copy)]
struct ActivePomodoroRun {
    last_tick_mono: Duration,
}

/// Single-process widget host state machine (`0` overhead, `0` providers, `0` timers when disabled).
#[derive(Debug)]
pub struct WidgetHost {
    manifest: FeatureManifest,
    state: FeatureState,
    ref_counts: ProviderRefCounts,
    running_pomodoros: BTreeMap<WidgetId, ActivePomodoroRun>,
    focused_note: Option<WidgetId>,
    last_rendered_minute: Option<(u8, u8, u8)>,
}

impl Default for WidgetHost {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetHost {
    /// Creates an idle disabled `WidgetHost` (`0` heap buffers, `0` timers).
    #[must_use]
    pub fn new() -> Self {
        Self {
            manifest: FeatureManifest {
                id: FeatureId("deskr.widgets".to_owned()),
                motion: SpringParams::default(),
                direction: LayoutDirection::Ltr,
            },
            state: FeatureState::Disabled,
            ref_counts: ProviderRefCounts::default(),
            running_pomodoros: BTreeMap::new(),
            focused_note: None,
            last_rendered_minute: None,
        }
    }

    /// Current feature lifecycle state.
    #[must_use]
    pub const fn state(&self) -> FeatureState {
        self.state
    }

    /// Current ref-counted provider subscription counts.
    #[must_use]
    pub const fn provider_ref_counts(&self) -> ProviderRefCounts {
        self.ref_counts
    }

    /// Currently focused Notes widget ID (`None` if unfocused).
    #[must_use]
    pub const fn focused_note(&self) -> Option<WidgetId> {
        self.focused_note
    }

    /// Sets or clears keyboard focus on a `Notes` widget.
    pub fn set_focused_note(&mut self, id: Option<WidgetId>) {
        self.focused_note = id;
    }

    /// Returns `true` if Pomodoro `id` is actively ticking.
    #[must_use]
    pub fn is_pomodoro_running(&self, id: WidgetId) -> bool {
        self.running_pomodoros.contains_key(&id)
    }

    /// Recomputes ref-counted provider bindings and advances any running Pomodoro timers.
    /// Returns `true` when widget surfaces need a redraw.
    pub fn sync_and_tick(
        &mut self,
        cfg: &mut WidgetsConfig,
        safe_mode: bool,
        suspended_or_locked: bool,
        now_mono: Duration,
        wall_time: LocalWallTime,
    ) -> bool {
        if !cfg.enabled || safe_mode || !cfg.instances.iter().any(|w| w.enabled) {
            let was_active = self.state != FeatureState::Disabled;
            self.disable_all();
            return was_active;
        }
        if suspended_or_locked {
            self.state = FeatureState::Suspended;
            return false;
        }
        let prev_state = self.state;
        self.state = FeatureState::Enabled;
        self.running_pomodoros.retain(|id, _| {
            cfg.instances
                .iter()
                .any(|w| w.id == *id && w.enabled && w.kind == WidgetKind::Pomodoro)
        });
        let pomo_changed = self.advance_running_pomodoros(cfg, now_mono);
        self.ref_counts = compute_ref_counts(cfg, &self.running_pomodoros);

        let need_sec = self.ref_counts.wall_clock_second > 0;
        let clock_sig = (
            wall_time.hour,
            wall_time.minute,
            if need_sec { wall_time.second } else { 0 },
        );
        let time_changed =
            self.ref_counts.wall_clock_minute > 0 && self.last_rendered_minute != Some(clock_sig);
        if self.ref_counts.wall_clock_minute > 0 {
            self.last_rendered_minute = Some(clock_sig);
        }
        prev_state != FeatureState::Enabled || pomo_changed || time_changed
    }

    /// Returns the next event-driven wakeup deadline in ms (`None` when disabled or suspended).
    /// Aligns `Clock`/`DateCalendar` strictly to the minute boundary (`60 - second`) unless `show_seconds` or Pomodoro is running!
    #[must_use]
    pub fn next_deadline_ms(&self, wall_time: LocalWallTime) -> Option<u32> {
        if self.state != FeatureState::Enabled {
            return None;
        }
        if self.ref_counts.pomodoro_running > 0 || self.ref_counts.wall_clock_second > 0 {
            return Some(1_000);
        }
        if self.ref_counts.wall_clock_minute > 0 {
            let secs_to_next_min = u32::from(60u8.saturating_sub(wall_time.second.min(59)).max(1));
            return Some(secs_to_next_min * 1_000);
        }
        None
    }

    /// Applies a [`PomodoroControlOp`] (`ToggleRun`, `Reset`, `SkipPhase`) to `widget_id`.
    pub fn control_pomodoro(
        &mut self,
        cfg: &mut WidgetsConfig,
        widget_id: WidgetId,
        op: PomodoroControlOp,
        now_mono: Duration,
    ) -> bool {
        let Some(inst) = cfg
            .instances
            .iter_mut()
            .find(|w| w.id == widget_id && w.kind == WidgetKind::Pomodoro)
        else {
            return false;
        };
        match op {
            PomodoroControlOp::ToggleRun => {
                if self.running_pomodoros.remove(&widget_id).is_none() {
                    if inst.pomodoro.remaining_secs == 0 {
                        inst.pomodoro.remaining_secs = phase_duration_secs(&inst.pomodoro);
                    }
                    self.running_pomodoros.insert(
                        widget_id,
                        ActivePomodoroRun {
                            last_tick_mono: now_mono,
                        },
                    );
                }
            }
            PomodoroControlOp::Reset => {
                self.running_pomodoros.remove(&widget_id);
                inst.pomodoro.remaining_secs = phase_duration_secs(&inst.pomodoro);
            }
            PomodoroControlOp::SkipPhase => {
                transition_pomodoro_phase(&mut inst.pomodoro);
                if let Some(run) = self.running_pomodoros.get_mut(&widget_id) {
                    run.last_tick_mono = now_mono;
                }
            }
        }
        self.ref_counts = compute_ref_counts(cfg, &self.running_pomodoros);
        true
    }

    fn advance_running_pomodoros(&mut self, cfg: &mut WidgetsConfig, now_mono: Duration) -> bool {
        let mut changed = false;
        for inst in &mut cfg.instances {
            let Some(run) = self.running_pomodoros.get_mut(&inst.id) else {
                continue;
            };
            let elapsed = now_mono.saturating_sub(run.last_tick_mono).as_secs() as u32;
            if elapsed == 0 {
                continue;
            }
            run.last_tick_mono += Duration::from_secs(u64::from(elapsed));
            changed = true;
            if elapsed >= inst.pomodoro.remaining_secs {
                transition_pomodoro_phase(&mut inst.pomodoro);
                self.running_pomodoros.remove(&inst.id);
            } else {
                inst.pomodoro.remaining_secs -= elapsed;
            }
        }
        changed
    }

    fn disable_all(&mut self) {
        self.state = FeatureState::Disabled;
        self.ref_counts = ProviderRefCounts::default();
        self.running_pomodoros.clear();
        self.focused_note = None;
        self.last_rendered_minute = None;
    }
}

fn phase_duration_secs(p: &deskr_core::PomodoroWidgetSettings) -> u32 {
    match p.phase {
        PomodoroPhase::Focus => u32::from(p.focus_mins.max(1)) * 60,
        PomodoroPhase::ShortBreak => u32::from(p.break_mins.max(1)) * 60,
    }
}

fn transition_pomodoro_phase(p: &mut deskr_core::PomodoroWidgetSettings) {
    match p.phase {
        PomodoroPhase::Focus => {
            p.completed_sessions = p.completed_sessions.saturating_add(1);
            p.phase = PomodoroPhase::ShortBreak;
            p.remaining_secs = u32::from(p.break_mins.max(1)) * 60;
        }
        PomodoroPhase::ShortBreak => {
            p.phase = PomodoroPhase::Focus;
            p.remaining_secs = u32::from(p.focus_mins.max(1)) * 60;
        }
    }
}

fn compute_ref_counts(
    cfg: &WidgetsConfig,
    running: &BTreeMap<WidgetId, ActivePomodoroRun>,
) -> ProviderRefCounts {
    let mut rc = ProviderRefCounts::default();
    if !cfg.enabled {
        return rc;
    }
    for w in cfg.instances.iter().filter(|w| w.enabled) {
        match w.kind {
            WidgetKind::Clock => {
                rc.wall_clock_minute += 1;
                if w.clock.show_seconds {
                    rc.wall_clock_second += 1;
                }
            }
            WidgetKind::DateCalendar => {
                rc.wall_clock_minute += 1;
                rc.calendar_agenda += 1;
            }
            WidgetKind::Notes => rc.notes_text += 1,
            WidgetKind::Pomodoro => {
                if running.contains_key(&w.id) {
                    rc.pomodoro_running += 1;
                }
            }
        }
    }
    rc
}

/// Reads, validates, and imports an RFC 5545 `.ics` file into `widget_id`'s agenda (`<= 64` events).
pub fn import_ics_into_widget(
    cfg: &mut WidgetsConfig,
    widget_id: WidgetId,
    ics_path: &Path,
) -> Result<usize, FeatureError> {
    let meta = fs::metadata(ics_path)
        .map_err(|e| PlatformError::OperationFailed(format!("stat {}: {e}", ics_path.display())))?;
    if meta.len() > MAX_ICS_BYTES as u64 {
        return Err(PlatformError::OperationFailed("ICS file exceeds 512 KiB".into()).into());
    }
    let raw = fs::read_to_string(ics_path)
        .map_err(|e| PlatformError::OperationFailed(format!("read {}: {e}", ics_path.display())))?;
    let mut events: Vec<CalendarEvent> = parse_ics_events(&raw)?;
    events.truncate(64);
    let count = events.len();
    let inst = cfg
        .instances
        .iter_mut()
        .find(|w| w.id == widget_id && w.kind == WidgetKind::DateCalendar)
        .ok_or_else(|| PlatformError::OperationFailed("calendar widget not found".into()))?;
    inst.calendar.ics_source_path = Some(ics_path.to_string_lossy().into_owned());
    inst.calendar.agenda_events = events;
    Ok(count)
}

impl Feature for WidgetHost {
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
        self.disable_all();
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
#[path = "widget_host_tests.rs"]
mod tests;
