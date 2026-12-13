//! Local wallpaper candidate discovery, folder/file import, and `IDesktopWallpaper` mode application (`M2.2`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Maximum allowed local wallpaper file size (`64 MiB`).
pub const MAX_WALLPAPER_FILE_BYTES: u64 = 64 * 1024 * 1024;

use deskr_core::config::fnv1a_64;
use deskr_core::{
    LocalWallTime, StateJournal, WallpaperAutoPausePolicy, WallpaperConfig,
    is_supported_wallpaper_extension, normalize_path_key,
};
use deskr_platform::{JournalStore, WallpaperManager, WallpaperPauseProbe};

use crate::FeatureError;

/// Active reason why scheduled wallpaper transitions are paused (`0%` CPU/GPU, `0` timers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperPauseReason {
    /// Host is in Safe Mode.
    SafeMode,
    /// Display is powered off, system is suspended, or interactive session is locked / UAC.
    ScreenOffOrLocked,
    /// Running inside a Remote Desktop (RDP) session.
    RemoteSession,
    /// A fullscreen application or game is active.
    Fullscreen,
    /// Normal visible windows cover `>= 95%` of the desktop work area.
    DesktopCovered,
    /// Windows Energy Saver / Battery Saver is engaged.
    BatterySaver,
    /// User input idle duration exceeded `user_idle_threshold_secs`.
    UserIdle,
}

impl WallpaperPauseReason {
    /// Stable diagnostic identifier for IPC and Control Center display.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SafeMode => "safe_mode",
            Self::ScreenOffOrLocked => "screen_off_or_locked",
            Self::RemoteSession => "remote_session",
            Self::Fullscreen => "fullscreen",
            Self::DesktopCovered => "desktop_covered",
            Self::BatterySaver => "battery_saver",
            Self::UserIdle => "user_idle",
        }
    }
}

/// Event-driven session and occlusion inputs evaluated by [`evaluate_pause_reason`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WallpaperRuntimeEnv {
    /// Host Safe Mode active.
    pub safe_mode: bool,
    /// System suspended (`PBT_APMSUSPEND`).
    pub suspended: bool,
    /// Session locked (`WTS_SESSION_LOCK`).
    pub session_locked: bool,
    /// Non-default input desktop (e.g., UAC secure desktop).
    pub in_secure_desktop: bool,
    /// Remote terminal session (`SM_REMOTESESSION` / `WTS_REMOTE_CONNECT`).
    pub is_remote: bool,
    /// Display powered off (`GUID_CONSOLE_DISPLAY_STATE == 0`).
    pub display_off: bool,
    /// Event-driven battery-saver override (`GUID_POWER_SAVING_STATUS`), if received.
    pub battery_saver_event: Option<bool>,
    /// Sampled fullscreen, coverage, battery-saver, and user-idle probe.
    pub probe: WallpaperPauseProbe,
}

/// Evaluates mandatory auto-pause rules (`prompt.md` §5.2) in deterministic priority order.
#[must_use]
pub fn evaluate_pause_reason(
    policy: &WallpaperAutoPausePolicy,
    env: &WallpaperRuntimeEnv,
) -> Option<WallpaperPauseReason> {
    if env.safe_mode {
        return Some(WallpaperPauseReason::SafeMode);
    }
    let locked_or_off = env.suspended
        || env.session_locked
        || env.in_secure_desktop
        || env.display_off
        || env.probe.screen_off;
    if policy.pause_on_screen_off_or_locked && locked_or_off {
        return Some(WallpaperPauseReason::ScreenOffOrLocked);
    }
    if policy.pause_on_remote_session && env.is_remote {
        return Some(WallpaperPauseReason::RemoteSession);
    }
    if policy.pause_on_fullscreen && env.probe.fullscreen_active {
        return Some(WallpaperPauseReason::Fullscreen);
    }
    if policy.pause_on_covered_desktop && env.probe.desktop_covered {
        return Some(WallpaperPauseReason::DesktopCovered);
    }
    let saver = env
        .battery_saver_event
        .unwrap_or(env.probe.battery_saver_active);
    if policy.pause_on_battery_saver && saver {
        return Some(WallpaperPauseReason::BatterySaver);
    }
    if policy.pause_on_user_idle && env.probe.user_idle_secs >= policy.user_idle_threshold_secs {
        return Some(WallpaperPauseReason::UserIdle);
    }
    None
}

