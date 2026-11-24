//! Retained Direct2D `ID2D1Bitmap1` store keyed by [`BitmapId`].

use std::collections::HashMap;
use std::mem::ManuallyDrop;

use deskr_ui_kit::{BitmapId, BitmapPixelFormat, BitmapUpload, UiError};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

struct BitmapEntry {
    bitmap: ID2D1Bitmap1,
    byte_size: usize,
}

/// Manages GPU-resident `ID2D1Bitmap1` resources on the shared `ID2D1Device`.
#[derive(Default)]
pub(crate) struct BitmapStore {
    next_id: u64,
    epoch: u64,
    total_bytes: usize,
    entries: HashMap<u64, BitmapEntry>,
}

impl BitmapStore {
    pub(crate) fn upload(
        &mut self,
        upload_dc: &ID2D1DeviceContext,
        upload: BitmapUpload<'_>,
    ) -> Result<BitmapId, UiError> {
        upload.validate()?;
        let (converted, pitch) = prepare_bgra_pixels(&upload)?;
        let src_ptr = converted.as_deref().unwrap_or(upload.pixels).as_ptr();
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: upload.dpi,
            dpiY: upload.dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };
        let size = D2D_SIZE_U {
            width: upload.width,
            height: upload.height,
        };
        let bitmap_res = {
            // SAFETY: `upload_dc` is a valid device context on the shared `ID2D1Device`,
            // `src_ptr` points to at least `pitch * height` valid bytes (validated above).
            unsafe { upload_dc.CreateBitmap(size, Some(src_ptr.cast()), pitch, &props) }
        };
        let bitmap = bitmap_res
            .map_err(|e| UiError::Backend(format!("ID2D1DeviceContext::CreateBitmap: {e}")))?;

        let byte_size = (upload.width as usize)
            .saturating_mul(upload.height as usize)
            .saturating_mul(4);
        self.next_id += 1;
        let id = self.next_id;
        self.entries.insert(id, BitmapEntry { bitmap, byte_size });
        self.total_bytes = self.total_bytes.saturating_add(byte_size);
        Ok(BitmapId(id))
    }

    pub(crate) fn destroy(&mut self, id: BitmapId) -> Result<(), UiError> {
        let Some(removed) = self.entries.remove(&id.0) else {
            return Err(UiError::BitmapNotFound(id.0));
        };
        self.total_bytes = self.total_bytes.saturating_sub(removed.byte_size);
        Ok(())
    }

    pub(crate) fn get(&self, id: BitmapId) -> Option<&ID2D1Bitmap1> {
        self.entries.get(&id.0).map(|entry| &entry.bitmap)
    }

    pub(crate) fn on_device_lost_rebuild(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
        self.epoch = self.epoch.saturating_add(1);
    }

    pub(crate) const fn epoch(&self) -> u64 {
        self.epoch
    }

    pub(crate) const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub(crate) fn count(&self) -> usize {
        self.entries.len()
    }
}

fn prepare_bgra_pixels(upload: &BitmapUpload<'_>) -> Result<(Option<Vec<u8>>, u32), UiError> {
    match upload.format {
        BitmapPixelFormat::Bgra8Premul => Ok((None, upload.stride)),
        BitmapPixelFormat::Rgba8Premul => {
            let row_bytes = (upload.width as usize)
                .checked_mul(4)
                .ok_or(UiError::InvalidMetric("bitmap row bytes overflow"))?;
            let pitch = u32::try_from(row_bytes)
                .map_err(|_| UiError::InvalidMetric("bitmap row stride overflow"))?;
            let mut out = Vec::with_capacity(row_bytes.saturating_mul(upload.height as usize));
            for y in 0..(upload.height as usize) {
                let row_start = y * (upload.stride as usize);
                let row = &upload.pixels[row_start..row_start + row_bytes];
                for px in row.as_chunks::<4>().0 {
                    out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
            }
            Ok((Some(out), pitch))
        }
    }
}
