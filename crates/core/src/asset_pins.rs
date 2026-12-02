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
    "14e203348de91b8450335f832d17022e8319756615ec45d001cb66825e160653";

/// Compiled-in SHA-256 pin of read-only `assets/cursors/manifest.json`.
pub const STARTER_CURSOR_MANIFEST_SHA256: &str =
    "138004f28c68d6b8fa28cea25c7035a07f212df51b3b905eb31030477a8223ab";

/// Compiled-in SHA-256 pin of read-only `assets/themes/manifest.json`.
pub const STARTER_THEME_MANIFEST_SHA256: &str =
    "089ea6429de220ec9e1c28ef08ce4c74ba5e3af40113410e013bb3894b67a739";

/// Compiled-in SHA-256 pin of read-only `assets/live_wallpapers/manifest.json`.
pub const STARTER_LIVE_WALLPAPER_MANIFEST_SHA256: &str =
    "4d859b3ddf3eda8f90f31bd61749c873117b6ab83d8b02ebec5cf286dc776323";

/// Compiled-in SHA-256 pin of read-only `assets/catalog/online_catalog.json`.
pub const STARTER_ONLINE_CATALOG_SHA256: &str =
    "d214ee864c3d7cfe0bd6547ff98e530fdac11ee5e7371cf36d9cfaa6fb9a4ef9";
