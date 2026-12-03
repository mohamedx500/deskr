//! Live XAML Visual Tree index, strict flyout-safe selector matcher, first-touch lossless baseline
//! cache, dynamic WinRT `IUIElement10` pill measurement, and monotonic generation coalescing.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::SetEvent;
use windows::Win32::System::WinRT::RoActivateInstance;
use windows::core::{GUID, HRESULT, HSTRING};

use crate::layout_tracker::{DynamicLayoutTracker, EventSubKind};
use crate::protocol::{
    ElementSelector, PropertyInfoDto, PropertyValueSpec, VisualNodeDto, XamlStyleRule,
};
use crate::ui_dispatch::UiDispatcherSlot;
use crate::xaml_om::{
    BaseValueSource, ComPtr, IID_IFRAMEWORKELEMENT, IID_IGENERALTRANSFORM, IID_IUIELEMENT,
    IID_IUIELEMENT10, IFrameworkElementVtbl, IGeneralTransformVtbl, IUIElement10Vtbl,
    IUIElementVtbl, IUnknownVtbl, IVisualTreeService3Vtbl, IXamlDiagnosticsVtbl, InstanceHandle,
    OwnedBstr, PropertyChainSource, PropertyChainValue, WinRtPoint, WinRtThickness, WinRtVector2,
    WinRtVector3, bstr_to_string, free_property_chain, query_interface, to_wide,
};

/// Hard global flyout/thumbnail exclusion guard: style rules NEVER mutate elements inside hover
/// window-preview thumbnails, tooltips, popups, flyouts, or jump lists.
const GLOBAL_EXCLUDED_ANCESTORS: &[&str] = &[
    "TaskListThumbnailView",
    "TaskItemThumbnailView",
    "Thumbnail",
    "PopupRoot",
    "Popup",
    "ToolTip",
    "FlyoutPresenter",
    "MenuFlyoutPresenter",
    "JumpList",
];

/// Cached pre-mutation property state captured ONCE before mutation #1 for 100% lossless revert.
enum OriginalPropValue {
    /// Property originally had a local WinRT object pinned by strong COM ref.
    LocalInspectable(ComPtr<IUnknownVtbl>),
    /// Fallback for local value types serialized as `(value_type, value_str)`.
    LocalValueString { value_type: String, value: String },
    /// Property originally came from a Style / ThemeResource / Default; restore via `ClearProperty`.
    ClearLocalOverride { prop_name: String },
    /// Guard when `BackgroundFill.Fill` was already pre-polluted with alpha=0 before attach.
    NativeTaskbarFallback { is_light: bool },
}

/// Thread-safe visual tree snapshot + mutation state owned by one attached TAP session.
#[derive(Default)]
pub struct StylerState {
    pub nodes: HashMap<InstanceHandle, VisualNodeDto>,
    /// Permanent first-touch baseline map (`entry().or_insert(...)`, NEVER drained on preset switch).
    originals: HashMap<(InstanceHandle, u32), OriginalPropValue>,
    /// Properties actively styled by the current preset (maps `(handle, prop_idx) -> applied_val`).
    applied_handles: HashMap<(InstanceHandle, u32), InstanceHandle>,
    pub active_preset: Option<String>,
    pub active_rules: Vec<XamlStyleRule>,
    pub dirty_new_handles: Vec<InstanceHandle>,
    pub dynamic_pill_dirty: bool,
    /// Last applied `(left_x, width)` per dynamic pill `BackgroundFill` (`>= 1.0px` loop-breaker).
    last_pill_geom: HashMap<InstanceHandle, (f64, f64)>,
}

/// Shared mutex-guarded state accessed by `OnVisualTreeChange` and XAML UI-thread command handlers.
pub struct SharedStyler {
    pub inner: Mutex<StylerState>,
    /// Event-driven `SizeChanged` + `LayoutUpdated` tracker for auto-fitting floating pills.
    pub layout_tracker: DynamicLayoutTracker,
    /// Optional Win32 auto-reset Event signaled by `OnVisualTreeChange` when new nodes need styling.
    wake_event_raw: AtomicUsize,
    /// Monotonic command generation for latest-wins coalescing (`0` = unversioned probe command).
    latest_generation: AtomicU64,
}

impl Default for SharedStyler {
    fn default() -> Self {
        Self {
            inner: Mutex::new(StylerState::default()),
            layout_tracker: DynamicLayoutTracker::default(),
            wake_event_raw: AtomicUsize::new(0),
            latest_generation: AtomicU64::new(0),
        }
    }
}

impl SharedStyler {
    /// Registers or clears the Win32 auto-reset event woken on visual-tree changes (zero polling).
    pub fn set_wake_event(&self, raw: usize) {
        self.wake_event_raw.store(raw, Ordering::Release);
    }

    /// Signals the worker event to wake immediately on `SetSite(null)` shutdown.
    pub fn wake_for_shutdown(&self) {
        self.signal_wake();
    }

    /// Records the newest monotonic generation received on the pipe (latest-wins coalescing).
    pub fn advance_generation(&self, generation: u64) {
        if generation > 0 {
            self.latest_generation.fetch_max(generation, Ordering::AcqRel);
        }
    }

    /// Returns `true` when `generation` has already been superseded by a newer queued command.
    pub fn is_stale_generation(&self, generation: u64) -> bool {
        generation > 0 && generation < self.latest_generation.load(Ordering::Acquire)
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
            let has_dynamic_pill = st.active_rules.iter().any(|r| {
                matches!(r.value, PropertyValueSpec::CenterIconsPillMargin { .. })
            });
            if is_add {
                let is_repeater_related = has_dynamic_pill
                    && (name == "TaskbarFrameRepeater"
                        || st
                            .nodes
                            .get(&parent)
                            .is_some_and(|p| p.name == "TaskbarFrameRepeater"));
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
                    if is_repeater_related {
                        st.dynamic_pill_dirty = true;
                    }
                    should_wake = true;
                }
            } else {
                let was_repeater_related = has_dynamic_pill
                    && (st
                        .nodes
                        .get(&handle)
                        .is_some_and(|n| n.name == "TaskbarFrameRepeater")
                        || st
                            .nodes
                            .get(&parent)
                            .is_some_and(|p| p.name == "TaskbarFrameRepeater"));
                st.nodes.remove(&handle);
                st.originals.retain(|&(h, _), _| h != handle);
                st.applied_handles.retain(|&(h, _), _| h != handle);
                st.last_pill_geom.remove(&handle);
                if was_repeater_related {
                    st.dynamic_pill_dirty = true;
                    should_wake = true;
                }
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

    /// Atomically transitions to `rules` in ONE UI-thread pass while keeping `originals` intact
    /// (NEVER overwriting first-touch baselines across preset switches).
    pub fn apply_rules(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
        dispatcher: &Arc<UiDispatcherSlot>,
        generation: u64,
        preset_id: String,
        rules: Vec<XamlStyleRule>,
    ) -> (usize, usize, Vec<String>) {
        if self.is_stale_generation(generation) {
            return (0, 0, Vec::new());
        }

        let has_dynamic_pill = rules
            .iter()
            .any(|r| matches!(r.value, PropertyValueSpec::CenterIconsPillMargin { .. }));
        if !has_dynamic_pill {
            self.layout_tracker.unhook_all();
            dispatcher.cancel_settle_timer();
        }

        let (snapshot_nodes, prev_applied_keys) = match self.inner.lock() {
            Ok(mut st) => {
                st.active_preset = Some(preset_id);
                st.active_rules = rules.clone();
                st.dirty_new_handles.clear();
                st.dynamic_pill_dirty = false;
                st.last_pill_geom.clear();
                let prev_keys: HashSet<(InstanceHandle, u32)> =
                    st.applied_handles.keys().copied().collect();
                (st.nodes.clone(), prev_keys)
            }
            Err(_) => return (0, 0, vec!["styler mutex poisoned".to_owned()]),
        };

        let mut warnings = Vec::new();
        let mut matched_elements = 0usize;
        let mut applied_mutations = 0usize;
        let mut next_keys: HashSet<(InstanceHandle, u32)> = HashSet::new();

        // 1. Apply all new preset rules in-place (preserving untouched first-touch `originals`).
        for rule in &rules {
            if self.is_stale_generation(generation) {
                return (matched_elements, applied_mutations, warnings);
            }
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
                match self.apply_single_rule(
                    diag,
                    vts,
                    handle,
                    rule,
                    &snapshot_nodes,
                    true,
                    &mut warnings,
                ) {
                    Ok(prop_indices) => {
                        for prop_idx in prop_indices {
                            next_keys.insert((handle, prop_idx));
                        }
                        applied_mutations += 1;
                    }
                    Err(msg) => warnings.push(format!("rule '{}' on 0x{handle:x}: {msg}", rule.id)),
                }
            }
        }

        // 2. Revert ONLY obsolete properties from the previous preset that the new preset doesn't touch.
        let obsolete: Vec<(InstanceHandle, u32)> = prev_applied_keys
            .into_iter()
            .filter(|k| !next_keys.contains(k))
            .collect();
        if !obsolete.is_empty() {
            self.restore_specific_keys(diag, vts, &obsolete, false, &mut warnings);
        }

        self.refresh_taskbar_layout(diag, &snapshot_nodes);
        if has_dynamic_pill {
            self.sync_dynamic_layout_subscriptions(diag, vts, dispatcher, &rules, &snapshot_nodes);
            // Schedule one post-layout pass after `UpdateLayout` settles any changed margins/paddings.
            self.request_dynamic_pill_recalc(diag, vts, dispatcher);
        }
        (matched_elements, applied_mutations, warnings)
    }

