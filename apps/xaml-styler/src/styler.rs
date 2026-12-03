//! Live XAML Visual Tree index, selector matcher, IInspectable-pinned original-value snapshot cache,
//! and 100% lossless instant revert (zero Explorer restart required).

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::SetEvent;
use windows::Win32::System::WinRT::RoActivateInstance;
use windows::core::{HRESULT, HSTRING};

use crate::protocol::{
    ElementSelector, PropertyInfoDto, PropertyValueSpec, VisualNodeDto, XamlStyleRule,
};
use crate::xaml_om::{
    BaseValueSource, ComPtr, IUnknownVtbl, IVisualTreeService3Vtbl, IXamlDiagnosticsVtbl,
    InstanceHandle, OwnedBstr, PropertyChainSource, PropertyChainValue, bstr_to_string,
    free_property_chain, to_wide,
};

/// Cached pre-mutation property state for 100% lossless instant revert without restarting Explorer.
enum OriginalPropValue {
    /// Property originally had a local WinRT object/boxed value pinned by strong COM ref.
    /// On revert, re-registered via `IXamlDiagnostics::RegisterInstance` and restored via `SetProperty`.
    LocalInspectable(ComPtr<IUnknownVtbl>),
    /// Fallback for local value types serialized as `(value_type, value_str)`.
    LocalValueString { value_type: String, value: String },
    /// Property originally came from a Style / ThemeResource / Template; restore via `ClearProperty`.
    ClearLocalOverride,
}

/// Thread-safe visual tree snapshot + mutation state owned by one attached TAP session.
#[derive(Default)]
pub struct StylerState {
    pub nodes: HashMap<InstanceHandle, VisualNodeDto>,
    originals: HashMap<(InstanceHandle, u32), OriginalPropValue>,
    applied_handles: HashMap<(InstanceHandle, u32), InstanceHandle>,
    pub active_preset: Option<String>,
    pub active_rules: Vec<XamlStyleRule>,
    pub dirty_new_handles: Vec<InstanceHandle>,
}

/// Shared mutex-guarded state accessed by `OnVisualTreeChange` (fast non-blocking insert/remove)
/// and the UI-thread dispatched command handlers.
pub struct SharedStyler {
    pub inner: Mutex<StylerState>,
    /// Optional Win32 auto-reset Event signaled by `OnVisualTreeChange` when new nodes need styling.
    wake_event_raw: AtomicUsize,
}

impl Default for SharedStyler {
    fn default() -> Self {
        Self {
            inner: Mutex::new(StylerState::default()),
            wake_event_raw: AtomicUsize::new(0),
        }
    }
}

impl SharedStyler {
    /// Registers or clears the Win32 auto-reset event woken on visual-tree additions (zero polling).
    pub fn set_wake_event(&self, raw: usize) {
        self.wake_event_raw.store(raw, Ordering::Release);
    }

    /// Signals the worker event to wake immediately on `SetSite(null)` shutdown.
    pub fn wake_for_shutdown(&self) {
        self.signal_wake();
    }

    fn signal_wake(&self) {
        let raw = self.wake_event_raw.load(Ordering::Acquire);
        if raw != 0 {
            // SAFETY: Valid Win32 event handle owned by pipe worker while registered.
            let _ = unsafe { SetEvent(HANDLE(raw as *mut c_void)) };
        }
    }