/// Collects deduplicated local image files from `slideshow_folders` and `imported_images`.
#[must_use]
pub fn discover_slideshow_candidates(cfg: &WallpaperConfig) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for folder in &cfg.slideshow_folders {
        let folder_path = Path::new(folder);
        if is_safe_wallpaper_dir(folder_path)
            && let Ok(entries) = fs::read_dir(folder_path)
        {
            let mut dir_files: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| is_safe_wallpaper_file(p))
                .collect();
            dir_files.sort();
            for p in dir_files {
                if seen.insert(normalize_path_key(&p.to_string_lossy())) {
                    out.push(p);
                }
            }
        }
    }
    for raw in &cfg.imported_images {
        let p = PathBuf::from(raw);
        if is_safe_wallpaper_file(&p) && seen.insert(normalize_path_key(raw)) {
            out.push(p);
        }
    }
    if cfg.shuffle && out.len() > 1 {
        shuffle_deterministic(&mut out);
    }
    out
}

fn shuffle_deterministic(items: &mut [PathBuf]) {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for p in items.iter() {
        state ^= fnv1a_64(p.to_string_lossy().as_bytes());
        state = state.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    }
    for i in (1..items.len()).rev() {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let idx = (state.wrapping_mul(0x2545_F491_4F6C_DD1D) as usize) % (i + 1);
        items.swap(i, idx);
    }
}

pub(crate) fn has_parent_dir(path: &Path) -> bool {
    path.components().any(|c| c == Component::ParentDir)
        || path
            .to_string_lossy()
            .split(['/', '\\'])
            .any(|seg| seg == "..")
}

