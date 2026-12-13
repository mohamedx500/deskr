//! `SHA256SUMS.txt` parsing, SHA-256 lookup, and mode-aware release asset selection.
//!
//! Pure, zero-`unsafe` logic enforcing strict Microsoft Store Policy 10.2.2 guards and
//! ensuring standalone installs (NSIS setup vs. Portable ZIP) only pick their exact
//! matching release artifact alongside a verified `SHA256SUMS.txt` checksum manifest.

use deskr_core::sha256::{decode_hex_fixed, sha256_bytes};
use deskr_platform::PlatformError;

/// Maximum accepted size for a release `SHA256SUMS.txt` manifest (`64 KiB`).
pub const MAX_SHA256SUMS_BYTES: usize = 64 * 1024;

/// Active installation distribution mode governing update behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    /// Per-user NSIS setup installation (`%LOCALAPPDATA%\Programs\Deskr`).
    Installed,
    /// Portable folder mode (`portable.flag` beside `deskr.exe`).
    Portable,
    /// Microsoft Store MSIX package (Store manages all updates natively).
    MicrosoftStore,
}

impl InstallMode {
    /// Resolves distribution mode from Store packaging and portable-flag state.
    #[must_use]
    pub const fn resolve(is_store_packaged: bool, is_portable: bool) -> Self {
        if is_store_packaged {
            Self::MicrosoftStore
        } else if is_portable {
            Self::Portable
        } else {
            Self::Installed
        }
    }

    /// Returns the stable wire identifier sent to Control Center UI (`installed` | `portable` | `store`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Portable => "portable",
            Self::MicrosoftStore => "store",
        }
    }
}

/// Discovered HTTPS GitHub Release asset URLs and sizes for one release tag.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseAssets {
    /// Optional CNG-signed `release-manifest.toml` download URL.
    pub manifest_url: Option<String>,
    /// Direct GitHub download URL for `SHA256SUMS.txt`.
    pub sha256sums_url: Option<String>,
    /// Direct GitHub download URL for the NSIS setup installer (`*-setup.exe`).
    pub setup_url: Option<String>,
    /// Exact asset filename of the NSIS setup installer.
    pub setup_filename: Option<String>,
    /// Advertised byte size of the setup installer (`0` if omitted).
    pub setup_size_bytes: u64,
    /// Direct GitHub download URL for the portable archive (`*-portable.zip`).
    pub portable_url: Option<String>,
    /// Exact asset filename of the portable archive.
    pub portable_filename: Option<String>,
    /// Advertised byte size of the portable archive (`0` if omitted).
    pub portable_size_bytes: u64,
}

/// Mode-matched standalone update artifact ready for SHA-256-verified in-app download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedUpdateAsset {
    /// Exact release asset basename (matched against `SHA256SUMS.txt`).
    pub filename: String,
    /// Validated `https://github.com/...` artifact download URL.
    pub download_url: String,
    /// Advertised asset byte length (`0` if unknown).
    pub size_bytes: u64,
    /// Validated `https://github.com/...` URL for `SHA256SUMS.txt`.
    pub sha256sums_url: String,
    /// Resolved installation mode (`Installed` or `Portable`).
    pub mode: InstallMode,
}

/// Selects the exact standalone release artifact matching the active install mode.
///
/// Strictly refuses Microsoft Store MSIX builds (Store Policy 10.2.2) and returns `Ok(None)`
/// when either the mode-specific asset or `SHA256SUMS.txt` is absent from the GitHub release.
pub fn select_update_asset(
    assets: &ReleaseAssets,
    is_store_packaged: bool,
    is_portable: bool,
) -> Result<Option<SelectedUpdateAsset>, PlatformError> {
    let mode = InstallMode::resolve(is_store_packaged, is_portable);
    if mode == InstallMode::MicrosoftStore {
        return Err(PlatformError::OperationFailed(
            "Updates are managed automatically by Microsoft Store.".into(),
        ));
    }
    let Some(sha256sums_url) = assets.sha256sums_url.clone() else {
        return Ok(None);
    };
    let candidate = match mode {
        InstallMode::Installed => assets.setup_url.as_ref().and_then(|url| {
            assets
                .setup_filename
                .as_ref()
                .map(|name| (name.clone(), url.clone(), assets.setup_size_bytes))
        }),
        InstallMode::Portable => assets.portable_url.as_ref().and_then(|url| {
            assets
                .portable_filename
                .as_ref()
                .map(|name| (name.clone(), url.clone(), assets.portable_size_bytes))
        }),
        InstallMode::MicrosoftStore => None,
    };
    Ok(
        candidate.map(|(filename, download_url, size_bytes)| SelectedUpdateAsset {
            filename,
            download_url,
            size_bytes,
            sha256sums_url,
            mode,
        }),
    )
}

