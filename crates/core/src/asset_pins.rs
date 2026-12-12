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
pub const OFFICIAL_CATALOG_PUBKEY_P256_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000\
     0000000000000000000000000000000000000000000000000000000000000000";

/// Compiled-in SHA-256 pin of read-only `assets/wallpapers/manifest.json`.
pub const STARTER_WALLPAPER_MANIFEST_SHA256: &str =
    "e9bcddd5243cc2512412c16930acb505a8d47d82119ba4fdc9f15920e373f415";

/// Compiled-in SHA-256 pin of read-only `assets/cursors/manifest.json`.
pub const STARTER_CURSOR_MANIFEST_SHA256: &str =
    "e494f17be669dd80fda23ab9b4f0d43c4bc20ed69cef12ecf85b3ee28bcc1d58";

/// Compiled-in SHA-256 pin of read-only `assets/themes/manifest.json`.
pub const STARTER_THEME_MANIFEST_SHA256: &str =
    "f142b430e91fc03b8648dc204f77da8574cdce044578de7d32904d2a2167c8fe";

/// Compiled-in SHA-256 pin of read-only `assets/live_wallpapers/manifest.json`.
pub const STARTER_LIVE_WALLPAPER_MANIFEST_SHA256: &str =
    "86a0eb470270b376396e9f401f8f1ea7c0d679bf6065c9539bdfff5af666944d";

/// Compiled-in SHA-256 pin of read-only `assets/catalog/online_catalog.json`.
pub const STARTER_ONLINE_CATALOG_SHA256: &str =
    "d7feafd3b917689e200d6f2932693e2b6f79b05e703fe83157b4400f14696a05";
