//! PII-scrubbed diagnostic report builder (`prompt.md` §8).

use crate::brand::PRODUCT_NAME;

/// Inputs assembled for [`build_diagnostic_report`].
///
/// Contains only structural counts, version/OS build metadata, and sanitized warning/error lines
/// — never user desktop item names or raw file listings.
#[derive(Debug, Clone)]
pub struct DiagnosticInput<'a> {
    /// Product semantic version.
    pub product_version: &'a str,
    /// Host OS version/build string.
    pub os_build: &'a str,
    /// Whether `portable.flag` mode is active.
    pub is_portable: bool,
    /// Whether Safe Mode is active.
    pub safe_mode: bool,
    /// Optional reason Safe Mode engaged.
    pub safe_mode_reason: Option<&'a str>,
    /// Recent crash count in the configured sliding window.
    pub recent_crash_count: u32,
    /// Summary of `config.toml` status.
    pub config_status: &'a str,
    /// Summary of `motion.toml` status.
    pub motion_status: &'a str,
    /// Summary of `journal.json` status.
    pub journal_status: &'a str,
    /// Active box count (no titles or item names).
    pub box_count: usize,
    /// Active tab count.
    pub tab_count: usize,
    /// Active item reference count.
    pub item_count: usize,
    /// Number of retained local crash/panic dump files.
    pub dump_file_count: usize,
    /// Recent sanitized warning/error log lines.
    pub log_tail: &'a [String],
    /// Current user profile path to scrub (`%USERPROFILE%`).
    pub user_profile: Option<&'a str>,
    /// Current OS username to scrub (`%USERNAME%`).
    pub username: Option<&'a str>,
    /// Current `%LOCALAPPDATA%` path to scrub.
    pub local_app_data: Option<&'a str>,
}

/// Replaces user-identifying paths and usernames case-insensitively with neutral tokens.
#[must_use]
pub fn sanitize_pii(
    input: &str,
    user_profile: Option<&str>,
    username: Option<&str>,
    local_app_data: Option<&str>,
) -> String {
    let mut out = input.to_owned();
    if let Some(lad) = local_app_data.filter(|s| !s.is_empty()) {
        out = scrub_path_variants(&out, lad, "<LOCALAPPDATA>");
    }
    if let Some(profile) = user_profile.filter(|s| !s.is_empty()) {
        out = scrub_path_variants(&out, profile, "<USERPROFILE>");
    }
    if let Some(user) = username.filter(|s| !s.is_empty()) {
        out = replace_ascii_ci(&out, user, "<USER>");
    }
    out
}

fn scrub_path_variants(input: &str, path: &str, token: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while cursor < input.len() {
        if let Some(matched_len) = match_path_at(&input[cursor..], trimmed) {
            out.push_str(token);
            cursor += matched_len;
        } else {
            let ch_len = input[cursor..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&input[cursor..cursor + ch_len]);
            cursor += ch_len;
        }
    }
    out
}

const fn is_path_sep(b: u8) -> bool {
    b == b'\\' || b == b'/'
}

fn match_path_at(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    let mut hi = 0usize;
    let mut ni = 0usize;
    while ni < nb.len() {
        if is_path_sep(nb[ni]) {
            let n_start = ni;
            while ni < nb.len() && is_path_sep(nb[ni]) {
                ni += 1;
            }
            let min_seps = if n_start == 0 { ni - n_start } else { 1 };
            let h_start = hi;
            while hi < hb.len() && is_path_sep(hb[hi]) {
                hi += 1;
            }
            if hi - h_start < min_seps {
                return None;
            }
        } else {
            if hi >= hb.len() || !hb[hi].eq_ignore_ascii_case(&nb[ni]) {
                return None;
            }
            hi += 1;
            ni += 1;
        }
    }
    Some(hi)
}

/// Builds a concise, PII-scrubbed plain-text diagnostic report suitable for clipboard copy.
#[must_use]
pub fn build_diagnostic_report(input: &DiagnosticInput<'_>) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "{PRODUCT_NAME} diagnostic report (v{})",
        input.product_version
    ));
    lines.push(format!("os_build: {}", input.os_build));
    lines.push(format!("portable_mode: {}", input.is_portable));
    lines.push(format!(
        "safe_mode: {} (recent_crashes={}, reason={})",
        input.safe_mode,
        input.recent_crash_count,
        input.safe_mode_reason.unwrap_or("none")
    ));
    lines.push(format!("config: {}", input.config_status));
    lines.push(format!("motion: {}", input.motion_status));
    lines.push(format!("journal: {}", input.journal_status));
    lines.push(format!(
        "workspace_counts: boxes={} tabs={} items={}",
        input.box_count, input.tab_count, input.item_count
    ));
    lines.push(format!("local_dump_files: {}", input.dump_file_count));
    lines.push("recent_warnings_and_errors:".to_owned());
    if input.log_tail.is_empty() {
        lines.push("  (none)".to_owned());
    } else {
        for entry in input.log_tail {
            lines.push(format!("  {entry}"));
        }
    }
    let raw = lines.join("\n");
    sanitize_pii(
        &raw,
        input.user_profile,
        input.username,
        input.local_app_data,
    )
}

