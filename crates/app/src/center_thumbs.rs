//! Bounded WIC wallpaper & Win32 cursor preview bitmap cache for `--center` (`WindowsCenterBridge`).
#![cfg(windows)]

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::Path;

use deskr_core::{BUILTIN_VECTOR_PACK_ID, CursorPackManifest, CursorRole};
use deskr_features::asset_library::resolve_cursor_pack_dir;
use deskr_features::cursor_packs::ensure_builtin_vector_pack;
use deskr_platform_windows::preview_thumbs::{
    decode_cursor_file_bitmap, decode_wallpaper_thumbnail,
};
use deskr_ui_kit::{BitmapId, BitmapPixelFormat, BitmapUpload, RendererBackend};

const MAX_CACHED_PREVIEW_BITMAPS: usize = 160;

#[derive(Default)]
pub(crate) struct CenterThumbCache {
    entries: BTreeMap<String, Option<BitmapId>>,
    order: VecDeque<String>,
}

impl CenterThumbCache {
    pub(crate) fn load_image_thumbnail(
        &mut self,
        renderer: &mut dyn RendererBackend,
        path: &Path,
        width_px: u32,
        height_px: u32,
    ) -> Option<BitmapId> {
        let key = format!("img:{width_px}x{height_px}:{}", path.to_string_lossy());
        if let Some(cached) = self.entries.get(&key) {
            return *cached;
        }
        let decoded = decode_wallpaper_thumbnail(path, width_px, height_px).ok();
        let id =
            decoded.and_then(|bmp| upload_decoded(renderer, bmp.width, bmp.height, &bmp.pixels));
        self.insert(renderer, key, id);
        id
    }

    pub(crate) fn load_cursor_preview(
        &mut self,
        renderer: &mut dyn RendererBackend,
        cursors_dir: &Path,
        accent_rgb: u32,
        pack_id: &str,
        role: CursorRole,
        size_px: u32,
    ) -> Option<BitmapId> {
        let key = format!("cur:{pack_id}:{}:{size_px}", role.key_name());
        if let Some(cached) = self.entries.get(&key) {
            return *cached;
        }
        let id = decode_pack_role(renderer, cursors_dir, accent_rgb, pack_id, role, size_px);
        self.insert(renderer, key, id);
        id
    }

    fn insert(&mut self, renderer: &mut dyn RendererBackend, key: String, id: Option<BitmapId>) {
        if self.entries.len() >= MAX_CACHED_PREVIEW_BITMAPS
            && let Some(oldest) = self.order.pop_front()
            && let Some(Some(old_id)) = self.entries.remove(&oldest)
        {
            let _ = renderer.destroy_bitmap(old_id);
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, id);
    }
}

fn decode_pack_role(
    renderer: &mut dyn RendererBackend,
    cursors_dir: &Path,
    accent_rgb: u32,
    pack_id: &str,
    role: CursorRole,
    size_px: u32,
) -> Option<BitmapId> {
    if pack_id == BUILTIN_VECTOR_PACK_ID {
        let _ = ensure_builtin_vector_pack(cursors_dir, accent_rgb);
    }
    let pack_dir = resolve_cursor_pack_dir(pack_id, cursors_dir)?;
    let raw = fs::read_to_string(pack_dir.join("pack.toml")).ok()?;
    let manifest = CursorPackManifest::parse_and_validate(&raw).ok()?;
    let rel = manifest.roles.get(role.key_name())?;
    let bmp = decode_cursor_file_bitmap(&pack_dir.join(rel), size_px).ok()?;
    upload_decoded(renderer, bmp.width, bmp.height, &bmp.pixels)
}

fn upload_decoded(
    renderer: &mut dyn RendererBackend,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Option<BitmapId> {
    renderer
        .upload_bitmap(BitmapUpload {
            width,
            height,
            stride: width.saturating_mul(4),
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels,
        })
        .ok()
}