    /// Fast, non-blocking callback handler invoked on `IVisualTreeServiceCallback::OnVisualTreeChange`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_mutation(
        &self,
        parent: InstanceHandle,
        handle: InstanceHandle,
        child_index: u32,
        type_name: String,
        name: String,
        num_children: u32,
        is_add: bool,
    ) {
        let mut should_wake = false;
        if let Ok(mut st) = self.inner.lock() {
            if is_add {
                st.nodes.insert(
                    handle,
                    VisualNodeDto {
                        handle,
                        parent,
                        child_index,
                        type_name,
                        name,
                        num_children,
                    },
                );
                if !st.active_rules.is_empty() {
                    st.dirty_new_handles.push(handle);
                    should_wake = true;
                }
            } else {
                st.nodes.remove(&handle);
                st.originals.retain(|&(h, _), _| h != handle);
                st.applied_handles.retain(|&(h, _), _| h != handle);
            }
        }
        if should_wake {
            self.signal_wake();
        }
    }

    pub fn counts(&self) -> (usize, usize) {
        self.inner
            .lock()
            .map(|st| (st.nodes.len(), st.originals.len()))
            .unwrap_or((0, 0))
    }

    pub fn dump_nodes(&self) -> Vec<VisualNodeDto> {
        let Ok(st) = self.inner.lock() else {
            return Vec::new();
        };
        let mut nodes: Vec<VisualNodeDto> = st.nodes.values().cloned().collect();
        nodes.sort_by_key(|n| (n.parent, n.child_index, n.handle));
        nodes
    }

    /// Inspects all properties on a live element via `IVisualTreeService::GetPropertyValuesChain`.
    pub fn inspect_element(
        &self,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
    ) -> Result<Vec<PropertyInfoDto>, String> {
        let mut src_count = 0u32;
        let mut src_ptr: *mut PropertyChainSource = std::ptr::null_mut();
        let mut val_count = 0u32;
        let mut val_ptr: *mut PropertyChainValue = std::ptr::null_mut();

        // SAFETY: Valid `IVisualTreeService3` COM pointer and out-parameter pointers (called on XAML UI thread).
        let hr = unsafe {
            (vts.vtbl().GetPropertyValuesChain)(
                vts.as_raw(),
                handle,
                &raw mut src_count,
                &raw mut src_ptr,
                &raw mut val_count,
                &raw mut val_ptr,
            )
        };
        if !hr.is_ok() {
            // SAFETY: Free any partial allocations defensively if non-null.
            unsafe { free_property_chain(src_ptr, src_count, val_ptr, val_count) };
            return Err(format!("GetPropertyValuesChain failed: 0x{:08X}", hr.0 as u32));
        }

        let mut out = Vec::with_capacity(val_count as usize);
        if !val_ptr.is_null() && val_count > 0 {
            // SAFETY: COM allocated `src_count` sources.
            let sources = if !src_ptr.is_null() && src_count > 0 {
                unsafe { std::slice::from_raw_parts(src_ptr, src_count as usize) }
            } else {
                &[]
            };
            // SAFETY: COM allocated `val_count` values.
            let values = unsafe { std::slice::from_raw_parts(val_ptr, val_count as usize) };
            for v in values {
                let base_source = sources
                    .get(v.PropertyChainIndex as usize)
                    .map(|s| s.Source)
                    .unwrap_or(0);
                // SAFETY: Valid COM-allocated BSTR fields inside `PropertyChainValue`.
                out.push(PropertyInfoDto {
                    index: v.Index,
                    property_name: unsafe { bstr_to_string(v.PropertyName) },
                    declaring_type: unsafe { bstr_to_string(v.DeclaringType) },
                    value_type: unsafe { bstr_to_string(v.ValueType) },
                    value: unsafe { bstr_to_string(v.Value) },
                    base_source,
                    overridden: v.Overridden.as_bool(),
                });
            }
        }
        // SAFETY: Releases all BSTRs and both CoTaskMem arrays cleanly.
        unsafe { free_property_chain(src_ptr, src_count, val_ptr, val_count) };
        Ok(out)
    }

    /// Reverts any prior rules, stores the new rule set, and applies all matching rules safely.
    pub fn apply_rules(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        preset_id: String,
        rules: Vec<XamlStyleRule>,
    ) -> (usize, usize, Vec<String>) {
        let (_, mut warnings) = self.revert_all(diag, vts);

        let snapshot_nodes: HashMap<InstanceHandle, VisualNodeDto> = match self.inner.lock() {
            Ok(mut st) => {
                st.active_preset = Some(preset_id);
                st.active_rules = rules.clone();
                st.dirty_new_handles.clear();
                st.nodes.clone()
            }
            Err(_) => return (0, 0, vec!["styler mutex poisoned".to_owned()]),
        };

        let mut matched_elements = 0usize;
        let mut applied_mutations = 0usize;

        for rule in &rules {
            let matches: Vec<InstanceHandle> = snapshot_nodes
                .values()
                .filter(|node| selector_matches(&rule.selector, node, &snapshot_nodes))
                .map(|node| node.handle)
                .collect();

            if matches.is_empty() {
                warnings.push(format!(
                    "rule '{}' matched 0 elements (gracefully skipped)",
                    rule.id
                ));
                continue;
            }
            matched_elements += matches.len();
            for handle in matches {
                match self.apply_single_rule(diag, vts, handle, rule, &mut warnings) {
                    Ok(()) => applied_mutations += 1,
                    Err(msg) => warnings.push(format!("rule '{}' on 0x{handle:x}: {msg}", rule.id)),
                }
            }
        }

        (matched_elements, applied_mutations, warnings)
    }

    /// Applies active rules to newly added XAML elements (e.g. secondary taskbar or reopened Start).
    pub fn apply_pending_new_nodes(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
    ) {
        let (pending, rules, snapshot_nodes) = {
            let Ok(mut st) = self.inner.lock() else {
                return;
            };
            if st.dirty_new_handles.is_empty() || st.active_rules.is_empty() {
                return;
            }
            let pending = std::mem::take(&mut st.dirty_new_handles);
            (pending, st.active_rules.clone(), st.nodes.clone())
        };
        let mut warnings = Vec::new();
        for handle in pending {
            let Some(node) = snapshot_nodes.get(&handle) else {
                continue;
            };
            for rule in &rules {
                if selector_matches(&rule.selector, node, &snapshot_nodes) {
                    let _ = self.apply_single_rule(diag, vts, handle, rule, &mut warnings);
                }
            }
        }
    }

    /// Re-applies active rules to any matching elements whose properties were overwritten by
    /// `Taskbar.View.dll` (e.g., on maximize/restore or system theme changes), preserving `originals`.
    pub fn reapply_active(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
    ) -> (String, usize, usize, Vec<String>) {
        let (preset_id, rules, snapshot_nodes, applied_snap) = match self.inner.lock() {
            Ok(st) => (
                st.active_preset.clone().unwrap_or_default(),
                st.active_rules.clone(),
                st.nodes.clone(),
                st.applied_handles.clone(),
            ),
            Err(_) => return (String::new(), 0, 0, vec!["styler mutex poisoned".to_owned()]),
        };
        if rules.is_empty() {
            return (preset_id, 0, 0, Vec::new());
        }
        let mut matched = 0usize;
        let mut reapplied = 0usize;
        let mut warnings = Vec::new();
        for rule in &rules {
            for node in snapshot_nodes.values() {
                if !selector_matches(&rule.selector, node, &snapshot_nodes) {
                    continue;
                }
                matched += 1;
                let is_brush = matches!(
                    rule.value,
                    PropertyValueSpec::SolidColorBrush { .. } | PropertyValueSpec::AcrylicBrush { .. }
                );
                let needs_reapply = match self.resolve_property_info(vts, node.handle, &rule.property) {
                    Some(info) => match applied_snap.get(&(node.handle, info.index)) {
                        Some(&expected_val) if is_brush => {
                            let mut cur_val: InstanceHandle = 0;
                            // SAFETY: Queries current live brush handle on XAML UI thread.
                            let hr = unsafe {
                                (vts.vtbl().GetProperty)(
                                    vts.as_raw(),
                                    node.handle,
                                    info.index,
                                    &raw mut cur_val,
                                )
                            };
                            !hr.is_ok() || cur_val != expected_val
                        }
                        Some(_) => false,
                        None => true,
                    },
                    None => false,
                };
                if needs_reapply {
                    match self.apply_single_rule(diag, vts, node.handle, rule, &mut warnings) {
                        Ok(()) => reapplied += 1,
                        Err(e) => warnings.push(format!("reapply '{}' on 0x{:x}: {e}", rule.id, node.handle)),
                    }
                }
            }
        }
        (preset_id, matched, reapplied, warnings)
    }

    /// Restores EVERY cached original XAML property instantaneously without restarting Explorer.
    pub fn revert_all(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
    ) -> (usize, Vec<String>) {
        let entries: Vec<((InstanceHandle, u32), OriginalPropValue)> = match self.inner.lock() {
            Ok(mut st) => {
                st.active_preset = None;
                st.active_rules.clear();
                st.dirty_new_handles.clear();
                st.applied_handles.clear();
                st.originals.drain().collect()
            }
            Err(_) => return (0, vec!["styler mutex poisoned".to_owned()]),
        };

        let mut restored = 0usize;
        let mut warnings = Vec::new();

        for ((handle, prop_idx), orig) in entries {
            let res: Result<(), String> = match orig {
                OriginalPropValue::LocalInspectable(insp) => {
                    match register_or_get_handle(diag, insp.as_raw()) {
                        Ok(live_val) => {
                            // SAFETY: Restores the exact original pinned WinRT object onto `prop_idx`.
                            let hr = unsafe {
                                (vts.vtbl().SetProperty)(vts.as_raw(), handle, live_val, prop_idx)
                            };
                            if hr.is_ok() {
                                Ok(())
                            } else {
                                Err(format!("SetProperty hr=0x{:08X}", hr.0 as u32))
                            }
                        }
                        Err(e) => Err(e),
                    }
                }
                OriginalPropValue::LocalValueString { value_type, value } => {
                    match create_instance(vts, &value_type, Some(&value)) {
                        Ok(val_h) => {
                            // SAFETY: Restores original parsed value type onto `prop_idx`.
                            let hr = unsafe {
                                (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_h, prop_idx)
                            };
                            if hr.is_ok() {
                                Ok(())
                            } else {
                                Err(format!("SetProperty(val) hr=0x{:08X}", hr.0 as u32))
                            }
                        }
                        Err(hr) => Err(format!(
                            "CreateInstance({value_type}, {value}) hr=0x{:08X}",
                            hr.0 as u32
                        )),
                    }
                }
                OriginalPropValue::ClearLocalOverride => {
                    // SAFETY: Clears local override so native Style/ThemeResource takes effect immediately.
                    let hr = unsafe { (vts.vtbl().ClearProperty)(vts.as_raw(), handle, prop_idx) };
                    if hr.is_ok() {
                        Ok(())
                    } else {
                        Err(format!("ClearProperty hr=0x{:08X}", hr.0 as u32))
                    }
                }
            };
            match res {
                Ok(()) => restored += 1,
                Err(msg) => warnings.push(format!("revert handle=0x{handle:x} prop={prop_idx}: {msg}")),
            }
        }
        (restored, warnings)
    }

    fn apply_single_rule(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        rule: &XamlStyleRule,
        warnings: &mut Vec<String>,
    ) -> Result<(), String> {
        let prop_info = self
            .resolve_property_info(vts, handle, &rule.property)
            .ok_or_else(|| format!("property '{}' not found on element", rule.property))?;
        let prop_idx = prop_info.index;

        // Snapshot original property state ONCE before our first mutation on `(handle, prop_idx)`.
        let already_cached = self
            .inner
            .lock()
            .map(|st| st.originals.contains_key(&(handle, prop_idx)))
            .unwrap_or(true);

        if !already_cached {
            let orig = capture_original_property(diag, vts, handle, &prop_info);
            if let Ok(mut st) = self.inner.lock() {
                st.originals.entry((handle, prop_idx)).or_insert(orig);
            }
        }

        match &rule.value {
            PropertyValueSpec::Clear => {
                // SAFETY: Clears property override on live element handle.
                let hr = unsafe { (vts.vtbl().ClearProperty)(vts.as_raw(), handle, prop_idx) };
                if hr.is_ok() {
                    Ok(())
                } else {
                    Err(format!("ClearProperty hr=0x{:08X}", hr.0 as u32))
                }
            }
            spec => {
                let val_handle = self.create_value_handle(diag, vts, spec, warnings)?;
                // SAFETY: Applies newly constructed XAML value handle to `prop_idx`.
                let hr = unsafe { (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_handle, prop_idx) };
                if hr.is_ok() {
                    if let Ok(mut st) = self.inner.lock() {
                        st.applied_handles.insert((handle, prop_idx), val_handle);
                    }
                    Ok(())
                } else {
                    Err(format!("SetProperty({}) hr=0x{:08X}", rule.property, hr.0 as u32))
                }
            }
        }
    }

    fn resolve_property_info(
        &self,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        prop_name: &str,
    ) -> Option<PropertyInfoDto> {
        if let Ok(props) = self.inspect_element(vts, handle)
            && let Some(p) = props
                .into_iter()
                .find(|p| !p.overridden && p.property_name == prop_name)
        {
            return Some(p);
        }
        get_property_index(vts, handle, prop_name)
            .ok()
            .map(|index| PropertyInfoDto {
                index,
                property_name: prop_name.to_owned(),
                declaring_type: String::new(),
                value_type: String::new(),
                value: String::new(),
                base_source: BaseValueSource::Default as i32,
                overridden: false,
            })
    }

    fn set_sub_property(
        &self,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        owner: InstanceHandle,
        prop_name: &str,
        val_type: &str,
        val_str: &str,
        warnings: &mut Vec<String>,
    ) {
        let Some(info) = self.resolve_property_info(vts, owner, prop_name) else {
            warnings.push(format!("subprop '{prop_name}' not found on created object"));
            return;
        };
        let val = match create_instance(vts, val_type, Some(val_str)) {
            Ok(h) => h,
            Err(hr) => {
                warnings.push(format!(
                    "subprop CreateInstance({val_type}, {val_str}) hr=0x{:08X}",
                    hr.0 as u32
                ));
                return;
            }
        };
        // SAFETY: Valid `owner`, `val`, and `info.index` handles obtained from `vts`.
        let hr = unsafe { (vts.vtbl().SetProperty)(vts.as_raw(), owner, val, info.index) };
        if !hr.is_ok() {
            warnings.push(format!(
                "subprop SetProperty({prop_name}) hr=0x{:08X}",
                hr.0 as u32
            ));
        }
    }

    fn create_value_handle(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        spec: &PropertyValueSpec,
        warnings: &mut Vec<String>,
    ) -> Result<InstanceHandle, String> {
        match spec {
            PropertyValueSpec::SolidColorBrush { color } => {
                create_instance(vts, "Windows.UI.Xaml.Media.SolidColorBrush", Some(color)).map_err(
                    |hr| {
                        format!(
                            "CreateInstance(SolidColorBrush, {color}) hr=0x{:08X}",
                            hr.0 as u32
                        )
                    },
                )
            }
            PropertyValueSpec::AcrylicBrush {
                background_source,
                tint_color,
                tint_opacity,
                tint_luminosity_opacity,
                fallback_color,
            } => {
                let brush = create_default_object(
                    diag,
                    vts,
                    "Windows.UI.Xaml.Media.AcrylicBrush",
                )?;
                self.set_sub_property(
                    vts,
                    brush,
                    "BackgroundSource",
                    "Windows.UI.Xaml.Media.AcrylicBackgroundSource",
                    background_source,
                    warnings,
                );
                self.set_sub_property(
                    vts,
                    brush,
                    "TintColor",
                    "Windows.UI.Color",
                    tint_color,
                    warnings,
                );
                self.set_sub_property(
                    vts,
                    brush,
                    "TintOpacity",
                    "Windows.Foundation.Double",
                    &format!("{tint_opacity:.3}"),
                    warnings,
                );
                if let Some(lum) = tint_luminosity_opacity {
                    self.set_sub_property(
                        vts,
                        brush,
                        "TintLuminosityOpacity",
                        "Windows.Foundation.Double",
                        &format!("{lum:.3}"),
                        warnings,
                    );
                }
                self.set_sub_property(
                    vts,
                    brush,
                    "FallbackColor",
                    "Windows.UI.Color",
                    fallback_color,
                    warnings,
                );
                Ok(brush)
            }
            PropertyValueSpec::CornerRadius { value } => {
                create_instance(vts, "Windows.UI.Xaml.CornerRadius", Some(value)).map_err(|hr| {
                    format!(
                        "CreateInstance(CornerRadius, {value}) hr=0x{:08X}",
                        hr.0 as u32
                    )
                })
            }
            PropertyValueSpec::Thickness { value } => {
                create_instance(vts, "Windows.UI.Xaml.Thickness", Some(value)).map_err(|hr| {
                    format!("CreateInstance(Thickness, {value}) hr=0x{:08X}", hr.0 as u32)
                })
            }
            PropertyValueSpec::Visibility { value } => {
                create_instance(vts, "Windows.UI.Xaml.Visibility", Some(value)).map_err(|hr| {
                    format!(
                        "CreateInstance(Visibility, {value}) hr=0x{:08X}",
                        hr.0 as u32
                    )
                })
            }
            PropertyValueSpec::Double { value } => {
                create_instance(vts, "Windows.Foundation.Double", Some(&format!("{value}")))
                    .map_err(|hr| format!("CreateInstance(Double, {value}) hr=0x{:08X}", hr.0 as u32))
            }
            PropertyValueSpec::Raw { type_name, value } => {
                let val_opt = (!value.is_empty()).then_some(value.as_str());
                create_instance(vts, type_name, val_opt).map_err(|hr| {
                    format!("CreateInstance({type_name}, {value}) hr=0x{:08X}", hr.0 as u32)
                })
            }
            PropertyValueSpec::Clear => Err("Clear handled directly".to_owned()),
        }
    }
}

