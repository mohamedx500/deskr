//! Live XAML Visual Tree index, strict flyout-safe selector matcher, first-touch lossless baseline
//! cache, O(1) property-index cache, in-place WinRT brush mutation, VSync-smoothed floating pills,
//! auto-balanced Weather pill, and consistent state-aware TaskListButton highlight plates.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::SetEvent;
use windows::core::{GUID, HRESULT};

use crate::brush_ops::{
    create_acrylic_brush_fast, create_linear_gradient_brush_fast, pin_inspectable_handle,
    register_or_get_handle, try_mutate_live_brush_in_place,
};
use crate::folder_morph::{FolderMorphParams, FolderMorphTracker};
use crate::layout_tracker::{DynamicLayoutTracker, EventSubKind, PillSpringState};
use crate::protocol::{
    ApplyTimingsUs, ElementSelector, PropertyInfoDto, PropertyValueSpec, VisualNodeDto,
    XamlStyleRule,
};
use crate::xaml_om::{
    BaseValueSource, ComPtr, IAutomationPeerVtbl, IFrameworkElementVtbl, IGeneralTransformVtbl,
    IID_IAUTOMATIONPEER, IID_IFRAMEWORKELEMENT, IID_IGENERALTRANSFORM, IID_IINVOKEPROVIDER,
    IID_IUIELEMENT, IID_IUIELEMENT10, IInvokeProviderVtbl, IUIElement10Vtbl, IUIElementVtbl,
    IUnknownVtbl, IVisualTreeService3Vtbl, IXamlDiagnosticsVtbl, InstanceHandle, OwnedBstr,
    PropertyChainSource, PropertyChainValue, WinRtPoint, WinRtThickness, WinRtVector2,
    WinRtVector3, bstr_to_string, free_property_chain, get_fe_automation_peer_statics,
    os_animations_enabled, query_interface, to_wide,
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
    /// Last applied declarative `PropertyValueSpec` per `(handle, prop_idx)` for 0ms no-op diff skip.
    applied_specs: HashMap<(InstanceHandle, u32), PropertyValueSpec>,
    /// Cached Deskr-owned live `AcrylicBrush` / `SolidColorBrush` COM refs for in-place mutation.
    live_brushes: HashMap<(InstanceHandle, u32), ComPtr<IUnknownVtbl>>,
    /// O(1) `(type_name, prop_name) -> prop_idx` cache avoiding `GetPropertyValuesChain` churn.
    prop_index_cache: HashMap<(String, String), u32>,
    pub active_preset: Option<String>,
    pub active_rules: Vec<XamlStyleRule>,
    pub dirty_new_handles: Vec<InstanceHandle>,
    pub dynamic_pill_dirty: bool,
    /// Critically damped VSync spring per dynamic pill `BackgroundFill`.
    pill_springs: HashMap<InstanceHandle, PillSpringState>,
    /// Last written `(left, width)` on `BackgroundFill` to avoid redundant WinRT writes.
    last_written_pill: HashMap<InstanceHandle, (f64, f64)>,
    /// Last applied `(left, top, right, bottom)` margin on Weather `BackgroundElement`.
    last_weather_margin: HashMap<InstanceHandle, (f64, f64, f64, f64)>,
    /// Last applied `(state_code, bg_color, brd_color)` on `TaskListButton > BackgroundElement`.
    last_tlb_state: HashMap<InstanceHandle, (u8, String, String)>,
    /// Last applied negative top offset for Start Menu Side-by-Side `ItemsWrapGrid`.
    last_sbs_offset: HashMap<InstanceHandle, f64>,
}

/// Shared mutex-guarded state accessed by `OnVisualTreeChange` and XAML UI-thread command handlers.
pub struct SharedStyler {
    pub inner: Mutex<StylerState>,
    /// Event-driven `SizeChanged` + `LayoutUpdated` + burst `CompositionTarget::Rendering` tracker.
    pub layout_tracker: DynamicLayoutTracker,
    /// GPU-composited `Windows.UI.Composition` folder open/close morph animation tracker.
    pub folder_morph: FolderMorphTracker,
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
            folder_morph: FolderMorphTracker::default(),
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
            self.latest_generation
                .fetch_max(generation, Ordering::AcqRel);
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

