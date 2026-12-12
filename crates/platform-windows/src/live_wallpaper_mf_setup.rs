//! D3D11 video device, composition swapchain, Media Foundation source reader, and VideoProcessor setup.

use std::path::Path;

use deskr_platform::PlatformError;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    D3D11_VPOV_DIMENSION_TEXTURE2D, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor,
    ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1,
};
use windows::Win32::Media::MediaFoundation::{
    IMFDXGIDeviceManager, IMFSourceReader, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MFCreateAttributes, MFCreateDXGIDeviceManager,
    MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video, MFVideoFormat_RGB32,
};
use windows::core::{HSTRING, Interface};

pub(crate) struct D3dVideoBlitter {
    pub(crate) vdev: ID3D11VideoDevice,
    pub(crate) vctx: ID3D11VideoContext,
    pub(crate) enumerator: ID3D11VideoProcessorEnumerator,
    pub(crate) processor: ID3D11VideoProcessor,
    pub(crate) out_view: ID3D11VideoProcessorOutputView,
}

pub(crate) fn create_video_d3d_device() -> Result<(ID3D11Device, ID3D11DeviceContext), PlatformError>
{
    let levels = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let hw_flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    for (driver, flags) in [
        (D3D_DRIVER_TYPE_HARDWARE, hw_flags),
        (D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT),
    ] {
        let mut dev = None;
        let mut ctx = None;
        // SAFETY: Creates standard D3D11 device + immediate context with hardware-then-WARP fallback.
        if unsafe {
            D3D11CreateDevice(
                None,
                driver,
                windows::Win32::Foundation::HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&raw mut dev),
                None,
                Some(&raw mut ctx),
            )
        }
        .is_ok()
            && let (Some(d), Some(c)) = (dev, ctx)
        {
            return Ok((d, c));
        }
    }
    Err(PlatformError::OperationFailed(
        "D3D11CreateDevice failed for live wallpaper".into(),
    ))
}

pub(crate) fn create_comp_swapchain(
    dxgi_device: &IDXGIDevice,
    width: u32,
    height: u32,
) -> Result<IDXGISwapChain1, PlatformError> {
    // SAFETY: Walks DXGI adapter -> factory2 from valid `dxgi_device`.
    let adapter: IDXGIAdapter = unsafe { dxgi_device.GetAdapter() }
        .map_err(|e| PlatformError::OperationFailed(format!("GetAdapter: {e}")))?;
    // SAFETY: Queries parent `IDXGIFactory2` to create composition swapchain.
    let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }
        .map_err(|e| PlatformError::OperationFailed(format!("GetParent(IDXGIFactory2): {e}")))?;
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: width,
        Height: height,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
        ..Default::default()
    };
    // SAFETY: Creates composition flip-model swapchain bound to DirectComposition visual.
    unsafe { factory.CreateSwapChainForComposition(dxgi_device, &desc, None) }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateSwapChainForComposition: {e}")))
}

pub(crate) fn create_mf_source_reader(
    device: &ID3D11Device,
    video_path: &Path,
) -> Result<IMFSourceReader, PlatformError> {
    let mut attrs = None;
    // SAFETY: Allocates MF attribute store for hardware-accelerated reader configuration.
    unsafe { MFCreateAttributes(&raw mut attrs, 4) }
        .map_err(|e| PlatformError::OperationFailed(format!("MFCreateAttributes: {e}")))?;
    let attrs = attrs.ok_or_else(|| PlatformError::OperationFailed("null MF attributes".into()))?;
    let mut reset_token = 0u32;
    let mut mgr: Option<IMFDXGIDeviceManager> = None;
    // SAFETY: Creates DXGI device manager bound to our D3D11 video device.
    if unsafe { MFCreateDXGIDeviceManager(&raw mut reset_token, &raw mut mgr) }.is_ok()
        && let Some(m) = mgr
    {
        // SAFETY: Resets DXGI device manager with `device` and attaches to MF reader attributes.
        unsafe {
            let _ = m.ResetDevice(device, reset_token);
            let _ = attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &m);
        }
    }
    // SAFETY: Enables hardware DXVA transforms and GPU video processing (NV12 -> RGB32 on GPU).
    unsafe {
        let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
        let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1);
    }
    let url = HSTRING::from(video_path.as_os_str());
    // SAFETY: Opens local validated video file via Media Foundation source reader.
    let reader = unsafe { MFCreateSourceReaderFromURL(&url, &attrs) }
        .map_err(|e| PlatformError::OperationFailed(format!("MFCreateSourceReaderFromURL: {e}")))?;
    configure_video_only_rgb32(&reader)?;
    Ok(reader)
}

