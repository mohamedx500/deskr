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
    "f8d3ed06e54105554361e5fd9e3903cd5a824676bb104facbe8166a2a01e1eba";

/// Compiled-in SHA-256 pin of read-only `assets/cursors/manifest.json`.
pub const STARTER_CURSOR_MANIFEST_SHA256: &str =
    "138004f28c68d6b8fa28cea25c7035a07f212df51b3b905eb31030477a8223ab";

/// Compiled-in SHA-256 pin of read-only `assets/themes/manifest.json`.
pub const STARTER_THEME_MANIFEST_SHA256: &str =
    "0dffd02f09da0cf9a863e9cd6a9ddb6433e3c3de9c680acf56fbd7815672f904";

/// Compiled-in SHA-256 pin of read-only `assets/live_wallpapers/manifest.json`.
pub const STARTER_LIVE_WALLPAPER_MANIFEST_SHA256: &str =
    "1bd6d4d61a9b79f74dab8afb0836afff3b1179b9b3c44b9157692739fcda0ef5";

/// Compiled-in SHA-256 pin of read-only `assets/catalog/online_catalog.json`.
pub const STARTER_ONLINE_CATALOG_SHA256: &str =
    "6a5af25873b72d86d399819ecf8939174cd32529b7e761d2cc226becf0ea4865";
