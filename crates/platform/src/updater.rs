//! Opt-in signed GitHub Releases update transport & signature verification trait (`M4`).

use deskr_core::sha256::decode_hex_fixed;
use deskr_core::{
    DEFAULT_RELEASE_MANIFEST_URL, MAX_UPDATE_MANIFEST_BYTES, OFFICIAL_SIGNING_PUBKEY_P256_HEX,
    UpdateManifest, is_allowed_github_https_url,
};

use crate::PlatformError;

/// Result of an update check (Store-packaged builds always bypass self-updating).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifiedUpdateOutcome {
    /// Running as a Microsoft Store MSIX package; updates are managed exclusively by Microsoft Store.
    ManagedByStore,
    /// Update checks are disabled (`general.check_for_updates == false`); zero network performed.
    OptInDisabled,
    /// Installed `current_version` is already up to date (`>= latest`).
    UpToDate {
        /// Installed version string.
        current_version: String,
    },
    /// A newer cryptographically verified GitHub Release is available for automatic download & install.
    UpdateAvailable {
        /// Verified newer version (`MAJOR.MINOR.PATCH`).
        version: String,
        /// Verified Git tag (`vX.Y.Z`).
        tag: String,
        /// Verified `https://github.com/...` URL.
        download_url: String,
        /// Verified 64-char SHA-256 hex digest of the release artifact.
        sha256: String,
        /// Plain-text release summary notes from the signed manifest.
        notes: String,
    },
}

/// OS-backed HTTPS fetch (`WinHTTP`) and ECDSA P-256 signature verifier (`Windows CNG`).
pub trait ReleaseUpdateClient {
    /// Fetches at most `max_bytes` over HTTPS (`https://github.com/...` only).
    fn fetch_manifest_bytes(
        &self,
        https_url: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, PlatformError>;

    /// Verifies a raw 64-byte `(r || s)` ECDSA P-256 signature over SHA-256(`payload`).
    fn verify_p256_signature(
        &self,
        pubkey_xy_64: &[u8; 64],
        payload: &[u8],
        sig_rs_64: &[u8; 64],
    ) -> Result<bool, PlatformError>;
}

/// Runs a Store-aware signed release check: immediately bypasses self-updating when packaged in MSIX.
pub fn check_signed_release_store_aware(
    client: &dyn ReleaseUpdateClient,
    is_store_packaged: bool,
    opt_in_enabled: bool,
    current_version: &str,
    manifest_url_override: Option<&str>,
    pubkey_hex_override: Option<&str>,
) -> Result<VerifiedUpdateOutcome, PlatformError> {
    if is_store_packaged {
        return Ok(VerifiedUpdateOutcome::ManagedByStore);
    }
    check_signed_release(
        client,
        opt_in_enabled,
        current_version,
        manifest_url_override,
        pubkey_hex_override,
    )
}

/// Runs an explicit opt-in update check, enforcing zero network when `opt_in_enabled == false`.
pub fn check_signed_release(
    client: &dyn ReleaseUpdateClient,
    opt_in_enabled: bool,
    current_version: &str,
    manifest_url_override: Option<&str>,
    pubkey_hex_override: Option<&str>,
) -> Result<VerifiedUpdateOutcome, PlatformError> {
    if !opt_in_enabled {
        return Ok(VerifiedUpdateOutcome::OptInDisabled);
    }
    let url = manifest_url_override.unwrap_or(DEFAULT_RELEASE_MANIFEST_URL);
    if !is_allowed_github_https_url(url) {
        return Err(PlatformError::OperationFailed(
            "update URL must start with https://github.com/".into(),
        ));
    }
    let pub_hex = pubkey_hex_override.unwrap_or(OFFICIAL_SIGNING_PUBKEY_P256_HEX);
    let pubkey = decode_hex_fixed::<64>(pub_hex)
        .ok_or_else(|| PlatformError::OperationFailed("invalid P-256 public key hex".into()))?;
    let raw = client.fetch_manifest_bytes(url, MAX_UPDATE_MANIFEST_BYTES)?;
    let text = std::str::from_utf8(&raw)
        .map_err(|e| PlatformError::OperationFailed(format!("manifest UTF-8 error: {e}")))?;
    verify_manifest_text(client, text, current_version, &pubkey)
}

/// Parses, signature-verifies, and compares a `release-manifest.toml` document without network I/O.
pub fn verify_manifest_text(
    client: &dyn ReleaseUpdateClient,
    manifest_toml: &str,
    current_version: &str,
    pubkey_xy_64: &[u8; 64],
) -> Result<VerifiedUpdateOutcome, PlatformError> {
    let manifest = UpdateManifest::parse_and_validate(manifest_toml)
        .map_err(|e| PlatformError::OperationFailed(format!("invalid release manifest: {e}")))?;
    let sig = manifest
        .signature_bytes()
        .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
    let payload = manifest.canonical_signing_payload();
    let valid = client.verify_p256_signature(pubkey_xy_64, &payload, &sig)?;
    if !valid {
        return Err(PlatformError::OperationFailed(
            "release manifest ECDSA P-256 signature verification failed".into(),
        ));
    }
    let newer = manifest
        .is_newer_than(current_version)
        .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
    if !newer {
        return Ok(VerifiedUpdateOutcome::UpToDate {
            current_version: current_version.to_owned(),
        });
    }
    Ok(VerifiedUpdateOutcome::UpdateAvailable {
        version: manifest.version,
        tag: manifest.tag,
        download_url: manifest.download_url,
        sha256: manifest.sha256,
        notes: manifest.notes,
    })
}