/// Parses a standard `SHA256SUMS.txt` text payload into `(lowercase_hex, basename)` pairs.
///
/// Supports both GNU text (`<hex>  <file>`) and binary (`<hex> *<file>`) formats, ignores
/// comments and blank lines, strips any leading directory prefix, and skips malformed hashes.
#[must_use]
pub fn parse_sha256sums(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut split = trimmed.splitn(2, char::is_whitespace);
        let Some(hash_raw) = split.next() else {
            continue;
        };
        let Some(rest) = split.next() else {
            continue;
        };
        if decode_hex_fixed::<32>(hash_raw).is_none() {
            continue;
        }
        let name_clean = rest.trim().trim_start_matches('*').trim_start_matches("./");
        let basename = name_clean.rsplit(['/', '\\']).next().unwrap_or("").trim();
        if !basename.is_empty() {
            out.push((hash_raw.to_ascii_lowercase(), basename.to_owned()));
        }
    }
    out
}

/// Finds the expected lowercase 64-char SHA-256 hex digest for `filename` in `SHA256SUMS.txt`.
#[must_use]
pub fn find_sha256_for_filename(raw_sums: &str, filename: &str) -> Option<String> {
    let target = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim();
    if target.is_empty() {
        return None;
    }
    parse_sha256sums(raw_sums)
        .into_iter()
        .find(|(_, name)| name.eq_ignore_ascii_case(target))
        .map(|(hex, _)| hex)
}

/// Verifies `payload` bytes against an expected 64-character hex SHA-256 digest.
#[must_use]
pub fn verify_bytes_sha256(payload: &[u8], expected_hex: &str) -> bool {
    let Some(expected) = decode_hex_fixed::<32>(expected_hex) else {
        return false;
    };
    sha256_bytes(payload) == expected
}

#[cfg(test)]
mod tests {
    use deskr_core::sha256::sha256_hex;

    use super::*;

    fn sample_assets() -> ReleaseAssets {
        ReleaseAssets {
            manifest_url: None,
            sha256sums_url: Some(
                "https://github.com/mohamedx500/deskr/releases/download/v1.0.2/SHA256SUMS.txt"
                    .into(),
            ),
            setup_url: Some(
                "https://github.com/mohamedx500/deskr/releases/download/v1.0.2/deskr-1.0.2-windows-x64-setup.exe"
                    .into(),
            ),
            setup_filename: Some("deskr-1.0.2-windows-x64-setup.exe".into()),
            setup_size_bytes: 112_000_000,
            portable_url: Some(
                "https://github.com/mohamedx500/deskr/releases/download/v1.0.2/deskr-1.0.2-windows-x64-portable.zip"
                    .into(),
            ),
            portable_filename: Some("deskr-1.0.2-windows-x64-portable.zip".into()),
            portable_size_bytes: 110_000_000,
        }
    }

    #[test]
    fn parses_sha256sums_and_verifies_payload_strictly() {
        let setup_bytes = b"fake-nsis-installer-payload";
        let portable_bytes = b"fake-portable-zip-payload";
        let setup_hex = sha256_hex(setup_bytes);
        let portable_hex = sha256_hex(portable_bytes);
        let sums = format!(
            "# Deskr release checksums\r\n\
             {}  deskr-1.0.2-windows-x64-setup.exe\r\n\
             {} *dist/deskr-1.0.2-windows-x64-portable.zip\r\n\
             not_a_valid_hash  ignored.exe\r\n",
            setup_hex.to_ascii_uppercase(),
            portable_hex
        );

        let found_setup =
            find_sha256_for_filename(&sums, "deskr-1.0.2-windows-x64-setup.exe").expect("setup");
        assert_eq!(found_setup, setup_hex);
        assert!(verify_bytes_sha256(setup_bytes, &found_setup));
        assert!(!verify_bytes_sha256(b"tampered-installer", &found_setup));

        let found_portable =
            find_sha256_for_filename(&sums, "DESKR-1.0.2-WINDOWS-X64-PORTABLE.ZIP")
                .expect("portable");
        assert_eq!(found_portable, portable_hex);
        assert!(verify_bytes_sha256(portable_bytes, &found_portable));
        assert!(find_sha256_for_filename(&sums, "ignored.exe").is_none());
        assert!(find_sha256_for_filename(&sums, "missing.exe").is_none());
    }

    #[test]
    fn selects_mode_matched_asset_and_blocks_msix_self_update() {
        let assets = sample_assets();
        let installed = select_update_asset(&assets, false, false)
            .expect("installed")
            .expect("selected");
        assert_eq!(installed.mode, InstallMode::Installed);
        assert_eq!(installed.filename, "deskr-1.0.2-windows-x64-setup.exe");

        let portable = select_update_asset(&assets, false, true)
            .expect("portable")
            .expect("selected");
        assert_eq!(portable.mode, InstallMode::Portable);
        assert_eq!(portable.filename, "deskr-1.0.2-windows-x64-portable.zip");

        let store_err = select_update_asset(&assets, true, false)
            .expect_err("MSIX must strictly reject external self-updater");
        assert!(store_err.to_string().contains("Microsoft Store"));

        let mut no_sums = sample_assets();
        no_sums.sha256sums_url = None;
        assert!(
            select_update_asset(&no_sums, false, false)
                .expect("no sums ok")
                .is_none()
        );
    }
}
