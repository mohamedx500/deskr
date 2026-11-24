//! Shared Direct3D11, Direct2D, DirectComposition, and DirectWrite device resources.

use deskr_ui_kit::UiError;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::{
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory,
    ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, IDXGIDevice,
};
use windows::core::Interface;

/// Shared hardware (with WARP fallback) graphics devices for all desktop surfaces.
pub(crate) struct D2dSharedDevice {
    pub(crate) _d3d_device: ID3D11Device,
    pub(crate) _d2d_factory: ID2D1Factory1,
    pub(crate) _d2d_device: ID2D1Device,
    pub(crate) upload_dc: ID2D1DeviceContext,
    pub(crate) dcomp_device: IDCompositionDesktopDevice,
    pub(crate) dwrite_factory: IDWriteFactory,
    pub(crate) is_warp: bool,
}

impl D2dSharedDevice {
    /// Initializes D3D11 + D2D1 + DirectComposition + DirectWrite, falling back to WARP if needed.
    pub(crate) fn new(prefer_hardware: bool) -> Result<Self, UiError> {
        let (d3d_device, is_warp) = if prefer_hardware {
            match create_d3d11(D3D_DRIVER_TYPE_HARDWARE) {
                Ok(dev) => (dev, false),
                Err(_) => (create_d3d11(D3D_DRIVER_TYPE_WARP)?, true),
            }
        } else {
            (create_d3d11(D3D_DRIVER_TYPE_WARP)?, true)
        };

        let dxgi_device: IDXGIDevice = d3d_device
            .cast()
            .map_err(|e| UiError::Backend(format!("ID3D11Device::cast::<IDXGIDevice>: {e}")))?;

        let d2d_factory: ID2D1Factory1 = {
            // SAFETY: Single-threaded D2D1 factory creation with default options.
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
        }
        .map_err(|e| UiError::Backend(format!("D2D1CreateFactory: {e}")))?;

        // SAFETY: `dxgi_device` is a valid D3D11 DXGI device created with `BGRA_SUPPORT`.
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device) }
            .map_err(|e| UiError::Backend(format!("ID2D1Factory1::CreateDevice: {e}")))?;

        // SAFETY: `d2d_device` is valid; persistent `upload_dc` creates shareable `ID2D1Bitmap1`s.
        let upload_dc = unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) }
            .map_err(|e| UiError::Backend(format!("CreateDeviceContext(upload): {e}")))?;

        // SAFETY: `d2d_device` is a valid `ID2D1Device` passed to `DCompositionCreateDevice2`.
        let dcomp_device = unsafe { DCompositionCreateDevice2(&d2d_device) }
            .map_err(|e| UiError::Backend(format!("DCompositionCreateDevice2: {e}")))?;

        // SAFETY: Shared DirectWrite factory has no pointer preconditions.
        let dwrite_factory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
            .map_err(|e| UiError::Backend(format!("DWriteCreateFactory: {e}")))?;

        Ok(Self {
            _d3d_device: d3d_device,
            _d2d_factory: d2d_factory,
            _d2d_device: d2d_device,
            upload_dc,
            dcomp_device,
            dwrite_factory,
            is_warp,
        })
    }
}

fn create_d3d11(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device, UiError> {
    let levels = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: `levels` is a valid slice of feature levels and `device` receives the created device.
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            None,
        )
    }
    .map_err(|e| UiError::Backend(format!("D3D11CreateDevice({driver:?}): {e}")))?;
    device.ok_or_else(|| UiError::Backend("D3D11CreateDevice returned null device".into()))
}

/// Returns `true` when `err` indicates D2D/DXGI device loss requiring device recreation.
pub(crate) fn is_device_lost_error(err: &windows::core::Error) -> bool {
    const D2DERR_RECREATE_TARGET_HR: i32 = -2_003_238_900; // 0x8899000C
    let hr = err.code();
    hr.0 == D2DERR_RECREATE_TARGET_HR
        || hr == DXGI_ERROR_DEVICE_REMOVED
        || hr == DXGI_ERROR_DEVICE_RESET
}
