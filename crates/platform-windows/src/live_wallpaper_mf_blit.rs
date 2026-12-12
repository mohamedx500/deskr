//! D3D11 VideoProcessor hardware blitting, fallback copy, and aspect-correct crop rects.

use deskr_core::WallpaperPosition;
use deskr_platform::PlatformError;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_TEXTURE2D_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VPIV_DIMENSION_TEXTURE2D, ID3D11DeviceContext,
    ID3D11Texture2D, ID3D11VideoProcessorInputView,
};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;

use crate::live_wallpaper_mf_setup::D3dVideoBlitter;

#[derive(Debug, Clone, Copy)]
pub(crate) struct VideoFrameDims {
    pub(crate) video_w: u32,
    pub(crate) video_h: u32,
    pub(crate) surface_w: u32,
    pub(crate) surface_h: u32,
}

fn create_vp_input_view(
    vp: &D3dVideoBlitter,
    src: &ID3D11Texture2D,
    subresource_idx: u32,
) -> Option<ID3D11VideoProcessorInputView> {
    let mut in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
        ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
        ..Default::default()
    };
    in_desc.Anonymous.Texture2D.ArraySlice = subresource_idx;
    let mut in_view = None;
    // SAFETY: Creates transient input view over decoded `src` texture slice.
    unsafe {
        vp.vdev
            .CreateVideoProcessorInputView(src, &vp.enumerator, &in_desc, Some(&raw mut in_view))
    }
    .ok()?;
    in_view
}

pub(crate) fn try_blit_video_processor(
    vp: &D3dVideoBlitter,
    src: &ID3D11Texture2D,
    subresource_idx: u32,
    dims: VideoFrameDims,
    fit: WallpaperPosition,
    frame_index: u32,
) -> Result<bool, PlatformError> {
    let (src_r, dst_r) = compute_video_src_dst_rects(
        dims.video_w,
        dims.video_h,
        dims.surface_w,
        dims.surface_h,
        fit,
    );
    let Some(iv) = create_vp_input_view(vp, src, subresource_idx) else {
        return Ok(false);
    };
    let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
        Enable: true.into(),
        pInputSurface: std::mem::ManuallyDrop::new(Some(iv)),
        ..Default::default()
    };
    // SAFETY: GPU hardware aspect-correct video scale/blit straight onto swapchain backbuffer.
    let blt_res = unsafe {
        vp.vctx
            .VideoProcessorSetStreamSourceRect(&vp.processor, 0, true, Some(&src_r));
        vp.vctx
            .VideoProcessorSetStreamDestRect(&vp.processor, 0, true, Some(&dst_r));
        vp.vctx
            .VideoProcessorSetOutputTargetRect(&vp.processor, true, Some(&dst_r));
        let res = vp.vctx.VideoProcessorBlt(
            &vp.processor,
            &vp.out_view,
            frame_index,
            std::slice::from_ref(&stream),
        );
        std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
        res
    };
    blt_res
        .map_err(|e| PlatformError::OperationFailed(format!("VideoProcessorBlt failed: {e}")))?;
    Ok(true)
}

pub(crate) fn blit_fallback_copy(
    context: &ID3D11DeviceContext,
    swap_chain: &IDXGISwapChain1,
    src: &ID3D11Texture2D,
    subresource_idx: u32,
) -> Result<(), PlatformError> {
    // SAFETY: Queries swapchain backbuffer 0 and copies overlapping subresource region.
    let back: ID3D11Texture2D = unsafe { swap_chain.GetBuffer(0) }
        .map_err(|e| PlatformError::OperationFailed(format!("SwapChain::GetBuffer: {e}")))?;
    let mut src_desc = D3D11_TEXTURE2D_DESC::default();
    let mut dst_desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: Reads valid texture descriptors from live D3D11 textures.
    unsafe {
        src.GetDesc(&raw mut src_desc);
        back.GetDesc(&raw mut dst_desc);
    }
    let (copy_w, copy_h) = (
        src_desc.Width.min(dst_desc.Width),
        src_desc.Height.min(dst_desc.Height),
    );
    if copy_w > 0 && copy_h > 0 {
        let src_box = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: copy_w,
            bottom: copy_h,
            back: 1,
        };
        // SAFETY: `src_box` is strictly clamped within both `src` and `back` bounds.
        unsafe {
            context.CopySubresourceRegion(&back, 0, 0, 0, 0, src, subresource_idx, Some(&src_box));
        }
    }
    Ok(())
}

fn compute_fit_dst_rect(vw: f64, vh: f64, surf_w: u32, surf_h: u32) -> RECT {
    let (sw, sh) = (surf_w.max(1) as f64, surf_h.max(1) as f64);
    let scale = (sw / vw).min(sh / vh);
    let dw = (vw * scale).round() as i32;
    let dh = (vh * scale).round() as i32;
    let dx = ((surf_w as i32) - dw) / 2;
    let dy = ((surf_h as i32) - dh) / 2;
    RECT {
        left: dx,
        top: dy,
        right: dx + dw,
        bottom: dy + dh,
    }
}

fn compute_fill_src_rect(vid_w: u32, vid_h: u32, vw: f64, vh: f64, sr: f64) -> RECT {
    if vw / vh > sr {
        let cw = (vh * sr).round() as i32;
        let cx = ((vid_w as i32) - cw) / 2;
        RECT {
            left: cx.max(0),
            top: 0,
            right: (cx + cw).min(vid_w as i32),
            bottom: vid_h as i32,
        }
    } else {
        let ch = (vw / sr).round() as i32;
        let cy = ((vid_h as i32) - ch) / 2;
        RECT {
            left: 0,
            top: cy.max(0),
            right: vid_w as i32,
            bottom: (cy + ch).min(vid_h as i32),
        }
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
    let full_src = RECT {
        left: 0,
        top: 0,
        right: vid_w.max(1) as i32,
        bottom: vid_h.max(1) as i32,
    };
    let full_dst = RECT {
        left: 0,
        top: 0,
        right: surf_w.max(1) as i32,
        bottom: surf_h.max(1) as i32,
    };
    match fit {
        WallpaperPosition::Stretch => (full_src, full_dst),
        WallpaperPosition::Fit => (full_src, compute_fit_dst_rect(vw, vh, surf_w, surf_h)),
        _ => (
            compute_fill_src_rect(vid_w, vid_h, vw, vh, sw / sh),
            full_dst,
        ),
    }
}