    /// Applies active rules to newly added XAML elements and refreshes dynamic pill trackers/bounds.
    pub fn apply_pending_new_nodes(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
        dispatcher: &Arc<UiDispatcherSlot>,
    ) {
        let (pending, pill_dirty, rules, snapshot_nodes) = {
            let Ok(mut st) = self.inner.lock() else {
                return;
            };
            if (st.dirty_new_handles.is_empty() && !st.dynamic_pill_dirty)
                || st.active_rules.is_empty()
            {
                return;
            }
            let pending = std::mem::take(&mut st.dirty_new_handles);
            let pill_dirty = std::mem::take(&mut st.dynamic_pill_dirty);
            (pending, pill_dirty, st.active_rules.clone(), st.nodes.clone())
        };
        let mut warnings = Vec::new();
        for handle in pending {
            let Some(node) = snapshot_nodes.get(&handle) else {
                continue;
            };
            for rule in &rules {
                if selector_matches(&rule.selector, node, &snapshot_nodes) {
                    let _ = self.apply_single_rule(
                        diag,
                        vts,
                        handle,
                        rule,
                        &snapshot_nodes,
                        true,
                        &mut warnings,
                    );
                }
            }
        }
        if pill_dirty {
            self.sync_dynamic_layout_subscriptions(diag, vts, dispatcher, &rules, &snapshot_nodes);
            // Enqueue on DispatcherQueue so measurement runs AFTER XAML's measure/arrange pass finishes.
            self.request_dynamic_pill_recalc(diag, vts, dispatcher);
        }
    }

    /// Re-measures and updates all active dynamic floating pills when `(x, width)` shifted `>= 1.0px`.
    /// Returns `true` when at least one pill moved (so caller schedules ONE post-animation settle pass).
    pub fn recompute_dynamic_pills(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        from_settle_timer: bool,
    ) -> bool {
        if !from_settle_timer && !self.layout_tracker.begin_recalc_pass() {
            return false;
        }
        let (rules, snapshot_nodes, prev_geom) = match self.inner.lock() {
            Ok(st) => {
                if st.active_rules.is_empty() {
                    return false;
                }
                (st.active_rules.clone(), st.nodes.clone(), st.last_pill_geom.clone())
            }
            Err(_) => return false,
        };
        let mut warnings = Vec::new();
        for rule in &rules {
            if !matches!(rule.value, PropertyValueSpec::CenterIconsPillMargin { .. }) {
                continue;
            }
            for node in snapshot_nodes.values() {
                if selector_matches(&rule.selector, node, &snapshot_nodes) {
                    let _ = self.apply_single_rule(
                        diag,
                        vts,
                        node.handle,
                        rule,
                        &snapshot_nodes,
                        false,
                        &mut warnings,
                    );
                }
            }
        }
        self.inner
            .lock()
            .map(|st| st.last_pill_geom != prev_geom)
            .unwrap_or(false)
    }

    fn request_dynamic_pill_recalc(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
        dispatcher: &Arc<UiDispatcherSlot>,
    ) {
        let w_self = Arc::downgrade(self);
        let w_diag = Arc::downgrade(diag);
        let w_vts = Arc::downgrade(vts);
        let w_disp = Arc::downgrade(dispatcher);
        let disp = Arc::clone(dispatcher);
        self.layout_tracker.request_recalc(move || {
            disp.try_enqueue_ui(move || {
                if let (Some(s), Some(d), Some(v), Some(dp)) = (
                    w_self.upgrade(),
                    w_diag.upgrade(),
                    w_vts.upgrade(),
                    w_disp.upgrade(),
                ) && s.recompute_dynamic_pills(&d, &v, false)
                {
                    // Bounded one-shot post-animation settle after Windows 11 spring slides finish
                    // (0% idle CPU; stops immediately once geometry stabilizes within < 1.0px).
                    schedule_bounded_settle(&s, &d, &v, &dp, 220, 3);
                }
            })
        });
    }

