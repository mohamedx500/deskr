//! Signed GitHub Releases update manifest schema, SemVer comparison, and SHA-256 verification (`M4`).

use serde::{Deserialize, Serialize};

use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::sha256::{decode_hex_fixed, sha256_bytes};

/// Schema version for `release-manifest.toml`.
pub const UPDATE_MANIFEST_SCHEMA_VERSION: u32 = 1;
/// Hard input cap for `release-manifest.toml` (`64 KiB`).
pub const MAX_UPDATE_MANIFEST_BYTES: usize = 64 * 1024;
/// Hard download cap for signed standalone release packages (`256 MiB`).
pub const MAX_UPDATE_ARTIFACT_BYTES: usize = 256 * 1024 * 1024;
/// Allowlisted GitHub HTTPS hosts permitted for manifest checks and release asset redirect hops.
pub const ALLOWED_UPDATE_REDIRECT_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
    "codeload.github.com",
];
/// Default HTTPS GitHub Releases manifest URL queried only when opt-in update checks are enabled.
pub const DEFAULT_RELEASE_MANIFEST_URL: &str =
    "https://github.com/mohamedx500/deskr/releases/latest/download/release-manifest.toml";
/// Default pinned uncompressed NIST P-256 public key `(X || Y)` (`64` bytes = `128` hex chars) for release verification.
pub const OFFICIAL_SIGNING_PUBKEY_P256_HEX: &str = "4645135726e9d830b1a48e37b474d7125eba35853d35f06c866bd6faabe9e130ebb74d9d778fe539a08190d4cbc9174abd79b4a8bf4b480899067b205ed58bf8";

/// Strict `MAJOR.MINOR.PATCH` semantic version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    /// Breaking version number.
    pub major: u32,
    /// Feature version number.
    pub minor: u32,
    /// Patch version number.
    pub patch: u32,
}

impl SemVer {
    /// Parses `"MAJOR.MINOR.PATCH"` (accepting optional leading `'v'`).
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        let core = trimmed.split('-').next().unwrap_or(trimmed);
        let mut parts = core.split('.');
        let major = parse_part(parts.next())?;
        let minor = parse_part(parts.next())?;
        let patch = parse_part(parts.next())?;
        if parts.next().is_some() {
            return Err(val_err("update.version", "expected MAJOR.MINOR.PATCH"));
        }
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
}

fn parse_part(part: Option<&str>) -> Result<u32, CoreError> {
    let s = part.ok_or_else(|| val_err("update.version", "incomplete version triple"))?;
    if s.is_empty() || s.len() > 9 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(val_err("update.version", "non-numeric version component"));
    }
    s.parse::<u32>()
        .map_err(|_| val_err("update.version", "invalid numeric component"))
}

/// Signed GitHub Releases manifest (`release-manifest.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Semantic release version (`"1.0.2"`).
    pub version: String,
    /// Git release tag (`"v1.0.2"`).
    pub tag: String,
    /// HTTPS GitHub Releases download URL (`https://github.com/...`).
    pub download_url: String,
    /// Lowercase 64-char SHA-256 hex digest of the release archive/installer.
    pub sha256: String,
    /// Lowercase 128-char hex ECDSA P-256 signature `(r || s)` over [`Self::canonical_signing_payload`].
    pub signature_p256: String,
    /// Concise plain-text release summary (`<= 2048` bytes).
    #[serde(default)]
    pub notes: String,
}

