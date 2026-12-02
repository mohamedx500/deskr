//! Cryptographically signed remote catalog envelopes and anti-downgrade trust state.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::asset_security::validate_safe_asset_id;
use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::sha256::decode_hex_fixed;

/// Current `SignedCatalogEnvelope` and `CatalogTrustState` schema version.
pub const CATALOG_TRUST_SCHEMA_VERSION: u32 = 1;

/// Cryptographically signed remote catalog envelope verified via Windows CNG ECDSA P-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedCatalogEnvelope {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Pinned signing key identifier (e.g. `"deskr-catalog-2026-p256"`).
    pub key_id: String,
    /// Asset category (`"wallpapers"`, `"cursors"`, or `"themes"`).
    pub category: String,
    /// Strictly monotonic catalog version (`>= MIN_CATALOG_VERSION`).
    pub catalog_version: u64,
    /// Unix epoch seconds when signed.
    pub published_at_epoch: u64,
    /// Lowercase 64-hex SHA-256 digest of the signed `manifest.json` bytes.
    pub entries_sha256: String,
    /// 128-hex raw `(r || s)` ECDSA NIST P-256 signature over `canonical_signing_payload()`.
    pub signature_p256_hex: String,
}

impl SignedCatalogEnvelope {
    /// Validates fields and hex encoding lengths.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != CATALOG_TRUST_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "signed_catalog_envelope",
                found: self.schema_version,
                expected: CATALOG_TRUST_SCHEMA_VERSION,
            });
        }
        validate_safe_asset_id(&self.key_id)?;
        if !matches!(self.category.as_str(), "wallpapers" | "cursors" | "themes")
            || self.catalog_version == 0
        {
            return Err(val_err(
                "catalog.envelope",
                "invalid category or catalog_version",
            ));
        }
        if decode_hex_fixed::<32>(&self.entries_sha256).is_none() {
            return Err(val_err(
                "catalog.entries_sha256",
                "expected 64-character hex SHA-256 digest",
            ));
        }
        if decode_hex_fixed::<64>(&self.signature_p256_hex).is_none() {
            return Err(val_err(
                "catalog.signature",
                "expected 128-hex ECDSA P-256 signature",
            ));
        }
        Ok(())
    }

    /// Returns the deterministic canonical byte payload signed by ECDSA P-256.
    #[must_use]
    pub fn canonical_signing_payload(&self) -> Vec<u8> {
        format!(
            "deskr-asset-catalog-v1\n{}\n{}\n{}\n{}\n{}\n",
            self.key_id,
            self.category,
            self.catalog_version,
            self.published_at_epoch,
            self.entries_sha256.to_ascii_lowercase(),
        )
        .into_bytes()
    }

    /// Decodes the 64-byte `(r || s)` signature.
    pub fn signature_bytes(&self) -> Result<[u8; 64], CoreError> {
        decode_hex_fixed::<64>(&self.signature_p256_hex)
            .ok_or_else(|| val_err("catalog.signature", "invalid ECDSA P-256 signature hex"))
    }
}

/// Persisted anti-downgrade trust state tracking highest accepted catalog versions per category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogTrustState {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Highest verified `catalog_version` accepted per category.
    #[serde(default)]
    pub highest_accepted_versions: BTreeMap<String, u64>,
}

impl Default for CatalogTrustState {
    fn default() -> Self {
        Self {
            schema_version: CATALOG_TRUST_SCHEMA_VERSION,
            highest_accepted_versions: BTreeMap::new(),
        }
    }
}

impl CatalogTrustState {
    /// Returns the minimum acceptable `catalog_version` for `category`, floored at `min_floor`.
    #[must_use]
    pub fn min_acceptable_version(&self, category: &str, min_floor: u64) -> u64 {
        self.highest_accepted_versions
            .get(category)
            .copied()
            .unwrap_or(0)
            .max(min_floor)
    }

    /// Records an accepted `version` for `category`, rejecting any downgrade below `min_floor` or previous high.
    pub fn record_accepted(
        &mut self,
        category: &str,
        version: u64,
        min_floor: u64,
    ) -> Result<(), CoreError> {
        let required = self.min_acceptable_version(category, min_floor);
        if version < required {
            return Err(val_err(
                "catalog.downgrade",
                "rejected catalog downgrade below monotonic trust floor",
            ));
        }
        self.highest_accepted_versions
            .insert(category.to_owned(), version);
        Ok(())
    }

    /// Loads trust state from disk, returning default if absent.
    pub fn load_from_path(path: &Path) -> Result<Self, CoreError> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)
            .map_err(|e| CoreError::Serialization(format!("read trust_state.json: {e}")))?;
        let parsed: Self = serde_json::from_str(&raw)
            .map_err(|e| CoreError::Serialization(format!("parse trust_state.json: {e}")))?;
        if parsed.schema_version != CATALOG_TRUST_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "catalog_trust_state",
                found: parsed.schema_version,
                expected: CATALOG_TRUST_SCHEMA_VERSION,
            });
        }
        Ok(parsed)
    }

    /// Persists trust state atomically via temp file + rename.
    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| CoreError::Serialization(format!("mkdir trust_state: {e}")))?;
        }
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| CoreError::Serialization(format!("encode trust_state: {e}")))?;
        fs::write(&tmp, &bytes)
            .map_err(|e| CoreError::Serialization(format!("write trust_state.tmp: {e}")))?;
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)
            .map_err(|e| CoreError::Serialization(format!("rename trust_state: {e}")))?;
        Ok(())
    }
}
