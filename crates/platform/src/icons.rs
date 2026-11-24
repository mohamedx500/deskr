//! OS-agnostic icon and thumbnail extraction contracts.

use std::path::{Path, PathBuf};

use crate::PlatformError;

/// Stable source key identifying a filesystem or shell item for icon caching.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IconSourceKey {
    /// Persistent NTFS/ReFS file identity surviving renames and moves on the same volume.
    FileId {
        /// Volume serial number hosting the file or directory.
        volume_serial: u64,
        /// 128-bit volume-unique file identifier.
        file_id: u128,
    },
    /// Canonical path fallback for virtual shell items, FAT32, or missing paths.
    Path(String),
}

/// Requested shell image extraction mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IconRequestKind {
    /// Prefer a content thumbnail if available, otherwise fall back to the file/folder icon.
    #[default]
    IconOrThumbnail,
    /// Extract only the file/folder icon (never a content thumbnail).
    IconOnly,
    /// Extract only a content thumbnail (fails if the item has no thumbnail provider).
    ThumbnailOnly,
}

/// Parameters describing an icon or thumbnail extraction request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconRequest {
    /// Filesystem or shell parsing path of the target item.
    pub path: PathBuf,
    /// Optional pre-resolved stable source key.
    pub source_hint: Option<IconSourceKey>,
    /// Target physical pixel edge size (e.g. `32`, `48`, `64`, `96`).
    pub target_px: u32,
    /// Extraction mode (`IconOrThumbnail`, `IconOnly`, or `ThumbnailOnly`).
    pub kind: IconRequestKind,
    /// Whether thumbnails should be cropped square rather than preserving aspect ratio.
    pub crop_square: bool,
}

/// Normalized premultiplied BGRA8 bitmap returned by an [`IconProvider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedBitmap {
    /// Physical bitmap width in pixels (`> 0`).
    pub width: u32,
    /// Physical bitmap height in pixels (`> 0`).
    pub height: u32,
    /// Premultiplied BGRA8 pixel data (`[b, g, r, a]`, `len == width * height * 4`).
    pub pixels: Vec<u8>,
    /// `true` when the returned image is a content thumbnail rather than an icon.
    pub is_thumbnail: bool,
}

impl DecodedBitmap {
    /// Returns the total pixel buffer size in bytes.
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.pixels.len()
    }

    /// Returns `true` when dimensions are positive, buffer length matches, and every pixel is valid premultiplied BGRA.
    #[must_use]
    pub fn is_valid_premultiplied(&self) -> bool {
        let Some(expected) = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return false;
        };
        if self.width == 0 || self.height == 0 || self.pixels.len() != expected {
            return false;
        }
        let (chunks, rem) = self.pixels.as_chunks::<4>();
        rem.is_empty()
            && chunks
                .iter()
                .all(|px| px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3])
    }
}

/// Thread-safe shell icon and thumbnail extractor implemented by OS backends.
pub trait IconProvider: Send + Sync {
    /// Resolves a rename-resilient [`IconSourceKey`] for `path`.
    fn resolve_source_key(&self, path: &Path) -> Result<IconSourceKey, PlatformError>;

    /// Extracts and normalizes an icon or thumbnail into premultiplied BGRA8 pixels.
    fn extract_icon(&self, req: &IconRequest) -> Result<DecodedBitmap, PlatformError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_bitmap_premul_validation_checks_bounds_and_alpha() {
        let valid = DecodedBitmap {
            width: 1,
            height: 1,
            pixels: vec![50, 100, 150, 200],
            is_thumbnail: false,
        };
        assert!(valid.is_valid_premultiplied());
        assert_eq!(valid.byte_len(), 4);

        let bad_premul = DecodedBitmap {
            width: 1,
            height: 1,
            pixels: vec![210, 100, 150, 200],
            is_thumbnail: false,
        };
        assert!(!bad_premul.is_valid_premultiplied());

        let bad_len = DecodedBitmap {
            width: 2,
            height: 2,
            pixels: vec![0; 4],
            is_thumbnail: false,
        };
        assert!(!bad_len.is_valid_premultiplied());
    }
}
