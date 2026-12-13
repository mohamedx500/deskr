//! Store-aware GitHub Releases REST API fallback & safe release-page opener.
//!
//! Queries `https://api.github.com/repos/mohamedx500/deskr/releases/latest` over TLS 1.2/1.3
//! for standalone builds only (immediately bypassed in Microsoft Store MSIX builds). Never
//! executes unsigned binaries: releases without a valid signed `release-manifest.toml` open
//! the official GitHub Release page in the user's default browser.

use deskr_core::{SemVer, is_allowed_github_https_url};
use deskr_platform::PlatformError;
use serde_json::Value;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::package_identity::is_store_packaged;
use crate::update_winhttp_raw::{
    open_update_request, read_response_body_bounded, send_request_with_headers_and_status,
};

/// Official Deskr GitHub Releases listing URL.
pub const OFFICIAL_RELEASES_PAGE_URL: &str = "https://github.com/mohamedx500/deskr/releases";
const GITHUB_API_HOST: &str = "api.github.com";
const GITHUB_LATEST_RELEASE_PATH: &str = "/repos/mohamedx500/deskr/releases/latest";
const GITHUB_API_HEADERS: &str =
    "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n";
const MAX_GITHUB_RELEASE_JSON_BYTES: usize = 256 * 1024;
const MAX_NOTES_CHARS: usize = 600;

/// Result of querying the GitHub Releases API for standalone installs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitHubReleaseCheck {
    /// Running inside a Microsoft Store MSIX package; zero network calls performed.
    ManagedByStore,
    /// Installed version is equal to or newer than the latest published release (or no release yet).
    UpToDate {
        /// Installed application version string.
        current_version: String,
    },
    /// A newer GitHub Release exists; optionally includes a `release-manifest.toml` asset URL.
    UpdateAvailable {
        /// Parsed canonical `MAJOR.MINOR.PATCH` version string.
        version: String,
        /// Git release tag (for example `v1.1.0`).
        tag: String,
        /// Validated official `https://github.com/mohamedx500/deskr/releases/...` page URL.
        release_url: String,
        /// Concise plain-text release notes preview.
        notes: String,
        /// Direct GitHub download URL for `release-manifest.toml` if present on the release.
        manifest_url: Option<String>,
    },
}

/// Checks GitHub Releases API for the latest Deskr release (Store-aware, TLS 1.2/1.3).
pub fn fetch_github_latest_release(
    current_version: &str,
) -> Result<GitHubReleaseCheck, PlatformError> {
    if is_store_packaged() {
        return Ok(GitHubReleaseCheck::ManagedByStore);
    }
    let (_sg, _cg, rg) = open_update_request(GITHUB_API_HOST, GITHUB_LATEST_RELEASE_PATH, 10_000)?;
    let status =
        send_request_with_headers_and_status(rg.0, Some(GITHUB_API_HEADERS)).map_err(|_| {
            PlatformError::OperationFailed(
                "Could not reach GitHub. Check your internet connection and try again.".into(),
            )
        })?;
    if status == 404 {
        return Ok(GitHubReleaseCheck::UpToDate {
            current_version: current_version.to_owned(),
        });
    }
    if matches!(status, 403 | 429) {
        return Err(PlatformError::OperationFailed(
            "GitHub API rate limit reached. Please try again later.".into(),
        ));
    }
    if status != 200 {
        return Err(PlatformError::OperationFailed(format!(
            "GitHub release check returned HTTP {status}."
        )));
    }
    let bytes = read_response_body_bounded(rg.0, MAX_GITHUB_RELEASE_JSON_BYTES)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|e| PlatformError::OperationFailed(format!("GitHub API UTF-8 error: {e}")))?;
    parse_github_release_json(text, current_version)
}

/// Parses a GitHub `/releases/latest` JSON body against `current_version` without network I/O.
pub fn parse_github_release_json(
    raw_json: &str,
    current_version: &str,
) -> Result<GitHubReleaseCheck, PlatformError> {
    let val: Value = serde_json::from_str(raw_json)
        .map_err(|e| PlatformError::OperationFailed(format!("invalid GitHub release JSON: {e}")))?;
    if val.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || val
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return Ok(GitHubReleaseCheck::UpToDate {
            current_version: current_version.to_owned(),
        });
    }
    let tag = val
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PlatformError::OperationFailed("GitHub release missing tag_name".into()))?;
    let latest = SemVer::parse(tag)
        .map_err(|e| PlatformError::OperationFailed(format!("invalid release tag '{tag}': {e}")))?;
    let current = SemVer::parse(current_version)
        .map_err(|e| PlatformError::OperationFailed(format!("invalid local version: {e}")))?;
    if latest <= current {
        return Ok(GitHubReleaseCheck::UpToDate {
            current_version: current_version.to_owned(),
        });
    }
    let release_url = val
        .get("html_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| is_allowed_deskr_release_page_url(u))
        .unwrap_or(OFFICIAL_RELEASES_PAGE_URL)
        .to_owned();
    let notes = truncate_notes(val.get("body").and_then(Value::as_str).unwrap_or(""));
    let manifest_url = extract_manifest_asset_url(&val);
    Ok(GitHubReleaseCheck::UpdateAvailable {
        version: format!("{}.{}.{}", latest.major, latest.minor, latest.patch),
        tag: tag.to_owned(),
        release_url,
        notes,
        manifest_url,
    })
}

