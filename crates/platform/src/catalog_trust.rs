//! Cryptographic verification and anti-downgrade gating for signed remote asset catalogs.

use deskr_core::sha256::{decode_hex_fixed, sha256_hex};
use deskr_core::{CatalogTrustState, SignedCatalogEnvelope};

use crate::PlatformError;

/// Pinned ECDSA NIST P-256 public key allowed to sign remote asset catalogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnedCatalogKey<'a> {
    /// Key identifier matched against [`SignedCatalogEnvelope::key_id`].
    pub key_id: &'a str,
    /// Uncompressed 64-byte `(X || Y)` ECDSA P-256 public key encoded as 128 hex chars.
    pub pubkey_hex: &'a str,
}

/// Platform ECDSA NIST P-256 verifier (backed by Windows CNG `bcrypt.dll`).
pub trait CatalogSignatureVerifier {
    /// Verifies a raw 64-byte `(r || s)` ECDSA P-256 signature over SHA-256(`payload`).
    fn verify_p256_signature(
        &self,
        pubkey_xy_64: &[u8; 64],
        payload: &[u8],
        sig_rs_64: &[u8; 64],
    ) -> Result<bool, PlatformError>;
}

/// Verifies a signed remote catalog manifest against pinned keys and anti-downgrade floor.
///
/// Enforces:
/// 1. `envelope` matches a compiled-in pinned `key_id`.
/// 2. `sha256_hex(manifest_bytes)` equals `envelope.entries_sha256`.
/// 3. `envelope.catalog_version >= max(trust_state[category], min_version_floor)`.
/// 4. Valid ECDSA NIST P-256 signature over `envelope.canonical_signing_payload()`.
/// 5. Monotonic advancement of `trust_state` on success.
pub fn verify_signed_catalog_manifest(
    verifier: &dyn CatalogSignatureVerifier,
    envelope: &SignedCatalogEnvelope,
    manifest_bytes: &[u8],
    pinned_keys: &[PinnedCatalogKey<'_>],
    trust_state: &mut CatalogTrustState,
    min_version_floor: u64,
) -> Result<u64, PlatformError> {
    envelope
        .validate()
        .map_err(|e| PlatformError::OperationFailed(format!("invalid catalog envelope: {e}")))?;

    let key = pinned_keys
        .iter()
        .find(|k| k.key_id == envelope.key_id)
        .ok_or_else(|| {
            PlatformError::OperationFailed(format!(
                "untrusted catalog signing key '{}'",
                envelope.key_id
            ))
        })?;
    let pubkey = decode_hex_fixed::<64>(key.pubkey_hex)
        .ok_or_else(|| PlatformError::OperationFailed("invalid pinned catalog key hex".into()))?;

    let actual_sha = sha256_hex(manifest_bytes);
    if !actual_sha.eq_ignore_ascii_case(&envelope.entries_sha256) {
        return Err(PlatformError::OperationFailed(
            "remote catalog manifest SHA-256 mismatch".into(),
        ));
    }

    let min_allowed = trust_state.min_acceptable_version(&envelope.category, min_version_floor);
    if envelope.catalog_version < min_allowed {
        return Err(PlatformError::OperationFailed(format!(
            "rejected catalog downgrade: version {} < required {}",
            envelope.catalog_version, min_allowed
        )));
    }

    let sig = envelope
        .signature_bytes()
        .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
    let payload = envelope.canonical_signing_payload();
    if !verifier.verify_p256_signature(&pubkey, &payload, &sig)? {
        return Err(PlatformError::OperationFailed(
            "catalog ECDSA P-256 signature verification failed".into(),
        ));
    }

    trust_state
        .record_accepted(
            &envelope.category,
            envelope.catalog_version,
            min_version_floor,
        )
        .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
    Ok(envelope.catalog_version)
}