pub(crate) fn is_safe_wallpaper_file(path: &Path) -> bool {
    if has_parent_dir(path) || !is_supported_path(path) {
        return false;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    !meta.file_type().is_symlink()
        && meta.file_type().is_file()
        && meta.len() <= MAX_WALLPAPER_FILE_BYTES
}

pub(crate) fn is_safe_wallpaper_dir(path: &Path) -> bool {
    if has_parent_dir(path) {
        return false;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    !meta.file_type().is_symlink() && meta.file_type().is_dir()
}

fn is_supported_path(path: &Path) -> bool {
    is_supported_wallpaper_extension(&path.to_string_lossy())
}

/// Imports dropped or selected local image files and folders into `cfg`, returning added count.
pub fn import_wallpaper_paths(cfg: &mut WallpaperConfig, paths: &[PathBuf]) -> usize {
    let mut added = 0usize;
    for p in paths {
        if is_safe_wallpaper_dir(p) {
            let s = p.to_string_lossy().into_owned();
            let key = normalize_path_key(&s);
            if !cfg
                .slideshow_folders
                .iter()
                .any(|f| normalize_path_key(f) == key)
            {
                cfg.slideshow_folders.push(s);
                added += 1;
            }
        } else if is_safe_wallpaper_file(p) {
            let s = p.to_string_lossy().into_owned();
            let key = normalize_path_key(&s);
            if !cfg
                .imported_images
                .iter()
                .any(|f| normalize_path_key(f) == key)
            {
                cfg.imported_images.push(s);
                added += 1;
            }
        }
    }
    added
}

/// Restores `journal.wallpaper` if `modified_by_deskr == true` and persists the updated journal.
pub fn restore_journaled_wallpaper(
    mgr: &mut dyn WallpaperManager,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> Result<bool, FeatureError> {
    if let Some(ref mut snap) = journal.wallpaper
        && snap.modified_by_deskr
    {
        mgr.restore_snapshot(snap)?;
        snap.modified_by_deskr = false;
        journal_store.save(journal)?;
        return Ok(true);
    }
    Ok(false)
}

pub(crate) fn ensure_baseline_journaled(
    mgr: &dyn WallpaperManager,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> Result<(), FeatureError> {
    if journal
        .wallpaper
        .as_ref()
        .is_some_and(|w| w.modified_by_deskr)
    {
        return Ok(());
    }
    let mut snap = mgr.capture_snapshot()?;
    snap.modified_by_deskr = true;
    journal.wallpaper = Some(snap);
    journal_store.save(journal)?;
    Ok(())
}

pub(crate) fn has_applicable_static_image(cfg: &WallpaperConfig) -> bool {
    let has_def = cfg
        .default_image
        .as_deref()
        .is_some_and(|p| is_safe_wallpaper_file(Path::new(p)));
    has_def
        || cfg
            .per_monitor_images
            .values()
            .any(|p| is_safe_wallpaper_file(Path::new(p)))
}

pub(crate) fn resolve_day_night_path(cfg: &WallpaperConfig, wt: LocalWallTime) -> Option<&str> {
    let is_day = wt.is_daytime(cfg.day_start_hour, cfg.night_start_hour);
    let chosen = if is_day {
        cfg.day_image.as_deref().or(cfg.night_image.as_deref())
    } else {
        cfg.night_image.as_deref().or(cfg.day_image.as_deref())
    }?;
    is_safe_wallpaper_file(Path::new(chosen)).then_some(chosen)
}

pub(crate) fn apply_static_wallpapers(
    cfg: &WallpaperConfig,
    mgr: &mut dyn WallpaperManager,
    active_monitors: &mut Vec<(String, String)>,
) -> Result<bool, FeatureError> {
    active_monitors.clear();
    let mut any = false;
    if let Some(ref def_img) = cfg.default_image {
        let p = Path::new(def_img);
        if is_safe_wallpaper_file(p) {
            mgr.set_wallpaper(None, p)?;
            active_monitors.push(("*".to_owned(), def_img.clone()));
            any = true;
        }
    }
    let live_monitors = mgr.query_monitor_wallpapers().unwrap_or_default();
    for (mon_id, img) in &cfg.per_monitor_images {
        let p = Path::new(img);
        if !is_safe_wallpaper_file(p) {
            continue;
        }
        if !live_monitors.is_empty()
            && !live_monitors
                .iter()
                .any(|m| m.monitor_id.eq_ignore_ascii_case(mon_id))
        {
            continue;
        }
        mgr.set_wallpaper(Some(mon_id), p)?;
        active_monitors.push((mon_id.clone(), img.clone()));
        any = true;
    }
    Ok(any)
}

pub(crate) fn apply_day_night_wallpaper(
    cfg: &WallpaperConfig,
    wt: LocalWallTime,
    mgr: &mut dyn WallpaperManager,
    last_daytime: &mut Option<bool>,
    active_monitors: &mut Vec<(String, String)>,
) -> Result<bool, FeatureError> {
    let is_day = wt.is_daytime(cfg.day_start_hour, cfg.night_start_hour);
    let Some(path_str) = resolve_day_night_path(cfg, wt) else {
        return Ok(false);
    };
    let p = Path::new(path_str);
    mgr.set_wallpaper(None, p)?;
    *last_daytime = Some(is_day);
    *active_monitors = vec![("*".to_owned(), path_str.to_owned())];
    Ok(true)
}

pub(crate) fn apply_live_poster_fallback(
    cfg: &WallpaperConfig,
    mgr: &mut dyn WallpaperManager,
    active_monitors: &mut Vec<(String, String)>,
) -> Result<bool, FeatureError> {
    let Some(ref video) = cfg.live_video_path else {
        return Ok(false);
    };
    if let Some(ref poster) = cfg.live_poster_path {
        let p = Path::new(poster);
        if is_safe_wallpaper_file(p) {
            let _ = mgr.set_wallpaper(None, p);
        }
    }
    *active_monitors = vec![("live".to_owned(), video.clone())];
    Ok(true)
}
