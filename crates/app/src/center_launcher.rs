//! Hybrid Control Center launcher (`deskr-center.exe` with pure-Rust `--center` fallback).

use std::path::{Path, PathBuf};

use deskr_core::BoxId;
use deskr_platform_windows::desktop_attach::spawn_on_default_desktop;
use deskr_platform_windows::package_identity::{
    file_exists_packaged_safe, resolve_package_sibling_file,
};
use deskr_platform_windows::webview2_probe::is_webview2_runtime_available;

/// Companion Tauri 2 Control Center executable filename placed beside `deskr.exe`.
pub const TAURI_CENTER_EXE: &str = "deskr-center.exe";

/// Resolved executable and CLI arguments for launching the Control Center.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CenterLaunchPlan {
    /// Executable path to spawn (`deskr-center.exe` or `deskr.exe`).
    pub exe: PathBuf,
    /// Arguments passed to the executable.
    pub args: Vec<String>,
    /// `true` when launching the Tauri 2 companion Control Center.
    pub uses_tauri: bool,
}

fn locate_tauri_center_exe(current_exe: &Path) -> Option<PathBuf> {
    let sibling = current_exe.with_file_name(TAURI_CENTER_EXE);
    if file_exists_packaged_safe(&sibling) {
        return Some(sibling);
    }
    if std::env::current_exe().ok().as_deref() == Some(current_exe)
        && let Some(packaged) = resolve_package_sibling_file(TAURI_CENTER_EXE)
    {
        return Some(packaged);
    }
    let dir = current_exe.parent()?;
    let in_cargo_target = dir
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|n| n == "target");
    if in_cargo_target && let Some(repo_root) = dir.parent().and_then(Path::parent) {
        let dev_release = repo_root
            .join("apps")
            .join("center-ui")
            .join("src-tauri")
            .join("target")
            .join("release")
            .join(TAURI_CENTER_EXE);
        if file_exists_packaged_safe(&dev_release) {
            return Some(dev_release);
        }
    }
    None
}

/// Resolves whether to launch sibling `deskr-center.exe` or pure-Rust `deskr.exe --center`.
#[must_use]
pub fn resolve_center_launch_plan(
    current_exe: &Path,
    tab: Option<&str>,
    box_id: Option<BoxId>,
    webview2_available: bool,
    force_rust: bool,
) -> CenterLaunchPlan {
    let tauri_exe = (!force_rust && webview2_available)
        .then(|| locate_tauri_center_exe(current_exe))
        .flatten();
    let uses_tauri = tauri_exe.is_some();
    let mut args = Vec::new();
    if !uses_tauri {
        args.push("--center".to_owned());
    }
    if let Some(t) = tab {
        args.push("--tab".to_owned());
        args.push(t.to_owned());
    }
    if let Some(id) = box_id {
        args.push("--box".to_owned());
        args.push(id.0.to_string());
    }
    CenterLaunchPlan {
        exe: tauri_exe.unwrap_or_else(|| current_exe.to_path_buf()),
        args,
        uses_tauri,
    }
}

fn force_rust_center_requested() -> bool {
    std::env::var_os("DESKR_FORCE_RUST_CENTER").is_some_and(|v| v == "1")
        || std::env::var_os("DESKR_TEST_HEADLESS_DESKTOP").is_some_and(|v| v == "1")
}

/// Spawns the best available Control Center on `WinSta0\Default` (from tray, hotkey, or box menu).
pub fn spawn_control_center_target(tab: Option<&str>, box_id: Option<BoxId>) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let force_rust = force_rust_center_requested();
    let wv2 = !force_rust && is_webview2_runtime_available();
    let plan = resolve_center_launch_plan(&exe, tab, box_id, wv2, force_rust);
    let refs: Vec<&str> = plan.args.iter().map(String::as_str).collect();
    if spawn_on_default_desktop(&plan.exe, &refs).is_err() && plan.uses_tauri {
        let fallback = resolve_center_launch_plan(&exe, tab, box_id, false, true);
        let fb_refs: Vec<&str> = fallback.args.iter().map(String::as_str).collect();
        let _ = spawn_on_default_desktop(&fallback.exe, &fb_refs);
    }
}

/// Hands off `deskr.exe --center` (e.g. Start Menu shortcut) to `deskr-center.exe` when available.
///
/// Returns `true` if `deskr-center.exe` was spawned and the caller should exit cleanly, or `false`
/// when the caller should proceed with the pure-Rust fallback UI in `crates/center`.
pub fn try_handoff_to_tauri_center(tab: Option<&str>, box_id: Option<u64>) -> bool {
    if force_rust_center_requested() {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let plan = resolve_center_launch_plan(
        &exe,
        tab,
        box_id.map(BoxId),
        is_webview2_runtime_available(),
        false,
    );
    if !plan.uses_tauri {
        return false;
    }
    let refs: Vec<&str> = plan.args.iter().map(String::as_str).collect();
    spawn_on_default_desktop(&plan.exe, &refs).is_ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn prefers_tauri_when_present_and_falls_back_cleanly() {
        let dir = std::env::temp_dir().join(format!("deskr_launcher_t_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let core_exe = dir.join("deskr.exe");
        let tauri_exe = dir.join(TAURI_CENTER_EXE);
        fs::write(&core_exe, b"").expect("core placeholder");

        // Missing deskr-center.exe -> pure-Rust fallback even when WebView2 exists.
        let missing = resolve_center_launch_plan(&core_exe, Some("themes"), None, true, false);
        assert!(!missing.uses_tauri);
        assert_eq!(missing.exe, core_exe);
        assert_eq!(missing.args, vec!["--center", "--tab", "themes"]);

        // Present deskr-center.exe + WebView2 -> Tauri 2 Control Center.
        fs::write(&tauri_exe, b"").expect("tauri placeholder");
        let tauri =
            resolve_center_launch_plan(&core_exe, Some("boxes"), Some(BoxId(9)), true, false);
        assert!(tauri.uses_tauri);
        assert_eq!(tauri.exe, tauri_exe);
        assert_eq!(tauri.args, vec!["--tab", "boxes", "--box", "9"]);

        // Missing WebView2 -> automatic pure-Rust fallback.
        let no_wv2 = resolve_center_launch_plan(&core_exe, None, None, false, false);
        assert!(!no_wv2.uses_tauri);
        assert_eq!(no_wv2.args, vec!["--center"]);

        // Explicit DESKR_FORCE_RUST_CENTER override -> pure-Rust fallback.
        let forced = resolve_center_launch_plan(&core_exe, None, None, true, true);
        assert!(!forced.uses_tauri);

        let _ = fs::remove_dir_all(&dir);
    }
}