/// Validates that a browser target URL points strictly to Deskr's official GitHub Releases pages.
#[must_use]
pub fn is_allowed_deskr_release_page_url(url: &str) -> bool {
    url.len() <= 512
        && !url.bytes().any(|b| b <= 0x20 || b == 0x7F)
        && (url == OFFICIAL_RELEASES_PAGE_URL
            || url.starts_with("https://github.com/mohamedx500/deskr/releases/"))
}

/// Opens an allowlisted Deskr GitHub Release page in the user's default browser (blocked in Store builds).
pub fn open_github_release_url(url: &str) -> Result<(), PlatformError> {
    if is_store_packaged() {
        return Err(PlatformError::OperationFailed(
            "Updates are managed by the Microsoft Store.".into(),
        ));
    }
    if !is_allowed_deskr_release_page_url(url) {
        return Err(PlatformError::OperationFailed(
            "Only official Deskr GitHub release URLs may be opened.".into(),
        ));
    }
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: Launches allowlisted HTTPS GitHub Releases URL with default browser shell verb.
    let rc = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (rc.0 as isize) <= 32 {
        return Err(PlatformError::OperationFailed(format!(
            "Failed to open browser (ShellExecuteW returned {}).",
            rc.0 as isize
        )));
    }
    Ok(())
}

fn extract_manifest_asset_url(release: &Value) -> Option<String> {
    let assets = release.get("assets")?.as_array()?;
    for asset in assets {
        let name = asset.get("name").and_then(Value::as_str)?;
        if name.eq_ignore_ascii_case("release-manifest.toml") {
            let url = asset
                .get("browser_download_url")
                .and_then(Value::as_str)
                .map(str::trim)?;
            if is_allowed_github_https_url(url) {
                return Some(url.to_owned());
            }
        }
    }
    None
}

fn truncate_notes(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= MAX_NOTES_CHARS {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(MAX_NOTES_CHARS).collect();
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_newer_release_with_and_without_signed_manifest_asset() {
        let json_unsigned = r#"{
            "tag_name": "v1.2.0",
            "html_url": "https://github.com/mohamedx500/deskr/releases/tag/v1.2.0",
            "body": "Performance improvements.",
            "draft": false,
            "prerelease": false,
            "assets": []
        }"#;
        let out = parse_github_release_json(json_unsigned, "1.0.0").expect("parse");
        assert_eq!(
            out,
            GitHubReleaseCheck::UpdateAvailable {
                version: "1.2.0".into(),
                tag: "v1.2.0".into(),
                release_url: "https://github.com/mohamedx500/deskr/releases/tag/v1.2.0".into(),
                notes: "Performance improvements.".into(),
                manifest_url: None,
            }
        );

        let json_signed = r#"{
            "tag_name": "v1.2.1",
            "html_url": "https://evil.example/hijack",
            "body": "Signed release.",
            "assets": [{
                "name": "release-manifest.toml",
                "browser_download_url": "https://github.com/mohamedx500/deskr/releases/download/v1.2.1/release-manifest.toml"
            }]
        }"#;
        let out_signed = parse_github_release_json(json_signed, "1.0.0").expect("parse signed");
        assert_eq!(
            out_signed,
            GitHubReleaseCheck::UpdateAvailable {
                version: "1.2.1".into(),
                tag: "v1.2.1".into(),
                release_url: OFFICIAL_RELEASES_PAGE_URL.into(),
                notes: "Signed release.".into(),
                manifest_url: Some(
                    "https://github.com/mohamedx500/deskr/releases/download/v1.2.1/release-manifest.toml"
                        .into()
                ),
            }
        );
    }

    #[test]
    fn same_or_older_version_and_url_allowlist_behave_strictly() {
        let same = r#"{"tag_name":"v1.0.0","html_url":"https://github.com/mohamedx500/deskr/releases/tag/v1.0.0"}"#;
        assert_eq!(
            parse_github_release_json(same, "1.0.0").expect("same"),
            GitHubReleaseCheck::UpToDate {
                current_version: "1.0.0".into()
            }
        );
        let draft = r#"{"tag_name":"v2.0.0","draft":true}"#;
        assert_eq!(
            parse_github_release_json(draft, "1.0.0").expect("draft"),
            GitHubReleaseCheck::UpToDate {
                current_version: "1.0.0".into()
            }
        );
        assert!(is_allowed_deskr_release_page_url(
            "https://github.com/mohamedx500/deskr/releases"
        ));
        assert!(is_allowed_deskr_release_page_url(
            "https://github.com/mohamedx500/deskr/releases/tag/v1.1.0"
        ));
        assert!(!is_allowed_deskr_release_page_url(
            "https://github.com/other/repo/releases/tag/v1.0.0"
        ));
        assert!(!is_allowed_deskr_release_page_url(
            "http://github.com/mohamedx500/deskr/releases"
        ));
        assert!(!is_allowed_deskr_release_page_url(
            "https://github.com/mohamedx500/deskr/releases/tag/v1.0.0\n"
        ));
    }
}
