//! CLI argument parser for `--tab <name>` and `--box <id>` launch routing.

use serde::Serialize;

/// Target view requested on launch or forwarded by a secondary single-instance invocation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LaunchTarget {
    /// Optional navigation tab slug (`boxes`, `wallpapers`, `cursors`, `themes`, `widgets`, `snapshots`, `settings`, `diagnostics`, `about`).
    pub tab: Option<String>,
    /// Optional numeric Desktop Box ID to focus.
    pub box_id: Option<u64>,
}

const VALID_TABS: [&str; 10] = [
    "boxes",
    "wallpapers",
    "personalization",
    "cursors",
    "themes",
    "widgets",
    "snapshots",
    "settings",
    "diagnostics",
    "about",
];

/// Parses `--tab <slug>` and `--box <id>` from an OS argument slice (skipping `argv[0]`).
#[must_use]
pub fn parse_launch_args<S: AsRef<str>>(args: &[S]) -> LaunchTarget {
    let mut target = LaunchTarget::default();
    let mut i = 1usize;
    while i < args.len() {
        let cur = args[i].as_ref();
        if let Some(val) = cur.strip_prefix("--tab=") {
            target.tab = normalize_tab(val);
        } else if cur == "--tab" && i + 1 < args.len() {
            i += 1;
            target.tab = normalize_tab(args[i].as_ref());
        } else if let Some(val) = cur.strip_prefix("--box=") {
            target.box_id = val.trim().parse::<u64>().ok();
        } else if cur == "--box" && i + 1 < args.len() {
            i += 1;
            target.box_id = args[i].as_ref().trim().parse::<u64>().ok();
        }
        i += 1;
    }
    target
}

fn normalize_tab(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    VALID_TABS.contains(&lower.as_str()).then_some(lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tab_and_box_arguments_safely() {
        let a = parse_launch_args(&["deskr-center.exe", "--tab", "Wallpapers", "--box", "42"]);
        assert_eq!(a.tab.as_deref(), Some("wallpapers"));
        assert_eq!(a.box_id, Some(42));

        let b = parse_launch_args(&["deskr-center.exe", "--tab=../../evil", "--box=abc"]);
        assert_eq!(b.tab, None);
        assert_eq!(b.box_id, None);
    }
}
