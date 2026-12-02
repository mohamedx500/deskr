//! Documented Microsoft Edge WebView2 Evergreen Runtime registry probe.
//!
//! Queries the three standard Microsoft Edge Update client keys for the
//! Evergreen WebView2 Runtime GUID (`{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`):
//! 1. `HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{...}`
//! 2. `HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\{...}`
//! 3. `HKCU\Software\Microsoft\EdgeUpdate\Clients\{...}`
//!
//! Used by `deskr` to select `deskr-center.exe` (Tauri 2) when the Evergreen
//! WebView2 Runtime is installed and automatically fall back to pure-Rust
//! `deskr.exe --center` otherwise.

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, RegOpenKeyExW,
};
use windows::core::PCWSTR;

use crate::reg_hkcu::{OwnedRegKey, read_string_val, to_wide};

const WEBVIEW2_GUID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

/// Returns `true` when `raw` is a valid non-empty, non-zero WebView2 version string.
#[must_use]
pub fn is_valid_webview2_version(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "0.0.0.0" {
        return false;
    }
    trimmed
        .split('.')
        .next()
        .is_some_and(|major| major.parse::<u32>().is_ok_and(|n| n > 0))
}

/// Returns the installed Evergreen WebView2 Runtime version string, if present.
#[must_use]
pub fn webview2_runtime_version() -> Option<String> {
    let candidates = [
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_GUID}"),
        ),
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_GUID}"),
        ),
        (
            HKEY_CURRENT_USER,
            format!(r"Software\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_GUID}"),
        ),
    ];
    for (root, subkey) in candidates {
        if let Some(ver) = query_pv_value(root, &subkey)
            && is_valid_webview2_version(&ver)
        {
            return Some(ver);
        }
    }
    None
}

/// Returns `true` when Microsoft Edge WebView2 Evergreen Runtime is available.
#[must_use]
pub fn is_webview2_runtime_available() -> bool {
    webview2_runtime_version().is_some()
}

fn query_pv_value(root: HKEY, subkey: &str) -> Option<String> {
    let wide = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Read-only registry open on predefined `HKLM`/`HKCU` handle with null-terminated UTF-16 path.
    let rc = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(wide.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &raw mut hkey,
        )
    };
    if rc.is_err() {
        return None;
    }
    let owned = OwnedRegKey(hkey);
    read_string_val(owned.0, "pv").ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_webview2_version_strings() {
        assert!(is_valid_webview2_version("156.0.4314.58"));
        assert!(is_valid_webview2_version(" 120.0.2210.91 "));
        assert!(!is_valid_webview2_version(""));
        assert!(!is_valid_webview2_version("0.0.0.0"));
        assert!(!is_valid_webview2_version("invalid"));
    }

    #[test]
    fn runtime_probe_matches_version_presence() {
        assert_eq!(
            is_webview2_runtime_available(),
            webview2_runtime_version().is_some()
        );
    }
}
