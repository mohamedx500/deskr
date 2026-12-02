//! Platform-agnostic streaming HTTPS catalog downloader trait.

use std::path::Path;

use crate::PlatformError;

/// Streams verified HTTPS assets from allowlisted open-source CDNs directly to disk.
pub trait CatalogDownloader: Send + Sync {
    /// Downloads `https_url` to `dest_path`, enforcing `max_bytes` and reporting chunk progress.
    ///
    /// Implementations must enforce TLS 1.2+, validate every redirect target against
    /// [`deskr_core::parse_allowed_catalog_https_url`], and return total written bytes on success.
    fn download_to_file(
        &self,
        https_url: &str,
        dest_path: &Path,
        max_bytes: usize,
        on_progress: &mut dyn FnMut(u64, u64),
    ) -> Result<u64, PlatformError>;
}
