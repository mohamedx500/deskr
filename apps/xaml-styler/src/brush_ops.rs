//! Fast direct WinRT COM `ISolidColorBrush` & `IAcrylicBrush` creation and in-place mutation
//! (eliminates BSTR `GetPropertyValuesChain` overhead & brush re-allocation on color/opacity drags).

use std::ffi::c_void;

use windows::Foundation::{IReference, PropertyValue};
use windows::core::{BSTR, IInspectable, Interface};

use crate::protocol::{GradientStopSpec, PropertyInfoDto, PropertyValueSpec};
use crate::xaml_om::{
    ComPtr, IAcrylicBrush2Vtbl, IAcrylicBrushVtbl, IBrushVtbl, IGradientBrushVtbl,
    IGradientStopVtbl, IID_IACRYLICBRUSH, IID_IACRYLICBRUSH2, IID_IBRUSH, IID_IGRADIENTBRUSH,
    IID_IGRADIENTSTOP, IID_ILINEARGRADIENTBRUSH, IID_ISOLIDCOLORBRUSH,
    IID_IXAMLCOMPOSITIONBRUSHBASE, IID_IXAMLCOMPOSITIONBRUSHBASEPROTECTED,
    ILinearGradientBrushVtbl, ISolidColorBrushVtbl, IUnknownVtbl, IVectorGradientStopVtbl,
    IVisualTreeService3Vtbl, IXamlCompositionBrushBaseProtectedVtbl, IXamlCompositionBrushBaseVtbl,
    IXamlDiagnosticsVtbl, InstanceHandle, WinRtColor, WinRtPoint, query_interface,
};

/// Mutates a live Deskr-owned `SolidColorBrush` or `AcrylicBrush` in-place via WinRT COM setters
/// when the element still references `expected_val_handle`. Returns `true` on fast-path hit.
pub fn try_mutate_live_brush_in_place(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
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
            opacity,
        } => mutate_acrylic_brush(
            live_brush,
            background_source,
            tint_color,
            *tint_opacity,
            *tint_luminosity_opacity,
            fallback_color,
            *opacity,
        ),
        PropertyValueSpec::LinearGradientBrush {
            start_point,
            end_point,
            stops,
            opacity,
        } => mutate_linear_gradient_brush(
            diag,
            vts,
            live_brush,
            *start_point,
            *end_point,
            stops,
            *opacity,
        ),
        _ => false,
    }
}

/// Creates a `Windows.UI.Xaml.Media.LinearGradientBrush` via `IVisualTreeService3::CreateInstance`
/// and configures its start/end points, gradient stops, and brush opacity via direct WinRT COM.
pub fn create_linear_gradient_brush_fast(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    start_point: [f64; 2],
    end_point: [f64; 2],
    stops: &[GradientStopSpec],
    opacity: Option<f64>,
) -> Result<(InstanceHandle, ComPtr<IUnknownVtbl>), String> {
    let ty_bstr = BSTR::from("Windows.UI.Xaml.Media.LinearGradientBrush");
    let mut handle: InstanceHandle = 0;
    // SAFETY: Creates `LinearGradientBrush` on the XAML UI thread via `CreateInstance`.
    let hr = unsafe {
        (vts.vtbl().CreateInstance)(
            vts.as_raw(),
            ty_bstr.as_ptr().cast_mut(),
            std::ptr::null_mut(),
            &raw mut handle,
        )
    };
    if !hr.is_ok() || handle == 0 {
        return Err(format!(
            "CreateInstance(LinearGradientBrush) hr=0x{:08X}",
            hr.0 as u32
        ));
    }
    let com = pin_inspectable_handle(diag, handle)
        .ok_or_else(|| "GetIInspectableFromHandle(LinearGradientBrush) failed".to_owned())?;
    if !mutate_linear_gradient_brush(diag, vts, &com, start_point, end_point, stops, opacity) {
        return Err("failed to configure LinearGradientBrush via COM".to_owned());
    }
    Ok((handle, com))
}