impl UpdateManifest {
    /// Parses and validates a bounded `release-manifest.toml` payload.
    pub fn parse_and_validate(raw: &str) -> Result<Self, CoreError> {
        if raw.len() > MAX_UPDATE_MANIFEST_BYTES {
            return Err(val_err("update_manifest", "exceeds 64 KiB limit"));
        }
        let manifest: Self =
            toml::from_str(raw).map_err(|e| CoreError::Serialization(e.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Validates schema version, SemVer, GitHub HTTPS URL, SHA-256 hex, and P-256 signature hex.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != UPDATE_MANIFEST_SCHEMA_VERSION {
            return Err(val_err("update.schema_version", "unsupported schema"));
        }
        let _ = SemVer::parse(&self.version)?;
        if self.tag.trim().is_empty() || self.tag.len() > 64 {
            return Err(val_err("update.tag", "must be 1..=64 chars"));
        }
        if !is_allowed_github_https_url(&self.download_url) {
            return Err(val_err(
                "update.download_url",
                "must start with https://github.com/ with no whitespace",
            ));
        }
        if decode_hex_fixed::<32>(&self.sha256).is_none() {
            return Err(val_err("update.sha256", "must be 64 hex digits"));
        }
        if decode_hex_fixed::<64>(&self.signature_p256).is_none() {
            return Err(val_err("update.signature_p256", "must be 128 hex digits"));
        }
        if self.notes.len() > 2048 {
            return Err(val_err("update.notes", "must be <= 2048 bytes"));
        }
        Ok(())
    }

    /// Canonical deterministic byte payload signed by the release key.
    #[must_use]
    pub fn canonical_signing_payload(&self) -> Vec<u8> {
        format!(
            "deskr-release-v1\n{}\n{}\n{}\n{}\n",
            self.version.trim(),
            self.tag.trim(),
            self.download_url.trim(),
            self.sha256.to_ascii_lowercase()
        )
        .into_bytes()
    }

    /// Decodes `signature_p256` into raw 64-byte `(r || s)` form.
    pub fn signature_bytes(&self) -> Result<[u8; 64], CoreError> {
        decode_hex_fixed::<64>(&self.signature_p256)
            .ok_or_else(|| val_err("update.signature_p256", "invalid signature hex"))
    }

    /// Verifies that `artifact_bytes` matches `self.sha256`.
    #[must_use]
    pub fn verify_artifact_sha256(&self, artifact_bytes: &[u8]) -> bool {
        let Some(expected) = decode_hex_fixed::<32>(&self.sha256) else {
            return false;
        };
        sha256_bytes(artifact_bytes) == expected
    }

    /// Returns `true` when `self.version` is strictly newer than `current_version`.
    pub fn is_newer_than(&self, current_version: &str) -> Result<bool, CoreError> {
        Ok(SemVer::parse(&self.version)? > SemVer::parse(current_version)?)
    }
}

/// Checks that an update URL strictly targets `https://github.com/` without control/whitespace chars.
#[must_use]
pub fn is_allowed_github_https_url(url: &str) -> bool {
    url.len() <= 512
        && url.starts_with("https://github.com/")
        && url.len() > "https://github.com/a/b".len()
        && !url.bytes().any(|b| b <= 0x20 || b == 0x7F)
}

/// Validates and splits a GitHub update/redirect HTTPS URL into `(host, path_and_query)`.
pub fn parse_allowed_update_https_url(url: &str) -> Result<(String, String), CoreError> {
    if url.len() > 2048 || url.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err(val_err("update.url", "malformed or oversized update URL"));
    }
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| val_err("update.url", "update URL must use https://"))?;
    let Some(slash) = rest.find('/') else {
        return Err(val_err("update.url", "update URL missing path"));
    };
    let host = &rest[..slash];
    let path = &rest[slash..];
    if host.contains('@') || host.contains(':') || path.len() < 2 {
        return Err(val_err(
            "update.url",
            "rejected unsafe update URL authority",
        ));
    }
    let host_lower = host.to_ascii_lowercase();
    if !ALLOWED_UPDATE_REDIRECT_HOSTS
        .iter()
        .any(|&h| h == host_lower)
    {
        return Err(val_err(
            "update.url",
            "update redirect host is not in the GitHub release allowlist",
        ));
    }
    Ok((host_lower, path.to_owned()))
}

/// Bounded (`<= 64 KiB`), panic-free fuzz entrypoint for `release-manifest.toml`.
pub fn fuzz_parse_update_manifest(raw: &[u8]) {
    if raw.len() > MAX_UPDATE_MANIFEST_BYTES {
        return;
    }
    if let Ok(text) = std::str::from_utf8(raw)
        && let Ok(m) = UpdateManifest::parse_and_validate(text)
    {
        let _ = m.canonical_signing_payload();
        let _ = m.is_newer_than("1.0.0");
    }
}

#[cfg(test)]
mod tests {
    use super::{SemVer, UpdateManifest};
    use crate::sha256::sha256_hex;

    #[test]
    fn manifest_validates_semver_github_https_and_sha256() {
        let payload = b"fake-portable-zip-bytes";
        let digest = sha256_hex(payload);
        let sig = "ab".repeat(64);
        let toml = format!(
            "schema_version = 1\n\
             version = \"1.1.0\"\n\
             tag = \"v1.1.0\"\n\
             download_url = \"https://github.com/mohamedx500/deskr/releases/download/v1.1.0/deskr.zip\"\n\
             sha256 = \"{digest}\"\n\
             signature_p256 = \"{sig}\"\n\
             notes = \"Bug fixes\"\n"
        );
        let m = UpdateManifest::parse_and_validate(&toml).expect("valid manifest");
        assert!(m.is_newer_than("1.0.0").expect("cmp"));
        assert!(!m.is_newer_than("1.1.0").expect("same"));
        assert!(m.verify_artifact_sha256(payload));
        assert!(!m.verify_artifact_sha256(b"tampered"));

        let bad_http = toml.replace("https://github.com/", "http://github.com/");
        assert!(UpdateManifest::parse_and_validate(&bad_http).is_err());
        let bad_host = toml.replace("https://github.com/", "https://evil.example/");
        assert!(UpdateManifest::parse_and_validate(&bad_host).is_err());
        assert_eq!(
            super::parse_allowed_update_https_url(
                "https://objects.githubusercontent.com/github-production-release-asset/foo.zip"
            )
            .expect("allowed redirect"),
            (
                "objects.githubusercontent.com".to_owned(),
                "/github-production-release-asset/foo.zip".to_owned()
            )
        );
        assert!(super::parse_allowed_update_https_url("https://evil.example/foo.zip").is_err());
        assert!(
            super::parse_allowed_update_https_url("https://github.com@evil.example/foo.zip")
                .is_err()
        );
        assert!(super::parse_allowed_update_https_url("http://github.com/a/b").is_err());
        assert_eq!(
            SemVer::parse("v1.2.3").expect("semver"),
            SemVer {
                major: 1,
                minor: 2,
                patch: 3
            }
        );
    }
}
