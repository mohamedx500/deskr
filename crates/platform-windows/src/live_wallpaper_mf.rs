//! Hardware-accelerated Windows Media Foundation + D3D11 VideoProcessor live wallpaper decoder.

use std::path::Path;
use std::sync::OnceLock;

use deskr_core::WallpaperPosition;
use deskr_platform::PlatformError;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VPIV_DIMENSION_TEXTURE2D, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_PRESENT_PARAMETERS, IDXGIDevice, IDXGISwapChain1,
};
use windows::Win32::Media::MediaFoundation::{
    IMFDXGIBuffer, IMFMediaBuffer, IMFSample, IMFSourceReader,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFSTARTUP_LITE,
    MFStartup,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, Interface};

use crate::live_wallpaper_mf_setup::{
    D3dVideoBlitter, create_comp_swapchain, create_mf_source_reader, create_video_blitter,
    create_video_d3d_device, read_video_frame_size,
};

static MF_RUNTIME_INIT: OnceLock<Result<(), String>> = OnceLock::new();

/// Ensures process-wide Media Foundation (`MFSTARTUP_LITE`) is initialized once without `MFShutdown` races.
pub(crate) struct MfSessionGuard;

impl MfSessionGuard {
    pub(crate) fn init() -> Result<Self, PlatformError> {
        let res = MF_RUNTIME_INIT.get_or_init(|| {
            // SAFETY: Initializes Windows Media Foundation lightweight runtime once per process.
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }
                .map_err(|e| format!("MFStartup: {e}"))
        });
        match res {
            Ok(()) => Ok(Self),
            Err(msg) => Err(PlatformError::OperationFailed(msg.clone())),
        }
    }
}

/// D3D11 + DXGI + Media Foundation video pipeline for zero-copy hardware decode & presentation.
pub(crate) struct MfVideoPipeline {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pub(crate) dxgi_device: IDXGIDevice,
    pub(crate) swap_chain: IDXGISwapChain1,
    reader: IMFSourceReader,
    video_width: u32,
    video_height: u32,
    surface_width: u32,
    surface_height: u32,
    video_proc: Option<D3dVideoBlitter>,
    cpu_staging: Option<ID3D11Texture2D>,
    pub(crate) frames_decoded: u64,
    pub(crate) loop_count: u64,
}