fn replace_ascii_ci(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() || needle.len() > haystack.len() {
        return haystack.to_owned();
    }
    let h_lower = haystack.to_ascii_lowercase();
    let n_lower = needle.to_ascii_lowercase();
    if h_lower.len() != haystack.len() {
        return haystack.replace(needle, replacement);
    }
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0usize;
    while let Some(pos) = h_lower[cursor..].find(&n_lower) {
        let abs = cursor + pos;
        out.push_str(&haystack[cursor..abs]);
        out.push_str(replacement);
        cursor = abs + needle.len();
    }
    out.push_str(&haystack[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_report_scrubs_pii_case_insensitively_and_omits_item_names() {
        let log_lines = vec![
            r"WARN failed reading c:\users\Alice\AppData\Local\deskr\config.toml".to_owned(),
            r"ERROR user Alice hit error at C:\Users\Alice\Desktop\secret_tax.pdf".to_owned(),
        ];
        let report = build_diagnostic_report(&DiagnosticInput {
            product_version: "0.1.0",
            os_build: "Windows 11 26300",
            is_portable: false,
            safe_mode: true,
            safe_mode_reason: Some("3 crashes in 300s"),
            recent_crash_count: 3,
            config_status: "valid",
            motion_status: "valid",
            journal_status: "clean_exit=true",
            box_count: 2,
            tab_count: 4,
            item_count: 15,
            dump_file_count: 1,
            log_tail: &log_lines,
            user_profile: Some(r"C:\Users\Alice"),
            username: Some("Alice"),
            local_app_data: Some(r"C:\Users\Alice\AppData\Local"),
        });

        assert!(!report.contains("Alice"));
        assert!(!report.to_ascii_lowercase().contains(r"c:\users\alice"));
        assert!(report.contains("<LOCALAPPDATA>"));
        assert!(report.contains("<USERPROFILE>"));
        assert!(report.contains("<USER>"));
        assert!(report.contains("boxes=2 tabs=4 items=15"));
    }

    #[test]
    fn sanitize_pii_scrubs_forward_slash_paths_when_username_differs_from_folder() {
        let line = "ERROR failed to load C:/Users/alice_000/AppData/Local/deskr/config.toml and C:/Users/alice_000/a.toml";
        let scrubbed = sanitize_pii(
            line,
            Some(r"C:\Users\alice_000"),
            Some("Alice Smith"),
            Some(r"C:\Users\alice_000\AppData\Local"),
        );
        assert!(scrubbed.contains("<LOCALAPPDATA>/deskr/config.toml"));
        assert!(scrubbed.contains("<USERPROFILE>/a.toml"));
        assert!(!scrubbed.to_ascii_lowercase().contains("alice_000"));
    }

    #[test]
    fn sanitize_pii_scrubs_debug_escaped_and_mixed_slash_paths() {
        let debug_line = r#"quarantined=Some("C:\\Users\\alice_000\\AppData\\Local\\deskr\\journal.json.corrupt-123")"#;
        let scrubbed_debug = sanitize_pii(
            debug_line,
            Some(r"C:\Users\alice_000"),
            Some("Alice Smith"),
            Some(r"C:\Users\alice_000\AppData\Local"),
        );
        assert!(!scrubbed_debug.to_ascii_lowercase().contains("alice_000"));
        assert!(scrubbed_debug.contains("<LOCALAPPDATA>"));

        let double_escaped = r#"tail=["quarantined=Some(\"C:\\\\Users\\\\alice_000\\\\AppData\\\\Local\\\\deskr\\\\journal.json.corrupt-123\")"]"#;
        let scrubbed_double = sanitize_pii(
            double_escaped,
            Some(r"C:\Users\alice_000"),
            Some("Alice Smith"),
            Some(r"C:\Users\alice_000\AppData\Local"),
        );
        assert!(!scrubbed_double.to_ascii_lowercase().contains("alice_000"));
        assert!(scrubbed_double.contains("<LOCALAPPDATA>"));

        let mixed = r"ERR C:\Users/alice_000/AppData\Local/deskr/config.toml";
        let scrubbed_mixed = sanitize_pii(
            mixed,
            Some(r"C:\Users\alice_000"),
            Some("Alice Smith"),
            Some(r"C:\Users\alice_000\AppData\Local"),
        );
        assert_eq!(scrubbed_mixed, "ERR <LOCALAPPDATA>/deskr/config.toml");

        let unicode = "خطأ path=\"C:\\\\Users\\\\alice_000\\\\Desktop\\\\secret.txt\"";
        let scrubbed_unicode = sanitize_pii(
            unicode,
            Some(r"C:\Users\alice_000"),
            Some("Alice Smith"),
            Some(r"C:\Users\alice_000\AppData\Local"),
        );
        assert!(!scrubbed_unicode.to_ascii_lowercase().contains("alice_000"));
        assert!(scrubbed_unicode.contains("<USERPROFILE>"));
        assert!(scrubbed_unicode.contains("خطأ"));
    }

    #[test]
    fn sanitize_pii_scrubs_trailing_forward_slash_env_against_backslash_log() {
        let out = sanitize_pii(
            r"ERR dir=C:\Users\alice_000",
            Some("C:/Users/alice_000/"),
            Some("Alice Smith"),
            None,
        );
        assert_eq!(out, "ERR dir=<USERPROFILE>");

        let out_with_file = sanitize_pii(
            r"ERR dir=C:\Users\alice_000 and file=C:\Users\alice_000\secret.txt",
            Some("C:/Users/alice_000/"),
            Some("Alice Smith"),
            None,
        );
        assert_eq!(
            out_with_file,
            r"ERR dir=<USERPROFILE> and file=<USERPROFILE>\secret.txt"
        );
    }
}