    fn sync_dynamic_layout_subscriptions(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
        dispatcher: &Arc<UiDispatcherSlot>,
        rules: &[XamlStyleRule],
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) {
        let mut targets: Vec<(InstanceHandle, EventSubKind)> = Vec::new();
        for rule in rules {
            let PropertyValueSpec::CenterIconsPillMargin { container_name, .. } = &rule.value
            else {
                continue;
            };
            for node in snapshot_nodes.values() {
                if !selector_matches(&rule.selector, node, snapshot_nodes) {
                    continue;
                }
                let Some(frame_h) = find_ancestor_by_type(node.handle, "TaskbarFrame", snapshot_nodes)
                else {
                    continue;
                };
                if let Some(rep) = snapshot_nodes.values().find(|n| {
                    n.name == *container_name && has_ancestor_handle(n.handle, frame_h, snapshot_nodes)
                }) {
                    for kind in [EventSubKind::SizeChanged, EventSubKind::LayoutUpdated] {
                        if !targets.contains(&(rep.handle, kind)) {
                            targets.push((rep.handle, kind));
                        }
                    }
                }
                let root_h = find_root_grid_for_frame(frame_h, snapshot_nodes).unwrap_or(frame_h);
                if !targets.contains(&(root_h, EventSubKind::SizeChanged)) {
                    targets.push((root_h, EventSubKind::SizeChanged));
                }
            }
        }
        let w_self = Arc::downgrade(self);
        let w_diag = Arc::downgrade(diag);
        let w_vts = Arc::downgrade(vts);
        let w_disp = Arc::downgrade(dispatcher);
        let on_event: Arc<dyn Fn() + Send + Sync + 'static> = Arc::new(move || {
            if let (Some(s), Some(d), Some(v), Some(disp)) = (
                w_self.upgrade(),
                w_diag.upgrade(),
                w_vts.upgrade(),
                w_disp.upgrade(),
            ) {
                s.request_dynamic_pill_recalc(&d, &v, &disp);
            }
        });
        self.layout_tracker.sync_subscriptions(diag, &targets, on_event);
    }

    /// Re-applies active rules if `Taskbar.View.dll` overwrote a brush or dynamic pill geometry shifted.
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
                let is_dynamic_pill =
                    matches!(rule.value, PropertyValueSpec::CenterIconsPillMargin { .. });
                let needs_reapply = if is_dynamic_pill {
                    true
                } else {
                    match self.resolve_property_info(vts, node.handle, &rule.property) {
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
                    }
                };
                if needs_reapply {
                    match self.apply_single_rule(
                        diag,
                        vts,
                        node.handle,
                        rule,
                        &snapshot_nodes,
                        false,
                        &mut warnings,
                    ) {
                        Ok(_) => reapplied += 1,
                        Err(e) => warnings.push(format!(
                            "reapply '{}' on 0x{:x}: {e}",
                            rule.id, node.handle
                        )),
                    }
                }
            }
        }
        (preset_id, matched, reapplied, warnings)
    }

    /// Restores EVERY first-touch cached original XAML property instantaneously without restarting Explorer,
    /// unregisters all WinRT `SizeChanged`/`LayoutUpdated` event tokens, and triggers `UpdateLayout`.
    pub fn revert_all(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
    ) -> (usize, Vec<String>) {
        // Unhook EVERY dynamic WinRT event handler FIRST so zero callbacks fire during or after revert.
        self.layout_tracker.unhook_all();

        let (all_keys, snapshot_nodes) = match self.inner.lock() {
            Ok(mut st) => {
                st.active_preset = None;
                st.active_rules.clear();
                st.dirty_new_handles.clear();
                st.dynamic_pill_dirty = false;
                st.applied_handles.clear();
                st.last_pill_geom.clear();
                let keys: Vec<(InstanceHandle, u32)> = st.originals.keys().copied().collect();
                (keys, st.nodes.clone())
            }
            Err(_) => return (0, vec!["styler mutex poisoned".to_owned()]),
        };

        let mut warnings = Vec::new();
        let restored = self.restore_specific_keys(diag, vts, &all_keys, true, &mut warnings);
        self.refresh_taskbar_layout(diag, &snapshot_nodes);
        (restored, warnings)
    }

    fn restore_specific_keys(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        keys: &[(InstanceHandle, u32)],
        remove_from_originals: bool,
        warnings: &mut Vec<String>,
    ) -> usize {
        // Extract/clone original values without holding mutex across COM calls.
        let mut to_restore: Vec<((InstanceHandle, u32), OriginalPropValue)> = Vec::new();
        if let Ok(mut st) = self.inner.lock() {
            for &key in keys {
                st.applied_handles.remove(&key);
                if remove_from_originals {
                    if let Some(orig) = st.originals.remove(&key) {
                        to_restore.push((key, orig));
                    }
                } else if let Some(orig) = st.originals.get(&key) {
                    to_restore.push((key, clone_original_value(orig)));
                }
            }
        }

        let mut restored = 0usize;
        for ((handle, prop_idx), orig) in to_restore {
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
                OriginalPropValue::ClearLocalOverride { prop_name } => {
                    // SAFETY: Clears local override so native Style/ThemeResource takes effect immediately.
                    let hr = unsafe { (vts.vtbl().ClearProperty)(vts.as_raw(), handle, prop_idx) };
                    if hr.is_ok() || restore_framework_element_default(diag, handle, &prop_name) {
                        Ok(())
                    } else if let Some((ty, def_val)) = default_fallback_for_property(&prop_name)
                        && let Ok(val_h) = create_instance(vts, ty, Some(def_val))
                    {
                        // SAFETY: Fallback restores canonical XAML default when ClearProperty rejects.
                        let shr = unsafe {
                            (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_h, prop_idx)
                        };
                        if shr.is_ok() {
                            Ok(())
                        } else {
                            Err(format!(
                                "ClearProperty(0x{:08X}) + fallback SetProperty(0x{:08X})",
                                hr.0 as u32, shr.0 as u32
                            ))
                        }
                    } else {
                        Err(format!("ClearProperty({prop_name}) hr=0x{:08X}", hr.0 as u32))
                    }
                }
                OriginalPropValue::NativeTaskbarFallback { is_light } => {
                    let spec = native_taskbar_fallback_brush(is_light);
                    match self.create_value_handle(diag, vts, &spec, warnings) {
                        Ok(val_h) => {
                            // SAFETY: Restores native Windows 11 Acrylic fallback when baseline was pre-polluted.
                            let hr = unsafe {
                                (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_h, prop_idx)
                            };
                            if hr.is_ok() {
                                Ok(())
                            } else {
                                Err(format!("SetProperty(fallback) hr=0x{:08X}", hr.0 as u32))
                            }
                        }
                        Err(e) => Err(e),
                    }
                }
            };
            match res {
                Ok(()) => restored += 1,
                Err(msg) => warnings.push(format!("revert handle=0x{handle:x} prop={prop_idx}: {msg}")),
            }
        }
        restored
    }

    fn ensure_original_captured(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        prop_info: &PropertyInfoDto,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) {
        let already_cached = self
            .inner
            .lock()
            .map(|st| st.originals.contains_key(&(handle, prop_info.index)))
            .unwrap_or(true);
        if !already_cached {
            let node_name = snapshot_nodes
                .get(&handle)
                .map(|n| n.name.as_str())
                .unwrap_or("");
            let orig = self.capture_original_property(diag, vts, handle, node_name, prop_info);
            if let Ok(mut st) = self.inner.lock() {
                st.originals.entry((handle, prop_info.index)).or_insert(orig);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_single_rule(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        rule: &XamlStyleRule,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        force_dynamic: bool,
        warnings: &mut Vec<String>,
    ) -> Result<Vec<u32>, String> {
        if let PropertyValueSpec::CenterIconsPillMargin {
            container_name,
            exclude_child_type,
            pad_x,
            top,
            bottom,
            min_left,
            min_right,
        } = &rule.value
        {
            return self.apply_dynamic_pill_geometry(
                diag,
                vts,
                handle,
                snapshot_nodes,
                container_name,
                exclude_child_type,
                *pad_x,
                *top,
                *bottom,
                *min_left,
                *min_right,
                force_dynamic,
            );
        }

        let prop_info = self
            .resolve_property_info(vts, handle, &rule.property)
            .ok_or_else(|| format!("property '{}' not found on element", rule.property))?;
        let prop_idx = prop_info.index;

        // STRICT FIRST-TOUCH BASELINE CACHE: capture ONCE before mutation #1 (`entry().or_insert(...)`).
        self.ensure_original_captured(diag, vts, handle, &prop_info, snapshot_nodes);

        match &rule.value {
            PropertyValueSpec::Clear => {
                // SAFETY: Clears property override on live element handle.
                let hr = unsafe { (vts.vtbl().ClearProperty)(vts.as_raw(), handle, prop_idx) };
                if hr.is_ok() {
                    if let Ok(mut st) = self.inner.lock() {
                        st.applied_handles.insert((handle, prop_idx), 0);
                    }
                    Ok(vec![prop_idx])
                } else {
                    Err(format!("ClearProperty hr=0x{:08X}", hr.0 as u32))
                }
            }
            spec => {
                let val_handle = self.create_value_handle(diag, vts, spec, warnings)?;
                // SAFETY: Applies newly constructed XAML value handle to `prop_idx`.
                let hr = unsafe {
                    (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_handle, prop_idx)
                };
                if hr.is_ok() {
                    if let Ok(mut st) = self.inner.lock() {
                        st.applied_handles.insert((handle, prop_idx), val_handle);
                    }
                    Ok(vec![prop_idx])
                } else {
                    Err(format!("SetProperty({}) hr=0x{:08X}", rule.property, hr.0 as u32))
                }
            }
        }
    }

    /// Dynamically computes tight horizontal bounds `[min_x, max_x]` of visible center-strip items
    /// via `UIElement::TransformToVisual(RootGrid)` + `get_Visibility` + `get_ActualWidth`, clamps
    /// cleanly against the left Weather pill and right System Tray, and applies exact
    /// `HorizontalAlignment = Left`, `Width`, and `Margin` (skipping no-op deltas `< 1.0px`).
    #[allow(clippy::too_many_arguments)]
    fn apply_dynamic_pill_geometry(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        container_name: &str,
        exclude_child_type: &str,
        pad_x: f64,
        top: f64,
        bottom: f64,
        min_left: f64,
        min_right: f64,
        force: bool,
    ) -> Result<Vec<u32>, String> {
        let halign_info = self
            .resolve_property_info(vts, handle, "HorizontalAlignment")
            .ok_or_else(|| "HorizontalAlignment not found on dynamic pill target".to_owned())?;
        let width_info = self
            .resolve_property_info(vts, handle, "Width")
            .ok_or_else(|| "Width not found on dynamic pill target".to_owned())?;
        let margin_info = self
            .resolve_property_info(vts, handle, "Margin")
            .ok_or_else(|| "Margin not found on dynamic pill target".to_owned())?;

        // Capture untouched first-touch baselines for ALL 3 geometry properties before mutation #1.
        self.ensure_original_captured(diag, vts, handle, &halign_info, snapshot_nodes);
        self.ensure_original_captured(diag, vts, handle, &width_info, snapshot_nodes);
        self.ensure_original_captured(diag, vts, handle, &margin_info, snapshot_nodes);

        let keys = vec![halign_info.index, width_info.index, margin_info.index];
        let Some((pill_left, pill_width)) = self.compute_dynamic_pill_rect(
            diag,
            vts,
            handle,
            snapshot_nodes,
            container_name,
            exclude_child_type,
            pad_x,
            min_left,
            min_right,
        ) else {
            return Ok(keys);
        };

        // Infinite layout-loop guard: skip mutations whenever `(x, width)` changed by < 1.0px.
        if !force
            && let Ok(st) = self.inner.lock()
            && let Some(&(lx, lw)) = st.last_pill_geom.get(&handle)
            && (pill_left - lx).abs() < 1.0
            && (pill_width - lw).abs() < 1.0
        {
            return Ok(keys);
        }

        // 1. HorizontalAlignment = Left (0)
        let halign_h = match create_instance(vts, "Windows.UI.Xaml.HorizontalAlignment", Some("Left")) {
            Ok(vh) => {
                // SAFETY: Sets `HorizontalAlignment = Left` on live pill target handle.
                let hr = unsafe {
                    (vts.vtbl().SetProperty)(vts.as_raw(), handle, vh, halign_info.index)
                };
                if !hr.is_ok() && !set_framework_element_halign(diag, handle, 0) {
                    return Err(format!("SetProperty(HorizontalAlignment) hr=0x{:08X}", hr.0 as u32));
                }
                vh
            }
            Err(_) => {
                if !set_framework_element_halign(diag, handle, 0) {
                    return Err("failed to set HorizontalAlignment=Left".to_owned());
                }
                0
            }
        };

        // 2. Width = pill_width
        let width_str = format!("{pill_width:.1}");
        let width_h = match create_instance(vts, "Windows.Foundation.Double", Some(&width_str)) {
            Ok(vh) => {
                // SAFETY: Sets explicit tight pill `Width` on live pill target handle.
                let hr = unsafe {
                    (vts.vtbl().SetProperty)(vts.as_raw(), handle, vh, width_info.index)
                };
                if !hr.is_ok() && !set_framework_element_width(diag, handle, pill_width) {
                    return Err(format!("SetProperty(Width={width_str}) hr=0x{:08X}", hr.0 as u32));
                }
                vh
            }
            Err(_) => {
                if !set_framework_element_width(diag, handle, pill_width) {
                    return Err(format!("failed to set Width={width_str}"));
                }
                0
            }
        };

        // 3. Margin = (pill_left, top, 0, bottom)
        let margin_str = format!("{pill_left:.1},{top:.1},0,{bottom:.1}");
        let margin_h = match create_instance(vts, "Windows.UI.Xaml.Thickness", Some(&margin_str)) {
            Ok(vh) => {
                // SAFETY: Sets tight horizontal/vertical `Margin` on live pill target handle.
                let hr = unsafe {
                    (vts.vtbl().SetProperty)(vts.as_raw(), handle, vh, margin_info.index)
                };
                if !hr.is_ok()
                    && !set_framework_element_margin(
                        diag,
                        handle,
                        WinRtThickness {
                            left: pill_left,
                            top,
                            right: 0.0,
                            bottom,
                        },
                    )
                {
                    return Err(format!("SetProperty(Margin={margin_str}) hr=0x{:08X}", hr.0 as u32));
                }
                vh
            }
            Err(_) => {
                if !set_framework_element_margin(
                    diag,
                    handle,
                    WinRtThickness {
                        left: pill_left,
                        top,
                        right: 0.0,
                        bottom,
                    },
                ) {
                    return Err(format!("failed to set Margin={margin_str}"));
                }
                0
            }
        };

        if let Ok(mut st) = self.inner.lock() {
            st.applied_handles.insert((handle, halign_info.index), halign_h);
            st.applied_handles.insert((handle, width_info.index), width_h);
            st.applied_handles.insert((handle, margin_info.index), margin_h);
            st.last_pill_geom.insert(handle, (pill_left, pill_width));
        }
        Ok(keys)
    }

    fn capture_original_property(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        node_name: &str,
        prop_info: &PropertyInfoDto,
    ) -> OriginalPropValue {
        // Guard against a previously-polluted `BackgroundStroke.Visibility == Collapsed` from an external crash.
        if node_name == "BackgroundStroke"
            && prop_info.property_name == "Visibility"
            && prop_info.value == "1"
        {
            return OriginalPropValue::ClearLocalOverride {
                prop_name: prop_info.property_name.clone(),
            };
        }

        if prop_info.base_source == BaseValueSource::Local as i32 {
            // Guard against a pre-polluted pure-transparent (`#00...` / `Transparent`) `BackgroundFill.Fill`.
            if node_name == "BackgroundFill"
                && prop_info.property_name == "Fill"
                && self.is_brush_fully_transparent(vts, &prop_info.value)
            {
                let is_light = self
                    .resolve_property_info(vts, handle, "ActualTheme")
                    .is_some_and(|p| p.value == "1");
                return OriginalPropValue::NativeTaskbarFallback { is_light };
            }

            let mut orig_val: InstanceHandle = 0;
            // SAFETY: Queries current local property value handle before mutation.
            let hr = unsafe {
                (vts.vtbl().GetProperty)(vts.as_raw(), handle, prop_info.index, &raw mut orig_val)
            };
            if hr.is_ok() && orig_val != 0 {
                let mut raw_insp: *mut c_void = std::ptr::null_mut();
                // SAFETY: Obtains strong `IInspectable` COM ref so XAML Diagnostics keeps the original object alive.
                let ihr = unsafe {
                    (diag.vtbl().GetIInspectableFromHandle)(
                        diag.as_raw(),
                        orig_val,
                        &raw mut raw_insp,
                    )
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
        OriginalPropValue::ClearLocalOverride {
            prop_name: prop_info.property_name.clone(),
        }
    }

    fn is_brush_fully_transparent(
        &self,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        brush_handle_str: &str,
    ) -> bool {
        let Ok(bh) = brush_handle_str.parse::<u64>() else {
            return false;
        };
        if bh == 0 {
            return true;
        }
        let Ok(props) = self.inspect_element(vts, bh) else {
            return false;
        };
        if let Some(color) = props.iter().find(|p| !p.overridden && p.property_name == "Color") {
            let v = color.value.trim();
            return v.eq_ignore_ascii_case("Transparent")
                || v.starts_with("#00")
                || v.eq_ignore_ascii_case("#00000000");
        }
        false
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
            PropertyValueSpec::ElementTheme { value } => {
                create_instance(vts, "Windows.UI.Xaml.ElementTheme", Some(value)).map_err(|hr| {
                    format!(
                        "CreateInstance(ElementTheme, {value}) hr=0x{:08X}",
                        hr.0 as u32
                    )
                })
            }
            PropertyValueSpec::CenterIconsPillMargin { .. } => {
                Err("CenterIconsPillMargin handled directly".to_owned())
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

    /// Computes exact `(pill_left, pill_width)` relative to `RootGrid` by measuring all visible
    /// center-strip children inside `container_name` via `UIElement::TransformToVisual(RootGrid)`
    /// and clamping cleanly against the left Weather pill and right System Tray.
    #[allow(clippy::too_many_arguments)]
    fn compute_dynamic_pill_rect(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        target_handle: InstanceHandle,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        container_name: &str,
        exclude_child_type: &str,
        pad_x: f64,
        min_left: f64,
        min_right: f64,
    ) -> Option<(f64, f64)> {
        let frame_handle = find_ancestor_by_type(target_handle, "TaskbarFrame", snapshot_nodes)?;
        let root_handle = find_root_grid_for_frame(frame_handle, snapshot_nodes).unwrap_or(frame_handle);
        let container = snapshot_nodes.values().find(|n| {
            n.name == container_name
                && has_ancestor_handle(n.handle, frame_handle, snapshot_nodes)
        })?;

        let root_ui = query_ui_element(diag, root_handle)?;
        let (root_w, root_h) = query_framework_actual_size(diag, root_handle).or_else(|| {
            let w = self
                .resolve_property_info(vts, frame_handle, "ActualWidth")
                .and_then(|p| p.value.parse::<f64>().ok())?;
            let h = self
                .resolve_property_info(vts, frame_handle, "ActualHeight")
                .and_then(|p| p.value.parse::<f64>().ok())
                .unwrap_or(48.0);
            Some((w, h))
        })?;
        if root_w < 120.0 || root_h < 16.0 {
            return None;
        }

        let mut spans: Vec<(f64, f64)> = Vec::new();
        for child in snapshot_nodes.values().filter(|n| n.parent == container.handle) {
            if !exclude_child_type.is_empty() && type_matches(exclude_child_type, &child.type_name) {
                continue;
            }
            if let Some(r) = measure_element_in_visual(diag, child.handle, &root_ui)
                && r.w > 1.0
                && r.h > 1.0
                && r.x >= -2.0
                && r.x + r.w <= root_w + 6.0
                && r.y >= -4.0
                && r.y < root_h
            {
                spans.push((r.x, r.x + r.w));
            }
        }

        // Measure visible Weather pill (`ExperienceToggleButtonRootPanel` or `AugmentedEntryPointButton`)
        // on this same monitor so the center pill NEVER overlaps it.
        let wx_span = find_weather_pill_handle(frame_handle, snapshot_nodes)
            .and_then(|h| measure_element_in_visual(diag, h, &root_ui))
            .filter(|r| r.w > 1.0 && r.x >= -2.0 && r.x + r.w <= root_w + 4.0)
            .map(|r| (r.x, r.x + r.w));

        // Measure visible System Tray pill (`SystemTrayFrameGrid`) on this same monitor.
        let tray_span = find_system_tray_handle(frame_handle, snapshot_nodes)
            .and_then(|h| measure_element_in_visual(diag, h, &root_ui))
            .filter(|r| r.w > 1.0 && r.x >= 0.0 && r.x <= root_w + 4.0)
            .map(|r| (r.x, r.x + r.w));

        calculate_dynamic_pill_geometry(
            root_w,
            &spans,
            pad_x,
            min_left,
            min_right,
            wx_span,
            tray_span,
        )
    }

    fn refresh_taskbar_layout(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) {
        for node in snapshot_nodes.values() {
            if type_matches("TaskbarFrame", &node.type_name)
                || type_matches("SystemTrayFrame", &node.type_name)
                || (node.name == "RootGrid"
                    && snapshot_nodes
                        .get(&node.parent)
                        .is_some_and(|p| type_matches("TaskbarFrame", &p.type_name)))
            {
                invalidate_and_update_layout(diag, node.handle);
            }
        }
    }
}

fn schedule_bounded_settle(
    styler: &Arc<SharedStyler>,
    diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
    vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
    disp: &Arc<UiDispatcherSlot>,
    delay_ms: u64,
    remaining_hops: u8,
) {
    let ws = Arc::downgrade(styler);
    let wd = Arc::downgrade(diag);
    let wv = Arc::downgrade(vts);
    let wp = Arc::downgrade(disp);
    disp.schedule_settle_once(std::time::Duration::from_millis(delay_ms), move || {
        if let (Some(s), Some(d), Some(v), Some(p)) =
            (ws.upgrade(), wd.upgrade(), wv.upgrade(), wp.upgrade())
            && s.recompute_dynamic_pills(&d, &v, true)
            && remaining_hops > 1
        {
            schedule_bounded_settle(&s, &d, &v, &p, 250, remaining_hops - 1);
        }
    });
}

#[derive(Debug, Clone, Copy)]
struct MeasuredRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn find_root_grid_for_frame(
    frame_handle: InstanceHandle,
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<InstanceHandle> {
    all.values()
        .find(|n| n.parent == frame_handle && n.name == "RootGrid")
        .map(|n| n.handle)
}

fn find_weather_pill_handle(
    frame_handle: InstanceHandle,
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<InstanceHandle> {
    all.values()
        .find(|n| {
            n.name == "BackgroundElement"
                && has_matching_ancestor(n, "AugmentedEntryPointButton", all)
                && has_ancestor_handle(n.handle, frame_handle, all)
        })
        .or_else(|| {
            all.values().find(|n| {
                type_matches("AugmentedEntryPointButton", &n.type_name)
                    && has_ancestor_handle(n.handle, frame_handle, all)
            })
        })
        .map(|n| n.handle)
}

fn find_system_tray_handle(
    frame_handle: InstanceHandle,
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<InstanceHandle> {
    let xaml_root = all.get(&frame_handle).map(|n| n.parent).unwrap_or(0);
    all.values()
        .find(|n| {
            n.name == "SystemTrayFrameGrid"
                && (has_ancestor_handle(n.handle, frame_handle, all)
                    || (xaml_root != 0 && has_ancestor_handle(n.handle, xaml_root, all)))
        })
        .map(|n| n.handle)
}

fn calculate_dynamic_pill_geometry(
    root_width: f64,
    child_spans: &[(f64, f64)],
    pad_x: f64,
    min_left: f64,
    min_right: f64,
    weather_span: Option<(f64, f64)>,
    tray_span: Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    if child_spans.is_empty() || root_width <= 80.0 {
        return None;
    }
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for &(x0, x1) in child_spans {
        if x1 > x0 {
            min_x = min_x.min(x0);
            max_x = max_x.max(x1);
        }
    }
    if !min_x.is_finite() || !max_x.is_finite() || max_x <= min_x {
        return None;
    }

    let mut left_limit = min_left;
    let mut right_limit = (root_width - min_right).max(left_limit + 40.0);

    for obstacle in [weather_span, tray_span].into_iter().flatten() {
        let (ox0, ox1) = obstacle;
        if ox1 <= ox0 {
            continue;
        }
        if ox1 <= min_x + 24.0 {
            left_limit = left_limit.max(ox1 + 6.0);
        } else if ox0 >= max_x - 24.0 {
            right_limit = right_limit.min(ox0 - 6.0);
        }
    }
    if right_limit <= left_limit + 40.0 {
        left_limit = min_left;
        right_limit = (root_width - min_right).max(left_limit + 40.0);
    }

    let pill_left = (min_x - pad_x).clamp(left_limit, (right_limit - 40.0).max(left_limit));
    let pill_right = (max_x + pad_x).clamp(pill_left + 40.0, right_limit);
    let pill_width = (pill_right - pill_left).max(40.0);
    Some((pill_left, pill_width))
}

fn query_ui_element(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IUIElementVtbl>> {
    let mut raw_insp: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries `IInspectable` for live element handle on XAML UI thread.
    let hr = unsafe {
        (diag.vtbl().GetIInspectableFromHandle)(diag.as_raw(), handle, &raw mut raw_insp)
    };
    if !hr.is_ok() || raw_insp.is_null() {
        return None;
    }
    // SAFETY: Takes ownership of returned COM reference.
    let insp = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_insp) }?;
    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.IUIElement`.
    unsafe { query_interface::<IUIElementVtbl>(insp.as_raw(), &IID_IUIELEMENT) }.ok()
}

fn query_framework_element(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IFrameworkElementVtbl>> {
    let mut raw_insp: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries `IInspectable` for live element handle on XAML UI thread.
    let hr = unsafe {
        (diag.vtbl().GetIInspectableFromHandle)(diag.as_raw(), handle, &raw mut raw_insp)
    };
    if !hr.is_ok() || raw_insp.is_null() {
        return None;
    }
    // SAFETY: Takes ownership of returned COM reference.
    let insp = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_insp) }?;
    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.IFrameworkElement`.
    unsafe { query_interface::<IFrameworkElementVtbl>(insp.as_raw(), &IID_IFRAMEWORKELEMENT) }.ok()
}

fn query_framework_actual_size(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<(f64, f64)> {
    let fe = query_framework_element(diag, handle)?;
    let mut w = 0.0f64;
    let mut h = 0.0f64;
    // SAFETY: Calls verified `IFrameworkElement::get_ActualWidth` / `get_ActualHeight` on UI thread.
    let ok_w = unsafe { (fe.vtbl().get_ActualWidth)(fe.as_raw(), &raw mut w) }.is_ok();
    let ok_h = unsafe { (fe.vtbl().get_ActualHeight)(fe.as_raw(), &raw mut h) }.is_ok();
    if ok_w && ok_h && w.is_finite() && h.is_finite() {
        Some((w, h))
    } else {
        None
    }
}

fn measure_element_in_visual(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    root_ui: &ComPtr<IUIElementVtbl>,
) -> Option<MeasuredRect> {
    let mut raw_insp: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries `IInspectable` for live element handle on XAML UI thread.
    let hr = unsafe {
        (diag.vtbl().GetIInspectableFromHandle)(diag.as_raw(), handle, &raw mut raw_insp)
    };
    if !hr.is_ok() || raw_insp.is_null() {
        return None;
    }
    // SAFETY: Takes ownership of returned COM reference.
    let insp = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_insp) }?;
    // SAFETY: Standard COM `QueryInterface` for `IUIElement` and `IFrameworkElement`.
    let ui = unsafe { query_interface::<IUIElementVtbl>(insp.as_raw(), &IID_IUIELEMENT) }.ok()?;

    let mut vis: i32 = 1;
    // SAFETY: Checks `IUIElement::get_Visibility` (`0 = Visible`, `1 = Collapsed`).
    if !unsafe { (ui.vtbl().get_Visibility)(ui.as_raw(), &raw mut vis) }.is_ok() || vis != 0 {
        return None;
    }
    let mut opacity: f64 = 1.0;
    // SAFETY: Checks `IUIElement::get_Opacity` to ignore hidden/recycled items.
    if unsafe { (ui.vtbl().get_Opacity)(ui.as_raw(), &raw mut opacity) }.is_ok() && opacity <= 0.01 {
        return None;
    }

    let (w, h) = if let Ok(fe) =
        // SAFETY: Standard COM `QueryInterface` for `IFrameworkElement`.
        unsafe { query_interface::<IFrameworkElementVtbl>(insp.as_raw(), &IID_IFRAMEWORKELEMENT) }
    {
        let mut aw = 0.0f64;
        let mut ah = 0.0f64;
        // SAFETY: Queries live `ActualWidth` / `ActualHeight` on UI thread.
        let ok_w = unsafe { (fe.vtbl().get_ActualWidth)(fe.as_raw(), &raw mut aw) }.is_ok();
        let ok_h = unsafe { (fe.vtbl().get_ActualHeight)(fe.as_raw(), &raw mut ah) }.is_ok();
        if ok_w && ok_h {
            (aw, ah)
        } else {
            return None;
        }
    } else {
        return None;
    };
    if !w.is_finite() || !h.is_finite() || w <= 1.0 || h <= 1.0 {
        return None;
    }

    // Prefer exact `UIElement::TransformToVisual(root_grid)` -> `TransformPoint(0, 0)`.
    let mut raw_xform: *mut c_void = std::ptr::null_mut();
    // SAFETY: Invokes `IUIElement::TransformToVisual` (slot 98) relative to `root_ui`.
    let thr = unsafe {
        (ui.vtbl().TransformToVisual)(ui.as_raw(), root_ui.as_raw(), &raw mut raw_xform)
    };
    if thr.is_ok()
        && !raw_xform.is_null()
        && let Some(xf_unk) = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_xform) }
        && let Ok(xf) =
            // SAFETY: Standard COM `QueryInterface` for `IGeneralTransform`.
            unsafe { query_interface::<IGeneralTransformVtbl>(xf_unk.as_raw(), &IID_IGENERALTRANSFORM) }
    {
        let mut pt = WinRtPoint { X: 0.0, Y: 0.0 };
        // SAFETY: Transforms local origin `(0, 0)` into `root_ui` coordinates.
        if unsafe { (xf.vtbl().TransformPoint)(xf.as_raw(), WinRtPoint { X: 0.0, Y: 0.0 }, &raw mut pt) }
            .is_ok()
            && pt.X.is_finite()
            && pt.Y.is_finite()
        {
            return Some(MeasuredRect {
                x: f64::from(pt.X),
                y: f64::from(pt.Y),
                w,
                h,
            });
        }
    }

    // Fallback to `IUIElement10::get_ActualOffset` if `TransformToVisual` is unavailable.
    let (off, _) = query_element_offset_and_size(diag, handle)?;
    Some(MeasuredRect {
        x: f64::from(off.x),
        y: f64::from(off.y),
        w,
        h,
    })
}

fn set_framework_element_halign(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    align: i32,
) -> bool {
    let Some(fe) = query_framework_element(diag, handle) else {
        return false;
    };
    // SAFETY: Sets `FrameworkElement.HorizontalAlignment` on the XAML UI thread.
    unsafe { (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), align) }.is_ok()
}

fn set_framework_element_width(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    width: f64,
) -> bool {
    let Some(fe) = query_framework_element(diag, handle) else {
        return false;
    };
    // SAFETY: Sets `FrameworkElement.Width` on the XAML UI thread.
    unsafe { (fe.vtbl().put_Width)(fe.as_raw(), width) }.is_ok()
}

fn set_framework_element_margin(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    margin: WinRtThickness,
) -> bool {
    let Some(fe) = query_framework_element(diag, handle) else {
        return false;
    };
    // SAFETY: Sets `FrameworkElement.Margin` on the XAML UI thread.
    unsafe { (fe.vtbl().put_Margin)(fe.as_raw(), margin) }.is_ok()
}

fn restore_framework_element_default(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    prop_name: &str,
) -> bool {
    match prop_name {
        "Width" => set_framework_element_width(diag, handle, f64::NAN),
        "HorizontalAlignment" => set_framework_element_halign(diag, handle, 3), // Stretch
        "Margin" => set_framework_element_margin(diag, handle, WinRtThickness::default()),
        _ => false,
    }
}

fn query_element_offset_and_size(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<(WinRtVector3, WinRtVector2)> {
    let mut raw_insp: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries `IInspectable` for live element handle on XAML UI thread.
    let hr = unsafe {
        (diag.vtbl().GetIInspectableFromHandle)(diag.as_raw(), handle, &raw mut raw_insp)
    };
    if !hr.is_ok() || raw_insp.is_null() {
        return None;
    }
    // SAFETY: Takes ownership of returned COM reference.
    let insp = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_insp) }?;
    let mut raw_el10: *mut c_void = std::ptr::null_mut();
    let iid: GUID = IID_IUIELEMENT10;
    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.IUIElement10`.
    let qhr = unsafe {
        (insp.vtbl().QueryInterface)(insp.as_raw(), &raw const iid, &raw mut raw_el10)
    };
    if !qhr.is_ok() || raw_el10.is_null() {
        return None;
    }
    // SAFETY: Takes ownership of `IUIElement10` COM reference.
    let el10 = unsafe { ComPtr::<IUIElement10Vtbl>::from_raw(raw_el10) }?;
    let mut offset = WinRtVector3::default();
    let mut size = WinRtVector2::default();
    // SAFETY: Invokes `get_ActualOffset` (slot 6) and `get_ActualSize` (slot 7) on XAML UI thread.
    let ok_off = unsafe { (el10.vtbl().get_ActualOffset)(el10.as_raw(), &raw mut offset) }.is_ok();
    let ok_sz = unsafe { (el10.vtbl().get_ActualSize)(el10.as_raw(), &raw mut size) }.is_ok();
    if ok_off && ok_sz {
        Some((offset, size))
    } else {
        None
    }
}

fn invalidate_and_update_layout(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) {
    if let Some(ui) = query_ui_element(diag, handle) {
        // SAFETY: Calls verified `IUIElement` layout refresh slots 99..=101 on UI thread.
        let _ = unsafe { (ui.vtbl().InvalidateMeasure)(ui.as_raw()) };
        let _ = unsafe { (ui.vtbl().InvalidateArrange)(ui.as_raw()) };
        let _ = unsafe { (ui.vtbl().UpdateLayout)(ui.as_raw()) };
    }
}

fn clone_original_value(orig: &OriginalPropValue) -> OriginalPropValue {
    match orig {
        OriginalPropValue::LocalInspectable(com) => {
            // SAFETY: Adds a COM ref to share the pinned WinRT object safely.
            unsafe { (com.vtbl().AddRef)(com.as_raw()) };
            // SAFETY: Wraps newly AddRef'd COM pointer into an owned `ComPtr`.
            match unsafe { ComPtr::<IUnknownVtbl>::from_raw(com.as_raw()) } {
                Some(cloned) => OriginalPropValue::LocalInspectable(cloned),
                None => OriginalPropValue::ClearLocalOverride {
                    prop_name: String::new(),
                },
            }
        }
        OriginalPropValue::LocalValueString { value_type, value } => {
            OriginalPropValue::LocalValueString {
                value_type: value_type.clone(),
                value: value.clone(),
            }
        }
        OriginalPropValue::ClearLocalOverride { prop_name } => {
            OriginalPropValue::ClearLocalOverride {
                prop_name: prop_name.clone(),
            }
        }
        OriginalPropValue::NativeTaskbarFallback { is_light } => {
            OriginalPropValue::NativeTaskbarFallback { is_light: *is_light }
        }
    }
}

fn default_fallback_for_property(prop_name: &str) -> Option<(&'static str, &'static str)> {
    match prop_name {
        "Visibility" => Some(("Windows.UI.Xaml.Visibility", "Visible")),
        "Margin" | "Padding" | "BorderThickness" => {
            Some(("Windows.UI.Xaml.Thickness", "0,0,0,0"))
        }
        "CornerRadius" => Some(("Windows.UI.Xaml.CornerRadius", "0,0,0,0")),
        "RadiusX" | "RadiusY" => Some(("Windows.Foundation.Double", "0")),
        "Opacity" => Some(("Windows.Foundation.Double", "1")),
        "HorizontalAlignment" => Some(("Windows.UI.Xaml.HorizontalAlignment", "Stretch")),
        "RequestedTheme" => Some(("Windows.UI.Xaml.ElementTheme", "Default")),
        _ => None,
    }
}

fn native_taskbar_fallback_brush(is_light: bool) -> PropertyValueSpec {
    if is_light {
        PropertyValueSpec::AcrylicBrush {
            background_source: "HostBackdrop".to_owned(),
            tint_color: "#FFF3F3F3".to_owned(),
            tint_opacity: 0.80,
            tint_luminosity_opacity: Some(0.90),
            fallback_color: "#FFF3F3F3".to_owned(),
        }
    } else {
        PropertyValueSpec::AcrylicBrush {
            background_source: "HostBackdrop".to_owned(),
            tint_color: "#FF202020".to_owned(),
            tint_opacity: 0.78,
            tint_luminosity_opacity: Some(0.85),
            fallback_color: "#FF202020".to_owned(),
        }
    }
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

fn token_matches_node(token: &str, node: &VisualNodeDto) -> bool {
    node.name == token
        || type_matches(token, &node.type_name)
        || node.type_name.contains(token)
        || node.name.contains(token)
}

fn find_ancestor_by_type(
    start: InstanceHandle,
    expected_type: &str,
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<InstanceHandle> {
    let mut cur = all.get(&start)?.parent;
    for _ in 0..64 {
        let p = all.get(&cur)?;
        if type_matches(expected_type, &p.type_name) {
            return Some(p.handle);
        }
        if p.parent == 0 || p.parent == cur {
            break;
        }
        cur = p.parent;
    }
    None
}

fn has_ancestor_handle(
    start: InstanceHandle,
    target_ancestor: InstanceHandle,
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> bool {
    let mut cur = start;
    for _ in 0..64 {
        let Some(n) = all.get(&cur) else { break };
        if n.parent == target_ancestor {
            return true;
        }
        if n.parent == 0 || n.parent == cur {
            break;
        }
        cur = n.parent;
    }
    false
}

fn has_matching_ancestor(
    node: &VisualNodeDto,
    expected: &str,
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> bool {
    let mut cur = node.parent;
    for _ in 0..64 {
        let Some(p) = all.get(&cur) else { break };
        if p.name == expected || type_matches(expected, &p.type_name) {
            return true;
        }
        if p.parent == 0 || p.parent == cur {
            break;
        }
        cur = p.parent;
    }
    false
}

fn has_forbidden_self_or_ancestor(
    node: &VisualNodeDto,
    extra_excluded: &[String],
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> bool {
    let mut cur = Some(node);
    for _ in 0..64 {
        let Some(n) = cur else { break };
        if GLOBAL_EXCLUDED_ANCESTORS
            .iter()
            .any(|tok| token_matches_node(tok, n))
            || extra_excluded.iter().any(|tok| token_matches_node(tok, n))
        {
            return true;
        }
        if n.parent == 0 || n.parent == n.handle {
            break;
        }
        cur = all.get(&n.parent);
    }
    false
}

pub(crate) fn selector_matches(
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
    // Hard global + per-rule flyout/thumbnail exclusion guard (Bug 4).
    if has_forbidden_self_or_ancestor(node, &sel.excluded_ancestors, all) {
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
    if let Some(ref anc) = sel.ancestor
        && !has_matching_ancestor(node, anc, all)
    {
        return false;
    }
    for req_anc in &sel.ancestor_types {
        if !has_matching_ancestor(node, req_anc, all) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(handle: u64, parent: u64, type_name: &str, name: &str) -> VisualNodeDto {
        VisualNodeDto {
            handle,
            parent,
            child_index: 0,
            type_name: type_name.to_owned(),
            name: name.to_owned(),
            num_children: 0,
        }
    }

    #[test]
    fn flyout_and_thumbnail_popups_are_strictly_excluded() {
        let mut all = HashMap::new();
        // Real taskbar BackgroundFill under TaskbarFrame -> TaskbarBackground -> Grid
        all.insert(1, mk(1, 0, "Windows.UI.Xaml.Hosting.DesktopWindowXamlSource", ""));
        all.insert(2, mk(2, 1, "Taskbar.TaskbarFrame", "TaskbarFrame"));
        all.insert(3, mk(3, 2, "Windows.UI.Xaml.Controls.Grid", "RootGrid"));
        all.insert(4, mk(4, 3, "Taskbar.TaskbarBackground", "BackgroundControl"));
        all.insert(5, mk(5, 4, "Windows.UI.Xaml.Controls.Grid", ""));
        all.insert(6, mk(6, 5, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill"));

        // Hover thumbnail preview popup BackgroundFill under PopupRoot -> TaskListThumbnailView
        all.insert(10, mk(10, 1, "Windows.UI.Xaml.PopupRoot", ""));
        all.insert(11, mk(11, 10, "Taskbar.TaskListThumbnailView", "ThumbnailView"));
        all.insert(12, mk(12, 11, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill"));

        // Even an unscoped BackgroundFill selector MUST reject the thumbnail popup!
        let unscoped = ElementSelector {
            type_name: Some("Rectangle".to_owned()),
            name: Some("BackgroundFill".to_owned()),
            ..Default::default()
        };
        assert!(selector_matches(&unscoped, &all[&6], &all));
        assert!(!selector_matches(&unscoped, &all[&12], &all));

        // Scoped selector with ancestor_types matches ONLY the real taskbar BackgroundFill.
        let scoped = ElementSelector {
            type_name: Some("Rectangle".to_owned()),
            name: Some("BackgroundFill".to_owned()),
            ancestor_types: vec![
                "Taskbar.TaskbarFrame".to_owned(),
                "Taskbar.TaskbarBackground".to_owned(),
            ],
            ..Default::default()
        };
        assert!(selector_matches(&scoped, &all[&6], &all));
        assert!(!selector_matches(&scoped, &all[&12], &all));
    }

    #[test]
    fn dynamic_pill_geometry_fits_tightly_across_search_toggle_alignment_and_obstacles() {
        // 1. Centered icons with Search Box ON (560..1360) + Weather (8..160) + Tray (1680..1912)
        let spans_search_on = vec![(560.0, 605.0), (605.0, 829.0), (829.0, 1360.0)];
        let (x, w) = calculate_dynamic_pill_geometry(
            1920.0,
            &spans_search_on,
            10.0,
            6.0,
            6.0,
            Some((8.0, 160.0)),
            Some((1680.0, 1912.0)),
        )
        .unwrap_or_default();
        assert!((x - 550.0).abs() < 0.01);
        assert!((w - 820.0).abs() < 0.01);

        // 2. Centered icons with Search Box HIDDEN (672..1248): shrinks tightly with zero empty gap!
        let spans_search_off = vec![(672.0, 717.0), (717.0, 1248.0)];
        let (x2, w2) = calculate_dynamic_pill_geometry(
            1920.0,
            &spans_search_off,
            10.0,
            6.0,
            6.0,
            Some((8.0, 160.0)),
            Some((1680.0, 1912.0)),
        )
        .unwrap_or_default();
        assert!((x2 - 662.0).abs() < 0.01);
        assert!((w2 - 596.0).abs() < 0.01);

        // 3. Left-aligned icons (4..620) with Weather/Tray on the right (1500..1912)
        let left_spans = vec![(4.0, 48.0), (48.0, 620.0)];
        let (lx, lw) = calculate_dynamic_pill_geometry(
            1920.0,
            &left_spans,
            10.0,
            6.0,
            6.0,
            Some((1500.0, 1660.0)),
            Some((1680.0, 1912.0)),
        )
        .unwrap_or_default();
        assert!((lx - 6.0).abs() < 0.01);
        assert!((lw - 624.0).abs() < 0.01);

        // 4. Crowded taskbar clamps strictly between Weather (8..160) and Tray (1680..1912)
        let crowded = vec![(155.0, 200.0), (200.0, 1685.0)];
        let (cx, cw) = calculate_dynamic_pill_geometry(
            1920.0,
            &crowded,
            10.0,
            6.0,
            6.0,
            Some((8.0, 160.0)),
            Some((1680.0, 1912.0)),
        )
        .unwrap_or_default();
        assert!((cx - 166.0).abs() < 0.01); // Weather right (160) + 6px gap
        assert!((cx + cw - 1674.0).abs() < 0.01); // Tray left (1680) - 6px gap
    }

    #[test]
    fn generation_staleness_skips_superseded_commands() {
        let s = SharedStyler::default();
        assert!(!s.is_stale_generation(0));
        s.advance_generation(5);
        assert!(s.is_stale_generation(4));
        assert!(!s.is_stale_generation(5));
        assert!(!s.is_stale_generation(6));
    }
}