    /// Fast, non-blocking callback handler invoked directly on the XAML UI thread by
    /// `IVisualTreeServiceCallback::OnVisualTreeChange`.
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
        let mut fire_vsync_now = false;
        let mut notify_folder_morph = false;
        if let Ok(mut st) = self.inner.lock() {
            let has_dynamic = st.active_rules.iter().any(is_dynamic_layout_rule);
            if is_add {
                let is_folder_content = matches!(
                    name.as_str(),
                    "UniversalTileContainer"
                        | "GridViewContainer"
                        | "LevelOneGridView"
                        | "LevelTwoGridView"
                        | "SubFolderNameTextBlock"
                        | "GoToLevelOneButton"
                        | "LogoContainer"
                ) || (self.folder_morph.is_open()
                    && (type_name.ends_with("GridViewItem")
                        || type_name.ends_with("ItemsWrapGrid")));
                let is_repeater_related = has_dynamic
                    && (name == "TaskbarFrameRepeater"
                        || st.nodes.get(&parent).is_some_and(|p| {
                            p.name == "TaskbarFrameRepeater" || p.name == "RootGrid"
                        }));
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
                    let node_ref = st.nodes.get(&handle);
                    let maybe_matches_rule = node_ref.is_some_and(|nr| {
                        st.active_rules.iter().any(|r| {
                            r.selector
                                .type_name
                                .as_deref()
                                .is_none_or(|t| type_matches(t, &nr.type_name))
                                && r.selector.name.as_deref().is_none_or(|n| nr.name == n)
                                && r.selector
                                    .child_index
                                    .is_none_or(|idx| nr.child_index == idx)
                        })
                    });
                    if maybe_matches_rule {
                        st.dirty_new_handles.push(handle);
                        should_wake = true;
                    }
                    if is_repeater_related {
                        st.dynamic_pill_dirty = true;
                        fire_vsync_now = true;
                        should_wake = true;
                    }
                    if is_folder_content {
                        notify_folder_morph = true;
                    }
                }
            } else {
                let was_folder_content = st.nodes.get(&handle).is_some_and(|n| {
                    matches!(
                        n.name.as_str(),
                        "UniversalTileContainer"
                            | "GridViewContainer"
                            | "LevelOneGridView"
                            | "LevelTwoGridView"
                            | "SubFolderNameTextBlock"
                            | "GoToLevelOneButton"
                    )
                });
                let was_repeater_related = has_dynamic
                    && (st
                        .nodes
                        .get(&handle)
                        .is_some_and(|n| n.name == "TaskbarFrameRepeater")
                        || st.nodes.get(&parent).is_some_and(|p| {
                            p.name == "TaskbarFrameRepeater" || p.name == "RootGrid"
                        }));
                st.nodes.remove(&handle);
                st.originals.retain(|&(h, _), _| h != handle);
                st.applied_handles.retain(|&(h, _), _| h != handle);
                st.applied_specs.retain(|&(h, _), _| h != handle);
                st.live_brushes.retain(|&(h, _), _| h != handle);
                st.pill_springs.remove(&handle);
                st.last_written_pill.remove(&handle);
                st.last_weather_margin.remove(&handle);
                st.last_tlb_state.remove(&handle);
                if was_folder_content {
                    notify_folder_morph = true;
                }
                if was_repeater_related {
                    st.dynamic_pill_dirty = true;
                    fire_vsync_now = true;
                    should_wake = true;
                }
            }
        }
        // Synchronously evict removed handles from `FolderMorphTracker` & `FolderCanvasRestorer`
        // BEFORE XAML frees the address back to the heap (prevents recycled pointer corruption on
        // `CategoryControl > FolderPlate > LogosRepeater` and lazy `LevelTwoGridView` items!).
        if !is_add {
            self.folder_morph.evict_removed_handle(handle);
        }
        // Mark folder morph tree dirty lock-free so the end-of-frame `LayoutUpdated` pass
        // processes all newly realized `GridViewItem`s in one batched pass (never mid-Measure!).
        if notify_folder_morph {
            self.folder_morph.mark_tree_dirty();
        }
        // Start VSync tracking immediately (0ms delay!) directly on the XAML UI thread.
        if fire_vsync_now {
            self.layout_tracker.fire_ui_trigger_now();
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
            return Err(format!(
                "GetPropertyValuesChain failed: 0x{:08X}",
                hr.0 as u32
            ));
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

    /// Atomically transitions to `rules` in ONE fast UI-thread diff pass:
    /// - Reuses O(1) cached property indices (zero `GetPropertyValuesChain` after first touch)
    /// - Skips identical unchanged property values in 0ms
    /// - Mutates existing `AcrylicBrush` / `SolidColorBrush` objects in-place on tint/opacity tweaks
    /// - Reverts ONLY obsolete properties from the previous preset without touching `originals`
    pub fn apply_rules(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
        generation: u64,
        preset_id: String,
        rules: Vec<XamlStyleRule>,
    ) -> (usize, usize, Vec<String>, ApplyTimingsUs) {
        let t_total = std::time::Instant::now();
        let mut timings = ApplyTimingsUs::default();
        if self.is_stale_generation(generation) {
            return (0, 0, Vec::new(), timings);
        }

        let has_dynamic = rules.iter().any(is_dynamic_layout_rule);
        if !has_dynamic {
            self.layout_tracker.unhook_all();
        }

        let (snapshot_nodes, prev_applied_keys, prev_preset) = match self.inner.lock() {
            Ok(mut st) => {
                let prev_p = st.active_preset.clone();
                st.active_preset = Some(preset_id.clone());
                st.active_rules = rules.clone();
                st.dirty_new_handles.clear();
                st.dynamic_pill_dirty = false;
                if !has_dynamic {
                    st.pill_springs.clear();
                    st.last_written_pill.clear();
                    st.last_weather_margin.clear();
                    st.last_sbs_offset.clear();
                }
                let prev_keys: HashSet<(InstanceHandle, u32)> =
                    st.applied_handles.keys().copied().collect();
                (st.nodes.clone(), prev_keys, prev_p)
            }
            Err(_) => return (0, 0, vec!["styler mutex poisoned".to_owned()], timings),
        };

        let mut warnings = Vec::new();
        let mut matched_elements = 0usize;
        let mut applied_mutations = 0usize;
        let preset_changed = prev_preset.as_deref() != Some(preset_id.as_str());
        let mut structural_changed = false;
        let mut next_keys: HashSet<(InstanceHandle, u32)> = HashSet::new();
        let mut next_morph_handles: HashSet<InstanceHandle> = HashSet::new();
        let mut inspected_cache: HashMap<InstanceHandle, Vec<PropertyInfoDto>> = HashMap::new();

        // 1. Apply all new preset rules in-place (skipping unchanged values & mutating live brushes).
        let t_rules = std::time::Instant::now();
        for rule in &rules {
            if self.is_stale_generation(generation) {
                timings.rules_us = t_rules.elapsed().as_micros() as u64;
                timings.total_ui_us = t_total.elapsed().as_micros() as u64;
                return (matched_elements, applied_mutations, warnings, timings);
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
                if matches!(rule.value, PropertyValueSpec::FolderMorphAnimation { .. }) {
                    match self.apply_folder_morph_rule(diag, vts, handle, &rule.value) {
                        Ok(_) => {
                            next_morph_handles.insert(handle);
                            applied_mutations += 1;
                        }
                        Err(msg) => {
                            warnings.push(format!("rule '{}' on 0x{handle:x}: {msg}", rule.id))
                        }
                    }
                    continue;
                }
                match self.apply_single_rule(
                    diag,
                    vts,
                    handle,
                    rule,
                    &snapshot_nodes,
                    preset_changed,
                    &mut inspected_cache,
                    &mut warnings,
                ) {
                    Ok((prop_indices, did_mutate)) => {
                        if did_mutate && is_structural_property(&rule.property) {
                            structural_changed = true;
                        }
                        for prop_idx in prop_indices {
                            next_keys.insert((handle, prop_idx));
                        }
                        applied_mutations += 1;
                    }
                    Err(msg) => warnings.push(format!("rule '{}' on 0x{handle:x}: {msg}", rule.id)),
                }
            }
        }
        timings.rules_us = t_rules.elapsed().as_micros() as u64;

        // 2. Revert ONLY obsolete properties & folder morph hooks from the previous preset.
        let t_rev = std::time::Instant::now();
        self.folder_morph.retain_only(&next_morph_handles);
        let obsolete: Vec<(InstanceHandle, u32)> = prev_applied_keys
            .into_iter()
            .filter(|k| !next_keys.contains(k))
            .collect();
        if !obsolete.is_empty() {
            structural_changed = true;
            self.restore_specific_keys(diag, vts, &obsolete, false, &mut warnings);
        }
        timings.revert_us = t_rev.elapsed().as_micros() as u64;

        // Only force synchronous `UpdateLayout` when structural layout geometry changed (never on tint/opacity drags!).
        let t_lay = std::time::Instant::now();
        if structural_changed {
            self.refresh_taskbar_layout(diag, &snapshot_nodes);
            if has_dynamic {
                self.snap_dynamic_pills_after_layout(
                    diag,
                    vts,
                    &rules,
                    &snapshot_nodes,
                    &mut inspected_cache,
                    &mut warnings,
                );
            }
        }
        timings.layout_us = t_lay.elapsed().as_micros() as u64;

        let t_sub = std::time::Instant::now();
        if has_dynamic
            && (structural_changed || self.layout_tracker.active_subscription_count() == 0)
        {
            self.sync_dynamic_layout_subscriptions(diag, vts, &rules, &snapshot_nodes);
        }
        timings.subs_us = t_sub.elapsed().as_micros() as u64;
        timings.total_ui_us = t_total.elapsed().as_micros() as u64;
        (matched_elements, applied_mutations, warnings, timings)
    }

    /// Re-measures dynamic Center & Weather pills ONCE immediately after `UpdateLayout` so
    /// newly applied repeater lift margins (`0,0,0,2`) align all 3 pills to the exact subpixel
    /// on frame #0 without burning a 520ms VSync burst.
    fn snap_dynamic_pills_after_layout(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        rules: &[XamlStyleRule],
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        inspected_cache: &mut HashMap<InstanceHandle, Vec<PropertyInfoDto>>,
        warnings: &mut Vec<String>,
    ) {
        for rule in rules {
            if !matches!(
                rule.value,
                PropertyValueSpec::CenterIconsPillMargin { .. }
                    | PropertyValueSpec::WeatherPillMargin { .. }
                    | PropertyValueSpec::StartSideBySideOffset { .. }
            ) {
                continue;
            }
            for node in snapshot_nodes.values() {
                if selector_matches(&rule.selector, node, snapshot_nodes) {
                    let _ = self.apply_single_rule(
                        diag,
                        vts,
                        node.handle,
                        rule,
                        snapshot_nodes,
                        true,
                        inspected_cache,
                        warnings,
                    );
                }
            }
        }
    }

    /// Applies active rules to newly added XAML elements and refreshes event subscriptions/VSync burst.
    pub fn apply_pending_new_nodes(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
    ) {
        let (matched_pairs, pill_dirty, rules, snapshot_nodes) = {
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
            let mut matched_pairs: Vec<(InstanceHandle, usize)> = Vec::new();
            for handle in pending {
                let Some(node) = st.nodes.get(&handle) else {
                    continue;
                };
                for (ri, rule) in st.active_rules.iter().enumerate() {
                    if selector_matches(&rule.selector, node, &st.nodes) {
                        matched_pairs.push((handle, ri));
                    }
                }
            }
            if matched_pairs.is_empty() && !pill_dirty {
                return;
            }
            (
                matched_pairs,
                pill_dirty,
                st.active_rules.clone(),
                st.nodes.clone(),
            )
        };
        let mut warnings = Vec::new();
        let mut inspected_cache = HashMap::new();
        for (handle, ri) in matched_pairs {
            let Some(rule) = rules.get(ri) else {
                continue;
            };
            if matches!(rule.value, PropertyValueSpec::FolderMorphAnimation { .. }) {
                let _ = self.apply_folder_morph_rule(diag, vts, handle, &rule.value);
            } else {
                let _ = self.apply_single_rule(
                    diag,
                    vts,
                    handle,
                    rule,
                    &snapshot_nodes,
                    true,
                    &mut inspected_cache,
                    &mut warnings,
                );
            }
        }
        if pill_dirty {
            self.sync_dynamic_layout_subscriptions(diag, vts, &rules, &snapshot_nodes);
            self.trigger_vsync_burst(diag, vts);
        }
    }

    /// Re-applies active rules if `Taskbar.View.dll` or Start Menu overwrote a brush on focus change.
    ///
    /// Fast path: scans only checkable rules (`brush`, `state_plates`, `weather_pill`) against
    /// `st.nodes` by reference without cloning the full visual tree unless a property actually drifted.
    pub fn reapply_active(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
    ) -> (String, usize, usize, Vec<String>) {
        struct ReapplyCandidate {
            rule_idx: usize,
            handle: InstanceHandle,
            type_name: String,
            property: String,
            always_reapply: bool,
            cached_prop_idx: Option<u32>,
            expected_val: Option<InstanceHandle>,
        }

        let (preset_id, has_rules, has_dynamic_pill, candidates) = match self.inner.lock() {
            Ok(st) => {
                let preset_id = st.active_preset.clone().unwrap_or_default();
                if st.active_rules.is_empty() {
                    return (preset_id, 0, 0, Vec::new());
                }
                let mut has_dynamic_pill = false;
                let mut candidates = Vec::new();
                for (rule_idx, rule) in st.active_rules.iter().enumerate() {
                    if matches!(rule.value, PropertyValueSpec::CenterIconsPillMargin { .. }) {
                        has_dynamic_pill = true;
                        continue;
                    }
                    let always_reapply = matches!(
                        rule.value,
                        PropertyValueSpec::TaskButtonStatePlates { .. }
                            | PropertyValueSpec::WeatherPillMargin { .. }
                            | PropertyValueSpec::StartSideBySideOffset { .. }
                    );
                    let is_brush = matches!(
                        rule.value,
                        PropertyValueSpec::SolidColorBrush { .. }
                            | PropertyValueSpec::AcrylicBrush { .. }
                            | PropertyValueSpec::LinearGradientBrush { .. }
                    );
                    if !always_reapply && !is_brush {
                        continue;
                    }
                    for node in st.nodes.values() {
                        if !selector_matches(&rule.selector, node, &st.nodes) {
                            continue;
                        }
                        let cached_prop_idx = if is_brush && !node.type_name.is_empty() {
                            st.prop_index_cache
                                .get(&(node.type_name.clone(), rule.property.clone()))
                                .copied()
                        } else {
                            None
                        };
                        let expected_val = cached_prop_idx
                            .and_then(|pi| st.applied_handles.get(&(node.handle, pi)).copied());
                        candidates.push(ReapplyCandidate {
                            rule_idx,
                            handle: node.handle,
                            type_name: if cached_prop_idx.is_none() && is_brush {
                                node.type_name.clone()
                            } else {
                                String::new()
                            },
                            property: if cached_prop_idx.is_none() && is_brush {
                                rule.property.clone()
                            } else {
                                String::new()
                            },
                            always_reapply,
                            cached_prop_idx,
                            expected_val,
                        });
                    }
                }
                (preset_id, true, has_dynamic_pill, candidates)
            }
            Err(_) => {
                return (
                    String::new(),
                    0,
                    0,
                    vec!["styler mutex poisoned".to_owned()],
                );
            }
        };
        if !has_rules {
            return (preset_id, 0, 0, Vec::new());
        }
        // Self-heal Start Menu `TopLevelRoot` & `SearchRow` immediately on foreground wake after
        // any folder open/close or preset switch; exits in <30 µs when visuals are already clean.
        self.folder_morph.ensure_visible_if_closed();

        let matched = candidates.len();
        let mut to_reapply: Vec<(InstanceHandle, usize)> = Vec::new();
        for cand in candidates {
            if cand.always_reapply {
                to_reapply.push((cand.handle, cand.rule_idx));
                continue;
            }
            let (prop_idx_opt, expected_opt) = if let Some(pi) = cand.cached_prop_idx {
                (Some(pi), cand.expected_val)
            } else {
                let pi =
                    self.resolve_prop_index_fast(vts, cand.handle, &cand.type_name, &cand.property);
                let exp = pi.and_then(|idx| {
                    self.inner
                        .lock()
                        .ok()
                        .and_then(|st| st.applied_handles.get(&(cand.handle, idx)).copied())
                });
                (pi, exp)
            };
            if let Some(prop_idx) = prop_idx_opt {
                let needs = match expected_opt {
                    Some(expected_val) => {
                        let mut cur_val: InstanceHandle = 0;
                        // SAFETY: Verifies live brush handle on XAML UI thread.
                        let hr = unsafe {
                            (vts.vtbl().GetProperty)(
                                vts.as_raw(),
                                cand.handle,
                                prop_idx,
                                &raw mut cur_val,
                            )
                        };
                        brush_handle_drifted(hr.is_ok(), cur_val, expected_val)
                    }
                    None => true,
                };
                if needs {
                    to_reapply.push((cand.handle, cand.rule_idx));
                }
            }
        }

        let mut reapplied = 0usize;
        let mut warnings = Vec::new();
        if !to_reapply.is_empty()
            && let Ok((rules, snapshot_nodes)) = self
                .inner
                .lock()
                .map(|st| (st.active_rules.clone(), st.nodes.clone()))
        {
            let mut inspected_cache = HashMap::new();
            for (handle, rule_idx) in to_reapply {
                let Some(rule) = rules.get(rule_idx) else {
                    continue;
                };
                match self.apply_single_rule(
                    diag,
                    vts,
                    handle,
                    rule,
                    &snapshot_nodes,
                    false,
                    &mut inspected_cache,
                    &mut warnings,
                ) {
                    Ok((_, did_mutate)) => {
                        if did_mutate {
                            reapplied += 1;
                        }
                    }
                    Err(e) => {
                        warnings.push(format!("reapply '{}' on 0x{:x}: {e}", rule.id, handle))
                    }
                }
            }
        }
        if has_dynamic_pill && self.has_live_pill_or_button_drift(diag, vts) {
            self.trigger_vsync_burst(diag, vts);
        }
        (preset_id, matched, reapplied, warnings)
    }

    /// Starts or extends a 60Hz–165Hz `CompositionTarget::Rendering` VSync burst on the UI thread.
    fn trigger_vsync_burst(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
    ) {
        let w_self = Arc::downgrade(self);
        let w_diag = Arc::downgrade(diag);
        let w_vts = Arc::downgrade(vts);
        let tick = Arc::new(move || {
            if let (Some(s), Some(d), Some(v)) =
                (w_self.upgrade(), w_diag.upgrade(), w_vts.upgrade())
            {
                s.step_vsync_frame(&d, &v);
            }
        });
        self.layout_tracker.start_or_extend_vsync_burst(tick);
    }

    /// Executes ONE ultra-fast (`< 0.05 ms`) VSync frame on the XAML UI thread:
    /// reads live animated bounds via `TransformToVisual`, steps the critically damped spring,
    /// writes `IFrameworkElement::put_Width`/`put_Margin` directly, refreshes Weather/TaskListButtons,
    /// and immediately unregisters `CompositionTarget::Rendering` once settled (`0.00%` idle CPU!).
    fn step_vsync_frame(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
    ) {
        let Some(dt) = self.layout_tracker.begin_vsync_frame() else {
            return;
        };
        let (rules, snapshot_nodes) = match self.inner.lock() {
            Ok(st) => {
                if st.active_rules.is_empty() {
                    self.layout_tracker.stop_vsync_burst();
                    return;
                }
                (st.active_rules.clone(), st.nodes.clone())
            }
            Err(_) => {
                self.layout_tracker.stop_vsync_burst();
                return;
            }
        };

        let animate = os_animations_enabled();
        let mut any_target_moved = false;
        let mut all_settled = true;
        let mut warnings = Vec::new();
        let mut inspected_cache = HashMap::new();

        for rule in &rules {
            match &rule.value {
                PropertyValueSpec::CenterIconsPillMargin {
                    container_name,
                    exclude_child_type,
                    pad_x,
                    top,
                    bottom,
                    min_left,
                    min_right,
                } => {
                    for node in snapshot_nodes.values() {
                        if !selector_matches(&rule.selector, node, &snapshot_nodes) {
                            continue;
                        }
                        if let Some((t_left, t_width)) = self.compute_dynamic_pill_rect(
                            diag,
                            vts,
                            node.handle,
                            &snapshot_nodes,
                            container_name,
                            exclude_child_type,
                            *pad_x,
                            *min_left,
                            *min_right,
                        ) {
                            let (cur_l, cur_w, moved, settled, should_write) = {
                                let Ok(mut st) = self.inner.lock() else {
                                    continue;
                                };
                                let spring = st
                                    .pill_springs
                                    .entry(node.handle)
                                    .or_insert_with(|| PillSpringState::snapped(t_left, t_width));
                                let (m, s) = spring.step(t_left, t_width, dt, animate);
                                let (cl, cw) = (spring.cur_left, spring.cur_width);
                                let write = st.last_written_pill.get(&node.handle).is_none_or(
                                    |&(pl, pw)| (cl - pl).abs() >= 0.15 || (cw - pw).abs() >= 0.15,
                                );
                                if write {
                                    st.last_written_pill.insert(node.handle, (cl, cw));
                                }
                                (cl, cw, m, s, write)
                            };
                            if moved {
                                any_target_moved = true;
                            }
                            if !settled {
                                all_settled = false;
                            }
                            if should_write {
                                let _ = set_framework_element_width(diag, node.handle, cur_w);
                                let _ = set_framework_element_margin(
                                    diag,
                                    node.handle,
                                    WinRtThickness {
                                        left: cur_l,
                                        top: *top,
                                        right: 0.0,
                                        bottom: *bottom,
                                    },
                                );
                            }
                        }
                    }
                }
                PropertyValueSpec::WeatherPillMargin { .. }
                | PropertyValueSpec::TaskButtonStatePlates { .. }
                | PropertyValueSpec::StartSideBySideOffset { .. } => {
                    for node in snapshot_nodes.values() {
                        if selector_matches(&rule.selector, node, &snapshot_nodes) {
                            let _ = self.apply_single_rule(
                                diag,
                                vts,
                                node.handle,
                                rule,
                                &snapshot_nodes,
                                false,
                                &mut inspected_cache,
                                &mut warnings,
                            );
                        }
                    }
                }
                _ => {}
            }
        }

        self.layout_tracker
            .finish_vsync_frame(any_target_moved, all_settled);
    }

    /// Ultra-fast `< 20 µs` check called from `LayoutUpdated` / `SizeChanged` when idle
    /// (`!is_rendering_active()`) so unrelated XAML ticks NEVER wake `CompositionTarget::Rendering`.
    fn has_live_pill_or_button_drift(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
    ) -> bool {
        // Fast zero-clone path when only `StartSideBySideOffset` is active (Start Menu Side-by-Side):
        // resolves header + target handles under lock without cloning ~2,000 `VisualNodeDto`s!
        let (needs_full_snapshot, sbs_checks) = {
            let Ok(st) = self.inner.lock() else {
                return false;
            };
            let mut full = false;
            let mut sbs: Vec<(InstanceHandle, f64, Option<f64>)> = Vec::new();
            for rule in &st.active_rules {
                match &rule.value {
                    PropertyValueSpec::CenterIconsPillMargin { .. }
                    | PropertyValueSpec::TaskButtonStatePlates { .. } => {
                        full = true;
                    }
                    PropertyValueSpec::StartSideBySideOffset {
                        header_name,
                        extra_top,
                        ..
                    } => {
                        if let Some(hdr) = st.nodes.values().find(|n| n.name == *header_name) {
                            for node in st.nodes.values() {
                                if selector_matches(&rule.selector, node, &st.nodes) {
                                    let prev = st.last_sbs_offset.get(&node.handle).copied();
                                    sbs.push((hdr.handle, *extra_top, prev));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            (full, sbs)
        };
        for (hdr_h, extra_top, prev) in sbs_checks {
            if let Some((_, hh)) = query_framework_actual_size(diag, hdr_h)
                && (20.0..=1200.0).contains(&hh)
            {
                let want_top = -(hh + extra_top);
                if prev.is_none_or(|p| (p - want_top).abs() >= 1.0) {
                    return true;
                }
            }
        }
        if !needs_full_snapshot {
            return false;
        }

        let (rules, snapshot_nodes, springs, tlb_states) = match self.inner.lock() {
            Ok(st) => (
                st.active_rules.clone(),
                st.nodes.clone(),
                st.pill_springs.clone(),
                st.last_tlb_state.clone(),
            ),
            Err(_) => return false,
        };
        for rule in &rules {
            match &rule.value {
                PropertyValueSpec::CenterIconsPillMargin {
                    container_name,
                    exclude_child_type,
                    pad_x,
                    min_left,
                    min_right,
                    ..
                } => {
                    for node in snapshot_nodes.values() {
                        if !selector_matches(&rule.selector, node, &snapshot_nodes) {
                            continue;
                        }
                        if let Some((tl, tw)) = self.compute_dynamic_pill_rect(
                            diag,
                            vts,
                            node.handle,
                            &snapshot_nodes,
                            container_name,
                            exclude_child_type,
                            *pad_x,
                            *min_left,
                            *min_right,
                        ) {
                            let drifted = springs.get(&node.handle).is_none_or(|s| {
                                (tl - s.target_left).abs() >= 0.35
                                    || (tw - s.target_width).abs() >= 0.35
                            });
                            if drifted {
                                return true;
                            }
                        }
                    }
                }
                PropertyValueSpec::TaskButtonStatePlates { .. } => {
                    for node in snapshot_nodes.values() {
                        if !selector_matches(&rule.selector, node, &snapshot_nodes) {
                            continue;
                        }
                        let state = detect_task_button_state(diag, node, &snapshot_nodes);
                        let prev = tlb_states.get(&node.handle).map(|x| x.0);
                        if prev != Some(state)
                            || (state > 0
                                && query_ui_opacity(diag, node.handle).is_some_and(|op| op < 0.98))
                        {
                            return true;
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn sync_dynamic_layout_subscriptions(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
        rules: &[XamlStyleRule],
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) {
        let mut size_targets: Vec<(InstanceHandle, EventSubKind)> = Vec::new();
        let mut layout_targets: Vec<(InstanceHandle, EventSubKind)> = Vec::new();

        for rule in rules {
            match &rule.value {
                PropertyValueSpec::CenterIconsPillMargin { container_name, .. } => {
                    for node in snapshot_nodes.values() {
                        if !selector_matches(&rule.selector, node, snapshot_nodes) {
                            continue;
                        }
                        let Some(frame_h) =
                            find_ancestor_by_type(node.handle, "TaskbarFrame", snapshot_nodes)
                        else {
                            continue;
                        };
                        let root_h =
                            find_root_grid_for_frame(frame_h, snapshot_nodes).unwrap_or(frame_h);
                        push_unique(&mut size_targets, (root_h, EventSubKind::SizeChanged));
                        if let Some(tray_h) = find_system_tray_handle(frame_h, snapshot_nodes) {
                            push_unique(&mut size_targets, (tray_h, EventSubKind::SizeChanged));
                        }
                        if let Some(wx_h) = find_weather_pill_handle(frame_h, snapshot_nodes) {
                            push_unique(&mut size_targets, (wx_h, EventSubKind::SizeChanged));
                        }

                        if let Some(rep) = snapshot_nodes.values().find(|n| {
                            n.name == *container_name
                                && has_ancestor_handle(n.handle, frame_h, snapshot_nodes)
                        }) {
                            push_unique(&mut size_targets, (rep.handle, EventSubKind::SizeChanged));
                            push_unique(
                                &mut layout_targets,
                                (rep.handle, EventSubKind::LayoutUpdated),
                            );
                            for child in snapshot_nodes.values().filter(|n| n.parent == rep.handle)
                            {
                                push_unique(
                                    &mut size_targets,
                                    (child.handle, EventSubKind::SizeChanged),
                                );
                            }
                        }
                    }
                }
                PropertyValueSpec::StartSideBySideOffset { header_name, .. } => {
                    // Subscribe ONLY to `SizeChanged` on `TopLevelHeader` (never global
                    // `LayoutUpdated`), so hover/scroll/folder ticks in Start Menu incur zero overhead!
                    for hdr in snapshot_nodes.values().filter(|n| n.name == *header_name) {
                        push_unique(&mut size_targets, (hdr.handle, EventSubKind::SizeChanged));
                    }
                }
                _ => {}
            }
        }

        // Also subscribe to `LayoutUpdated` on `TaskbarFrameRepeater` when only `TaskButtonStatePlates` is active.
        if layout_targets.is_empty() && rules.iter().any(is_dynamic_layout_rule) {
            for rep in snapshot_nodes
                .values()
                .filter(|n| n.name == "TaskbarFrameRepeater")
            {
                push_unique(
                    &mut layout_targets,
                    (rep.handle, EventSubKind::LayoutUpdated),
                );
            }
        }

        let mut all_targets = size_targets;
        for t in layout_targets {
            push_unique(&mut all_targets, t);
        }

        let w_self = Arc::downgrade(self);
        let w_diag = Arc::downgrade(diag);
        let w_vts = Arc::downgrade(vts);
        let on_event: Arc<dyn Fn() + Send + Sync + 'static> = Arc::new(move || {
            if let (Some(s), Some(d), Some(v)) =
                (w_self.upgrade(), w_diag.upgrade(), w_vts.upgrade())
            {
                if s.layout_tracker.is_rendering_active() {
                    // VSync burst is already running; its per-frame check extends automatically if moving.
                    return;
                }
                if s.has_live_pill_or_button_drift(&d, &v) {
                    s.trigger_vsync_burst(&d, &v);
                }
            }
        });
        self.layout_tracker
            .sync_subscriptions(diag, &all_targets, on_event);
    }

    /// Restores EVERY first-touch cached original XAML property instantaneously without restarting Explorer,
    /// unregisters all WinRT `SizeChanged`, `LayoutUpdated`, and `CompositionTarget::Rendering` tokens,
    /// and triggers a clean `UpdateLayout` visual refresh.
    pub fn revert_all(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
    ) -> (usize, Vec<String>, ApplyTimingsUs) {
        let t_total = std::time::Instant::now();
        let mut timings = ApplyTimingsUs::default();
        self.layout_tracker.unhook_all();
        self.folder_morph.revert_all();

        let (all_keys, snapshot_nodes) = match self.inner.lock() {
            Ok(mut st) => {
                st.active_preset = None;
                st.active_rules.clear();
                st.dirty_new_handles.clear();
                st.dynamic_pill_dirty = false;
                st.applied_handles.clear();
                st.applied_specs.clear();
                st.live_brushes.clear();
                st.pill_springs.clear();
                st.last_written_pill.clear();
                st.last_weather_margin.clear();
                st.last_tlb_state.clear();
                st.last_sbs_offset.clear();
                let keys: Vec<(InstanceHandle, u32)> = st.originals.keys().copied().collect();
                (keys, st.nodes.clone())
            }
            Err(_) => return (0, vec!["styler mutex poisoned".to_owned()], timings),
        };

        let mut warnings = Vec::new();
        let t_rev = std::time::Instant::now();
        let restored = self.restore_specific_keys(diag, vts, &all_keys, true, &mut warnings);
        timings.revert_us = t_rev.elapsed().as_micros() as u64;
        let t_lay = std::time::Instant::now();
        self.refresh_taskbar_layout(diag, &snapshot_nodes);
        timings.layout_us = t_lay.elapsed().as_micros() as u64;
        timings.total_ui_us = t_total.elapsed().as_micros() as u64;
        (restored, warnings, timings)
    }

    fn restore_specific_keys(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        keys: &[(InstanceHandle, u32)],
        remove_from_originals: bool,
        warnings: &mut Vec<String>,
    ) -> usize {
        let mut to_restore: Vec<((InstanceHandle, u32), OriginalPropValue, bool)> = Vec::new();
        if let Ok(mut st) = self.inner.lock() {
            for &key in keys {
                st.applied_handles.remove(&key);
                st.applied_specs.remove(&key);
                st.live_brushes.remove(&key);
                let is_tray_grid = st
                    .nodes
                    .get(&key.0)
                    .is_some_and(|n| n.name == "SystemTrayFrameGrid");
                if remove_from_originals {
                    if let Some(orig) = st.originals.remove(&key) {
                        to_restore.push((key, orig, is_tray_grid));
                    }
                } else if let Some(orig) = st.originals.get(&key) {
                    to_restore.push((key, clone_original_value(orig), is_tray_grid));
                }
            }
        }

        let mut restored = 0usize;
        for ((handle, prop_idx), orig, is_tray_grid) in to_restore {
            let res: Result<(), String> = match orig {
                OriginalPropValue::LocalInspectable(insp) => {
                    match register_or_get_handle(diag, &insp) {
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
                    // For `SystemTrayFrameGrid` (natively transparent/borderless StackPanel), explicitly
                    // reset transparent brush/zero border before clearing so no stale pill seam persists.
                    if is_tray_grid
                        && let Some((ty, def_val)) = default_fallback_for_property(&prop_name)
                        && let Ok(val_h) = create_instance(vts, ty, Some(def_val))
                    {
                        // SAFETY: Clears visual chrome on `SystemTrayFrameGrid` prior to `ClearProperty`.
                        let _ = unsafe {
                            (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_h, prop_idx)
                        };
                    }
                    // SAFETY: Clears local override so native Style/ThemeResource takes effect immediately.
                    let hr = unsafe { (vts.vtbl().ClearProperty)(vts.as_raw(), handle, prop_idx) };
                    let fe_reset = if matches!(
                        prop_name.as_str(),
                        "Width" | "Height" | "HorizontalAlignment" | "VerticalAlignment"
                    ) {
                        restore_framework_element_default(diag, handle, &prop_name)
                    } else {
                        false
                    };
                    if hr.is_ok()
                        || fe_reset
                        || restore_framework_element_default(diag, handle, &prop_name)
                    {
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
                        Err(format!(
                            "ClearProperty({prop_name}) hr=0x{:08X}",
                            hr.0 as u32
                        ))
                    }
                }
                OriginalPropValue::NativeTaskbarFallback { is_light } => {
                    let spec = native_taskbar_fallback_brush(is_light);
                    match self.create_value_handle(diag, vts, &spec, warnings) {
                        Ok((val_h, _)) => {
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
                Err(msg) => {
                    warnings.push(format!("revert handle=0x{handle:x} prop={prop_idx}: {msg}"))
                }
            }
        }
        restored
    }

    /// Fast O(1) property index resolution using `(type_name, prop_name)` cache + `GetPropertyIndex`
    /// (NEVER calls `GetPropertyValuesChain`!).
    fn resolve_prop_index_fast(
        &self,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        type_name: &str,
        prop_name: &str,
    ) -> Option<u32> {
        if !type_name.is_empty()
            && let Ok(st) = self.inner.lock()
            && let Some(&idx) = st
                .prop_index_cache
                .get(&(type_name.to_owned(), prop_name.to_owned()))
        {
            return Some(idx);
        }
        if let Ok(idx) = get_property_index(vts, handle, prop_name) {
            if !type_name.is_empty()
                && let Ok(mut st) = self.inner.lock()
            {
                st.prop_index_cache
                    .insert((type_name.to_owned(), prop_name.to_owned()), idx);
            }
            return Some(idx);
        }
        // Fallback only on cold first encounter of `(type_name, prop_name)`: cache ALL property
        // indices returned by this single `GetPropertyValuesChain` so future lookups are O(1)!
        let props = self.inspect_element(vts, handle).ok()?;
        let mut found = None;
        if !type_name.is_empty()
            && let Ok(mut st) = self.inner.lock()
        {
            for p in &props {
                if !p.overridden && !p.property_name.is_empty() {
                    st.prop_index_cache
                        .entry((type_name.to_owned(), p.property_name.clone()))
                        .or_insert(p.index);
                    if p.property_name == prop_name && found.is_none() {
                        found = Some(p.index);
                    }
                }
            }
        } else {
            found = props
                .into_iter()
                .find(|p| !p.overridden && p.property_name == prop_name)
                .map(|p| p.index);
        }
        found
    }

    /// Captures the untouched first-touch baseline for `(handle, prop_idx)` ONCE, reusing
    /// `inspected_cache` so multi-rule targets call `GetPropertyValuesChain` at most ONCE total!
    #[allow(clippy::too_many_arguments)]
    fn ensure_original_captured_fast(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        prop_idx: u32,
        prop_name: &str,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        inspected_cache: &mut HashMap<InstanceHandle, Vec<PropertyInfoDto>>,
    ) {
        let already_cached = self
            .inner
            .lock()
            .map(|st| st.originals.contains_key(&(handle, prop_idx)))
            .unwrap_or(true);
        if already_cached {
            return;
        }
        let props = inspected_cache.entry(handle).or_insert_with(|| {
            let list = self.inspect_element(vts, handle).unwrap_or_default();
            if let Some(node) = snapshot_nodes.get(&handle)
                && !node.type_name.is_empty()
                && let Ok(mut st) = self.inner.lock()
            {
                for p in &list {
                    if !p.overridden && !p.property_name.is_empty() {
                        st.prop_index_cache
                            .entry((node.type_name.clone(), p.property_name.clone()))
                            .or_insert(p.index);
                    }
                }
            }
            list
        });
        let prop_info = props
            .iter()
            .find(|p| !p.overridden && p.index == prop_idx)
            .cloned()
            .unwrap_or_else(|| PropertyInfoDto {
                index: prop_idx,
                property_name: prop_name.to_owned(),
                declaring_type: String::new(),
                value_type: String::new(),
                value: String::new(),
                base_source: BaseValueSource::Default as i32,
                overridden: false,
            });
        let node_name = snapshot_nodes
            .get(&handle)
            .map(|n| n.name.as_str())
            .unwrap_or("");
        let orig = self.capture_original_property(diag, vts, handle, node_name, &prop_info);
        if let Ok(mut st) = self.inner.lock() {
            st.originals.entry((handle, prop_idx)).or_insert(orig);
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
        inspected_cache: &mut HashMap<InstanceHandle, Vec<PropertyInfoDto>>,
        warnings: &mut Vec<String>,
    ) -> Result<(Vec<u32>, bool), String> {
        let node_type = snapshot_nodes
            .get(&handle)
            .map(|n| n.type_name.as_str())
            .unwrap_or("");

        match &rule.value {
            PropertyValueSpec::CenterIconsPillMargin {
                container_name,
                exclude_child_type,
                pad_x,
                top,
                bottom,
                min_left,
                min_right,
            } => {
                return self.apply_dynamic_pill_geometry(
                    diag,
                    vts,
                    handle,
                    node_type,
                    snapshot_nodes,
                    container_name,
                    exclude_child_type,
                    *pad_x,
                    *top,
                    *bottom,
                    *min_left,
                    *min_right,
                    force_dynamic,
                    inspected_cache,
                );
            }
            PropertyValueSpec::WeatherPillMargin {
                pad_left,
                pad_right,
                top,
                bottom,
                min_left,
            } => {
                return self.apply_weather_pill_margin(
                    diag,
                    vts,
                    handle,
                    node_type,
                    snapshot_nodes,
                    *pad_left,
                    *pad_right,
                    *top,
                    *bottom,
                    *min_left,
                    force_dynamic,
                    inspected_cache,
                );
            }
            PropertyValueSpec::TaskButtonStatePlates {
                active_bg,
                active_border,
                running_bg,
                running_border,
                inactive_bg,
                inactive_border,
            } => {
                return self.apply_task_button_state_plates(
                    diag,
                    vts,
                    handle,
                    node_type,
                    snapshot_nodes,
                    active_bg,
                    active_border,
                    running_bg,
                    running_border,
                    inactive_bg,
                    inactive_border,
                    force_dynamic,
                    inspected_cache,
                    warnings,
                );
            }
            PropertyValueSpec::StartSideBySideOffset {
                header_name,
                left,
                right,
                bottom,
                extra_top,
            } => {
                return self.apply_start_sbs_offset(
                    diag,
                    vts,
                    handle,
                    node_type,
                    snapshot_nodes,
                    header_name,
                    *left,
                    *right,
                    *bottom,
                    *extra_top,
                    force_dynamic,
                    inspected_cache,
                );
            }
            PropertyValueSpec::FolderMorphAnimation { .. } => {
                return Ok((Vec::new(), false));
            }
            _ => {}
        }

        let prop_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, &rule.property)
            .ok_or_else(|| format!("property '{}' not found on element", rule.property))?;

        // 0ms no-op diff skip when the exact same spec is already active on `(handle, prop_idx)`.
        let is_brush = matches!(
            rule.value,
            PropertyValueSpec::SolidColorBrush { .. }
                | PropertyValueSpec::AcrylicBrush { .. }
                | PropertyValueSpec::LinearGradientBrush { .. }
        );
        if let Ok(st) = self.inner.lock()
            && st.applied_specs.get(&(handle, prop_idx)) == Some(&rule.value)
        {
            let still_valid = if is_brush {
                st.applied_handles
                    .get(&(handle, prop_idx))
                    .is_some_and(|&expected| {
                        let mut cur: InstanceHandle = 0;
                        // SAFETY: Fast handle equality check on XAML UI thread.
                        unsafe {
                            (vts.vtbl().GetProperty)(vts.as_raw(), handle, prop_idx, &raw mut cur)
                        }
                        .is_ok()
                            && cur == expected
                    })
            } else {
                true
            };
            if still_valid {
                return Ok((vec![prop_idx], false));
            }
        }

        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            prop_idx,
            &rule.property,
            snapshot_nodes,
            inspected_cache,
        );

        // Fast-path: mutate an existing Deskr-owned live `AcrylicBrush` or `SolidColorBrush` IN-PLACE!
        if is_brush {
            let live_hit = self.inner.lock().ok().and_then(|st| {
                let expected = *st.applied_handles.get(&(handle, prop_idx))?;
                let brush = st.live_brushes.get(&(handle, prop_idx))?;
                let ok = try_mutate_live_brush_in_place(
                    diag,
                    vts,
                    handle,
                    prop_idx,
                    expected,
                    brush,
                    &rule.value,
                );
                ok.then_some(())
            });
            if live_hit.is_some() {
                if let Ok(mut st) = self.inner.lock() {
                    st.applied_specs
                        .insert((handle, prop_idx), rule.value.clone());
                }
                return Ok((vec![prop_idx], true));
            }
        }

        match &rule.value {
            PropertyValueSpec::Clear => {
                // SAFETY: Clears property override on live element handle.
                let hr = unsafe { (vts.vtbl().ClearProperty)(vts.as_raw(), handle, prop_idx) };
                if hr.is_ok() {
                    if let Ok(mut st) = self.inner.lock() {
                        st.applied_handles.insert((handle, prop_idx), 0);
                        st.applied_specs
                            .insert((handle, prop_idx), PropertyValueSpec::Clear);
                        st.live_brushes.remove(&(handle, prop_idx));
                    }
                    Ok((vec![prop_idx], true))
                } else {
                    Err(format!("ClearProperty hr=0x{:08X}", hr.0 as u32))
                }
            }
            spec => {
                let (val_handle, pinned_brush) =
                    self.create_value_handle(diag, vts, spec, warnings)?;
                // SAFETY: Applies newly constructed XAML value handle to `prop_idx`.
                let hr =
                    unsafe { (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_handle, prop_idx) };
                if hr.is_ok() {
                    let mut tracked_handle = val_handle;
                    let mut tracked_brush = pinned_brush;
                    if is_brush {
                        let mut live_h: InstanceHandle = 0;
                        // SAFETY: Reads back canonical brush handle so `reapply_active` never
                        // spuriously rebuilds brushes when XAML normalizes `CreateInstance` handles.
                        let ghr = unsafe {
                            (vts.vtbl().GetProperty)(
                                vts.as_raw(),
                                handle,
                                prop_idx,
                                &raw mut live_h,
                            )
                        };
                        if ghr.is_ok() && live_h != 0 && live_h != val_handle {
                            tracked_handle = live_h;
                            tracked_brush = pin_inspectable_handle(diag, live_h).or(tracked_brush);
                        }
                    }
                    if let Ok(mut st) = self.inner.lock() {
                        st.applied_handles
                            .insert((handle, prop_idx), tracked_handle);
                        st.applied_specs.insert((handle, prop_idx), spec.clone());
                        if let Some(com) = tracked_brush {
                            st.live_brushes.insert((handle, prop_idx), com);
                        } else {
                            st.live_brushes.remove(&(handle, prop_idx));
                        }
                    }
                    Ok((vec![prop_idx], true))
                } else {
                    Err(format!(
                        "SetProperty({}) hr=0x{:08X}",
                        rule.property, hr.0 as u32
                    ))
                }
            }
        }
    }

    /// Dynamically computes tight horizontal bounds `[min_x, max_x]` of visible center-strip items
    /// via `UIElement::TransformToVisual(RootGrid)` and initializes/updates the spring-tracked
    /// `HorizontalAlignment = Left`, `Width`, and `Margin` on `BackgroundFill`.
    #[allow(clippy::too_many_arguments)]
    fn apply_dynamic_pill_geometry(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        node_type: &str,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        container_name: &str,
        exclude_child_type: &str,
        pad_x: f64,
        top: f64,
        bottom: f64,
        min_left: f64,
        min_right: f64,
        force: bool,
        inspected_cache: &mut HashMap<InstanceHandle, Vec<PropertyInfoDto>>,
    ) -> Result<(Vec<u32>, bool), String> {
        let halign_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, "HorizontalAlignment")
            .ok_or_else(|| "HorizontalAlignment not found on dynamic pill target".to_owned())?;
        let width_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, "Width")
            .ok_or_else(|| "Width not found on dynamic pill target".to_owned())?;
        let margin_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, "Margin")
            .ok_or_else(|| "Margin not found on dynamic pill target".to_owned())?;

        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            halign_idx,
            "HorizontalAlignment",
            snapshot_nodes,
            inspected_cache,
        );
        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            width_idx,
            "Width",
            snapshot_nodes,
            inspected_cache,
        );
        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            margin_idx,
            "Margin",
            snapshot_nodes,
            inspected_cache,
        );

        let keys = vec![halign_idx, width_idx, margin_idx];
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
            return Ok((keys, false));
        };

        if !force
            && let Ok(st) = self.inner.lock()
            && let Some(&(lx, lw)) = st.last_written_pill.get(&handle)
            && (pill_left - lx).abs() < 0.5
            && (pill_width - lw).abs() < 0.5
        {
            return Ok((keys, false));
        }

        let _ = set_framework_element_halign(diag, handle, 0); // HorizontalAlignment::Left
        let _ = set_framework_element_width(diag, handle, pill_width);
        let _ = set_framework_element_margin(
            diag,
            handle,
            WinRtThickness {
                left: pill_left,
                top,
                right: 0.0,
                bottom,
            },
        );

        if let Ok(mut st) = self.inner.lock() {
            st.applied_handles.insert((handle, halign_idx), 0);
            st.applied_handles.insert((handle, width_idx), 0);
            st.applied_handles.insert((handle, margin_idx), 0);
            st.pill_springs
                .insert(handle, PillSpringState::snapped(pill_left, pill_width));
            st.last_written_pill.insert(handle, (pill_left, pill_width));
        }
        Ok((keys, true))
    }

    /// Dynamically measures the Weather pill's live icon + visible text bounds inside
    /// `AugmentedEntryPointContentGrid` so left/right padding is balanced (zero 50px dead tail)
    /// and vertical geometry matches the center pill & System Tray (`42px` exact).
    #[allow(clippy::too_many_arguments)]
    fn apply_weather_pill_margin(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        node_type: &str,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        pad_left: f64,
        pad_right: f64,
        top: f64,
        bottom: f64,
        min_left: f64,
        force: bool,
        inspected_cache: &mut HashMap<InstanceHandle, Vec<PropertyInfoDto>>,
    ) -> Result<(Vec<u32>, bool), String> {
        let margin_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, "Margin")
            .ok_or_else(|| "Margin not found on Weather pill".to_owned())?;
        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            margin_idx,
            "Margin",
            snapshot_nodes,
            inspected_cache,
        );

        let (ml, mt, mr, mb) = self
            .compute_weather_pill_margin(
                diag,
                handle,
                snapshot_nodes,
                pad_left,
                pad_right,
                top,
                bottom,
                min_left,
            )
            .unwrap_or((-4.0, top - 4.0, 24.0, bottom - 4.0));

        if !force
            && let Ok(st) = self.inner.lock()
            && let Some(&(pl, pt, pr, pb)) = st.last_weather_margin.get(&handle)
            && (ml - pl).abs() < 0.5
            && (mt - pt).abs() < 0.5
            && (mr - pr).abs() < 0.5
            && (mb - pb).abs() < 0.5
        {
            return Ok((vec![margin_idx], false));
        }

        let ok = set_framework_element_margin(
            diag,
            handle,
            WinRtThickness {
                left: ml,
                top: mt,
                right: mr,
                bottom: mb,
            },
        );
        if !ok {
            let s = format!("{ml:.1},{mt:.1},{mr:.1},{mb:.1}");
            let vh = create_instance(vts, "Windows.UI.Xaml.Thickness", Some(&s))
                .map_err(|hr| format!("CreateInstance(Thickness, {s}) hr=0x{:08X}", hr.0 as u32))?;
            // SAFETY: Applies Weather pill margin fallback via `IVisualTreeService3::SetProperty`.
            let hr = unsafe { (vts.vtbl().SetProperty)(vts.as_raw(), handle, vh, margin_idx) };
            if !hr.is_ok() {
                return Err(format!(
                    "SetProperty(Weather Margin) hr=0x{:08X}",
                    hr.0 as u32
                ));
            }
        }
        if let Ok(mut st) = self.inner.lock() {
            st.applied_handles.insert((handle, margin_idx), 0);
            st.last_weather_margin.insert(handle, (ml, mt, mr, mb));
        }
        Ok((vec![margin_idx], true))
    }

    /// Consistently styles `TaskListButton > Border#BackgroundElement` across ALL running & active
    /// apps (keeping proportional rounded plates visible and distinguishing active vs running vs idle).
    #[allow(clippy::too_many_arguments)]
    fn apply_task_button_state_plates(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        node_type: &str,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        active_bg: &str,
        active_border: &str,
        running_bg: &str,
        running_border: &str,
        inactive_bg: &str,
        inactive_border: &str,
        force: bool,
        inspected_cache: &mut HashMap<InstanceHandle, Vec<PropertyInfoDto>>,
        warnings: &mut Vec<String>,
    ) -> Result<(Vec<u32>, bool), String> {
        let bg_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, "Background")
            .ok_or_else(|| "Background not found on TaskListButton BackgroundElement".to_owned())?;
        let brd_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, "BorderBrush")
            .ok_or_else(|| {
                "BorderBrush not found on TaskListButton BackgroundElement".to_owned()
            })?;
        let op_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, "Opacity")
            .ok_or_else(|| "Opacity not found on TaskListButton BackgroundElement".to_owned())?;

        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            bg_idx,
            "Background",
            snapshot_nodes,
            inspected_cache,
        );
        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            brd_idx,
            "BorderBrush",
            snapshot_nodes,
            inspected_cache,
        );
        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            op_idx,
            "Opacity",
            snapshot_nodes,
            inspected_cache,
        );

        let keys = vec![bg_idx, brd_idx, op_idx];
        let Some(node) = snapshot_nodes.get(&handle) else {
            return Ok((keys, false));
        };
        let state = detect_task_button_state(diag, node, snapshot_nodes);
        let (target_bg, target_brd) = match state {
            2 => (active_bg, active_border),
            1 => (running_bg, running_border),
            _ => (inactive_bg, inactive_border),
        };

        let cur_op = query_ui_opacity(diag, handle).unwrap_or(1.0);
        let same_as_last = !force
            && cur_op >= 0.98
            && self.inner.lock().ok().is_some_and(|st| {
                st.last_tlb_state
                    .get(&handle)
                    .is_some_and(|(ps, pbg, pbrd)| {
                        *ps == state && pbg == target_bg && pbrd == target_brd
                    })
            });
        if same_as_last {
            return Ok((keys, false));
        }

        // Force Opacity = 1.0 so Windows 11's stale unfocused `Opacity=0` never hides running plates!
        if (cur_op < 0.99 || force)
            && let Ok(op_h) = create_instance(vts, "Windows.Foundation.Double", Some("1"))
        {
            // SAFETY: Ensures `BackgroundElement.Opacity = 1.0` on XAML UI thread.
            let _ = unsafe { (vts.vtbl().SetProperty)(vts.as_raw(), handle, op_h, op_idx) };
            if let Ok(mut st) = self.inner.lock() {
                st.applied_handles.insert((handle, op_idx), op_h);
            }
        }

        self.apply_solid_brush_prop_fast(diag, vts, handle, bg_idx, target_bg, warnings)?;
        self.apply_solid_brush_prop_fast(diag, vts, handle, brd_idx, target_brd, warnings)?;

        if let Ok(mut st) = self.inner.lock() {
            st.last_tlb_state
                .insert(handle, (state, target_bg.to_owned(), target_brd.to_owned()));
        }
        Ok((keys, true))
    }

    fn apply_solid_brush_prop_fast(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        prop_idx: u32,
        color: &str,
        warnings: &mut Vec<String>,
    ) -> Result<(), String> {
        let spec = PropertyValueSpec::SolidColorBrush {
            color: color.to_owned(),
        };
        let mutated_in_place = self.inner.lock().ok().is_some_and(|st| {
            let Some(&expected) = st.applied_handles.get(&(handle, prop_idx)) else {
                return false;
            };
            let Some(brush) = st.live_brushes.get(&(handle, prop_idx)) else {
                return false;
            };
            try_mutate_live_brush_in_place(diag, vts, handle, prop_idx, expected, brush, &spec)
        });
        if mutated_in_place {
            return Ok(());
        }
        let (val_h, pinned) = self.create_value_handle(diag, vts, &spec, warnings)?;
        // SAFETY: Applies `SolidColorBrush` handle onto `(handle, prop_idx)`.
        let hr = unsafe { (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_h, prop_idx) };
        if hr.is_ok() {
            if let Ok(mut st) = self.inner.lock() {
                st.applied_handles.insert((handle, prop_idx), val_h);
                if let Some(com) = pinned {
                    st.live_brushes.insert((handle, prop_idx), com);
                }
            }
            Ok(())
        } else {
            Err(format!(
                "SetProperty(solid {color}) hr=0x{:08X}",
                hr.0 as u32
            ))
        }
    }

    fn capture_original_property(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        node_name: &str,
        prop_info: &PropertyInfoDto,
    ) -> OriginalPropValue {
        if node_name == "BackgroundStroke"
            && prop_info.property_name == "Visibility"
            && prop_info.value == "1"
        {
            return OriginalPropValue::ClearLocalOverride {
                prop_name: prop_info.property_name.clone(),
            };
        }

        if prop_info.base_source == BaseValueSource::Local as i32 {
            if node_name == "BackgroundFill"
                && prop_info.property_name == "Fill"
                && self.is_brush_fully_transparent(vts, &prop_info.value)
            {
                let is_light = self
                    .inspect_element(vts, handle)
                    .ok()
                    .and_then(|ps| {
                        ps.into_iter()
                            .find(|p| !p.overridden && p.property_name == "ActualTheme")
                    })
                    .is_some_and(|p| p.value == "1");
                return OriginalPropValue::NativeTaskbarFallback { is_light };
            }

            let mut orig_val: InstanceHandle = 0;
            // SAFETY: Queries current local property value handle before mutation.
            let hr = unsafe {
                (vts.vtbl().GetProperty)(vts.as_raw(), handle, prop_info.index, &raw mut orig_val)
            };
            if hr.is_ok()
                && orig_val != 0
                && let Some(pinned) = pin_inspectable_handle(diag, orig_val)
            {
                return OriginalPropValue::LocalInspectable(pinned);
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
        if let Some(color) = props
            .iter()
            .find(|p| !p.overridden && p.property_name == "Color")
        {
            let v = color.value.trim();
            return v.eq_ignore_ascii_case("Transparent")
                || v.starts_with("#00")
                || v.eq_ignore_ascii_case("#00000000");
        }
        false
    }

    fn create_value_handle(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        spec: &PropertyValueSpec,
        _warnings: &mut Vec<String>,
    ) -> Result<(InstanceHandle, Option<ComPtr<IUnknownVtbl>>), String> {
        match spec {
            PropertyValueSpec::SolidColorBrush { color } => {
                let h = create_instance(vts, "Windows.UI.Xaml.Media.SolidColorBrush", Some(color))
                    .map_err(|hr| {
                        format!(
                            "CreateInstance(SolidColorBrush, {color}) hr=0x{:08X}",
                            hr.0 as u32
                        )
                    })?;
                let pinned = pin_inspectable_handle(diag, h);
                Ok((h, pinned))
            }
            PropertyValueSpec::AcrylicBrush {
                background_source,
                tint_color,
                tint_opacity,
                tint_luminosity_opacity,
                fallback_color,
                opacity,
            } => {
                let (h, com) = create_acrylic_brush_fast(
                    diag,
                    vts,
                    background_source,
                    tint_color,
                    *tint_opacity,
                    *tint_luminosity_opacity,
                    fallback_color,
                    *opacity,
                )?;
                Ok((h, Some(com)))
            }
            PropertyValueSpec::LinearGradientBrush {
                start_point,
                end_point,
                stops,
                opacity,
            } => {
                let (h, com) = create_linear_gradient_brush_fast(
                    diag,
                    vts,
                    *start_point,
                    *end_point,
                    stops,
                    *opacity,
                )?;
                Ok((h, Some(com)))
            }
            PropertyValueSpec::CornerRadius { value } => {
                let h = create_instance(vts, "Windows.UI.Xaml.CornerRadius", Some(value)).map_err(
                    |hr| {
                        format!(
                            "CreateInstance(CornerRadius, {value}) hr=0x{:08X}",
                            hr.0 as u32
                        )
                    },
                )?;
                Ok((h, None))
            }
            PropertyValueSpec::Thickness { value } => {
                let h = create_instance(vts, "Windows.UI.Xaml.Thickness", Some(value)).map_err(
                    |hr| {
                        format!(
                            "CreateInstance(Thickness, {value}) hr=0x{:08X}",
                            hr.0 as u32
                        )
                    },
                )?;
                Ok((h, None))
            }
            PropertyValueSpec::Visibility { value } => {
                let h = create_instance(vts, "Windows.UI.Xaml.Visibility", Some(value)).map_err(
                    |hr| {
                        format!(
                            "CreateInstance(Visibility, {value}) hr=0x{:08X}",
                            hr.0 as u32
                        )
                    },
                )?;
                Ok((h, None))
            }
            PropertyValueSpec::Double { value } => {
                let h =
                    create_instance(vts, "Windows.Foundation.Double", Some(&format!("{value}")))
                        .map_err(|hr| {
                            format!("CreateInstance(Double, {value}) hr=0x{:08X}", hr.0 as u32)
                        })?;
                Ok((h, None))
            }
            PropertyValueSpec::Int32 { value } => {
                let h = create_instance(vts, "Windows.Foundation.Int32", Some(&format!("{value}")))
                    .map_err(|hr| {
                        format!("CreateInstance(Int32, {value}) hr=0x{:08X}", hr.0 as u32)
                    })?;
                Ok((h, None))
            }
            PropertyValueSpec::Boolean { value } => {
                let s = if *value { "True" } else { "False" };
                let h =
                    create_instance(vts, "Windows.Foundation.Boolean", Some(s)).map_err(|hr| {
                        format!("CreateInstance(Boolean, {s}) hr=0x{:08X}", hr.0 as u32)
                    })?;
                Ok((h, None))
            }
            PropertyValueSpec::HorizontalAlignment { value } => {
                let h = create_instance(vts, "Windows.UI.Xaml.HorizontalAlignment", Some(value))
                    .map_err(|hr| {
                        format!(
                            "CreateInstance(HorizontalAlignment, {value}) hr=0x{:08X}",
                            hr.0 as u32
                        )
                    })?;
                Ok((h, None))
            }
            PropertyValueSpec::VerticalAlignment { value } => {
                let h = create_instance(vts, "Windows.UI.Xaml.VerticalAlignment", Some(value))
                    .map_err(|hr| {
                        format!(
                            "CreateInstance(VerticalAlignment, {value}) hr=0x{:08X}",
                            hr.0 as u32
                        )
                    })?;
                Ok((h, None))
            }
            PropertyValueSpec::ElementTheme { value } => {
                let h = create_instance(vts, "Windows.UI.Xaml.ElementTheme", Some(value)).map_err(
                    |hr| {
                        format!(
                            "CreateInstance(ElementTheme, {value}) hr=0x{:08X}",
                            hr.0 as u32
                        )
                    },
                )?;
                Ok((h, None))
            }
            PropertyValueSpec::Raw { type_name, value } => {
                let val_opt = (!value.is_empty()).then_some(value.as_str());
                let h = create_instance(vts, type_name, val_opt).map_err(|hr| {
                    format!(
                        "CreateInstance({type_name}, {value}) hr=0x{:08X}",
                        hr.0 as u32
                    )
                })?;
                Ok((h, None))
            }
            PropertyValueSpec::CenterIconsPillMargin { .. }
            | PropertyValueSpec::WeatherPillMargin { .. }
            | PropertyValueSpec::TaskButtonStatePlates { .. }
            | PropertyValueSpec::StartSideBySideOffset { .. }
            | PropertyValueSpec::FolderMorphAnimation { .. }
            | PropertyValueSpec::Clear => Err("composite spec handled directly".to_owned()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_start_sbs_offset(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        vts: &ComPtr<IVisualTreeService3Vtbl>,
        handle: InstanceHandle,
        node_type: &str,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        header_name: &str,
        left: f64,
        right: f64,
        bottom: f64,
        extra_top: f64,
        force: bool,
        inspected_cache: &mut HashMap<InstanceHandle, Vec<PropertyInfoDto>>,
    ) -> Result<(Vec<u32>, bool), String> {
        let Some(hdr) = snapshot_nodes.values().find(|n| n.name == header_name) else {
            return Err(format!("header '{header_name}' not found"));
        };
        let header_h = query_framework_actual_size(diag, hdr.handle)
            .map(|(_, h)| h)
            .filter(|&h| (20.0..=1200.0).contains(&h))
            .unwrap_or(240.0);
        let top = -(header_h + extra_top);
        let prop_idx = self
            .resolve_prop_index_fast(vts, handle, node_type, "Margin")
            .ok_or_else(|| "Margin property not found on ItemsWrapGrid".to_owned())?;
        self.ensure_original_captured_fast(
            diag,
            vts,
            handle,
            prop_idx,
            "Margin",
            snapshot_nodes,
            inspected_cache,
        );
        let same = !force
            && self
                .inner
                .lock()
                .ok()
                .and_then(|st| st.last_sbs_offset.get(&handle).copied())
                .is_some_and(|p| (p - top).abs() < 1.0);
        if same {
            return Ok((vec![prop_idx], false));
        }
        let thick_str = format!("{left:.1},{top:.1},{right:.1},{bottom:.1}");
        let val_h =
            create_instance(vts, "Windows.UI.Xaml.Thickness", Some(&thick_str)).map_err(|hr| {
                format!(
                    "CreateInstance(Thickness, {thick_str}) hr=0x{:08X}",
                    hr.0 as u32
                )
            })?;
        // SAFETY: Sets negative top Margin on `AllAppsGrid > ItemsWrapGrid` on UI thread.
        let hr = unsafe { (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_h, prop_idx) };
        if !hr.is_ok() {
            return Err(format!("SetProperty(Margin) hr=0x{:08X}", hr.0 as u32));
        }
        if let Ok(mut st) = self.inner.lock() {
            st.applied_handles.insert((handle, prop_idx), val_h);
            st.last_sbs_offset.insert(handle, top);
        }
        Ok((vec![prop_idx], true))
    }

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
        let root_handle =
            find_root_grid_for_frame(frame_handle, snapshot_nodes).unwrap_or(frame_handle);
        let container = snapshot_nodes.values().find(|n| {
            n.name == container_name && has_ancestor_handle(n.handle, frame_handle, snapshot_nodes)
        })?;

        let root_ui = query_ui_element(diag, root_handle)?;
        let (root_w, root_h) = query_framework_actual_size(diag, root_handle).or_else(|| {
            let props = self.inspect_element(vts, frame_handle).ok()?;
            let w = props
                .iter()
                .find(|p| !p.overridden && p.property_name == "ActualWidth")
                .and_then(|p| p.value.parse::<f64>().ok())?;
            let h = props
                .iter()
                .find(|p| !p.overridden && p.property_name == "ActualHeight")
                .and_then(|p| p.value.parse::<f64>().ok())
                .unwrap_or(48.0);
            Some((w, h))
        })?;
        if root_w < 120.0 || root_h < 16.0 {
            return None;
        }

        let min_live_h = (root_h - 6.0).max(24.0);
        let mut spans: Vec<(f64, f64)> = Vec::new();
        for child in snapshot_nodes
            .values()
            .filter(|n| n.parent == container.handle)
        {
            if !exclude_child_type.is_empty() && type_matches(exclude_child_type, &child.type_name)
            {
                continue;
            }
            // Exclude recycled `ItemsRepeater` ghost buttons (Build 26300 keeps closed buttons at 44x32!).
            if let Some(r) = measure_element_in_visual(diag, child.handle, &root_ui)
                && r.w > 1.0
                && r.h >= min_live_h
                && r.x >= -2.0
                && r.x + r.w <= root_w + 6.0
                && r.y >= -4.0
                && r.y < root_h
            {
                spans.push((r.x, r.x + r.w));
            }
        }

        let wx_span = find_weather_pill_handle(frame_handle, snapshot_nodes)
            .and_then(|h| measure_element_in_visual(diag, h, &root_ui))
            .filter(|r| r.w > 1.0 && r.x >= -2.0 && r.x + r.w <= root_w + 4.0)
            .map(|r| (r.x, r.x + r.w));

        let tray_span = find_system_tray_handle(frame_handle, snapshot_nodes)
            .and_then(|h| measure_element_in_visual(diag, h, &root_ui))
            .filter(|r| r.w > 1.0 && r.x >= 0.0 && r.x <= root_w + 4.0)
            .map(|r| (r.x, r.x + r.w));

        calculate_dynamic_pill_geometry(
            root_w, &spans, pad_x, min_left, min_right, wx_span, tray_span,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_weather_pill_margin(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        bg_handle: InstanceHandle,
        snapshot_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        pad_left: f64,
        pad_right: f64,
        top: f64,
        bottom: f64,
        min_left: f64,
    ) -> Option<(f64, f64, f64, f64)> {
        let frame_h = find_ancestor_by_type(bg_handle, "TaskbarFrame", snapshot_nodes)?;
        let root_h = find_root_grid_for_frame(frame_h, snapshot_nodes).unwrap_or(frame_h);
        let root_ui = query_ui_element(diag, root_h)?;
        let (_, root_height) = query_framework_actual_size(diag, root_h)?;

        let panel_h = snapshot_nodes.get(&bg_handle)?.parent;
        let panel_rect = measure_element_in_visual(diag, panel_h, &root_ui)?;

        // Measure `ExperienceToggleButtonRootPanel`'s inner layout slot (`Padding` defaults to 6,4,2,4).
        let (p_left, p_top, p_right, p_bottom) = (6.0, 4.0, 2.0, 4.0);
        let slot_x0 = panel_rect.x + p_left;
        let slot_y0 = panel_rect.y + p_top;
        let slot_x1 = panel_rect.x + panel_rect.w - p_right;
        let slot_y1 = panel_rect.y + panel_rect.h - p_bottom;

        // Measure actual visible icon (`Image`) and text (`TextBlock`) ink bounds inside Weather.
        let wx_btn_h =
            find_ancestor_by_type(bg_handle, "AugmentedEntryPointButton", snapshot_nodes)?;
        let mut content_min_x = f64::INFINITY;
        let mut content_max_x = f64::NEG_INFINITY;
        for node in snapshot_nodes.values() {
            let is_visual_leaf = type_matches("TextBlock", &node.type_name)
                || type_matches("Image", &node.type_name);
            if !is_visual_leaf || !has_ancestor_handle(node.handle, wx_btn_h, snapshot_nodes) {
                continue;
            }
            if let Some(r) = measure_element_in_visual(diag, node.handle, &root_ui)
                && r.w > 2.0
                && r.h > 2.0
                && r.x >= panel_rect.x - 4.0
                && r.x + r.w <= panel_rect.x + panel_rect.w + 8.0
                && r.y >= -2.0
                && r.y < root_height
            {
                content_min_x = content_min_x.min(r.x);
                content_max_x = content_max_x.max(r.x + r.w);
            }
        }

        if !content_min_x.is_finite()
            || !content_max_x.is_finite()
            || content_max_x <= content_min_x
        {
            return None;
        }

        Some(calculate_weather_pill_margin_values(
            (slot_x0, slot_y0, slot_x1, slot_y1),
            root_height,
            (content_min_x, content_max_x),
            pad_left,
            pad_right,
            top,
            bottom,
            min_left,
        ))
    }

    fn apply_folder_morph_rule(
        self: &Arc<Self>,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
        handle: InstanceHandle,
        spec: &PropertyValueSpec,
    ) -> Result<bool, String> {
        let PropertyValueSpec::FolderMorphAnimation {
            open_scale,
            close_scale,
            offset_y,
            damping_ratio,
            period_ms,
            fade_ms,
            scrim_only,
            full_canvas,
            open_ms,
            close_ms,
            recede_scale,
        } = spec
        else {
            return Ok(false);
        };
        let w_self = Arc::downgrade(self);
        let nodes_fn = Arc::new(move || {
            w_self
                .upgrade()
                .and_then(|s| s.inner.lock().ok().map(|st| st.nodes.clone()))
                .unwrap_or_default()
        });
        self.folder_morph.apply(
            diag,
            vts,
            handle,
            &FolderMorphParams {
                open_scale: *open_scale,
                close_scale: *close_scale,
                offset_y: *offset_y,
                damping_ratio: *damping_ratio,
                period_ms: *period_ms,
                fade_ms: *fade_ms,
                scrim_only: *scrim_only,
                full_canvas: *full_canvas,
                open_ms: *open_ms,
                close_ms: *close_ms,
                recede_scale: *recede_scale,
            },
            nodes_fn,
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
                || type_matches("StartBlendedFlexFrame", &node.type_name)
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

fn is_dynamic_layout_rule(rule: &XamlStyleRule) -> bool {
    matches!(
        rule.value,
        PropertyValueSpec::CenterIconsPillMargin { .. }
            | PropertyValueSpec::WeatherPillMargin { .. }
            | PropertyValueSpec::TaskButtonStatePlates { .. }
            | PropertyValueSpec::StartSideBySideOffset { .. }
    )
}

fn is_structural_property(prop: &str) -> bool {
    matches!(
        prop,
        "Margin"
            | "Padding"
            | "Visibility"
            | "Width"
            | "Height"
            | "MaxWidth"
            | "MaxHeight"
            | "MinWidth"
            | "MinHeight"
            | "HorizontalAlignment"
            | "VerticalAlignment"
            | "MaximumRowsOrColumns"
            | "ItemWidth"
            | "ItemHeight"
            | "Grid.Row"
            | "Grid.RowSpan"
            | "Grid.Column"
            | "Grid.ColumnSpan"
            | "RenderTransform"
    )
}

fn push_unique<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Detects live TaskListButton running/active state via its sibling `Rectangle#RunningIndicator`:
/// `2` = active focused app (`ActualWidth >= 12`), `1` = running inactive (`1 < w < 12`), `0` = idle.
fn detect_task_button_state(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    bg_node: &VisualNodeDto,
    all: &HashMap<InstanceHandle, VisualNodeDto>,
) -> u8 {
    let Some(ri) = all
        .values()
        .find(|n| n.parent == bg_node.parent && n.name == "RunningIndicator")
    else {
        return 0;
    };
    let Some(ui) = query_ui_element(diag, ri.handle) else {
        return 0;
    };
    let mut vis = 1i32;
    // SAFETY: Checks `RunningIndicator.Visibility` (`0 = Visible`).
    if !unsafe { (ui.vtbl().get_Visibility)(ui.as_raw(), &raw mut vis) }.is_ok() || vis != 0 {
        return 0;
    }
    let Some((aw, _)) = query_framework_actual_size(diag, ri.handle) else {
        return 0;
    };
    if aw >= 12.0 {
        2
    } else if aw > 1.0 {
        1
    } else {
        0
    }
}

#[allow(clippy::too_many_arguments)]
fn calculate_weather_pill_margin_values(
    slot: (f64, f64, f64, f64),
    root_height: f64,
    content_x: (f64, f64),
    pad_left: f64,
    pad_right: f64,
    top: f64,
    bottom: f64,
    min_left: f64,
) -> (f64, f64, f64, f64) {
    let (slot_x0, slot_y0, slot_x1, slot_y1) = slot;
    let (c_min_x, c_max_x) = content_x;
    let desired_left = (c_min_x - pad_left).max(min_left);
    let desired_right = (c_max_x + pad_right).clamp(desired_left + 44.0, slot_x1 + 6.0);
    let ml = desired_left - slot_x0;
    let mr = slot_x1 - desired_right;
    let mt = top - slot_y0;
    let mb = slot_y1 - (root_height - bottom);
    (ml, mt, mr, mb)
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

const MIN_PILL_GAP_DIP: f64 = 8.0;
const MIN_PILL_WIDTH_DIP: f64 = 36.0;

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

    let icons_center = (min_x + max_x) * 0.5;
    let mut left_limit = min_left.max(0.0);
    let mut right_limit = (root_width - min_right.max(0.0)).max(left_limit + MIN_PILL_WIDTH_DIP);

    // Classify obstacles by side relative to the icon strip center so BOTH LTR and RTL layouts
    // strictly preserve a minimum gap before SystemTrayFrameGrid and Weather at any DPI/icon count.
    for (ox0, ox1) in [weather_span, tray_span].into_iter().flatten() {
        let ow = ox1 - ox0;
        if !ox0.is_finite() || !ox1.is_finite() || ow <= 1.0 || ow >= root_width * 0.65 {
            continue;
        }
        let obs_center = (ox0 + ox1) * 0.5;
        if obs_center < icons_center {
            left_limit = left_limit.max(ox1 + MIN_PILL_GAP_DIP);
        } else {
            right_limit = right_limit.min(ox0 - MIN_PILL_GAP_DIP);
        }
    }

    // Clamp limits safely without ever discarding a non-overlapping System Tray boundary.
    if right_limit < left_limit + MIN_PILL_WIDTH_DIP {
        let mid = (left_limit + right_limit) * 0.5;
        let half = MIN_PILL_WIDTH_DIP * 0.5;
        left_limit = (mid - half).clamp(0.0, (root_width - MIN_PILL_WIDTH_DIP).max(0.0));
        right_limit = (left_limit + MIN_PILL_WIDTH_DIP).min(root_width);
    }

    let eff_pad_left = pad_x.max(0.0).min((min_x - left_limit).max(0.0));
    let eff_pad_right = pad_x.max(0.0).min((right_limit - max_x).max(0.0));

    let max_left = (right_limit - MIN_PILL_WIDTH_DIP).max(left_limit);
    let pill_left = (min_x - eff_pad_left).clamp(left_limit, max_left);
    let pill_right = (max_x + eff_pad_right).clamp(
        (pill_left + MIN_PILL_WIDTH_DIP).min(right_limit),
        right_limit,
    );
    let pill_width = (pill_right - pill_left).max(1.0);
    Some((pill_left, pill_width))
}

fn query_ui_element(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IUIElementVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.IUIElement`.
    unsafe { query_interface::<IUIElementVtbl>(insp.as_raw(), &IID_IUIELEMENT) }.ok()
}

fn query_ui_opacity(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) -> Option<f64> {
    let ui = query_ui_element(diag, handle)?;
    let mut op = 1.0f64;
    // SAFETY: Queries `IUIElement::get_Opacity` (slot 9) on XAML UI thread.
    unsafe { (ui.vtbl().get_Opacity)(ui.as_raw(), &raw mut op) }
        .is_ok()
        .then_some(op)
}

fn query_framework_element(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IFrameworkElementVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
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
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `IUIElement`.
    let ui = unsafe { query_interface::<IUIElementVtbl>(insp.as_raw(), &IID_IUIELEMENT) }.ok()?;

    let mut vis: i32 = 1;
    // SAFETY: Checks `IUIElement::get_Visibility` (`0 = Visible`, `1 = Collapsed`).
    if !unsafe { (ui.vtbl().get_Visibility)(ui.as_raw(), &raw mut vis) }.is_ok() || vis != 0 {
        return None;
    }
    let mut opacity: f64 = 1.0;
    // SAFETY: Checks `IUIElement::get_Opacity` to ignore hidden/recycled items.
    if unsafe { (ui.vtbl().get_Opacity)(ui.as_raw(), &raw mut opacity) }.is_ok() && opacity <= 0.01
    {
        return None;
    }

    // SAFETY: Standard COM `QueryInterface` for `IFrameworkElement`.
    let fe =
        unsafe { query_interface::<IFrameworkElementVtbl>(insp.as_raw(), &IID_IFRAMEWORKELEMENT) }
            .ok()?;
    let mut w = 0.0f64;
    let mut h = 0.0f64;
    // SAFETY: Queries live `ActualWidth` / `ActualHeight` on UI thread.
    let ok_w = unsafe { (fe.vtbl().get_ActualWidth)(fe.as_raw(), &raw mut w) }.is_ok();
    let ok_h = unsafe { (fe.vtbl().get_ActualHeight)(fe.as_raw(), &raw mut h) }.is_ok();
    if !ok_w || !ok_h || !w.is_finite() || !h.is_finite() || w <= 1.0 || h <= 1.0 {
        return None;
    }

    let mut raw_xform: *mut c_void = std::ptr::null_mut();
    // SAFETY: Invokes `IUIElement::TransformToVisual` (slot 98) relative to `root_ui`.
    let thr =
        unsafe { (ui.vtbl().TransformToVisual)(ui.as_raw(), root_ui.as_raw(), &raw mut raw_xform) };
    if thr.is_ok()
        && !raw_xform.is_null()
        && let Some(xf_unk) = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_xform) }
        && let Ok(xf) =
            // SAFETY: Standard COM `QueryInterface` for `IGeneralTransform`.
            unsafe {
                query_interface::<IGeneralTransformVtbl>(xf_unk.as_raw(), &IID_IGENERALTRANSFORM)
            }
    {
        let mut pt = WinRtPoint { X: 0.0, Y: 0.0 };
        // SAFETY: Transforms local origin `(0, 0)` into `root_ui` coordinates.
        if unsafe {
            (xf.vtbl().TransformPoint)(xf.as_raw(), WinRtPoint { X: 0.0, Y: 0.0 }, &raw mut pt)
        }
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
    let Some(fe) = query_framework_element(diag, handle) else {
        return false;
    };
    match prop_name {
        // SAFETY: Restores canonical `FrameworkElement` layout defaults on the XAML UI thread.
        "Width" => unsafe { (fe.vtbl().put_Width)(fe.as_raw(), f64::NAN) }.is_ok(),
        // SAFETY: Restores canonical `FrameworkElement.Height = Auto (NaN)`.
        "Height" => unsafe { (fe.vtbl().put_Height)(fe.as_raw(), f64::NAN) }.is_ok(),
        // SAFETY: Restores canonical `FrameworkElement.MinWidth = 0`.
        "MinWidth" => unsafe { (fe.vtbl().put_MinWidth)(fe.as_raw(), 0.0) }.is_ok(),
        // SAFETY: Restores canonical `FrameworkElement.MaxWidth = Infinity`.
        "MaxWidth" => unsafe { (fe.vtbl().put_MaxWidth)(fe.as_raw(), f64::INFINITY) }.is_ok(),
        // SAFETY: Restores canonical `FrameworkElement.MinHeight = 0`.
        "MinHeight" => unsafe { (fe.vtbl().put_MinHeight)(fe.as_raw(), 0.0) }.is_ok(),
        // SAFETY: Restores canonical `FrameworkElement.MaxHeight = Infinity`.
        "MaxHeight" => unsafe { (fe.vtbl().put_MaxHeight)(fe.as_raw(), f64::INFINITY) }.is_ok(),
        // SAFETY: Restores canonical `HorizontalAlignment = Stretch`.
        "HorizontalAlignment" => {
            unsafe { (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 3) }.is_ok()
        }
        // SAFETY: Restores canonical `VerticalAlignment = Stretch`.
        "VerticalAlignment" => unsafe { (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), 3) }.is_ok(),
        // SAFETY: Restores canonical `Margin = 0,0,0,0`.
        "Margin" => {
            unsafe { (fe.vtbl().put_Margin)(fe.as_raw(), WinRtThickness::default()) }.is_ok()
        }
        _ => false,
    }
}

/// Invokes a XAML button/control via documented `FrameworkElementAutomationPeer` + `IInvokeProvider`
/// on the XAML UI thread (used for automated live verification).
pub fn invoke_ui_element(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Result<(), String> {
    let ui = query_ui_element(diag, handle)
        .ok_or_else(|| format!("QI(IUIElement) failed on 0x{handle:x}"))?;
    let statics = get_fe_automation_peer_statics().ok_or_else(|| {
        "FrameworkElementAutomationPeer activation factory unavailable".to_owned()
    })?;
    let mut raw_peer: *mut c_void = std::ptr::null_mut();
    // SAFETY: Calls `FrameworkElementAutomationPeer::CreatePeerForElement` (slot 7) on UI thread.
    let hr = unsafe {
        (statics.vtbl().CreatePeerForElement)(statics.as_raw(), ui.as_raw(), &raw mut raw_peer)
    };
    if !hr.is_ok() || raw_peer.is_null() {
        return Err(format!("CreatePeerForElement hr=0x{:08X}", hr.0 as u32));
    }
    // SAFETY: Adopts AddRef'd `IAutomationPeer*`.
    let peer_unk = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_peer) }
        .ok_or_else(|| "null automation peer".to_owned())?;
    // SAFETY: Queries `IAutomationPeer`.
    let peer =
        unsafe { query_interface::<IAutomationPeerVtbl>(peer_unk.as_raw(), &IID_IAUTOMATIONPEER) }
            .map_err(|e| format!("QI(IAutomationPeer) hr=0x{:08X}", e.0 as u32))?;
    let mut raw_pat: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries `PatternInterface::Invoke` (`0`) via slot 8 `GetPattern`.
    let phr = unsafe { (peer.vtbl().GetPattern)(peer.as_raw(), 0, &raw mut raw_pat) };
    if !phr.is_ok() || raw_pat.is_null() {
        return Err(format!("GetPattern(Invoke) hr=0x{:08X}", phr.0 as u32));
    }
    // SAFETY: Adopts AddRef'd `IInspectable*` pattern provider.
    let pat_unk = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_pat) }
        .ok_or_else(|| "null invoke pattern".to_owned())?;
    // SAFETY: Queries `IInvokeProvider`.
    let inv =
        unsafe { query_interface::<IInvokeProviderVtbl>(pat_unk.as_raw(), &IID_IINVOKEPROVIDER) }
            .map_err(|e| format!("QI(IInvokeProvider) hr=0x{:08X}", e.0 as u32))?;
    // SAFETY: Calls `IInvokeProvider::Invoke()` (slot 6) on XAML UI thread.
    let ihr = unsafe { (inv.vtbl().Invoke)(inv.as_raw()) };
    if ihr.is_ok() {
        Ok(())
    } else {
        Err(format!("IInvokeProvider::Invoke hr=0x{:08X}", ihr.0 as u32))
    }
}

/// Calls `Windows.UI.Xaml.VisualStateManager::GoToState(control, state, use_transitions)` on the
/// XAML UI thread (used by live probe tests to exercise real `FolderModal` `Opened`/`Closed` transitions).
pub fn go_to_visual_state(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    state: &str,
    use_transitions: bool,
) -> Result<bool, String> {
    let insp = pin_inspectable_handle(diag, handle)
        .ok_or_else(|| format!("GetIInspectableFromHandle failed on 0x{handle:x}"))?;
    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.Controls.IControl`.
    let ctrl =
        unsafe { query_interface::<IUnknownVtbl>(insp.as_raw(), &crate::xaml_om::IID_ICONTROL) }
            .map_err(|e| format!("QI(IControl) hr=0x{:08X}", e.0 as u32))?;
    let vsm = crate::xaml_om::get_visual_state_manager_statics()
        .ok_or_else(|| "VisualStateManager activation factory unavailable".to_owned())?;
    let hs = windows::core::HSTRING::from(state);
    // SAFETY: Borrows the transparent WinRT `HSTRING` handle while `hs` remains live across the call.
    let raw_hs: *mut c_void = unsafe { std::mem::transmute_copy(&hs) };
    let mut ok_flag = 0u8;
    // SAFETY: Calls verified `IVisualStateManagerStatics::GoToState` (slot 10) on XAML UI thread.
    let hr = unsafe {
        (vsm.vtbl().GoToState)(
            vsm.as_raw(),
            ctrl.as_raw(),
            raw_hs,
            u8::from(use_transitions),
            &raw mut ok_flag,
        )
    };
    drop(hs);
    if hr.is_ok() {
        Ok(ok_flag != 0)
    } else {
        Err(format!(
            "VisualStateManager::GoToState({state}) hr=0x{:08X}",
            hr.0 as u32
        ))
    }
}

fn query_element_offset_and_size(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<(WinRtVector3, WinRtVector2)> {
    let insp = pin_inspectable_handle(diag, handle)?;
    let mut raw_el10: *mut c_void = std::ptr::null_mut();
    let iid: GUID = IID_IUIELEMENT10;
    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.IUIElement10`.
    let qhr =
        unsafe { (insp.vtbl().QueryInterface)(insp.as_raw(), &raw const iid, &raw mut raw_el10) };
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
            OriginalPropValue::NativeTaskbarFallback {
                is_light: *is_light,
            }
        }
    }
}

fn default_fallback_for_property(prop_name: &str) -> Option<(&'static str, &'static str)> {
    match prop_name {
        "Visibility" => Some(("Windows.UI.Xaml.Visibility", "Visible")),
        "Margin" | "Padding" | "BorderThickness" => Some(("Windows.UI.Xaml.Thickness", "0,0,0,0")),
        "CornerRadius" => Some(("Windows.UI.Xaml.CornerRadius", "0,0,0,0")),
        "Background" | "BorderBrush" | "Stroke" => {
            Some(("Windows.UI.Xaml.Media.SolidColorBrush", "#00000000"))
        }
        "RadiusX" | "RadiusY" | "StrokeThickness" => Some(("Windows.Foundation.Double", "0")),
        "Width" | "Height" => Some(("Windows.Foundation.Double", "NaN")),
        "Opacity" => Some(("Windows.Foundation.Double", "1")),
        "HorizontalAlignment" => Some(("Windows.UI.Xaml.HorizontalAlignment", "Stretch")),
        "VerticalAlignment" => Some(("Windows.UI.Xaml.VerticalAlignment", "Stretch")),
        "MaximumRowsOrColumns" => Some(("Windows.Foundation.Int32", "-1")),
        "Grid.Row" | "Grid.Column" => Some(("Windows.Foundation.Int32", "0")),
        "Grid.RowSpan" | "Grid.ColumnSpan" => Some(("Windows.Foundation.Int32", "1")),
        "IsHitTestVisible" => Some(("Windows.Foundation.Boolean", "True")),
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
            opacity: None,
        }
    } else {
        PropertyValueSpec::AcrylicBrush {
            background_source: "HostBackdrop".to_owned(),
            tint_color: "#FF202020".to_owned(),
            tint_opacity: 0.78,
            tint_luminosity_opacity: Some(0.85),
            fallback_color: "#FF202020".to_owned(),
            opacity: None,
        }
    }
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
    let v_raw = v_bstr
        .as_ref()
        .map_or(std::ptr::null_mut(), OwnedBstr::as_raw);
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

fn brush_handle_drifted(
    hr_ok: bool,
    cur_val: InstanceHandle,
    expected_val: InstanceHandle,
) -> bool {
    expected_val != 0 && hr_ok && cur_val != expected_val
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
        all.insert(
            1,
            mk(1, 0, "Windows.UI.Xaml.Hosting.DesktopWindowXamlSource", ""),
        );
        all.insert(2, mk(2, 1, "Taskbar.TaskbarFrame", "TaskbarFrame"));
        all.insert(3, mk(3, 2, "Windows.UI.Xaml.Controls.Grid", "RootGrid"));
        all.insert(
            4,
            mk(4, 3, "Taskbar.TaskbarBackground", "BackgroundControl"),
        );
        all.insert(5, mk(5, 4, "Windows.UI.Xaml.Controls.Grid", ""));
        all.insert(
            6,
            mk(6, 5, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill"),
        );

        all.insert(10, mk(10, 1, "Windows.UI.Xaml.PopupRoot", ""));
        all.insert(
            11,
            mk(11, 10, "Taskbar.TaskListThumbnailView", "ThumbnailView"),
        );
        all.insert(
            12,
            mk(12, 11, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill"),
        );

        let unscoped = ElementSelector {
            type_name: Some("Rectangle".to_owned()),
            name: Some("BackgroundFill".to_owned()),
            ..Default::default()
        };
        assert!(selector_matches(&unscoped, &all[&6], &all));
        assert!(!selector_matches(&unscoped, &all[&12], &all));
    }

    #[test]
    fn dynamic_pill_geometry_fits_tightly_across_search_toggle_alignment_and_obstacles() {
        let spans_search_on = vec![(560.0, 605.0), (605.0, 829.0), (829.0, 1360.0)];
        let (x, w) = calculate_dynamic_pill_geometry(
            1920.0,
            &spans_search_on,
            12.0,
            6.0,
            6.0,
            Some((8.0, 116.0)),
            Some((1680.0, 1912.0)),
        )
        .unwrap_or_default();
        assert!((x - 548.0).abs() < 0.01);
        assert!((w - 824.0).abs() < 0.01);

        let spans_search_off = vec![(672.0, 717.0), (717.0, 1248.0)];
        let (x2, w2) = calculate_dynamic_pill_geometry(
            1920.0,
            &spans_search_off,
            12.0,
            6.0,
            6.0,
            Some((8.0, 116.0)),
            Some((1680.0, 1912.0)),
        )
        .unwrap_or_default();
        assert!((x2 - 660.0).abs() < 0.01);
        assert!((w2 - 600.0).abs() < 0.01);
    }

    #[test]
    fn dynamic_pill_geometry_never_overlaps_tray_on_dense_high_dpi_rtl_or_secondary_monitor() {
        // Dense icons + wide Search box on 1280 logical DIPs (e.g., 1920px @ 150% DPI):
        // Tray starts at x = 1020.0, icons reach x = 1012.0 -> pill MUST stop at <= 1012.0 (8px gap).
        let dense_spans = vec![(140.0, 184.0), (184.0, 420.0), (420.0, 1012.0)];
        let (x, w) = calculate_dynamic_pill_geometry(
            1280.0,
            &dense_spans,
            12.0,
            6.0,
            6.0,
            Some((6.0, 118.0)),
            Some((1020.0, 1274.0)),
        )
        .expect("dense high-dpi pill");
        assert!(
            x >= 118.0 + MIN_PILL_GAP_DIP - 0.01,
            "x={x} overlapped weather"
        );
        assert!(
            x + w <= 1020.0 - MIN_PILL_GAP_DIP + 0.01,
            "right={} overlapped tray",
            x + w
        );

        // RTL layout: SystemTrayFrameGrid on left [6..260], icons in center/right [280..1120], Weather on right [1150..1274].
        let rtl_spans = vec![(280.0, 740.0), (740.0, 1120.0)];
        let (rx, rw) = calculate_dynamic_pill_geometry(
            1280.0,
            &rtl_spans,
            12.0,
            6.0,
            6.0,
            Some((1150.0, 1274.0)),
            Some((6.0, 260.0)),
        )
        .expect("rtl pill");
        assert!(
            rx >= 260.0 + MIN_PILL_GAP_DIP - 0.01,
            "rtl x={rx} overlapped left tray"
        );
        assert!(
            rx + rw <= 1150.0 - MIN_PILL_GAP_DIP + 0.01,
            "rtl right={} overlapped right weather",
            rx + rw
        );

        // Multi-monitor secondary taskbar (left-aligned, no Weather, no System Tray).
        let sec_spans = vec![(12.0, 56.0), (56.0, 240.0)];
        let (sx, sw) =
            calculate_dynamic_pill_geometry(1920.0, &sec_spans, 12.0, 6.0, 6.0, None, None)
                .expect("secondary monitor pill");
        assert!((sx - 6.0).abs() < 0.01);
        assert!((sx + sw - 252.0).abs() < 0.01);

        // Revert fallback covers brush/border/width defaults so preset switches leave zero seams.
        assert_eq!(
            default_fallback_for_property("Background"),
            Some(("Windows.UI.Xaml.Media.SolidColorBrush", "#00000000"))
        );
        assert_eq!(
            default_fallback_for_property("BorderBrush"),
            Some(("Windows.UI.Xaml.Media.SolidColorBrush", "#00000000"))
        );
        assert_eq!(
            default_fallback_for_property("Width"),
            Some(("Windows.Foundation.Double", "NaN"))
        );
    }

    #[test]
    fn weather_pill_margin_trims_dead_right_space_and_aligns_42px_height() {
        // Real Build 26300 measurements: panel inner slot [12, 4, 156, 44], icon+Arabic text [19, 100.3]
        let (ml, mt, mr, mb) = calculate_weather_pill_margin_values(
            (12.0, 4.0, 156.0, 44.0),
            48.0,
            (19.0, 100.3),
            11.0,
            14.0,
            3.0,
            3.0,
            8.0,
        );
        // Resulting pill x = [12 + ml .. 156 - mr] = [8.0 .. 114.3], y = [4 + mt .. 44 - mb] = [3.0 .. 45.0] (42px tall!)
        assert!((12.0 + ml - 8.0).abs() < 0.01);
        assert!((156.0 - mr - 114.3).abs() < 0.01);
        assert!((4.0 + mt - 3.0).abs() < 0.01);
        assert!((44.0 - mb - 45.0).abs() < 0.01);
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

    #[test]
    fn brush_handle_drift_detects_shell_overwrites_without_spurious_rebuilds() {
        // Matching handle -> clean (no rebuild on foreground wake).
        assert!(!brush_handle_drifted(true, 0xABCD, 0xABCD));
        // Shell overwrote with different brush or cleared to null -> drifted (must reapply).
        assert!(brush_handle_drifted(true, 0x1234, 0xABCD));
        assert!(brush_handle_drifted(true, 0, 0xABCD));
        // GetProperty error or cleared/untracked expected handle -> never spuriously rebuild.
        assert!(!brush_handle_drifted(false, 0, 0xABCD));
        assert!(!brush_handle_drifted(true, 0x1234, 0));
    }
}