fn configure_video_only_rgb32(reader: &IMFSourceReader) -> Result<(), PlatformError> {
    // SAFETY: Deselects audio streams and enables ONLY the first video stream (zero audio overhead).
    unsafe {
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        reader
            .SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true)
            .map_err(|e| PlatformError::OperationFailed(format!("SetStreamSelection: {e}")))?;
        let out_type = MFCreateMediaType()
            .map_err(|e| PlatformError::OperationFailed(format!("MFCreateMediaType: {e}")))?;
        out_type
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(|e| PlatformError::OperationFailed(format!("SetGUID(Major): {e}")))?;
        out_type
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(|e| PlatformError::OperationFailed(format!("SetGUID(RGB32): {e}")))?;
        reader
            .SetCurrentMediaType(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                None,
                &out_type,
            )
            .map_err(|e| PlatformError::OperationFailed(format!("SetCurrentMediaType: {e}")))?;
    }
    Ok(())
}

pub(crate) fn read_video_frame_size(reader: &IMFSourceReader) -> Result<(u32, u32), PlatformError> {
    // SAFETY: Queries negotiated output media type frame size `(width << 32 | height)`.
    let mt = unsafe { reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetCurrentMediaType: {e}")))?;
    // SAFETY: Reads packed 64-bit `MF_MT_FRAME_SIZE` attribute.
    let packed = unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetUINT64(FRAME_SIZE): {e}")))?;
    let w = ((packed >> 32) as u32).max(1);
    let h = ((packed & 0xFFFF_FFFF) as u32).max(1);
    Ok((w, h))
}

pub(crate) fn create_video_blitter(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    swap_chain: &IDXGISwapChain1,
    vid_w: u32,
    vid_h: u32,
    surf_w: u32,
    surf_h: u32,
) -> Result<D3dVideoBlitter, PlatformError> {
    let vdev: ID3D11VideoDevice = device
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("cast ID3D11VideoDevice: {e}")))?;
    let vctx: ID3D11VideoContext = context
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("cast ID3D11VideoContext: {e}")))?;
    let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
        InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        InputWidth: vid_w,
        InputHeight: vid_h,
        OutputWidth: surf_w,
        OutputHeight: surf_h,
        Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        ..Default::default()
    };
    // SAFETY: Creates hardware video processor for GPU aspect-correct scaling.
    let enumerator = unsafe { vdev.CreateVideoProcessorEnumerator(&desc) }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateVPEnum: {e}")))?;
    // SAFETY: Instantiates default rate-conversion video processor index 0.
    let processor = unsafe { vdev.CreateVideoProcessor(&enumerator, 0) }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateVP: {e}")))?;
    // SAFETY: Queries swapchain backbuffer 0 for output view binding.
    let back: ID3D11Texture2D = unsafe { swap_chain.GetBuffer(0) }
        .map_err(|e| PlatformError::OperationFailed(format!("SwapChain::GetBuffer: {e}")))?;
    let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
        ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
        ..Default::default()
    };
    let mut out_view = None;
    // SAFETY: Binds `out_view` directly to swapchain backbuffer 0.
    unsafe {
        vdev.CreateVideoProcessorOutputView(&back, &enumerator, &out_desc, Some(&raw mut out_view))
    }
    .map_err(|e| PlatformError::OperationFailed(format!("CreateVPOutView: {e}")))?;
    let out_view =
        out_view.ok_or_else(|| PlatformError::OperationFailed("null VP output view".into()))?;
    Ok(D3dVideoBlitter {
        vdev,
        vctx,
        enumerator,
        processor,
        out_view,
    })
}