fn capture_original_property(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    handle: InstanceHandle,
    prop_info: &PropertyInfoDto,
) -> OriginalPropValue {
    if prop_info.base_source == BaseValueSource::Local as i32 {
        let mut orig_val: InstanceHandle = 0;
        // SAFETY: Queries current local property value handle before mutation.
        let hr = unsafe {
            (vts.vtbl().GetProperty)(vts.as_raw(), handle, prop_info.index, &raw mut orig_val)
        };
        if hr.is_ok() && orig_val != 0 {
            let mut raw_insp: *mut c_void = std::ptr::null_mut();
            // SAFETY: Obtains strong `IInspectable` COM ref so XAML Diagnostics keeps the original object alive.
            let ihr = unsafe {
                (diag.vtbl().GetIInspectableFromHandle)(diag.as_raw(), orig_val, &raw mut raw_insp)
            };
            if ihr.is_ok()
                && let Some(pinned) = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_insp) }
            {
                return OriginalPropValue::LocalInspectable(pinned);
            }
        }
        if !prop_info.value_type.is_empty() && !prop_info.value.is_empty() {
            return OriginalPropValue::LocalValueString {
                value_type: prop_info.value_type.clone(),
                value: prop_info.value.clone(),
            };
        }
    }
    OriginalPropValue::ClearLocalOverride
}

