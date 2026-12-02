//! Compiled-in starter asset manifest SHA-256 pins and remote catalog trust constants (`< 1 KB`).
//!
//! Updated deterministically by `python scripts/fetch_assets.py --write-pins`.

/// Minimum remote catalog version floor compiled into this binary (prevents rollback attacks).
pub const MIN_CATALOG_VERSION: u64 = 1;

/// Official catalog signing key identifier for future remote catalog updates.
pub const OFFICIAL_CATALOG_KEY_ID: &str = "deskr-catalog-2026-p256";

/// Official pinned uncompressed ECDSA NIST P-256 catalog public key (`X || Y`, 64 bytes hex).
///
/// Mirrors [`crate::update_manifest::OFFICIAL_SIGNING_PUBKEY_P256_HEX`] until release key rotation.
pub const OFFICIAL_CATALOG_PUBKEY_P256_HEX: &str =
    "0000000000000000000000000000000000000000000000000000000000000000\
     0000000000000000000000000000000000000000000000000000000000000000";

/// Compiled-in SHA-256 pin of read-only `assets/wallpapers/manifest.json`.
pub const STARTER_WALLPAPER_MANIFEST_SHA256: &str =
    "9bf91be5cd63318bfff82f418b9738916fafbc0e2f1610d06a7f159ee38fdda1";

/// Compiled-in SHA-256 pin of read-only `assets/cursors/manifest.json`.
pub const STARTER_CURSOR_MANIFEST_SHA256: &str =
    "80d9fba27e8389c885452043e5c19f2d061e5fb60dcfce6fc4f3579b4aef11c5";

/// Compiled-in SHA-256 pin of read-only `assets/themes/manifest.json`.
pub const STARTER_THEME_MANIFEST_SHA256: &str =
    "68b91982d657cf2f944206f98673d9a7d6d639b8e4daeb40d675b2b627dbefae";