impl MfVideoPipeline {
    /// Creates D3D11/DXGI hardware device, flip swapchain, and Media Foundation `IMFSourceReader`.
    pub(crate) fn create(
        video_path: &Path,
        surface_w: u32,
        surface_h: u32,
    ) -> Result<Self, PlatformError> {
        let (device, context) = create_video_d3d_device()?;
        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            // SAFETY: Enables D3D11 multithread protection required when sharing with DXVA/MF.
            let _ = unsafe { mt.SetMultithreadProtected(true) };
        }
        let dxgi_device: IDXGIDevice = device
            .cast()
            .map_err(|e| PlatformError::OperationFailed(format!("cast IDXGIDevice: {e}")))?;
        let swap_chain = create_comp_swapchain(&dxgi_device, surface_w.max(1), surface_h.max(1))?;
        let reader = create_mf_source_reader(&device, video_path)?;
        let (video_width, video_height) = read_video_frame_size(&reader)?;
        let video_proc = create_video_blitter(
            &device,
            &context,
            &swap_chain,
            video_width,
            video_height,
            surface_w.max(1),
            surface_h.max(1),
        )
        .ok();
        Ok(Self {
            device,
            context,
            dxgi_device,
            swap_chain,
            reader,
            video_width,
            video_height,
            surface_width: surface_w.max(1),
            surface_height: surface_h.max(1),
            video_proc,
            cpu_staging: None,
            frames_decoded: 0,
            loop_count: 0,
        })
    }

    /// Reads the next video frame (seeking smoothly to 0 on EOS), blits aspect-correct, and presents.
    pub(crate) fn step_and_present(
        &mut self,
        fit: WallpaperPosition,
        present_to_screen: bool,
    ) -> Result<bool, PlatformError> {
        let Some(sample) = self.read_next_sample_looping()? else {
            return Ok(false);
        };
        let src_tex = self.extract_sample_texture(&sample)?;
        self.blit_to_backbuffer(&src_tex, fit)?;
        if present_to_screen {
            let params = DXGI_PRESENT_PARAMETERS::default();
            // SAFETY: Presents flip-model swapchain frame (`sync_interval = 1`, zero tearing).
            let _ = unsafe { self.swap_chain.Present1(1, DXGI_PRESENT(0), &params) };
        }
        self.frames_decoded = self.frames_decoded.saturating_add(1);
        Ok(true)
    }

    fn read_next_sample_looping(&mut self) -> Result<Option<IMFSample>, PlatformError> {
        for _attempt in 0..3 {
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample: Option<IMFSample> = None;
            // SAFETY: Reads next video sample synchronously from MF `IMFSourceReader`.
            unsafe {
                self.reader.ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&raw mut flags),
                    Some(&raw mut ts),
                    Some(&raw mut sample),
                )
            }
            .map_err(|e| PlatformError::OperationFailed(format!("MF ReadSample: {e}")))?;

            if let Some(s) = sample {
                return Ok(Some(s));
            }
            if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
                // Seamless zero-flash loop: seek to 0 without clearing swapchain frontbuffer.
                let zero = PROPVARIANT::from(0i64);
                // SAFETY: Seeks `IMFSourceReader` to presentation time 0 (`GUID_NULL` time format).
                unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &zero) }.map_err(
                    |e| PlatformError::OperationFailed(format!("MF SetCurrentPosition(0): {e}")),
                )?;
                self.loop_count = self.loop_count.saturating_add(1);
                continue;
            }
        }
        Ok(None)
    }

    fn extract_sample_texture(&mut self, sample: &IMFSample) -> Result<ID3D11Texture2D, PlatformError> {
        // SAFETY: Extracts primary buffer from valid `IMFSample`.
        let buf: IMFMediaBuffer = unsafe { sample.ConvertToContiguousBuffer() }
            .map_err(|e| PlatformError::OperationFailed(format!("ConvertToContiguousBuffer: {e}")))?;
        if let Ok(dxgi_buf) = buf.cast::<IMFDXGIBuffer>() {
            let mut raw_tex: Option<ID3D11Texture2D> = None;
            // SAFETY: Retrieves hardware-decoded GPU `ID3D11Texture2D` zero-copy from DXGI buffer.
            if unsafe {
                dxgi_buf.GetResource(
                    &ID3D11Texture2D::IID,
                    (&raw mut raw_tex).cast::<*mut std::ffi::c_void>(),
                )
            }
            .is_ok()
                && let Some(tex) = raw_tex
            {
                return Ok(tex);
            }
        }
        self.upload_cpu_buffer_to_texture(&buf)
    }

    fn upload_cpu_buffer_to_texture(
        &mut self,
        buf: &IMFMediaBuffer,
    ) -> Result<ID3D11Texture2D, PlatformError> {
        let tex = match self.cpu_staging.as_ref() {
            Some(t) => t.clone(),
            None => {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: self.video_width.max(1),
                    Height: self.video_height.max(1),
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                    ..Default::default()
                };
                let mut created: Option<ID3D11Texture2D> = None;
                // SAFETY: Creates default BGRA texture matching decoded video dimensions.
                unsafe { self.device.CreateTexture2D(&desc, None, Some(&raw mut created)) }
                    .map_err(|e| PlatformError::OperationFailed(format!("CreateTexture2D: {e}")))?;
                let t = created
                    .ok_or_else(|| PlatformError::OperationFailed("null CPU upload texture".into()))?;
                self.cpu_staging = Some(t.clone());
                t
            }
        };
        let mut ptr = std::ptr::null_mut();
        let mut cur_len = 0u32;
        // SAFETY: Locks CPU `IMFMediaBuffer` memory for `UpdateSubresource`, then immediately unlocks.
        unsafe { buf.Lock(&raw mut ptr, None, Some(&raw mut cur_len)) }
            .map_err(|e| PlatformError::OperationFailed(format!("IMFMediaBuffer::Lock: {e}")))?;
        let stride = self.video_width.saturating_mul(4);
        let expected = stride.saturating_mul(self.video_height);
        if !ptr.is_null() && cur_len >= expected {
            // SAFETY: `ptr` holds at least `stride * video_height` BGRA bytes while locked.
            unsafe {
                self.context
                    .UpdateSubresource(&tex, 0, None, ptr.cast_const().cast(), stride, 0);
            }
        }
        // SAFETY: Unlocks previously locked `IMFMediaBuffer`.
        let _ = unsafe { buf.Unlock() };
        Ok(tex)
    }

    fn blit_to_backbuffer(
        &mut self,
        src: &ID3D11Texture2D,
        fit: WallpaperPosition,
    ) -> Result<(), PlatformError> {
        if let Some(ref vp) = self.video_proc {
            let (src_r, dst_r) = compute_video_src_dst_rects(
                self.video_width,
                self.video_height,
                self.surface_width,
                self.surface_height,
                fit,
            );
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            let mut in_view = None;
            // SAFETY: Creates transient input view over decoded `src` texture.
            if unsafe {
                vp.vdev.CreateVideoProcessorInputView(
                    src,
                    &vp.enumerator,
                    &in_desc,
                    Some(&raw mut in_view),
                )
            }
            .is_ok()
                && let Some(iv) = in_view
            {
                let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                    Enable: true.into(),
                    pInputSurface: std::mem::ManuallyDrop::new(Some(iv)),
                    ..Default::default()
                };
                // SAFETY: GPU hardware aspect-correct video scale/blit straight onto swapchain backbuffer.
                unsafe {
                    vp.vctx.VideoProcessorSetStreamSourceRect(&vp.processor, 0, true, Some(&src_r));
                    vp.vctx.VideoProcessorSetStreamDestRect(&vp.processor, 0, true, Some(&dst_r));
                    vp.vctx.VideoProcessorSetOutputTargetRect(&vp.processor, true, Some(&dst_r));
                    let _ = vp.vctx.VideoProcessorBlt(
                        &vp.processor,
                        &vp.out_view,
                        0,
                        std::slice::from_ref(&stream),
                    );
                    std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
                }
                return Ok(());
            }
        }
        // Fallback: direct region copy when sizes match or VideoProcessor is unavailable on WARP.
        // SAFETY: Queries swapchain backbuffer 0 and copies overlapping subresource region.
        let back: ID3D11Texture2D = unsafe { self.swap_chain.GetBuffer(0) }
            .map_err(|e| PlatformError::OperationFailed(format!("SwapChain::GetBuffer: {e}")))?;
        // SAFETY: Both textures are valid `ID3D11Texture2D` resources on `self.device`.
        unsafe { self.context.CopyResource(&back, src) };
        Ok(())
    }
}