fn register_or_get_handle(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    insp_raw: *mut c_void,
) -> Result<InstanceHandle, String> {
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

fn create_default_object(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    class_name: &str,
) -> Result<InstanceHandle, String> {
    if let Ok(h) = create_instance(vts, class_name, None) {
        return Ok(h);
    }
    // Fallback: WinRT `RoActivateInstance` + `IXamlDiagnostics::RegisterInstance` (works for AcrylicBrush!).
    let hs = HSTRING::from(class_name);
    // SAFETY: Activates documented WinRT runtime class on the XAML UI thread.
    let insp = unsafe { RoActivateInstance(&hs) }
        .map_err(|e| format!("RoActivateInstance({class_name}): {e}"))?;
    let raw = windows::core::Interface::as_raw(&insp);
    register_or_get_handle(diag, raw)
}

fn get_property_index(
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    handle: InstanceHandle,
    prop_name: &str,
) -> Result<u32, HRESULT> {
    let name_w = to_wide(prop_name);
    let mut prop_idx = 0u32;
    // SAFETY: `name_w` is NUL-terminated UTF-16 and `prop_idx` is a valid out-pointer.
    let hr = unsafe {
        (vts.vtbl().GetPropertyIndex)(vts.as_raw(), handle, name_w.as_ptr(), &raw mut prop_idx)
    };
    if hr.is_ok() { Ok(prop_idx) } else { Err(hr) }
}

fn create_instance(
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    type_name: &str,
    value: Option<&str>,
) -> Result<InstanceHandle, HRESULT> {
    let t_bstr = OwnedBstr::new(type_name);
    let v_bstr = value.map(OwnedBstr::new);
    let v_raw = v_bstr.as_ref().map_or(std::ptr::null_mut(), OwnedBstr::as_raw);
    let mut handle: InstanceHandle = 0;
    // SAFETY: `t_bstr` is valid and `v_raw` is either a valid BSTR or NULL (default constructor).
    let hr = unsafe {
        (vts.vtbl().CreateInstance)(vts.as_raw(), t_bstr.as_raw(), v_raw, &raw mut handle)
    };
    if hr.is_ok() && handle != 0 {
        Ok(handle)
    } else {
        Err(hr)
    }
}

fn type_matches(expected: &str, actual: &str) -> bool {
    actual == expected
        || actual
            .rsplit_once('.')
            .is_some_and(|(_, short)| short == expected)
}

fn selector_matches(
    sel: &ElementSelector,
    node: &VisualNodeDto,
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> bool {
    if let Some(ref t) = sel.type_name
        && !type_matches(t, &node.type_name)
    {
        return false;
    }
    if let Some(ref n) = sel.name
        && node.name != *n
    {
        return false;
    }
    if let Some(idx) = sel.child_index
        && node.child_index != idx
    {
        return false;
    }
    if sel.parent_type.is_some() || sel.parent_name.is_some() {
        let Some(parent) = all.get(&node.parent) else {
            return false;
        };
        if let Some(ref pt) = sel.parent_type
            && !type_matches(pt, &parent.type_name)
        {
            return false;
        }
        if let Some(ref pn) = sel.parent_name
            && parent.name != *pn
        {
            return false;
        }
    }
    if let Some(ref anc) = sel.ancestor {
        let mut cur = node.parent;
        let mut found = false;
        for _ in 0..64 {
            let Some(p) = all.get(&cur) else { break };
            if p.name == *anc || type_matches(anc, &p.type_name) {
                found = true;
                break;
            }
            if p.parent == 0 || p.parent == cur {
                break;
            }
            cur = p.parent;
        }
        if !found {
            return false;
        }
    }
    true
}
