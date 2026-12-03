//! Fast direct WinRT COM `ISolidColorBrush` & `IAcrylicBrush` creation and in-place mutation
//! (eliminates BSTR `GetPropertyValuesChain` overhead & brush re-allocation on color/opacity drags).

use std::ffi::c_void;

use windows::Foundation::PropertyValue;
use windows::core::{BSTR, Interface};

use crate::protocol::PropertyValueSpec;
use crate::xaml_om::{
    ComPtr, IAcrylicBrush2Vtbl, IAcrylicBrushVtbl, IID_IACRYLICBRUSH, IID_IACRYLICBRUSH2,
    IID_ISOLIDCOLORBRUSH, IID_IXAMLCOMPOSITIONBRUSHBASE, ISolidColorBrushVtbl, IUnknownVtbl,
    IVisualTreeService3Vtbl, IXamlCompositionBrushBaseVtbl, IXamlDiagnosticsVtbl, InstanceHandle,
    WinRtColor, query_interface,
};

/// Mutates a live Deskr-owned `SolidColorBrush` or `AcrylicBrush` in-place via WinRT COM setters
/// when the element still references `expected_val_handle`. Returns `true` on fast-path hit.
pub fn try_mutate_live_brush_in_place(
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    handle: InstanceHandle,
    prop_idx: u32,
    expected_val_handle: InstanceHandle,
    live_brush: &ComPtr<IUnknownVtbl>,
    spec: &PropertyValueSpec,
) -> bool {
    if expected_val_handle == 0 {
        return false;
    }
    let mut cur_val: InstanceHandle = 0;
    // SAFETY: Verifies `handle.prop_idx` still points to our live brush before mutating in-place.
    let hr = unsafe { (vts.vtbl().GetProperty)(vts.as_raw(), handle, prop_idx, &raw mut cur_val) };
    if !hr.is_ok() || cur_val != expected_val_handle {
        return false;
    }

    match spec {
        PropertyValueSpec::SolidColorBrush { color } => {
            let Some(c) = WinRtColor::parse_hex(color) else {
                return false;
            };
            mutate_solid_brush(live_brush, c)
        }
        PropertyValueSpec::AcrylicBrush {
            background_source,
            tint_color,
            tint_opacity,
            tint_luminosity_opacity,
            fallback_color,
        } => mutate_acrylic_brush(
            live_brush,
            background_source,
            tint_color,
            *tint_opacity,
            *tint_luminosity_opacity,
            fallback_color,
        ),
        _ => false,
    }
}

/// Creates a fresh `Windows.UI.Xaml.Media.AcrylicBrush` via `IVisualTreeService3::CreateInstance`
/// (composable XAML class; `RoActivateInstance` returns `E_NOTIMPL` inside XAML Islands), then
/// configures all properties directly via WinRT COM interfaces (zero `GetPropertyValuesChain` calls).
pub fn create_acrylic_brush_fast(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    background_source: &str,
    tint_color: &str,
    tint_opacity: f64,
    tint_luminosity_opacity: Option<f64>,
    fallback_color: &str,
) -> Result<(InstanceHandle, ComPtr<IUnknownVtbl>), String> {
    let ty_bstr = BSTR::from("Windows.UI.Xaml.Media.AcrylicBrush");
    let mut handle: InstanceHandle = 0;
    // SAFETY: Creates composable `AcrylicBrush` through `IVisualTreeService3::CreateInstance`.
    let hr = unsafe {
        (vts.vtbl().CreateInstance)(
            vts.as_raw(),
            ty_bstr.as_ptr().cast_mut(),
            std::ptr::null_mut(),
            &raw mut handle,
        )
    };
    if !hr.is_ok() || handle == 0 {
        return Err(format!("CreateInstance(AcrylicBrush) hr=0x{:08X}", hr.0 as u32));
    }

    let com = pin_inspectable_handle(diag, handle)
        .ok_or_else(|| "GetIInspectableFromHandle(AcrylicBrush) failed".to_owned())?;

    if !mutate_acrylic_brush(
        &com,
        background_source,
        tint_color,
        tint_opacity,
        tint_luminosity_opacity,
        fallback_color,
    ) {
        return Err("failed to configure AcrylicBrush via COM".to_owned());
    }

    Ok((handle, com))
}

/// Pins an already-created brush `InstanceHandle` as a strong `ComPtr<IUnknownVtbl>`.
pub fn pin_inspectable_handle(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    val_handle: InstanceHandle,
) -> Option<ComPtr<IUnknownVtbl>> {
    if val_handle == 0 {
        return None;
    }
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries live `IInspectable*` for `val_handle` on XAML UI thread.
    let hr = unsafe { (diag.vtbl().GetIInspectableFromHandle)(diag.as_raw(), val_handle, &raw mut raw) };
    if hr.is_ok() && !raw.is_null() {
        // SAFETY: Adopts returned AddRef'd COM pointer.
        unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw) }
    } else {
        None
    }
}