/// Computes `(src_rect, dst_rect)` in pixels implementing aspect-correct `Fill` / `Fit` / `Stretch`.
#[must_use]
pub(crate) fn compute_video_src_dst_rects(
    vid_w: u32,
    vid_h: u32,
    surf_w: u32,
    surf_h: u32,
    fit: WallpaperPosition,
) -> (RECT, RECT) {
    let (vw, vh) = (vid_w.max(1) as f64, vid_h.max(1) as f64);
    let (sw, sh) = (surf_w.max(1) as f64, surf_h.max(1) as f64);
    let full_src = RECT { left: 0, top: 0, right: vid_w.max(1) as i32, bottom: vid_h.max(1) as i32 };
    let full_dst = RECT { left: 0, top: 0, right: surf_w.max(1) as i32, bottom: surf_h.max(1) as i32 };
    match fit {
        WallpaperPosition::Stretch => (full_src, full_dst),
        WallpaperPosition::Fit => {
            let scale = (sw / vw).min(sh / vh);
            let dw = (vw * scale).round() as i32;
            let dh = (vh * scale).round() as i32;
            let dx = ((surf_w as i32) - dw) / 2;
            let dy = ((surf_h as i32) - dh) / 2;
            (full_src, RECT { left: dx, top: dy, right: dx + dw, bottom: dy + dh })
        }
        _ => {
            let (vr, sr) = (vw / vh, sw / sh);
            if vr > sr {
                let cw = (vh * sr).round() as i32;
                let cx = ((vid_w as i32) - cw) / 2;
                (RECT { left: cx.max(0), top: 0, right: (cx + cw).min(vid_w as i32), bottom: vid_h as i32 }, full_dst)
            } else {
                let ch = (vw / sr).round() as i32;
                let cy = ((vid_h as i32) - ch) / 2;
                (RECT { left: 0, top: cy.max(0), right: vid_w as i32, bottom: (cy + ch).min(vid_h as i32) }, full_dst)
            }
        }
    }
}