/// Creates a fresh `Windows.UI.Xaml.Media.AcrylicBrush` via `IVisualTreeService3::CreateInstance`
/// (composable XAML class; `RoActivateInstance` returns `E_NOTIMPL` inside XAML Islands), then
/// configures all properties directly via WinRT COM interfaces (zero `GetPropertyValuesChain` calls).
#[allow(clippy::too_many_arguments)]
pub fn create_acrylic_brush_fast(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    background_source: &str,
    tint_color: &str,
    tint_opacity: f64,
    tint_luminosity_opacity: Option<f64>,
    fallback_color: &str,
    opacity: Option<f64>,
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
        return Err(format!(
            "CreateInstance(AcrylicBrush) hr=0x{:08X}",
            hr.0 as u32
        ));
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
        opacity,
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
    let hr =
        unsafe { (diag.vtbl().GetIInspectableFromHandle)(diag.as_raw(), val_handle, &raw mut raw) };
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
    let Ok(sb) =
        (unsafe { query_interface::<ISolidColorBrushVtbl>(brush.as_raw(), &IID_ISOLIDCOLORBRUSH) })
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
    opacity: Option<f64>,
) -> bool {
    let Some(tc) = WinRtColor::parse_hex(tint_color) else {
        return false;
    };
    let Some(fc) = WinRtColor::parse_hex(fallback_color) else {
        return false;
    };
    let src_val = if background_source.eq_ignore_ascii_case("Backdrop") {
        1
    } else {
        0
    };
    let clamped_tint_op = tint_opacity.clamp(0.0, 1.0);
    let clamped_brush_op = opacity.unwrap_or(1.0).clamp(0.0, 1.0);

    // SAFETY: Standard COM `QueryInterface` for `IAcrylicBrush`.
    let Ok(ab) =
        (unsafe { query_interface::<IAcrylicBrushVtbl>(brush.as_raw(), &IID_IACRYLICBRUSH) })
    else {
        return false;
    };
    // Avoid calling `put_BackgroundSource` when already set — it tears down & rebuilds DWM HostBackdrop!
    let mut cur_src = -1i32;
    let src_ok = if unsafe { (ab.vtbl().get_BackgroundSource)(ab.as_raw(), &raw mut cur_src) }
        .is_ok()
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
        && unsafe { (ab.vtbl().put_TintOpacity)(ab.as_raw(), clamped_tint_op) }.is_ok();
    if !ok {
        return false;
    }

    // SAFETY: Standard COM `QueryInterface` for `IXamlCompositionBrushBase`.
    if let Ok(base) = unsafe {
        query_interface::<IXamlCompositionBrushBaseVtbl>(
            brush.as_raw(),
            &IID_IXAMLCOMPOSITIONBRUSHBASE,
        )
    } {
        // SAFETY: Calls verified `IXamlCompositionBrushBase::put_FallbackColor` (slot 7).
        let _ = unsafe { (base.vtbl().put_FallbackColor)(base.as_raw(), fc) };
    }

    // SAFETY: Standard COM `QueryInterface` for `IAcrylicBrush2`.
    if let Ok(ab2) =
        unsafe { query_interface::<IAcrylicBrush2Vtbl>(brush.as_raw(), &IID_IACRYLICBRUSH2) }
    {
        if let Some(lum) = tint_luminosity_opacity {
            if let Ok(boxed_lum) = PropertyValue::CreateDouble(lum.clamp(0.0, 1.0))
                && let Ok(lum_ref) = boxed_lum.cast::<IReference<f64>>()
            {
                // SAFETY: Passes properly QI'd `IReference<double>*` to `put_TintLuminosityOpacity` (slot 7).
                let _ = unsafe {
                    (ab2.vtbl().put_TintLuminosityOpacity)(ab2.as_raw(), lum_ref.as_raw())
                };
            }
        } else {
            // SAFETY: Clears nullable `TintLuminosityOpacity` (`IReference<double>* = null`).
            let _ = unsafe {
                (ab2.vtbl().put_TintLuminosityOpacity)(ab2.as_raw(), std::ptr::null_mut())
            };
        }
    }

    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.Media.IBrush`.
    if let Ok(br) = unsafe { query_interface::<IBrushVtbl>(brush.as_raw(), &IID_IBRUSH) } {
        // SAFETY: Calls verified `IBrush::put_Opacity` (slot 7) so transparency updates in BOTH
        // live HostBackdrop AND unfocused FallbackColor states without fading child text/icons.
        let _ = unsafe { (br.vtbl().put_Opacity)(br.as_raw(), clamped_brush_op) };
    }
    true
}

fn mutate_linear_gradient_brush(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    brush: &ComPtr<IUnknownVtbl>,
    start_point: [f64; 2],
    end_point: [f64; 2],
    stops: &[GradientStopSpec],
    opacity: Option<f64>,
) -> bool {
    if stops.is_empty() {
        return false;
    }
    // SAFETY: Standard COM `QueryInterface` for `ILinearGradientBrush` & `IGradientBrush`.
    let Ok(lgb) = (unsafe {
        query_interface::<ILinearGradientBrushVtbl>(brush.as_raw(), &IID_ILINEARGRADIENTBRUSH)
    }) else {
        return false;
    };
    let Ok(gb) =
        (unsafe { query_interface::<IGradientBrushVtbl>(brush.as_raw(), &IID_IGRADIENTBRUSH) })
    else {
        return false;
    };
    let sp = WinRtPoint {
        X: start_point[0] as f32,
        Y: start_point[1] as f32,
    };
    let ep = WinRtPoint {
        X: end_point[0] as f32,
        Y: end_point[1] as f32,
    };
    // SAFETY: Calls verified `ILinearGradientBrush::put_StartPoint` (slot 7) & `put_EndPoint` (slot 9).
    if !unsafe { (lgb.vtbl().put_StartPoint)(lgb.as_raw(), sp) }.is_ok()
        || !unsafe { (lgb.vtbl().put_EndPoint)(lgb.as_raw(), ep) }.is_ok()
    {
        return false;
    }
    let mut raw_vec: *mut c_void = std::ptr::null_mut();
    // SAFETY: Calls verified `IGradientBrush::get_GradientStops` (slot 12).
    if !unsafe { (gb.vtbl().get_GradientStops)(gb.as_raw(), &raw mut raw_vec) }.is_ok()
        || raw_vec.is_null()
    {
        return false;
    }
    // SAFETY: Adopts AddRef'd `IVector<GradientStop>` COM pointer.
    let Some(vec_com) = (unsafe { ComPtr::<IVectorGradientStopVtbl>::from_raw(raw_vec) }) else {
        return false;
    };
    // SAFETY: Clears existing gradient stops before repopulating.
    if !unsafe { (vec_com.vtbl().Clear)(vec_com.as_raw()) }.is_ok() {
        return false;
    }

    let stop_ty = BSTR::from("Windows.UI.Xaml.Media.GradientStop");
    for stop in stops {
        let Some(col) = WinRtColor::parse_hex(&stop.color) else {
            return false;
        };
        let mut stop_h: InstanceHandle = 0;
        // SAFETY: Creates a `Windows.UI.Xaml.Media.GradientStop` instance on UI thread.
        let hr = unsafe {
            (vts.vtbl().CreateInstance)(
                vts.as_raw(),
                stop_ty.as_ptr().cast_mut(),
                std::ptr::null_mut(),
                &raw mut stop_h,
            )
        };
        if !hr.is_ok() || stop_h == 0 {
            return false;
        }
        let Some(stop_unk) = pin_inspectable_handle(diag, stop_h) else {
            return false;
        };
        // SAFETY: Standard COM `QueryInterface` for `IGradientStop`.
        let Ok(gs) = (unsafe {
            query_interface::<IGradientStopVtbl>(stop_unk.as_raw(), &IID_IGRADIENTSTOP)
        }) else {
            return false;
        };
        // SAFETY: Sets verified `IGradientStop::put_Color` (slot 7) and `put_Offset` (slot 9).
        if !unsafe { (gs.vtbl().put_Color)(gs.as_raw(), col) }.is_ok()
            || !unsafe { (gs.vtbl().put_Offset)(gs.as_raw(), stop.offset.clamp(0.0, 1.0)) }.is_ok()
        {
            return false;
        }
        // SAFETY: Appends configured `IGradientStop*` into `GradientStops` collection.
        if !unsafe { (vec_com.vtbl().Append)(vec_com.as_raw(), gs.as_raw()) }.is_ok() {
            return false;
        }
    }

    if let Ok(br) = unsafe { query_interface::<IBrushVtbl>(brush.as_raw(), &IID_IBRUSH) } {
        let op = opacity.unwrap_or(1.0).clamp(0.0, 1.0);
        // SAFETY: Sets verified `IBrush::put_Opacity` (slot 7).
        let _ = unsafe { (br.vtbl().put_Opacity)(br.as_raw(), op) };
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

/// Appends low-level COM diagnostics (`BackgroundSource`, `AlwaysUseFallback`, and active
/// `CompositionBrush` runtime class) when `handle` is an `AcrylicBrush` / `XamlCompositionBrushBase`.
pub fn probe_acrylic_diagnostics(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    props: &mut Vec<PropertyInfoDto>,
) {
    let Some(unk) = pin_inspectable_handle(diag, handle) else {
        return;
    };
    let push_diag = |props: &mut Vec<PropertyInfoDto>, name: &str, val: String| {
        props.push(PropertyInfoDto {
            index: 9999,
            property_name: name.to_owned(),
            declaring_type: "DeskrDiag".to_owned(),
            value_type: "String".to_owned(),
            value: val,
            base_source: 4,
            overridden: false,
        });
    };
    // SAFETY: Queries `IAcrylicBrush` directly on the XAML UI thread.
    if let Ok(ab) =
        unsafe { query_interface::<IAcrylicBrushVtbl>(unk.as_raw(), &IID_IACRYLICBRUSH) }
    {
        let mut src = -1i32;
        let mut fb = 255u8;
        // SAFETY: Calls verified `get_BackgroundSource` (slot 6) & `get_AlwaysUseFallback` (slot 14).
        let _ = unsafe { (ab.vtbl().get_BackgroundSource)(ab.as_raw(), &raw mut src) };
        let _ = unsafe { (ab.vtbl().get_AlwaysUseFallback)(ab.as_raw(), &raw mut fb) };
        push_diag(props, "Diag_BackgroundSource", format!("{src}"));
        push_diag(props, "Diag_AlwaysUseFallback", format!("{fb}"));
    }
    // SAFETY: Queries `IXamlCompositionBrushBaseProtected` directly on the XAML UI thread.
    if let Ok(prot) = unsafe {
        query_interface::<IXamlCompositionBrushBaseProtectedVtbl>(
            unk.as_raw(),
            &IID_IXAMLCOMPOSITIONBRUSHBASEPROTECTED,
        )
    } {
        let mut raw_cb: *mut c_void = std::ptr::null_mut();
        // SAFETY: Calls verified `get_CompositionBrush` (slot 6).
        let hr = unsafe { (prot.vtbl().get_CompositionBrush)(prot.as_raw(), &raw mut raw_cb) };
        if hr.is_ok() && !raw_cb.is_null() {
            // SAFETY: Adopts returned AddRef'd `IInspectable*` (`CompositionBrush`).
            let cb_insp = unsafe { IInspectable::from_raw(raw_cb) };
            let cls = cb_insp
                .GetRuntimeClassName()
                .map(|s| s.to_string())
                .unwrap_or_else(|e| format!("<err {e}>"));
            push_diag(props, "Diag_CompositionBrush", cls);
        } else {
            push_diag(
                props,
                "Diag_CompositionBrush",
                format!("null (hr=0x{:08X})", hr.0 as u32),
            );
        }
    }
}