/// Mutates a live `ISolidColorBrush` COM object's `Color` in-place.
pub fn mutate_solid_brush(brush: &ComPtr<IUnknownVtbl>, color: WinRtColor) -> bool {
    // SAFETY: Standard COM `QueryInterface` for `ISolidColorBrush`.
    let Ok(sb) = (unsafe { query_interface::<ISolidColorBrushVtbl>(brush.as_raw(), &IID_ISOLIDCOLORBRUSH) })
    else {
        return false;
    };
    // SAFETY: Calls verified `ISolidColorBrush::put_Color` (slot 7) on XAML UI thread.
    unsafe { (sb.vtbl().put_Color)(sb.as_raw(), color) }.is_ok()
}

fn mutate_acrylic_brush(
    brush: &ComPtr<IUnknownVtbl>,
    background_source: &str,
    tint_color: &str,
    tint_opacity: f64,
    tint_luminosity_opacity: Option<f64>,
    fallback_color: &str,
) -> bool {
    let Some(tc) = WinRtColor::parse_hex(tint_color) else {
        return false;
    };
    let Some(fc) = WinRtColor::parse_hex(fallback_color) else {
        return false;
    };
    let src_val = if background_source.eq_ignore_ascii_case("Backdrop") { 1 } else { 0 };

    // SAFETY: Standard COM `QueryInterface` for `IAcrylicBrush`.
    let Ok(ab) = (unsafe { query_interface::<IAcrylicBrushVtbl>(brush.as_raw(), &IID_IACRYLICBRUSH) }) else {
        return false;
    };
    // Avoid calling `put_BackgroundSource` when already set — it tears down & rebuilds DWM HostBackdrop!
    let mut cur_src = -1i32;
    let src_ok = if unsafe { (ab.vtbl().get_BackgroundSource)(ab.as_raw(), &raw mut cur_src) }.is_ok()
        && cur_src == src_val
    {
        true
    } else {
        // SAFETY: Calls verified `IAcrylicBrush::put_BackgroundSource` (slot 7) only when changed.
        unsafe { (ab.vtbl().put_BackgroundSource)(ab.as_raw(), src_val) }.is_ok()
    };
    // SAFETY: Calls verified `IAcrylicBrush::put_TintColor` (slot 9) & `put_TintOpacity` (slot 11).
    let ok = src_ok
        && unsafe { (ab.vtbl().put_TintColor)(ab.as_raw(), tc) }.is_ok()
        && unsafe { (ab.vtbl().put_TintOpacity)(ab.as_raw(), tint_opacity) }.is_ok();
    if !ok {
        return false;
    }

    // SAFETY: Standard COM `QueryInterface` for `IXamlCompositionBrushBase`.
    if let Ok(base) =
        unsafe { query_interface::<IXamlCompositionBrushBaseVtbl>(brush.as_raw(), &IID_IXAMLCOMPOSITIONBRUSHBASE) }
    {
        // SAFETY: Calls verified `IXamlCompositionBrushBase::put_FallbackColor` (slot 7).
        let _ = unsafe { (base.vtbl().put_FallbackColor)(base.as_raw(), fc) };
    }

    if let Some(lum) = tint_luminosity_opacity
        // SAFETY: Standard COM `QueryInterface` for `IAcrylicBrush2`.
        && let Ok(ab2) = unsafe { query_interface::<IAcrylicBrush2Vtbl>(brush.as_raw(), &IID_IACRYLICBRUSH2) }
        && let Ok(boxed_lum) = PropertyValue::CreateDouble(lum)
    {
        // SAFETY: Calls verified `IAcrylicBrush2::put_TintLuminosityOpacity` (slot 7) with `IReference<double>*`.
        let _ = unsafe { (ab2.vtbl().put_TintLuminosityOpacity)(ab2.as_raw(), boxed_lum.as_raw()) };
    }
    true
}

pub fn register_or_get_handle(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    insp: &ComPtr<IUnknownVtbl>,
) -> Result<InstanceHandle, String> {
    let insp_raw = insp.as_raw();
    let mut handle: InstanceHandle = 0;
    // SAFETY: Checks whether XAML Diagnostics already tracks `insp_raw`.
    let hr = unsafe {
        (diag.vtbl().GetHandleFromIInspectable)(diag.as_raw(), insp_raw, &raw mut handle)
    };
    if hr.is_ok() && handle != 0 {
        return Ok(handle);
    }
    // SAFETY: Registers pinned `IInspectable` with XAML Diagnostics to mint a live `InstanceHandle`.
    let rhr = unsafe { (diag.vtbl().RegisterInstance)(diag.as_raw(), insp_raw, &raw mut handle) };
    if rhr.is_ok() && handle != 0 {
        Ok(handle)
    } else {
        Err(format!("RegisterInstance hr=0x{:08X}", rhr.0 as u32))
    }
}
