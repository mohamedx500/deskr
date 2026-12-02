//! Fast Windows Start Menu program & recent document scanner and launcher (zero injection).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use windows::Win32::System::Shutdown::LockWorkStation;

use crate::taskbar_shell_data::shell_open_path;

/// Start Menu application or recent document shortcut entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartShortcutItem {
    /// Clean display label (filename stem without `.lnk`).
    pub title: String,
    /// Full path to `.lnk` or target item.
    pub path: PathBuf,
}

/// Scans per-user and machine Start Menu Programs folders recursively (capped for `< 20 ms` load).
#[must_use]
pub fn scan_start_menu_shortcuts() -> Vec<StartShortcutItem> {
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(progdata) = std::env::var_os("PROGRAMDATA") {
        roots.push(
            PathBuf::from(progdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        collect_lnk_recursive(&root, 0, &mut seen, &mut out);
    }
    out.sort_by_key(|a| a.title.to_ascii_lowercase());
    out
}

fn collect_lnk_recursive(
    dir: &Path,
    depth: usize,
    seen: &mut HashSet<String>,
    out: &mut Vec<StartShortcutItem>,
) {
    if depth > 3 || out.len() >= 256 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lnk_recursive(&path, depth + 1, seen, out);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            let title = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let key = title.to_ascii_lowercase();
            if !title.is_empty() && !key.contains("uninstall") && seen.insert(key) {
                out.push(StartShortcutItem { title, path });
            }
        }
    }
}

/// Returns up to 12 most recently modified `.lnk` items from `%APPDATA%\Microsoft\Windows\Recent`.
#[must_use]
pub fn scan_recent_shortcuts() -> Vec<StartShortcutItem> {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let dir = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Recent");
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut dated = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            let mtime = entry.metadata().and_then(|m| m.modified()).ok();
            let title = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !title.is_empty() {
                dated.push((mtime, StartShortcutItem { title, path }));
            }
        }
    }
    dated.sort_by_key(|a| std::cmp::Reverse(a.0));
    dated.into_iter().take(12).map(|(_, item)| item).collect()
}

/// Returns the current Windows username for display in the Start Launcher footer.
#[must_use]
pub fn current_windows_user_name() -> String {
    std::env::var("USERNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Windows User".to_owned())
}

/// Opens a quick user folder (`"documents"`, `"downloads"`, `"pictures"`, or `"settings"`).
pub fn open_quick_folder(kind: &str) {
    if kind == "settings" {
        shell_open_path(Path::new("ms-settings:"));
        return;
    }
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return;
    };
    let sub = match kind {
        "documents" => "Documents",
        "downloads" => "Downloads",
        "pictures" => "Pictures",
        _ => return,
    };
    shell_open_path(&PathBuf::from(home).join(sub));
}

/// Executes a safe Start Menu footer power action (`lock` locks workstation; `power` opens Power settings).
pub fn trigger_start_power_action(lock_workstation: bool) {
    if lock_workstation {
        // SAFETY: Documented Win32 `LockWorkStation` locks the interactive session cleanly.
        let _ = unsafe { LockWorkStation() };
    } else {
        shell_open_path(Path::new("ms-settings:powersleep"));
    }
}
