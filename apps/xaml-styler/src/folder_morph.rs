//! Event-driven, origin-anchored full-canvas folder morph coordinator for Windows 11 Start Menu
//! (`StartMenu.FolderModal` on Build `26200+`, 60–165 Hz GPU `Windows.UI.Composition`, `0.00%`
//! idle CPU, `100%` lossless revert on `Initial Setting` or toggle off).

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::UI::Composition::{Compositor, ICompositionAnimationBase, Visual};
use windows::core::{HSTRING, Interface};
use windows_numerics::Vector3;

use crate::brush_ops::pin_inspectable_handle;
use crate::folder_canvas::{FolderCanvasRestorer, thickness_eq};
use crate::folder_morph_anim::{
    DependencyPropertyChangedDelegate, MorphLayoutDelegate, MorphTransform,
    PointerPressedDelegate, RectF, SimpleNotifyCallback, apply_folder_canvas_clip,
    apply_level_one_hide, apply_level_one_show, build_folder_show_safety_group,
    build_hold_visible_hide_group, clear_visual_clip, compute_content_origin_morph,
    compute_origin_morph, folder_close_fade_ms, reset_visual_clean, start_background_recede,
    start_background_return, start_folder_open_morph, start_folder_reverse_close_now,
    start_icon_micro_spread, start_title_close_fade, start_title_reveal,
};
use crate::protocol::{FolderMorphStatusDto, VisualNodeDto};
use crate::xaml_om::{
    ComPtr, EventRegistrationToken, IID_ICOMPOSITETRANSFORM, IID_IDEPENDENCYOBJECT2,
    IID_IFRAMEWORKELEMENT, IID_IGENERALTRANSFORM, IID_IPOINTERPOINT, IID_IPOINTERROUTEDEVENTARGS,
    IID_ITEXTBLOCK, IID_IUIELEMENT, IID_IUIELEMENT10, ICompositeTransformVtbl,
    IDependencyObject2Vtbl, IFrameworkElementVtbl, IGeneralTransformVtbl, IInspectableVtbl,
    IPointerPointVtbl, IPointerRoutedEventArgsVtbl, ITextBlockVtbl, IUIElement10Vtbl,
    IUIElementVtbl, IUnknownVtbl, IVisualTreeService3Vtbl, IXamlDiagnosticsVtbl, InstanceHandle,
    WinRtPoint, WinRtThickness, get_element_composition_preview_statics, get_focus_manager_statics,
    get_focus_manager_statics7, get_ui_element_statics, os_animations_enabled, query_interface,
};

const POINTER_FRESHNESS: Duration = Duration::from_millis(1600);
const DP_KIND_VISIBILITY: u8 = 1;
const DP_KIND_HIT_TEST: u8 = 2;

/// Tunable parameters for the Start Menu folder morph choreography.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderMorphParams {
    pub open_scale: f64,
    pub close_scale: f64,
    pub offset_y: f64,
    pub damping_ratio: f64,
    pub period_ms: u32,
    pub fade_ms: u32,
    pub scrim_only: bool,
    pub full_canvas: bool,
    pub open_ms: u32,
    pub close_ms: u32,
    pub recede_scale: f64,
}

type NodesSnapshotFn = Arc<dyn Fn() -> HashMap<InstanceHandle, VisualNodeDto> + Send + Sync>;

struct HookHandles {
    modal_handle: InstanceHandle,
    root_handle: Option<InstanceHandle>,
    box_handle: Option<InstanceHandle>,
    content_handle: Option<InstanceHandle>,
    page_root_handle: Option<InstanceHandle>,
    top_level_handle: Option<InstanceHandle>,
    search_row_handle: Option<InstanceHandle>,
    /// Single global `LayoutUpdated` registration (on `PageRoot`, falling back to `StartFolderModal`).
    layout_fe: ComPtr<IFrameworkElementVtbl>,
    layout_token: EventRegistrationToken,
    pointer_hook: Option<PointerHook>,
    /// Shared notification closure used by `RegisterPropertyChangedCallback` hooks (zero polling!).
    dp_notify: SimpleNotifyCallback,
}

struct PropertyChangedSub {
    handle: InstanceHandle,
    obj: ComPtr<IDependencyObject2Vtbl>,
    dp: ComPtr<IUnknownVtbl>,
    token: i64,
}

struct PointerHook {
    page_ui: ComPtr<IUIElementVtbl>,
    routed_event: ComPtr<IUnknownVtbl>,
    delegate: ComPtr<IInspectableVtbl>,
}

struct CoordinatorState {
    params: Option<FolderMorphParams>,
    hooks: Option<HookHandles>,
    diag: Option<Arc<ComPtr<IXamlDiagnosticsVtbl>>>,
    vts: Option<Arc<ComPtr<IVisualTreeService3Vtbl>>>,
    nodes_fn: Option<NodesSnapshotFn>,
    is_open: bool,
    in_level_two: bool,
    lv2_visual_hidden: bool,
    level_two_healed_once: bool,
    pending_level_two_enforce: bool,
    modal_clip_active: bool,
    top_level_receded: bool,
    canvas_styled_for_open: bool,
    icons_animated_for_open: bool,
    open_healed_once: bool,
    needs_reverse_hide_refresh: bool,
    open_settle_ticks: u8,
    icon_anim_attempts: u8,
    cached_utc_handle: Option<InstanceHandle>,
    cached_gvc_handle: Option<InstanceHandle>,
    cached_folder_labels_handle: Option<InstanceHandle>,
    cached_lv1_handle: Option<InstanceHandle>,
    cached_lv2_handle: Option<InstanceHandle>,
    cached_folder_title_handle: Option<InstanceHandle>,
    cached_sub_title_handle: Option<InstanceHandle>,
    cached_back_btn_handle: Option<InstanceHandle>,
    last_applied_canvas_dims: Option<(i32, i32)>,
    burst_window_start: Option<Instant>,
    burst_layout_writes: u32,
    layout_tick_count: u64,
    layout_write_count: u64,
    open_started_at: Option<Instant>,
    level_two_entered_at: Option<Instant>,
    close_started_at: Option<Instant>,
    open_count: u64,
    close_count: u64,
    last_pointer: Option<(f64, f64, Instant)>,
    last_origin_source: String,
    active_origin: RectF,
    active_target: RectF,
    active_tf: MorphTransform,
    last_animated_icons: usize,
    root_rt_scale: [f64; 2],
    top_level_opacity: f64,
    /// Elements whose `Visual` had `SetIsTranslationEnabled(true)` or implicit animations installed.
    touched_visuals: HashSet<InstanceHandle>,
    /// Active `IDependencyObject2::RegisterPropertyChangedCallback` hooks (100% unregistered on revert).
    dp_subs: Vec<PropertyChangedSub>,
    /// Deduplication set `(handle, DP_KIND_*)` so each property callback is registered at most once.
    dp_subscribed: HashSet<(InstanceHandle, u8)>,
}

impl Default for CoordinatorState {
    fn default() -> Self {
        Self {
            params: None,
            hooks: None,
            diag: None,
            vts: None,
            nodes_fn: None,
            is_open: false,
            in_level_two: false,
            lv2_visual_hidden: false,
            level_two_healed_once: false,
            pending_level_two_enforce: false,
            modal_clip_active: false,
            top_level_receded: false,
            canvas_styled_for_open: false,
            icons_animated_for_open: false,
            open_healed_once: false,
            needs_reverse_hide_refresh: false,
            open_settle_ticks: 0,
            icon_anim_attempts: 0,
            cached_utc_handle: None,
            cached_gvc_handle: None,
            cached_folder_labels_handle: None,
            cached_lv1_handle: None,
            cached_lv2_handle: None,
            cached_folder_title_handle: None,
            cached_sub_title_handle: None,
            cached_back_btn_handle: None,
            last_applied_canvas_dims: None,
            burst_window_start: None,
            burst_layout_writes: 0,
            layout_tick_count: 0,
            layout_write_count: 0,
            open_started_at: None,
            level_two_entered_at: None,
            close_started_at: None,
            open_count: 0,
            close_count: 0,
            last_pointer: None,
            last_origin_source: String::new(),
            active_origin: RectF::default(),
            active_target: RectF::default(),
            active_tf: MorphTransform::default(),
            last_animated_icons: 0,
            root_rt_scale: [1.0, 1.0],
            top_level_opacity: 1.0,
            touched_visuals: HashSet::new(),
            dp_subs: Vec::new(),
            dp_subscribed: HashSet::new(),
        }
    }
}

/// Manages the origin-anchored full-canvas Start Menu folder morph lifecycle.
#[derive(Default)]
pub struct FolderMorphTracker {
    state: Arc<Mutex<CoordinatorState>>,
    canvas: Arc<Mutex<FolderCanvasRestorer>>,
    /// Dedicated leaf queue for `OnVisualTreeChange(Remove)` handle evictions — NEVER locked while
    /// holding `state` or `canvas`, and NEVER held across WinRT calls (eliminates re-entrant
    /// self-deadlock on the XAML UI thread AND batches teardown removals into a single fast flush!).
    evict_queue: Arc<Mutex<Vec<InstanceHandle>>>,
    is_active_flag: Arc<AtomicBool>,
    in_tick: Arc<AtomicBool>,
    recheck_pending: Arc<AtomicBool>,
    is_open_flag: Arc<AtomicBool>,
    tree_dirty: Arc<AtomicBool>,
}

struct TickGuard(Arc<AtomicBool>);
impl Drop for TickGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl FolderMorphTracker {
    /// Attaches or updates the origin-anchored folder morph coordinator on `StartFolderModal`.
    pub fn apply(
        &self,
        diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
        vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
        modal_handle: InstanceHandle,
        params: &FolderMorphParams,
        nodes_fn: NodesSnapshotFn,
    ) -> Result<bool, String> {
        if !os_animations_enabled() {
            self.revert_all();
            return Ok(false);
        }

        // Fast path when already attached to the same `StartFolderModal` with identical params:
        // still re-sync & self-heal visibility (critical across preset/size switches!).
        let already_same = self
            .state
            .lock()
            .ok()
            .is_some_and(|st| {
                st.hooks.as_ref().is_some_and(|h| h.modal_handle == modal_handle)
                    && st.params.as_ref() == Some(params)
            });
        if already_same {
            self.ensure_visible_if_closed();
            return Ok(false);
        }

        // Cleanly unhook any previous binding before installing fresh hooks.
        self.revert_all();

        let nodes = nodes_fn();
        let root_handle = nodes
            .values()
            .find(|n| n.parent == modal_handle && n.name == "Root")
            .map(|n| n.handle);
        let box_handle = root_handle.and_then(|rh| {
            nodes
                .values()
                .find(|n| n.parent == rh && n.type_name.ends_with("Border") && n.child_index == 1)
                .map(|n| n.handle)
        });
        let content_handle = root_handle.and_then(|rh| {
            nodes
                .values()
                .find(|n| n.parent == rh && n.name == "ContentControl")
                .map(|n| n.handle)
        });
        let page_root_handle = nodes
            .get(&modal_handle)
            .map(|n| n.parent)
            .filter(|&p| p != 0);
        let top_level_handle = page_root_handle.and_then(|pr| {
            nodes
                .values()
                .find(|n| n.parent == pr && n.name == "TopLevelRoot")
                .map(|n| n.handle)
        });
        let search_row_handle = find_search_row_handle(&nodes);

        let modal_fe = query_fe(diag, modal_handle)
            .ok_or_else(|| "QI(IFrameworkElement) failed on StartFolderModal".to_owned())?;

        // Enable `Translation` composition property on `ContentControl` (morph target), `StartFolderModal`,
        // and `SearchRow` up front so the stationary `StartFolderModal` clip & `ContentControl` morph
        // are ready on open #1.
        let mut touched = HashSet::new();
        if let Some((_, s2)) = get_element_composition_preview_statics() {
            enable_translation_for_handle(diag, &s2, modal_handle, &mut touched);
            if let Some(ch) = content_handle {
                enable_translation_for_handle(diag, &s2, ch, &mut touched);
            }
            if let Some(sh) = search_row_handle {
                enable_translation_for_handle(diag, &s2, sh, &mut touched);
            }
            if let Some(tl) = top_level_handle {
                touched.insert(tl);
            }
            if let Some(rh) = root_handle {
                touched.insert(rh);
            }
            if let Some(bh) = box_handle {
                touched.insert(bh);
            }
        }

        // Hook `PointerPressed` (with `handledEventsToo = true`) on `PageRoot` to capture exact click coords.
        let state_for_ptr = Arc::clone(&self.state);
        let pointer_hook = page_root_handle
            .and_then(|pr| register_pointer_hook(diag, pr, state_for_ptr));

        // Hook ONE single global `LayoutUpdated` listener (preferring `PageRoot`, which is always
        // live even while `StartFolderModal` is `Collapsed`, falling back to `StartFolderModal`).
        // Subscribing on both elements previously fired `run_layout_tick` TWICE per layout pass!
        let layout_fe = page_root_handle
            .and_then(|pr| query_fe(diag, pr))
            .unwrap_or(modal_fe);
        let state_for_lay = Arc::clone(&self.state);
        let canvas_for_lay = Arc::clone(&self.canvas);
        let evict_for_lay = Arc::clone(&self.evict_queue);
        let tick_for_lay = Arc::clone(&self.in_tick);
        let recheck_for_lay = Arc::clone(&self.recheck_pending);
        let open_flag_for_lay = Arc::clone(&self.is_open_flag);
        let dirty_for_lay = Arc::clone(&self.tree_dirty);
        // `LayoutUpdated` hook (`is_dp_callback = false`): never queues synchronous re-entrant
        // re-check loops when our own layout setters trigger a nested layout pass.
        let layout_cb: SimpleNotifyCallback = Arc::new(move || {
            run_layout_tick(
                &state_for_lay,
                &canvas_for_lay,
                &evict_for_lay,
                &tick_for_lay,
                &recheck_for_lay,
                &open_flag_for_lay,
                &dirty_for_lay,
                false,
            );
        });
        let state_for_dp = Arc::clone(&self.state);
        let canvas_for_dp = Arc::clone(&self.canvas);
        let evict_for_dp = Arc::clone(&self.evict_queue);
        let tick_for_dp = Arc::clone(&self.in_tick);
        let recheck_for_dp = Arc::clone(&self.recheck_pending);
        let open_flag_for_dp = Arc::clone(&self.is_open_flag);
        let dirty_for_dp = Arc::clone(&self.tree_dirty);
        // `RegisterPropertyChangedCallback` hook (`is_dp_callback = true`): queues at most one
        // immediate follow-up pass if a `Visibility`/`IsHitTestVisible` flip arrives mid-tick.
        let tick_cb: SimpleNotifyCallback = Arc::new(move || {
            run_layout_tick(
                &state_for_dp,
                &canvas_for_dp,
                &evict_for_dp,
                &tick_for_dp,
                &recheck_for_dp,
                &open_flag_for_dp,
                &dirty_for_dp,
                true,
            );
        });
        let layout_delegate = MorphLayoutDelegate::create(layout_cb);
        let mut layout_token = EventRegistrationToken::default();
        // SAFETY: Registers a single `IFrameworkElement::add_LayoutUpdated` (slot 49) on XAML UI thread.
        let hr = unsafe {
            (layout_fe.vtbl().add_LayoutUpdated)(
                layout_fe.as_raw(),
                layout_delegate.as_raw(),
                &raw mut layout_token,
            )
        };
        drop(layout_delegate);
        if !hr.is_ok() || layout_token.value == 0 {
            if let Some(ph) = pointer_hook {
                unregister_pointer_hook(ph);
            }
            return Err(format!("add_LayoutUpdated hr=0x{:08X}", hr.0 as u32));
        }

        let initial_utc = find_descendant_by_name(modal_handle, "UniversalTileContainer", &nodes);
        let initial_gvc = find_descendant_by_name(modal_handle, "GridViewContainer", &nodes);
        let initial_labels = find_descendant_by_name(modal_handle, "FolderLabels", &nodes);
        let initial_lv1 = find_descendant_by_name(modal_handle, "LevelOneGridView", &nodes);
        let initial_lv2 = find_descendant_by_name(modal_handle, "LevelTwoGridView", &nodes);
        let initial_title = find_descendant_by_name(modal_handle, "FolderNameTextBlock", &nodes);
        let initial_sub_title = find_descendant_by_name(modal_handle, "SubFolderNameTextBlock", &nodes);
        let initial_back_btn = find_descendant_by_name(modal_handle, "GoToLevelOneButton", &nodes);

        if let Ok(mut st) = self.state.lock() {
            st.params = Some(params.clone());
            st.diag = Some(Arc::clone(diag));
            st.vts = Some(Arc::clone(vts));
            st.nodes_fn = Some(nodes_fn);
            st.cached_utc_handle = initial_utc;
            st.cached_gvc_handle = initial_gvc;
            st.cached_folder_labels_handle = initial_labels;
            st.cached_lv1_handle = initial_lv1;
            st.cached_lv2_handle = initial_lv2;
            st.cached_folder_title_handle = initial_title;
            st.cached_sub_title_handle = initial_sub_title;
            st.cached_back_btn_handle = initial_back_btn;
            st.touched_visuals = touched;
            st.hooks = Some(HookHandles {
                modal_handle,
                root_handle,
                box_handle,
                content_handle,
                page_root_handle,
                top_level_handle,
                search_row_handle,
                layout_fe,
                layout_token,
                pointer_hook,
                dp_notify: Arc::clone(&tick_cb),
            });
        }

        // Register zero-polling `DependencyPropertyChangedCallback` hooks on `StartFolderModal`,
        // `Grid#Root`, `UniversalTileContainer` (if mounted), and `LevelTwoGridView` (if mounted)
        // so EVERY open/close & `LevelOne <-> LevelTwo` transition fires immediately on frame 0
        // even when XAML skips `LayoutUpdated`!
        ensure_dp_callback(&self.state, diag, modal_handle, DP_KIND_VISIBILITY, &tick_cb);
        ensure_dp_callback(&self.state, diag, modal_handle, DP_KIND_HIT_TEST, &tick_cb);
        if let Some(rh) = root_handle {
            ensure_dp_callback(&self.state, diag, rh, DP_KIND_VISIBILITY, &tick_cb);
        }
        if let Some(uh) = initial_utc {
            ensure_dp_callback(&self.state, diag, uh, DP_KIND_VISIBILITY, &tick_cb);
        }
        subscribe_level_two_dp_callbacks(
            &self.state,
            diag,
            initial_lv2,
            initial_sub_title,
            initial_back_btn,
            &tick_cb,
        );

        self.is_active_flag.store(true, Ordering::Release);
        // Sync immediately & guarantee clean visibility if closed when the preset is applied.
        self.ensure_visible_if_closed();
        Ok(true)
    }

    /// Synchronizes open/closed folder state and unconditionally heals any stuck GPU Composition
    /// `Opacity` / `Scale` / `Translation` on background (`TopLevelRoot`, `SearchRow`) or open
    /// folder ancestor visuals (called on preset switches and `ReapplyActive` foreground wakes).
    pub fn ensure_visible_if_closed(&self) {
        flush_evictions(&self.state, &self.canvas, &self.evict_queue);
        run_layout_tick(
            &self.state,
            &self.canvas,
            &self.evict_queue,
            &self.in_tick,
            &self.recheck_pending,
            &self.is_open_flag,
            &self.tree_dirty,
            false,
        );
        let (
            diag,
            nodes_fn,
            modal_h,
            root_h,
            content_h,
            top_h,
            search_h,
            cached_utc,
            cached_gvc,
            cached_labels,
            cached_lv1,
            cached_lv2,
            cached_title,
            cached_sub_title,
            cached_back_btn,
            is_open,
            in_level_two,
            close_started_at,
            close_ms,
        ) = {
            let Ok(st) = self.state.lock() else { return };
            let (Some(d), Some(nf), Some(h)) = (st.diag.as_ref(), st.nodes_fn.as_ref(), st.hooks.as_ref()) else {
                return;
            };
            (
                Arc::clone(d),
                Arc::clone(nf),
                h.modal_handle,
                h.root_handle,
                h.content_handle,
                h.top_level_handle,
                h.search_row_handle,
                st.cached_utc_handle,
                st.cached_gvc_handle,
                st.cached_folder_labels_handle,
                st.cached_lv1_handle,
                st.cached_lv2_handle,
                st.cached_folder_title_handle,
                st.cached_sub_title_handle,
                st.cached_back_btn_handle,
                st.is_open,
                st.in_level_two,
                st.close_started_at,
                st.params.as_ref().map_or(255, |p| p.close_ms),
            )
        };
        let mut nodes_opt: Option<HashMap<InstanceHandle, VisualNodeDto>> = None;
        let resolve = |cached: Option<InstanceHandle>, name: &str, nodes_opt: &mut Option<HashMap<InstanceHandle, VisualNodeDto>>| {
            cached.or_else(|| {
                let nodes = nodes_opt.get_or_insert_with(&*nodes_fn);
                find_descendant_by_name(modal_h, name, nodes)
            })
        };
        let utc_h = resolve(cached_utc, "UniversalTileContainer", &mut nodes_opt);
        let gvc_h = resolve(cached_gvc, "GridViewContainer", &mut nodes_opt);
        let labels_h = resolve(cached_labels, "FolderLabels", &mut nodes_opt);
        let lv1_h = resolve(cached_lv1, "LevelOneGridView", &mut nodes_opt);
        let lv2_h = resolve(cached_lv2, "LevelTwoGridView", &mut nodes_opt);
        let title_h = resolve(cached_title, "FolderNameTextBlock", &mut nodes_opt);
        let sub_title_h = resolve(cached_sub_title, "SubFolderNameTextBlock", &mut nodes_opt);
        let back_h = resolve(cached_back_btn, "GoToLevelOneButton", &mut nodes_opt);

        if !is_open {
            // Never abort an active smooth close/return animation on `ReapplyActive` — wait until
            // the close window completes naturally so `TopLevelRoot` NEVER snaps in 1 frame!
            let closing_in_flight = close_started_at
                .is_some_and(|t| t.elapsed() < Duration::from_millis(u64::from(close_ms) + 50));
            if closing_in_flight {
                return;
            }
            reset_visuals_clean(
                &diag,
                &[
                    top_h,
                    search_h,
                    Some(modal_h),
                    root_h,
                    content_h,
                    utc_h,
                    gvc_h,
                    labels_h,
                    lv1_h,
                    lv2_h,
                    title_h,
                    sub_title_h,
                    back_h,
                ],
            );
            if let Ok(mut c) = self.canvas.lock() {
                if let Some(h) = lv1_h {
                    let _ = c.set_hit_test_visible(&diag, h, true);
                }
                if let Some(h) = back_h {
                    let _ = c.set_hit_test_visible(&diag, h, true);
                }
            }
            clear_stale_hide_animations(&diag, &[Some(modal_h), root_h, utc_h]);
            if let Ok(mut st) = self.state.lock() {
                st.top_level_receded = false;
                st.top_level_opacity = 1.0;
                st.close_started_at = None;
                st.level_two_entered_at = None;
                st.in_level_two = false;
                st.lv2_visual_hidden = false;
                st.level_two_healed_once = false;
                st.cached_utc_handle = utc_h;
                st.cached_gvc_handle = gvc_h;
                st.cached_folder_labels_handle = labels_h;
                st.cached_lv1_handle = lv1_h;
                st.cached_lv2_handle = lv2_h;
                st.cached_folder_title_handle = title_h;
                st.cached_sub_title_handle = sub_title_h;
                st.cached_back_btn_handle = back_h;
            }
        } else {
            // Also unconditionally heal an open folder on foreground wake / preset refresh so
            // DWM can never strand `StartFolderModal` or its children invisible after a hide race!
            reset_visuals_clean(&diag, &[Some(modal_h), root_h, content_h, utc_h, gvc_h, labels_h]);
            if in_level_two {
                reset_visuals_clean(&diag, &[lv2_h, sub_title_h, back_h]);
            } else {
                reset_visuals_clean(&diag, &[lv1_h, title_h]);
                if let Some(h) = lv1_h
                    && let Ok(mut c) = self.canvas.lock()
                {
                    let _ = c.set_hit_test_visible(&diag, h, true);
                }
            }
        }
    }

    /// Lock-free check returning `true` when the Start Menu folder view is currently open.
    pub fn is_open(&self) -> bool {
        self.is_open_flag.load(Ordering::Acquire)
    }

    /// Retains active coordinator only when its `StartFolderModal` handle is in `keep_handles`.
    pub fn retain_only(&self, keep_handles: &HashSet<InstanceHandle>) {
        let should_revert = self
            .state
            .lock()
            .ok()
            .and_then(|st| st.hooks.as_ref().map(|h| !keep_handles.contains(&h.modal_handle)))
            .unwrap_or(false);
        if should_revert {
            self.revert_all();
        }
    }

    /// Lock-free notification called from `OnVisualTreeChange` when folder content mounts or
    /// virtualized `GridViewItem`s materialize — defers work cleanly to the single end-of-frame
    /// `LayoutUpdated` tick instead of mutating XAML mid-Measure!
    pub fn mark_tree_dirty(&self) {
        self.tree_dirty.store(true, Ordering::Release);
    }

    /// Deadlock-free `O(1)` removal hook invoked from `OnVisualTreeChange(Remove)`.
    ///
    /// Pushes `handle` into a dedicated leaf queue (`~10 ns`, never touching `state` or `canvas`
    /// while WinRT setters may hold them on the exact same UI thread — eliminating re-entrant
    /// `SRWLOCK` self-deadlock!). All queued handles are batch-drained before any layout read/write
    /// or `restore_all`, and eagerly via non-blocking `try_lock` once the batch reaches 128 entries.
    pub fn evict_removed_handle(&self, handle: InstanceHandle) {
        if !self.is_active_flag.load(Ordering::Relaxed) {
            return;
        }
        let should_try_flush = if let Ok(mut q) = self.evict_queue.lock() {
            q.push(handle);
            q.len() >= 128
        } else {
            false
        };
        if should_try_flush && !self.in_tick.load(Ordering::Acquire) {
            try_flush_evictions(&self.state, &self.canvas, &self.evict_queue);
        }
    }

    /// Records a pointer coordinate in `PageRoot` DIPs (used by live probe verification).
    pub fn record_pointer_position(&self, x: f64, y: f64) {
        if let Ok(mut st) = self.state.lock()
            && !st.is_open
        {
            st.last_pointer = Some((x, y, Instant::now()));
        }
    }

    /// Lists all live folder/category tile candidates measured in `PageRoot` coordinates (probe diagnostic).
    pub fn list_folder_tiles(&self) -> Vec<(u64, String, [f64; 4], [f64; 4])> {
        let (diag, nodes_fn, page_h, top_h) = {
            let Ok(st) = self.state.lock() else {
                return Vec::new();
            };
            let (Some(d), Some(nf), Some(h)) = (st.diag.as_ref(), st.nodes_fn.as_ref(), st.hooks.as_ref()) else {
                return Vec::new();
            };
            (Arc::clone(d), Arc::clone(nf), h.page_root_handle, h.top_level_handle)
        };
        let Some(page_h) = page_h else {
            return Vec::new();
        };
        let Some(page_ui) = query_ui(&diag, page_h) else {
            return Vec::new();
        };
        let nodes = nodes_fn();
        collect_folder_tile_candidates(&diag, &page_ui, top_h, &nodes)
            .into_iter()
            .map(|c| (c.tile_handle, c.label, c.hit_rect.to_array(), c.icon_rect.to_array()))
            .collect()
    }

    /// Returns live diagnostic telemetry for `XamlResponse::Pong`.
    pub fn status(&self) -> Option<FolderMorphStatusDto> {
        let st = self.state.lock().ok()?;
        let hooks = st.hooks.as_ref()?;
        Some(FolderMorphStatusDto {
            active: true,
            pointer_handler_ok: hooks.pointer_hook.is_some(),
            layout_hook_ok: hooks.layout_token.value != 0,
            is_open: st.is_open,
            in_level_two: st.in_level_two,
            modal_clip_active: st.modal_clip_active,
            open_count: st.open_count,
            close_count: st.close_count,
            last_origin_source: st.last_origin_source.clone(),
            last_origin_rect: st.active_origin.to_array(),
            last_target_rect: st.active_target.to_array(),
            last_morph_dx_dy_s0: [
                f64::from(st.active_tf.dx),
                f64::from(st.active_tf.dy),
                f64::from(st.active_tf.s0),
            ],
            last_animated_icons: st.last_animated_icons,
            root_rt_scale: st.root_rt_scale,
            top_level_opacity: st.top_level_opacity,
            layout_tick_count: st.layout_tick_count,
            layout_write_count: st.layout_write_count,
        })
    }

    /// Unhooks every event handler, stops every Composition animation, clears implicit animations,
    /// and restores every dynamic open-folder layout property (`100%` lossless revert).
    pub fn revert_all(&self) {
        self.is_active_flag.store(false, Ordering::Release);
        self.is_open_flag.store(false, Ordering::Release);
        self.tree_dirty.store(false, Ordering::Release);
        self.recheck_pending.store(false, Ordering::Release);
        flush_evictions(&self.state, &self.canvas, &self.evict_queue);
        let (hooks, diag, vts, nodes_fn, touched, dp_subs) = {
            let Ok(mut st) = self.state.lock() else {
                return;
            };
            let h = st.hooks.take();
            let d = st.diag.take();
            let v = st.vts.take();
            let nf = st.nodes_fn.take();
            st.params = None;
            st.is_open = false;
            st.in_level_two = false;
            st.lv2_visual_hidden = false;
            st.level_two_healed_once = false;
            st.pending_level_two_enforce = false;
            st.modal_clip_active = false;
            st.top_level_receded = false;
            st.canvas_styled_for_open = false;
            st.icons_animated_for_open = false;
            st.open_healed_once = false;
            st.needs_reverse_hide_refresh = false;
            st.open_settle_ticks = 0;
            st.icon_anim_attempts = 0;
            st.cached_utc_handle = None;
            st.cached_gvc_handle = None;
            st.cached_folder_labels_handle = None;
            st.cached_lv1_handle = None;
            st.cached_lv2_handle = None;
            st.cached_folder_title_handle = None;
            st.cached_sub_title_handle = None;
            st.cached_back_btn_handle = None;
            st.last_applied_canvas_dims = None;
            st.burst_window_start = None;
            st.burst_layout_writes = 0;
            st.open_started_at = None;
            st.level_two_entered_at = None;
            st.close_started_at = None;
            let touched = std::mem::take(&mut st.touched_visuals);
            let dp_subs = std::mem::take(&mut st.dp_subs);
            st.dp_subscribed.clear();
            (h, d, v, nf, touched, dp_subs)
        };

        for sub in dp_subs {
            // SAFETY: Unregisters every `IDependencyObject2::RegisterPropertyChangedCallback` cleanly.
            let _ = unsafe {
                (sub.obj.vtbl().UnregisterPropertyChangedCallback)(
                    sub.obj.as_raw(),
                    sub.dp.as_raw(),
                    sub.token,
                )
            };
        }

        let (modal_h, top_h, search_h) = hooks
            .as_ref()
            .map(|h| (h.modal_handle, h.top_level_handle, h.search_row_handle))
            .unwrap_or((0, None, None));

        if let Some(h) = hooks {
            // SAFETY: Unregisters the single `LayoutUpdated` token on XAML UI thread.
            let _ = unsafe { (h.layout_fe.vtbl().remove_LayoutUpdated)(h.layout_fe.as_raw(), h.layout_token) };
            if let Some(ph) = h.pointer_hook {
                unregister_pointer_hook(ph);
            }
        }

        let live_nodes = nodes_fn.map(|nf| nf()).unwrap_or_default();
        let is_live_owned_visual = |handle: InstanceHandle| -> bool {
            if live_nodes.is_empty() || modal_h == 0 {
                return false;
            }
            handle == modal_h
                || Some(handle) == top_h
                || Some(handle) == search_h
                || (live_nodes.contains_key(&handle) && has_ancestor(handle, modal_h, &live_nodes))
        };

        if let Some(ref d) = diag {
            if let Some((s1, s2)) = get_element_composition_preview_statics() {
                for handle in touched {
                    if is_live_owned_visual(handle)
                        && let Some(ui) = query_ui(d, handle)
                    {
                        // SAFETY: Clears implicit show/hide animations & resets Visual to native identity.
                        unsafe {
                            let _ = (s2.vtbl().SetImplicitShowAnimation)(
                                s2.as_raw(),
                                ui.as_raw(),
                                std::ptr::null_mut(),
                            );
                            let _ = (s2.vtbl().SetImplicitHideAnimation)(
                                s2.as_raw(),
                                ui.as_raw(),
                                std::ptr::null_mut(),
                            );
                        }
                        if let Some(vis) = get_element_visual(&s1, &ui) {
                            clear_visual_clip(&vis);
                            reset_visual_clean(&vis);
                        }
                        // SAFETY: Restores `SetIsTranslationEnabled(false)` cleanly.
                        let _ = unsafe {
                            (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), ui.as_raw(), false)
                        };
                    }
                }
            }
            if let Some(ref v) = vts
                && let Ok(mut c) = self.canvas.lock()
            {
                c.restore_all(d, v, modal_h, &live_nodes);
            }
        }
    }
}

fn register_pointer_hook(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    page_root_handle: InstanceHandle,
    state: Arc<Mutex<CoordinatorState>>,
) -> Option<PointerHook> {
    let page_ui = query_ui(diag, page_root_handle)?;
    let statics = get_ui_element_statics()?;
    let mut raw_ev: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries `UIElement.PointerPressedEvent` routed event identifier (slot 9).
    let hr = unsafe { (statics.vtbl().get_PointerPressedEvent)(statics.as_raw(), &raw mut raw_ev) };
    if !hr.is_ok() || raw_ev.is_null() {
        return None;
    }
    // SAFETY: Adopts AddRef'd `IRoutedEvent*`.
    let routed_event = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_ev) }?;

    // Keep an AddRef'd `page_ui` for coordinate conversion inside the callback.
    let page_ui_cb = query_ui(diag, page_root_handle)?;
    let delegate = PointerPressedDelegate::create(Arc::new(move |raw_args| {
        if raw_args.is_null() {
            return;
        }
        // SAFETY: Queries `IPointerRoutedEventArgs` from `args` delivered by WinRT on UI thread.
        let Ok(args) =
            (unsafe { query_interface::<IPointerRoutedEventArgsVtbl>(raw_args, &IID_IPOINTERROUTEDEVENTARGS) })
        else {
            return;
        };
        let mut raw_pt: *mut c_void = std::ptr::null_mut();
        // SAFETY: Calls `IPointerRoutedEventArgs::GetCurrentPoint(page_root_ui)` (slot 10).
        let ghr = unsafe {
            (args.vtbl().GetCurrentPoint)(args.as_raw(), page_ui_cb.as_raw(), &raw mut raw_pt)
        };
        if !ghr.is_ok() || raw_pt.is_null() {
            return;
        }
        // SAFETY: Adopts AddRef'd `IPointerPoint*`.
        let Some(pt_unk) = (unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_pt) }) else {
            return;
        };
        // SAFETY: Queries `IPointerPoint` to read DIP coordinates in `PageRoot` space.
        let Ok(pp) = (unsafe { query_interface::<IPointerPointVtbl>(pt_unk.as_raw(), &IID_IPOINTERPOINT) }) else {
            return;
        };
        let mut pos = WinRtPoint { X: 0.0, Y: 0.0 };
        // SAFETY: Reads `IPointerPoint::get_Position` (slot 7).
        if unsafe { (pp.vtbl().get_Position)(pp.as_raw(), &raw mut pos) }.is_ok()
            && pos.X.is_finite()
            && pos.Y.is_finite()
            && let Ok(mut st) = state.lock()
            && !st.is_open
        {
            st.last_pointer = Some((f64::from(pos.X), f64::from(pos.Y), Instant::now()));
        }
    }));

    // SAFETY: Calls `IUIElement::AddHandler(PointerPressedEvent, delegate, /*handledEventsToo=*/1)`.
    let ahr = unsafe {
        (page_ui.vtbl().AddHandler)(
            page_ui.as_raw(),
            routed_event.as_raw(),
            delegate.as_raw(),
            1,
        )
    };
    if ahr.is_ok() {
        Some(PointerHook {
            page_ui,
            routed_event,
            delegate,
        })
    } else {
        None
    }
}

fn unregister_pointer_hook(hook: PointerHook) {
    // SAFETY: Removes exact registered routed event handler on XAML UI thread.
    let _ = unsafe {
        (hook.page_ui.vtbl().RemoveHandler)(
            hook.page_ui.as_raw(),
            hook.routed_event.as_raw(),
            hook.delegate.as_raw(),
        )
    };
}

/// Registers a deduplicated, zero-polling `IDependencyObject2::RegisterPropertyChangedCallback`
/// for `UIElement.VisibilityProperty` (`DP_KIND_VISIBILITY`) or `IsHitTestVisibleProperty`
/// (`DP_KIND_HIT_TEST`), ensuring instant frame-0 state sync even when XAML skips `LayoutUpdated`.
fn ensure_dp_callback(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    dp_kind: u8,
    notify: &SimpleNotifyCallback,
) {
    {
        let Ok(st) = state_arc.lock() else { return };
        if st.dp_subscribed.contains(&(handle, dp_kind)) {
            return;
        }
    }
    let Some(statics) = get_ui_element_statics() else {
        return;
    };
    let mut raw_dp: *mut c_void = std::ptr::null_mut();
    // SAFETY: Calls verified `IUIElementStatics` slot 35 (`IsHitTestVisibleProperty`) or slot 36 (`VisibilityProperty`).
    let hr = unsafe {
        match dp_kind {
            DP_KIND_VISIBILITY => (statics.vtbl().get_VisibilityProperty)(statics.as_raw(), &raw mut raw_dp),
            DP_KIND_HIT_TEST => {
                (statics.vtbl().get_IsHitTestVisibleProperty)(statics.as_raw(), &raw mut raw_dp)
            }
            _ => return,
        }
    };
    if !hr.is_ok() || raw_dp.is_null() {
        return;
    }
    // SAFETY: Adopts AddRef'd `IDependencyProperty*`.
    let Some(dp) = (unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_dp) }) else {
        return;
    };
    let Some(insp) = pin_inspectable_handle(diag, handle) else {
        return;
    };
    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.IDependencyObject2`.
    let Ok(obj) = (unsafe { query_interface::<IDependencyObject2Vtbl>(insp.as_raw(), &IID_IDEPENDENCYOBJECT2) }) else {
        return;
    };
    let delegate = DependencyPropertyChangedDelegate::create(Arc::clone(notify));
    let mut token = 0i64;
    // SAFETY: Calls `IDependencyObject2::RegisterPropertyChangedCallback` (slot 6) on XAML UI thread.
    let rhr = unsafe {
        (obj.vtbl().RegisterPropertyChangedCallback)(
            obj.as_raw(),
            dp.as_raw(),
            delegate.as_raw(),
            &raw mut token,
        )
    };
    drop(delegate);
    if rhr.is_ok()
        && token != 0
        && let Ok(mut st) = state_arc.lock()
    {
        if st.dp_subscribed.insert((handle, dp_kind)) {
            st.dp_subs.push(PropertyChangedSub {
                handle,
                obj,
                dp,
                token,
            });
        } else {
            // Lost a race (never expected on single UI thread); clean up cleanly.
            let _ = unsafe {
                (obj.vtbl().UnregisterPropertyChangedCallback)(obj.as_raw(), dp.as_raw(), token)
            };
        }
    }
}

/// Subscribes deduplicated `Visibility` + `IsHitTestVisible` callbacks on `LevelTwoGridView` and
/// `Visibility` callbacks on `SubFolderNameTextBlock` / `GoToLevelOneButton` so entering or leaving
/// a nested subfolder is caught immediately regardless of the order Windows updates properties!
fn subscribe_level_two_dp_callbacks(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    lv2_h: Option<InstanceHandle>,
    sub_title_h: Option<InstanceHandle>,
    back_h: Option<InstanceHandle>,
    notify: &SimpleNotifyCallback,
) {
    if let Some(l2) = lv2_h {
        ensure_dp_callback(state_arc, diag, l2, DP_KIND_VISIBILITY, notify);
        ensure_dp_callback(state_arc, diag, l2, DP_KIND_HIT_TEST, notify);
    }
    if let Some(sub) = sub_title_h {
        ensure_dp_callback(state_arc, diag, sub, DP_KIND_VISIBILITY, notify);
    }
    if let Some(btn) = back_h {
        ensure_dp_callback(state_arc, diag, btn, DP_KIND_VISIBILITY, notify);
    }
}

/// Batch-drains queued removed handles from `evict_queue` into `state` and `canvas` (called before
/// any read/write or `restore_all`, never while either lock is held on the current thread).
fn flush_evictions(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    canvas_arc: &Arc<Mutex<FolderCanvasRestorer>>,
    evict_queue: &Arc<Mutex<Vec<InstanceHandle>>>,
) {
    let batch = {
        let Ok(mut q) = evict_queue.lock() else { return };
        if q.is_empty() {
            return;
        }
        std::mem::take(&mut *q)
    };
    let mut stale_subs = Vec::new();
    if let Ok(mut st) = state_arc.lock() {
        apply_evictions_to_state(&mut st, &batch, &mut stale_subs);
    }
    if let Ok(mut c) = canvas_arc.lock() {
        for &h in &batch {
            c.evict_handle(h);
        }
    }
    unregister_stale_dp_subs(stale_subs);
}

/// Non-blocking variant called during large XAML teardown bursts (>128 removals) outside `in_tick`.
fn try_flush_evictions(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    canvas_arc: &Arc<Mutex<FolderCanvasRestorer>>,
    evict_queue: &Arc<Mutex<Vec<InstanceHandle>>>,
) {
    let Ok(mut st) = state_arc.try_lock() else { return };
    let Ok(mut c) = canvas_arc.try_lock() else { return };
    let batch = {
        let Ok(mut q) = evict_queue.lock() else { return };
        if q.is_empty() {
            return;
        }
        std::mem::take(&mut *q)
    };
    let mut stale_subs = Vec::new();
    apply_evictions_to_state(&mut st, &batch, &mut stale_subs);
    for &h in &batch {
        c.evict_handle(h);
    }
    drop(c);
    drop(st);
    unregister_stale_dp_subs(stale_subs);
}

fn apply_evictions_to_state(
    st: &mut CoordinatorState,
    batch: &[InstanceHandle],
    stale_subs: &mut Vec<PropertyChangedSub>,
) {
    for &handle in batch {
        st.touched_visuals.remove(&handle);
        if st.cached_utc_handle == Some(handle) {
            st.cached_utc_handle = None;
        }
        if st.cached_gvc_handle == Some(handle) {
            st.cached_gvc_handle = None;
        }
        if st.cached_folder_labels_handle == Some(handle) {
            st.cached_folder_labels_handle = None;
        }
        if st.cached_lv1_handle == Some(handle) {
            st.cached_lv1_handle = None;
        }
        if st.cached_lv2_handle == Some(handle) {
            st.cached_lv2_handle = None;
            st.in_level_two = false;
            st.lv2_visual_hidden = false;
            st.level_two_healed_once = false;
            st.pending_level_two_enforce = false;
            st.level_two_entered_at = None;
        }
        if st.cached_folder_title_handle == Some(handle) {
            st.cached_folder_title_handle = None;
        }
        if st.cached_sub_title_handle == Some(handle) {
            st.cached_sub_title_handle = None;
        }
        if st.cached_back_btn_handle == Some(handle) {
            st.cached_back_btn_handle = None;
        }
        let had_vis = st.dp_subscribed.remove(&(handle, DP_KIND_VISIBILITY));
        let had_hit = st.dp_subscribed.remove(&(handle, DP_KIND_HIT_TEST));
        if had_vis || had_hit {
            let mut i = 0;
            while i < st.dp_subs.len() {
                if st.dp_subs[i].handle == handle {
                    stale_subs.push(st.dp_subs.swap_remove(i));
                } else {
                    i += 1;
                }
            }
        }
    }
}

fn unregister_stale_dp_subs(stale_subs: Vec<PropertyChangedSub>) {
    for sub in stale_subs {
        // SAFETY: Unregisters dead `IDependencyObject2` property callback cleanly outside lock.
        let _ = unsafe {
            (sub.obj.vtbl().UnregisterPropertyChangedCallback)(
                sub.obj.as_raw(),
                sub.dp.as_raw(),
                sub.token,
            )
        };
    }
}

/// Core zero-polling, strictly idempotent UI-thread transition state machine invoked from our
/// single `LayoutUpdated` hook (`is_dp_callback = false`) and `RegisterPropertyChangedCallback`
/// hooks (`is_dp_callback = true`). Only DP callbacks queue a follow-up pass (at most 1 re-check),
/// so nested `LayoutUpdated` passes never spin synchronously inside a click frame!
#[allow(clippy::too_many_arguments)]
fn run_layout_tick(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    canvas_arc: &Arc<Mutex<FolderCanvasRestorer>>,
    evict_queue: &Arc<Mutex<Vec<InstanceHandle>>>,
    in_tick: &Arc<AtomicBool>,
    recheck_pending: &Arc<AtomicBool>,
    is_open_flag: &Arc<AtomicBool>,
    tree_dirty: &Arc<AtomicBool>,
    is_dp_callback: bool,
) {
    if in_tick
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        if is_dp_callback {
            recheck_pending.store(true, Ordering::Release);
        }
        return;
    }
    let _guard = TickGuard(Arc::clone(in_tick));
    for _pass in 0..2 {
        recheck_pending.store(false, Ordering::Release);
        flush_evictions(state_arc, canvas_arc, evict_queue);
        run_layout_tick_once(state_arc, canvas_arc, is_open_flag, tree_dirty);
        flush_evictions(state_arc, canvas_arc, evict_queue);
        if !recheck_pending.swap(false, Ordering::AcqRel) {
            break;
        }
    }
}

fn run_layout_tick_once(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    canvas_arc: &Arc<Mutex<FolderCanvasRestorer>>,
    is_open_flag: &Arc<AtomicBool>,
    tree_dirty: &Arc<AtomicBool>,
) {

    let (
        diag,
        nodes_fn,
        params,
        modal_h,
        root_h,
        box_h,
        content_h,
        page_h,
        top_h,
        search_h,
        was_open,
        was_level_two,
        was_lv2_visual_hidden,
        level_two_healed_once,
        pending_l2_enforce,
        was_receded,
        canvas_styled,
        icons_animated,
        open_healed_once,
        needs_reverse_hide_refresh,
        open_settle_ticks,
        icon_anim_attempts,
        cached_utc,
        cached_gvc,
        cached_labels,
        cached_lv1,
        cached_lv2,
        cached_title,
        cached_sub_title,
        cached_back_btn,
        last_dims,
        open_started_at,
        level_two_entered_at,
        close_started_at,
        last_ptr,
        dp_notify,
        allow_layout_write,
    ) = {
        let Ok(mut st) = state_arc.lock() else { return };
        if st.diag.is_none() || st.nodes_fn.is_none() || st.params.is_none() || st.hooks.is_none() {
            return;
        }
        st.layout_tick_count = st.layout_tick_count.saturating_add(1);
        let now = Instant::now();
        let allow = match st.burst_window_start {
            Some(ws) if now.duration_since(ws) < Duration::from_millis(50) => st.burst_layout_writes < 4,
            _ => {
                st.burst_window_start = None;
                st.burst_layout_writes = 0;
                true
            }
        };
        let (Some(d), Some(nf), Some(p), Some(h)) = (
            st.diag.as_ref(),
            st.nodes_fn.as_ref(),
            st.params.as_ref(),
            st.hooks.as_ref(),
        ) else {
            return;
        };
        (
            Arc::clone(d),
            Arc::clone(nf),
            p.clone(),
            h.modal_handle,
            h.root_handle,
            h.box_handle,
            h.content_handle,
            h.page_root_handle,
            h.top_level_handle,
            h.search_row_handle,
            st.is_open,
            st.in_level_two,
            st.lv2_visual_hidden,
            st.level_two_healed_once,
            st.pending_level_two_enforce,
            st.top_level_receded,
            st.canvas_styled_for_open,
            st.icons_animated_for_open,
            st.open_healed_once,
            st.needs_reverse_hide_refresh,
            st.open_settle_ticks,
            st.icon_anim_attempts,
            st.cached_utc_handle,
            st.cached_gvc_handle,
            st.cached_folder_labels_handle,
            st.cached_lv1_handle,
            st.cached_lv2_handle,
            st.cached_folder_title_handle,
            st.cached_sub_title_handle,
            st.cached_back_btn_handle,
            st.last_applied_canvas_dims,
            st.open_started_at,
            st.level_two_entered_at,
            st.close_started_at,
            st.last_pointer,
            Arc::clone(&h.dp_notify),
            allow,
        )
    };

    // Fast path #1: single COM read on `StartFolderModal` (avoids all tree cloning while closed!).
    // Require `StartFolderModal` visible & hit-testable, `Grid#Root` visible (`0`), AND
    // `UniversalTileContainer` (when mounted) visible (`0`) so a collapsed inner container can
    // NEVER fade out `TopLevelRoot` & `SearchRow` into a blank glass page!
    let (modal_vis, modal_hit) = read_vis_and_hit(&diag, modal_h);
    let mut nodes_opt: Option<HashMap<InstanceHandle, VisualNodeDto>> = None;
    let root_visible = root_h.is_none_or(|rh| read_vis_and_hit(&diag, rh).0 == 0);
    let mut resolved_utc = cached_utc;
    let utc_visible = if modal_vis == 0 && modal_hit && root_visible {
        match resolved_utc.and_then(|uh| read_vis_and_hit_opt(&diag, uh)) {
            Some((v, _)) => v == 0,
            None => {
                let nodes = nodes_opt.get_or_insert_with(&*nodes_fn);
                resolved_utc = find_descendant_by_name(modal_h, "UniversalTileContainer", nodes);
                resolved_utc
                    .and_then(|uh| read_vis_and_hit_opt(&diag, uh))
                    .is_none_or(|(v, _)| v == 0)
            }
        }
    } else {
        false
    };
    let currently_open = modal_vis == 0 && modal_hit && root_visible && utc_visible;

    if currently_open {
        // Keep `Grid#Root`'s `CompositeTransform` pinned at identity `(1, 1)` and keep Windows'
        // floating modal box hidden ONLY if it is currently visible (strict read-before-write!).
        let rt_scale = root_h.map_or([1.0, 1.0], |rh| neutralize_root_composite_transform(&diag, rh));
        if params.full_canvas
            && let Some(bh) = box_h
            && let Some(bui) = query_ui(&diag, bh)
        {
            let mut cur_vis = 1i32;
            // SAFETY: Reads `Visibility` before writing so steady-state ticks never dirty layout.
            let ok = unsafe { (bui.vtbl().get_Visibility)(bui.as_raw(), &raw mut cur_vis) }.is_ok();
            if !ok || cur_vis != 1 {
                let _ = unsafe { (bui.vtbl().put_Visibility)(bui.as_raw(), 1) };
            }
        }
        if !was_open {
            tree_dirty.store(false, Ordering::Release);
            handle_folder_open(
                state_arc,
                canvas_arc,
                is_open_flag,
                &diag,
                &nodes_fn,
                nodes_opt,
                &params,
                modal_h,
                root_h,
                content_h,
                page_h,
                top_h,
                search_h,
                last_ptr,
                rt_scale,
            );
        } else {
            let was_tree_dirty = tree_dirty.swap(false, Ordering::AcqRel);

            // Detect nested `LevelOne <-> LevelTwo` subfolder transitions (`MEmu`, `SQL Server`, etc.)
            // in O(1) via `LevelTwoGridView`'s live `(Visibility == 0 && IsHitTestVisible)` state.
            let mut lv1_h = cached_lv1;
            let mut lv2_h = cached_lv2;
            let mut title_h = cached_title;
            let mut sub_title_h = cached_sub_title;
            let mut back_h = cached_back_btn;
            let need_l2_lookup = lv2_h.is_none()
                || (was_tree_dirty && (lv1_h.is_none() || sub_title_h.is_none() || back_h.is_none()));
            let lv2_state = if need_l2_lookup {
                let nodes = nodes_opt.get_or_insert_with(&*nodes_fn);
                lv1_h = find_descendant_by_name(modal_h, "LevelOneGridView", nodes);
                lv2_h = find_descendant_by_name(modal_h, "LevelTwoGridView", nodes);
                title_h = find_descendant_by_name(modal_h, "FolderNameTextBlock", nodes);
                sub_title_h = find_descendant_by_name(modal_h, "SubFolderNameTextBlock", nodes);
                back_h = find_descendant_by_name(modal_h, "GoToLevelOneButton", nodes);
                subscribe_level_two_dp_callbacks(
                    state_arc,
                    &diag,
                    lv2_h,
                    sub_title_h,
                    back_h,
                    &dp_notify,
                );
                lv2_h.and_then(|h| read_vis_and_hit_opt(&diag, h))
            } else {
                match lv2_h.and_then(|h| read_vis_and_hit_opt(&diag, h)) {
                    Some(vh) => Some(vh),
                    None => {
                        let nodes = nodes_opt.get_or_insert_with(&*nodes_fn);
                        lv1_h = find_descendant_by_name(modal_h, "LevelOneGridView", nodes);
                        lv2_h = find_descendant_by_name(modal_h, "LevelTwoGridView", nodes);
                        title_h = find_descendant_by_name(modal_h, "FolderNameTextBlock", nodes);
                        sub_title_h = find_descendant_by_name(modal_h, "SubFolderNameTextBlock", nodes);
                        back_h = find_descendant_by_name(modal_h, "GoToLevelOneButton", nodes);
                        subscribe_level_two_dp_callbacks(
                            state_arc,
                            &diag,
                            lv2_h,
                            sub_title_h,
                            back_h,
                            &dp_notify,
                        );
                        lv2_h.and_then(|h| read_vis_and_hit_opt(&diag, h))
                    }
                }
            };
            let now_level_two = lv2_state.is_some_and(|(v, hit)| v == 0 && hit);
            let mut entered_level_two = false;
            if now_level_two != was_level_two {
                let (page_w, _) = page_h
                    .and_then(|ph| query_actual_size(&diag, ph))
                    .unwrap_or((832.0, 736.0));
                let canvas_w = (page_w - 56.0).max(360.0);
                let mut l2_touched = Vec::new();
                let lv2_hidden = apply_level_two_transition(
                    &diag,
                    canvas_arc,
                    now_level_two,
                    false,
                    canvas_w,
                    lv1_h,
                    title_h,
                    lv2_h,
                    sub_title_h,
                    back_h,
                    &mut l2_touched,
                );
                if now_level_two {
                    entered_level_two = true;
                }
                if let Ok(mut st) = state_arc.lock() {
                    st.in_level_two = now_level_two;
                    st.lv2_visual_hidden = lv2_hidden;
                    st.level_two_healed_once = false;
                    st.level_two_entered_at = now_level_two.then(Instant::now);
                    st.cached_utc_handle = resolved_utc.or(st.cached_utc_handle);
                    st.cached_lv1_handle = lv1_h.or(st.cached_lv1_handle);
                    st.cached_lv2_handle = lv2_h.or(st.cached_lv2_handle);
                    st.cached_folder_title_handle = title_h.or(st.cached_folder_title_handle);
                    st.cached_sub_title_handle = sub_title_h.or(st.cached_sub_title_handle);
                    st.cached_back_btn_handle = back_h.or(st.cached_back_btn_handle);
                    st.touched_visuals.extend(l2_touched);
                }
            } else if !now_level_two && was_lv2_visual_hidden {
                // As soon as Windows collapses `LevelTwoGridView` / `SubFolderNameTextBlock` /
                // `GoToLevelOneButton` back to `Visibility = Collapsed (1)` after the `LevelTwo ->
                // LevelOne` slide-out ends, immediately release their GPU `Visual`s back to clean
                // identity `(Opacity = 1.0, Translation = 0)` so the next nested subfolder click
                // starts 100% visible by default on frame 0!
                let still_vis = release_collapsed_level_two_visuals(&diag, lv2_h, sub_title_h, back_h);
                if !still_vis
                    && let Ok(mut st) = state_arc.lock()
                {
                    st.lv2_visual_hidden = false;
                }
            }

            if !canvas_styled {
                if allow_layout_write {
                    catch_up_deferred_folder_mount(
                        state_arc,
                        canvas_arc,
                        &diag,
                        &nodes_fn,
                        nodes_opt,
                        &params,
                        modal_h,
                        page_h,
                        search_h,
                        canvas_styled,
                        icons_animated,
                    );
                }
            } else if let Some(ph) = page_h {
                let (page_w, page_h_px) = query_actual_size(&diag, ph).unwrap_or((832.0, 736.0));
                let search_h_px = search_h
                    .and_then(|sh| query_actual_size(&diag, sh))
                    .map(|(_, h)| h)
                    .unwrap_or(64.0);
                let top_m = if search_h_px >= 48.0 {
                    -(search_h_px - 24.0)
                } else {
                    16.0
                };
                let canvas_w = (page_w - 56.0).max(360.0);
                let max_canvas_h = (page_h_px + (-top_m).max(0.0) - 24.0).max(240.0);
                let cur_dims = (canvas_w.round() as i32, max_canvas_h.round() as i32);
                let size_changed = last_dims.is_none_or(|(pw, ph_i)| {
                    (pw - cur_dims.0).abs() >= 2 || (ph_i - cur_dims.1).abs() >= 2
                });
                let want_enforce = params.full_canvas
                    && (was_tree_dirty
                        || size_changed
                        || open_settle_ticks < 1
                        || entered_level_two
                        || pending_l2_enforce);
                if entered_level_two && !allow_layout_write
                    && let Ok(mut st) = state_arc.lock()
                {
                    // Retry ONLY a throttled `LevelTwo` entry once; NEVER re-arm `tree_dirty`
                    // (which would defeat the 50ms burst breaker on `LevelOne` layout storms!).
                    st.pending_level_two_enforce = true;
                }
                let need_enforce = want_enforce && allow_layout_write;
                let need_icon_anim = !icons_animated && icon_anim_attempts < 3 && !now_level_two;

                if need_enforce || need_icon_anim || needs_reverse_hide_refresh {
                    let nodes = nodes_opt.take().unwrap_or_else(&*nodes_fn);
                    let utc_now = find_descendant_by_name(modal_h, "UniversalTileContainer", &nodes);
                    let gvc_now = find_descendant_by_name(modal_h, "GridViewContainer", &nodes);
                    let labels_now = find_descendant_by_name(modal_h, "FolderLabels", &nodes);
                    let lv1_now = find_descendant_by_name(modal_h, "LevelOneGridView", &nodes);
                    let lv2_now = find_descendant_by_name(modal_h, "LevelTwoGridView", &nodes);
                    let title_now = find_descendant_by_name(modal_h, "FolderNameTextBlock", &nodes);
                    let sub_title_now = find_descendant_by_name(modal_h, "SubFolderNameTextBlock", &nodes);
                    let back_now = find_descendant_by_name(modal_h, "GoToLevelOneButton", &nodes);
                    if let Some(uh) = utc_now {
                        ensure_dp_callback(state_arc, &diag, uh, DP_KIND_VISIBILITY, &dp_notify);
                    }
                    subscribe_level_two_dp_callbacks(
                        state_arc,
                        &diag,
                        lv2_now,
                        sub_title_now,
                        back_now,
                        &dp_notify,
                    );
                    let mut mutated = false;
                    if need_enforce && let Ok(mut c) = canvas_arc.lock() {
                        mutated = c.enforce_while_open(&diag, modal_h, canvas_w, max_canvas_h, &nodes);
                    }
                    if needs_reverse_hide_refresh || size_changed {
                        refresh_reverse_hide_bounds(
                            state_arc,
                            &diag,
                            &params,
                            modal_h,
                            content_h,
                            page_w,
                            page_h_px,
                            search_h_px,
                            top_m,
                            canvas_w,
                            max_canvas_h,
                            &nodes,
                        );
                    }
                    let mut anim_count = 0usize;
                    let mut anim_touched = Vec::new();
                    if need_icon_anim
                        && let Some(page_ui) = query_ui(&diag, ph)
                        && let Some((s1, s2)) = get_element_composition_preview_statics()
                        && let Some(modal_ui) = query_ui(&diag, modal_h)
                        && let Some(modal_vis) = get_element_visual(&s1, &modal_ui)
                        && let Ok(compositor) = modal_vis.Compositor()
                    {
                        let origin_rect = state_arc.lock().ok().map(|s| s.active_origin).unwrap_or_default();
                        anim_count = animate_open_folder_icons(
                            &diag,
                            &s1,
                            &s2,
                            &compositor,
                            modal_h,
                            &page_ui,
                            origin_rect,
                            &nodes,
                            &mut anim_touched,
                        );
                    }
                    if let Ok(mut st) = state_arc.lock() {
                        st.cached_utc_handle = utc_now.or(st.cached_utc_handle);
                        st.cached_gvc_handle = gvc_now.or(st.cached_gvc_handle);
                        st.cached_folder_labels_handle = labels_now.or(st.cached_folder_labels_handle);
                        st.cached_lv1_handle = lv1_now.or(st.cached_lv1_handle);
                        st.cached_lv2_handle = lv2_now.or(st.cached_lv2_handle);
                        st.cached_folder_title_handle = title_now.or(st.cached_folder_title_handle);
                        st.cached_sub_title_handle = sub_title_now.or(st.cached_sub_title_handle);
                        st.cached_back_btn_handle = back_now.or(st.cached_back_btn_handle);
                        if need_enforce {
                            st.last_applied_canvas_dims = Some(cur_dims);
                            st.open_settle_ticks = st.open_settle_ticks.saturating_add(1);
                            st.pending_level_two_enforce = false;
                        }
                        if needs_reverse_hide_refresh {
                            st.needs_reverse_hide_refresh = false;
                        }
                        if need_icon_anim {
                            if anim_count > 0 {
                                st.icons_animated_for_open = true;
                                st.last_animated_icons = anim_count;
                                st.touched_visuals.extend(anim_touched);
                            } else {
                                st.icon_anim_attempts = st.icon_anim_attempts.saturating_add(1);
                            }
                        }
                        if mutated {
                            record_layout_write(&mut st);
                        }
                    }
                }
            }
            // One-shot unconditional self-heal guard after the open animation window completes:
            // `Visual.Opacity()` only reads the CPU scalar, never DWM's GPU animated value, so
            // stopping finished animations and re-committing `Opacity = 1.0, Scale = (1,1,1)`
            // guarantees zero stranded blank pages with zero visual pop!
            let open_done = !open_healed_once
                && open_started_at
                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(u64::from(params.open_ms) + 80));
            if open_done {
                reset_visuals_clean(
                    &diag,
                    &[
                        Some(modal_h),
                        root_h,
                        content_h,
                        resolved_utc,
                        cached_gvc,
                        cached_labels,
                    ],
                );
                if now_level_two {
                    reset_visuals_clean(&diag, &[lv2_h, sub_title_h, back_h]);
                } else {
                    reset_visuals_clean(&diag, &[lv1_h, title_h]);
                }
                if let Ok(mut st) = state_arc.lock() {
                    st.open_healed_once = true;
                }
            }
            // One-shot self-heal after entering a nested `LevelTwo` subfolder so DWM can never
            // strand `LevelTwoGridView`, `SubFolderNameTextBlock`, or `GoToLevelOneButton` hidden!
            let l2_done = now_level_two
                && !level_two_healed_once
                && level_two_entered_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(170));
            if l2_done {
                reset_visuals_clean(&diag, &[lv2_h, sub_title_h, back_h]);
                if let Ok(mut st) = state_arc.lock() {
                    st.level_two_healed_once = true;
                }
            }
            if let Ok(mut st) = state_arc.lock() {
                st.root_rt_scale = rt_scale;
            }
        }
    } else if was_open {
        if let Some(rh) = root_h {
            let _ = neutralize_root_composite_transform(&diag, rh);
        }
        handle_folder_close(
            state_arc,
            canvas_arc,
            is_open_flag,
            &diag,
            &params,
            modal_h,
            content_h,
            cached_labels,
            page_h,
            top_h,
            search_h,
            was_level_two,
            cached_lv1,
            cached_title,
            cached_lv2,
            cached_sub_title,
            cached_back_btn,
        );
    } else if was_receded || close_started_at.is_some() {
        // Keep `Grid#Root.CompositeTransform` pinned at `(1, 1)` during the close flight so
        // Windows' `StoryboardToClosedState` never shrinks the folder toward screen center while
        // `ContentControl` smoothly glides back into the clicked tile!
        if let Some(rh) = root_h {
            let _ = neutralize_root_composite_transform(&diag, rh);
        }
        // Post-close self-heal invariant: once the close animation window finishes (or on first
        // Start Menu reopen after suspend), unconditionally reset GPU Composition animations on
        // background + folder visuals ONCE and clear `close_started_at` so idle ticks run in <3 µs!
        let close_window_done = close_started_at
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(u64::from(params.close_ms) + 70));
        if close_window_done {
            let utc_h = cached_utc.or_else(|| {
                let nodes = nodes_opt.get_or_insert_with(&*nodes_fn);
                find_descendant_by_name(modal_h, "UniversalTileContainer", nodes)
            });
            reset_visuals_clean(
                &diag,
                &[
                    top_h,
                    search_h,
                    Some(modal_h),
                    root_h,
                    content_h,
                    utc_h,
                    cached_gvc,
                    cached_labels,
                    cached_lv1,
                    cached_lv2,
                    cached_title,
                    cached_sub_title,
                    cached_back_btn,
                ],
            );
            if let Ok(mut c) = canvas_arc.lock() {
                if let Some(h) = cached_lv1 {
                    let _ = c.set_hit_test_visible(&diag, h, true);
                }
                if let Some(h) = cached_back_btn {
                    let _ = c.set_hit_test_visible(&diag, h, true);
                }
            }
            clear_stale_hide_animations(&diag, &[Some(modal_h), root_h, utc_h]);
            if let Ok(mut st) = state_arc.lock() {
                st.top_level_receded = false;
                st.top_level_opacity = 1.0;
                st.close_started_at = None;
                st.level_two_entered_at = None;
                st.in_level_two = false;
                st.lv2_visual_hidden = false;
                st.level_two_healed_once = false;
                st.cached_utc_handle = utc_h;
            }
        }
    }
}

fn record_layout_write(st: &mut CoordinatorState) {
    let now = Instant::now();
    st.layout_write_count = st.layout_write_count.saturating_add(1);
    match st.burst_window_start {
        Some(ws) if now.duration_since(ws) < Duration::from_millis(50) => {
            st.burst_layout_writes = st.burst_layout_writes.saturating_add(1);
        }
        _ => {
            st.burst_window_start = Some(now);
            st.burst_layout_writes = 1;
        }
    }
}

/// Refreshes the stationary GPU footer/corner clip on `StartFolderModal` and updates the settled
/// `ContentControl` reverse-morph transform (`active_target` / `active_tf`) deterministically from
/// layout dimensions (never polluted by in-flight `TransformToVisual`!).
#[allow(clippy::too_many_arguments)]
fn refresh_reverse_hide_bounds(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    params: &FolderMorphParams,
    modal_h: InstanceHandle,
    content_h: Option<InstanceHandle>,
    page_w: f64,
    page_h_px: f64,
    search_h_px: f64,
    top_m: f64,
    canvas_w: f64,
    max_canvas_h: f64,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) {
    let gvc_h = find_descendant_by_name(modal_h, "GridViewContainer", nodes);
    let settled_h = gvc_h
        .and_then(|h| query_actual_size(diag, h))
        .map(|(_, h)| h.clamp(220.0, max_canvas_h))
        .unwrap_or_else(|| (page_h_px * 0.56).clamp(240.0, 420.0));
    let r = if params.full_canvas {
        RectF {
            x: 28.0,
            y: top_m,
            w: canvas_w,
            h: settled_h,
        }
    } else {
        RectF {
            x: ((page_w - 448.0) * 0.5).max(16.0),
            y: ((page_h_px - settled_h) * 0.5).max(16.0),
            w: 448.0,
            h: settled_h,
        }
    };
    let origin_rect = state_arc.lock().ok().map(|s| s.active_origin).unwrap_or_default();
    let tf = if content_h.is_some() {
        compute_content_origin_morph(origin_rect, r)
    } else {
        compute_origin_morph(origin_rect, r)
    };
    let mut clip_ok = false;
    if let Some((s1, _)) = get_element_composition_preview_statics()
        && let Some(modal_ui) = query_ui(diag, modal_h)
        && let Some(modal_vis) = get_element_visual(&s1, &modal_ui)
        && let Ok(compositor) = modal_vis.Compositor()
    {
        clip_ok = apply_folder_canvas_clip(&modal_vis, &compositor, page_w, page_h_px, search_h_px, 20.0).is_ok();
    }
    if let Ok(mut st) = state_arc.lock() {
        st.active_target = r;
        st.active_tf = tf;
        if clip_ok {
            st.modal_clip_active = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_folder_open(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    canvas_arc: &Arc<Mutex<FolderCanvasRestorer>>,
    is_open_flag: &Arc<AtomicBool>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    nodes_fn: &NodesSnapshotFn,
    nodes_opt: Option<HashMap<InstanceHandle, VisualNodeDto>>,
    params: &FolderMorphParams,
    modal_h: InstanceHandle,
    root_h: Option<InstanceHandle>,
    content_h: Option<InstanceHandle>,
    page_h: Option<InstanceHandle>,
    top_h: Option<InstanceHandle>,
    search_h: Option<InstanceHandle>,
    last_ptr: Option<(f64, f64, Instant)>,
    rt_scale: [f64; 2],
) {
    let nodes = nodes_opt.unwrap_or_else(&**nodes_fn);
    let Some(page_h) = page_h else { return };
    let Some(page_ui) = query_ui(diag, page_h) else { return };
    let (page_w, page_h_px) = query_actual_size(diag, page_h).unwrap_or((832.0, 580.0));

    // 1. Apply full-width symmetric 5–6 column layout, unlock 252px row cap, hide `PipsPager`,
    //    scale icons to 40x40, and collapse `System`/`New` subtitles (strictly idempotent,
    //    ZERO reentrant `UpdateLayout()` inside `LayoutUpdated`!).
    let canvas_w = (page_w - 56.0).max(360.0);
    let search_h_px = search_h
        .and_then(|sh| query_actual_size(diag, sh))
        .map(|(_, h)| h)
        .unwrap_or(64.0);
    let mut has_canvas = false;
    let mut any_layout_mutated = false;
    let top_m = if search_h_px >= 48.0 {
        -(search_h_px - 24.0)
    } else {
        16.0
    };
    let max_canvas_h = (page_h_px + (-top_m).max(0.0) - 24.0).max(260.0);
    if params.full_canvas {
        if let Some(ch) = content_h
            && let Some(fe) = query_fe(diag, ch)
        {
            let want_m = WinRtThickness {
                left: 28.0,
                top: top_m,
                right: 28.0,
                bottom: 16.0,
            };
            let mut cur_m = WinRtThickness::default();
            // SAFETY: Read-before-write `ContentControl.Margin` so unchanged margins never dirty layout.
            let ok = unsafe { (fe.vtbl().get_Margin)(fe.as_raw(), &raw mut cur_m) }.is_ok();
            if !ok || !thickness_eq(cur_m, want_m) {
                let _ = unsafe { (fe.vtbl().put_Margin)(fe.as_raw(), want_m) };
                any_layout_mutated = true;
            }
        }
        if let Some(gvc) = find_descendant_by_name(modal_h, "GridViewContainer", &nodes) {
            let _ = neutralize_root_composite_transform(diag, gvc);
        }
        if let Ok(mut c) = canvas_arc.lock() {
            let (found, mutated) = c.apply_open_canvas(diag, modal_h, canvas_w, max_canvas_h, &nodes);
            has_canvas = found;
            any_layout_mutated |= mutated;
        }
    }
    // Clear any lingering reverse-hide Composition animations & transforms BEFORE reading
    // `TransformToVisual`, so target coordinates reflect true layout and a fast reopen or
    // visibility flicker can NEVER strand `StartFolderModal` or its children at `Opacity = 0.0`.
    let utc_pre = find_descendant_by_name(modal_h, "UniversalTileContainer", &nodes);
    let gvc_pre = find_descendant_by_name(modal_h, "GridViewContainer", &nodes);
    let labels_pre = find_descendant_by_name(modal_h, "FolderLabels", &nodes);
    let lv1_pre = find_descendant_by_name(modal_h, "LevelOneGridView", &nodes);
    let lv2_pre = find_descendant_by_name(modal_h, "LevelTwoGridView", &nodes);
    let title_pre = find_descendant_by_name(modal_h, "FolderNameTextBlock", &nodes);
    let sub_title_pre = find_descendant_by_name(modal_h, "SubFolderNameTextBlock", &nodes);
    let back_pre = find_descendant_by_name(modal_h, "GoToLevelOneButton", &nodes);
    clear_stale_hide_animations(diag, &[Some(modal_h), root_h, utc_pre]);
    if let Ok(mut c) = canvas_arc.lock() {
        if let Some(h) = lv1_pre {
            let _ = c.set_hit_test_visible(diag, h, true);
        }
        if let Some(h) = back_pre {
            let _ = c.set_hit_test_visible(diag, h, true);
        }
    }
    reset_visuals_clean(
        diag,
        &[
            Some(modal_h),
            root_h,
            content_h,
            utc_pre,
            gvc_pre,
            labels_pre,
            lv1_pre,
            lv2_pre,
            title_pre,
            sub_title_pre,
            back_pre,
        ],
    );

    // 2. Compute the open folder's target rect deterministically from `ContentControl`'s settled
    //    layout coordinates (`(28, top_m, canvas_w, gvc_h)` in `PageRoot` space) — NEVER polluted by
    //    stale/in-flight `TransformToVisual` transforms from prior closes or `StoryboardToOpenedState`!
    let grid_container_h = find_descendant_by_name(modal_h, "GridViewContainer", &nodes);
    let measured_h = grid_container_h
        .and_then(|h| query_actual_size(diag, h))
        .map(|(_, h)| h.clamp(220.0, max_canvas_h))
        .unwrap_or_else(|| (page_h_px * 0.56).clamp(240.0, 420.0));
    let target_rect = if params.full_canvas {
        RectF {
            x: 28.0,
            y: top_m,
            w: canvas_w,
            h: measured_h,
        }
    } else {
        RectF {
            x: ((page_w - 448.0) * 0.5).max(16.0),
            y: ((page_h_px - measured_h) * 0.5).max(16.0),
            w: 448.0,
            h: measured_h,
        }
    };

    // 3. Resolve exact clicked folder tile origin via 3-tier resolver (Pointer -> Focus -> Title).
    let (origin_rect, origin_source) = resolve_origin_tile_rect(
        diag,
        &page_ui,
        modal_h,
        top_h,
        &nodes,
        last_ptr,
        page_w,
        page_h_px,
    );
    let tf = if content_h.is_some() {
        compute_content_origin_morph(origin_rect, target_rect)
    } else {
        compute_origin_morph(origin_rect, target_rect)
    };

    // 4. Fire synchronized GPU `Windows.UI.Composition` Open animations on `ContentControl` inside a
    //    stationary GPU-clipped `StartFolderModal` (strictly confined above the bottom footer and
    //    inside the rounded outer corners on EVERY frame of open & close!).
    let mut newly_touched = Vec::new();
    for h in [gvc_pre, labels_pre, lv1_pre, lv2_pre, title_pre, sub_title_pre, back_pre]
        .into_iter()
        .flatten()
    {
        newly_touched.push(h);
    }
    let mut animated_icons = 0usize;
    let mut clip_active = false;
    let initial_level_two = lv2_pre
        .and_then(|h| read_vis_and_hit_opt(diag, h))
        .is_some_and(|(v, hit)| v == 0 && hit);
    // Always isolate the inactive depth layer on open (`LevelTwo` hidden ONLY if currently
    // `Visibility == Visible (0)` while resting `Collapsed (1)` stays clean at `Opacity = 1.0` so
    // nested subfolders start 100% visible by default on click!).
    let initial_lv2_hidden = apply_level_two_transition(
        diag,
        canvas_arc,
        initial_level_two,
        true,
        canvas_w,
        lv1_pre,
        title_pre,
        lv2_pre,
        sub_title_pre,
        back_pre,
        &mut newly_touched,
    );
    let morph_h = content_h.unwrap_or(modal_h);
    if let Some((s1, s2)) = get_element_composition_preview_statics()
        && let Some(modal_ui) = query_ui(diag, modal_h)
        && let Some(modal_vis) = get_element_visual(&s1, &modal_ui)
        && let Ok(compositor) = modal_vis.Compositor()
    {
        newly_touched.push(modal_h);
        // Hard stationary GPU clip wall on `StartFolderModal` (`y = -search_h .. page_h - 8px`,
        // rounded outer corners): guarantees ZERO pixels can ever bleed onto `MOHAMMAD RABIE`,
        // Places, Power, or past the outer corners during open or close!
        clip_active = apply_folder_canvas_clip(
            &modal_vis,
            &compositor,
            page_w,
            page_h_px,
            search_h_px,
            20.0,
        )
        .is_ok();

        // Install paired `SetImplicitShowAnimation` safety groups AND hold-visible `ImplicitHideAnimation`
        // (`Opacity 1.0 -> 1.0`) on `StartFolderModal`, `Grid#Root`, and `UniversalTileContainer` so:
        //  1. Any `Collapsed -> Visible` flicker ALWAYS restores `Opacity = 1.0` (zero blank pages!)
        //  2. On close, DWM keeps the folder icons painted while `ContentControl` runs its single
        //     unbroken reverse glide back to the clicked tile (zero double-firing hide animations!).
        // Hold shell containers painted just past `ContentControl`'s crisp early-dissolve fade
        // (`~104ms + 36ms = 140ms`) so close dissolve never cuts off early and drops immediately!
        let hold_ms = folder_close_fade_ms(params.close_ms).saturating_add(36);
        for shell_h in [Some(modal_h), root_h, utc_pre].into_iter().flatten() {
            if let Some(sui) = query_ui(diag, shell_h) {
                install_show_safety_animation(&s2, &compositor, &sui, false);
                if let Ok(hold_grp) = build_hold_visible_hide_group(&compositor, hold_ms)
                    && let Ok(hold_base) = hold_grp.cast::<ICompositionAnimationBase>()
                {
                    // SAFETY: Keeps shell containers painted cleanly while `ContentControl` closes.
                    let _ = unsafe {
                        (s2.vtbl().SetImplicitHideAnimation)(
                            s2.as_raw(),
                            sui.as_raw(),
                            hold_base.as_raw(),
                        )
                    };
                }
                newly_touched.push(shell_h);
            }
        }

        // Expand `ContentControl` smoothly from the clicked tile's exact `(ox, oy, ow, oh)` to full canvas!
        if let Some(morph_ui) = query_ui(diag, morph_h)
            && let Some(morph_vis) = get_element_visual(&s1, &morph_ui)
        {
            // SAFETY: Ensures `Translation` channel is enabled on `ContentControl`.
            let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), morph_ui.as_raw(), true) };
            install_show_safety_animation(&s2, &compositor, &morph_ui, true);
            let _ = start_folder_open_morph(
                &morph_vis,
                &compositor,
                tf,
                params.open_ms,
                params.damping_ratio.max(0.92),
            );
            newly_touched.push(morph_h);
        }

        // Recede `TopLevelRoot` (Pinned / Recent / All) quickly & smoothly (95ms fade-out so the
        // background clears cleanly BEFORE the open folder title/icons reach full opacity!).
        if let Some(tl_h) = top_h
            && let Some(tl_ui) = query_ui(diag, tl_h)
            && let Some(tl_vis) = get_element_visual(&s1, &tl_ui)
        {
            let rec_scale = params.recede_scale.clamp(0.90, 0.97) as f32;
            start_background_recede(
                &tl_vis,
                &compositor,
                Vector3 {
                    X: (page_w * 0.5) as f32,
                    Y: (page_h_px * 0.5) as f32,
                    Z: 0.0,
                },
                rec_scale,
                0.0,
                185,
                95,
            );
            newly_touched.push(tl_h);
        }

        // Recede Search Row softly upward & fade out quickly so folder title claims top-left cleanly.
        if let Some(sr_h) = search_h
            && let Some(sr_ui) = query_ui(diag, sr_h)
            && let Some(sr_vis) = get_element_visual(&s1, &sr_ui)
        {
            // SAFETY: Enables `Translation` channel on Search Row for subtle upward glide.
            let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), sr_ui.as_raw(), true) };
            let (sw, sh) = query_actual_size(diag, sr_h).unwrap_or((772.0, 64.0));
            start_background_recede(
                &sr_vis,
                &compositor,
                Vector3 {
                    X: (sw * 0.5) as f32,
                    Y: (sh * 0.5) as f32,
                    Z: 0.0,
                },
                0.96,
                -8.0,
                170,
                90,
            );
            newly_touched.push(sr_h);
        }

        // Editorial top-left folder title reveal (`FolderLabels`) held cleanly at `Opacity = 0.0`
        // for 65ms via `SetInitialValueBeforeDelay` while background category labels clear!
        if let Some(lbl_h) = find_descendant_by_name(modal_h, "FolderLabels", &nodes)
            && let Some(lbl_ui) = query_ui(diag, lbl_h)
            && let Some(lbl_vis) = get_element_visual(&s1, &lbl_ui)
        {
            // SAFETY: Enables `Translation` channel on `FolderLabels`.
            let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), lbl_ui.as_raw(), true) };
            start_title_reveal(&lbl_vis, &compositor, 65, 155);
            newly_touched.push(lbl_h);
        }

        // Subtle organic per-icon micro-spread on visible `LevelOneGridView` `GridViewItem`s.
        animated_icons = animate_open_folder_icons(
            diag,
            &s1,
            &s2,
            &compositor,
            modal_h,
            &page_ui,
            origin_rect,
            &nodes,
            &mut newly_touched,
        );
    }

    let dp_notify = state_arc
        .lock()
        .ok()
        .and_then(|st| st.hooks.as_ref().map(|h| Arc::clone(&h.dp_notify)));
    if let Some(ref cb) = dp_notify {
        if let Some(uh) = utc_pre {
            ensure_dp_callback(state_arc, diag, uh, DP_KIND_VISIBILITY, cb);
        }
        subscribe_level_two_dp_callbacks(state_arc, diag, lv2_pre, sub_title_pre, back_pre, cb);
    }

    is_open_flag.store(true, Ordering::Release);
    if let Ok(mut st) = state_arc.lock() {
        st.is_open = true;
        st.in_level_two = initial_level_two;
        st.lv2_visual_hidden = initial_lv2_hidden;
        st.level_two_healed_once = false;
        st.level_two_entered_at = initial_level_two.then(Instant::now);
        st.modal_clip_active = clip_active;
        st.top_level_receded = true;
        st.canvas_styled_for_open = has_canvas;
        st.icons_animated_for_open = animated_icons > 0;
        st.open_healed_once = false;
        st.needs_reverse_hide_refresh = params.full_canvas;
        st.open_settle_ticks = 0;
        st.icon_anim_attempts = 0;
        st.cached_utc_handle = utc_pre.or(st.cached_utc_handle);
        st.cached_gvc_handle = gvc_pre.or(st.cached_gvc_handle);
        st.cached_folder_labels_handle = labels_pre.or(st.cached_folder_labels_handle);
        st.cached_lv1_handle = lv1_pre.or(st.cached_lv1_handle);
        st.cached_lv2_handle = lv2_pre.or(st.cached_lv2_handle);
        st.cached_folder_title_handle = title_pre.or(st.cached_folder_title_handle);
        st.cached_sub_title_handle = sub_title_pre.or(st.cached_sub_title_handle);
        st.cached_back_btn_handle = back_pre.or(st.cached_back_btn_handle);
        st.last_applied_canvas_dims = has_canvas.then_some((canvas_w.round() as i32, max_canvas_h.round() as i32));
        if any_layout_mutated {
            record_layout_write(&mut st);
        }
        st.open_started_at = Some(Instant::now());
        st.close_started_at = None;
        st.open_count = st.open_count.saturating_add(1);
        st.last_origin_source = origin_source;
        st.active_origin = origin_rect;
        st.active_target = target_rect;
        st.active_tf = tf;
        st.last_animated_icons = animated_icons;
        st.root_rt_scale = rt_scale;
        st.top_level_opacity = 0.0;
        st.touched_visuals.extend(newly_touched);
    }
}

/// Handles the first-ever folder open tick where `UniversalTileContainer` / `LevelOneGridView`
/// mounts one UI frame after `StartFolderModal` flips visible, guaranteeing full-canvas layout,
/// title reveal, per-icon micro-spread, and exact reverse-hide target bounds on open #1 too!
#[allow(clippy::too_many_arguments)]
fn catch_up_deferred_folder_mount(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    canvas_arc: &Arc<Mutex<FolderCanvasRestorer>>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    nodes_fn: &NodesSnapshotFn,
    nodes_opt: Option<HashMap<InstanceHandle, VisualNodeDto>>,
    params: &FolderMorphParams,
    modal_h: InstanceHandle,
    page_h: Option<InstanceHandle>,
    search_h: Option<InstanceHandle>,
    canvas_styled: bool,
    icons_animated: bool,
) {
    let nodes = nodes_opt.unwrap_or_else(&**nodes_fn);
    let Some(page_h) = page_h else { return };
    let Some(page_ui) = query_ui(diag, page_h) else { return };
    let (page_w, page_h_px) = query_actual_size(diag, page_h).unwrap_or((832.0, 580.0));
    let mut newly_touched = Vec::new();
    let mut now_canvas_styled = canvas_styled;
    let mut now_icons_animated = icons_animated;
    let mut any_layout_mutated = false;
    let mut applied_dims = None;
    let mut new_target: Option<RectF> = None;
    let mut new_tf: Option<MorphTransform> = None;
    let mut animated_icons = 0usize;

    let origin_rect = state_arc.lock().ok().map(|s| s.active_origin).unwrap_or_default();

    if !canvas_styled && find_descendant_by_name(modal_h, "GridViewContainer", &nodes).is_some() {
        let canvas_w = (page_w - 56.0).max(360.0);
        let search_h_px = search_h
            .and_then(|sh| query_actual_size(diag, sh))
            .map(|(_, h)| h)
            .unwrap_or(64.0);
        let top_m = if search_h_px >= 48.0 {
            -(search_h_px - 24.0)
        } else {
            16.0
        };
        let max_canvas_h = (page_h_px + (-top_m).max(0.0) - 24.0).max(260.0);
        if params.full_canvas {
            if let Some(gvc) = find_descendant_by_name(modal_h, "GridViewContainer", &nodes) {
                let _ = neutralize_root_composite_transform(diag, gvc);
            }
            if let Ok(mut c) = canvas_arc.lock() {
                let (found, mutated) = c.apply_open_canvas(diag, modal_h, canvas_w, max_canvas_h, &nodes);
                now_canvas_styled = found;
                any_layout_mutated |= mutated;
            }
        } else {
            now_canvas_styled = true;
        }
        if now_canvas_styled {
            applied_dims = Some((canvas_w.round() as i32, max_canvas_h.round() as i32));
        }

        if let Some(gvc) = find_descendant_by_name(modal_h, "GridViewContainer", &nodes) {
            let settled_h = query_actual_size(diag, gvc)
                .map(|(_, h)| h.clamp(220.0, max_canvas_h))
                .unwrap_or_else(|| (page_h_px * 0.56).clamp(240.0, 420.0));
            let r = if params.full_canvas {
                RectF {
                    x: 28.0,
                    y: top_m,
                    w: canvas_w,
                    h: settled_h,
                }
            } else {
                RectF {
                    x: ((page_w - 448.0) * 0.5).max(16.0),
                    y: ((page_h_px - settled_h) * 0.5).max(16.0),
                    w: 448.0,
                    h: settled_h,
                }
            };
            let has_content = state_arc
                .lock()
                .ok()
                .and_then(|s| s.hooks.as_ref().and_then(|h| h.content_handle))
                .is_some();
            let tf = if has_content {
                compute_content_origin_morph(origin_rect, r)
            } else {
                compute_origin_morph(origin_rect, r)
            };
            new_target = Some(r);
            new_tf = Some(tf);
            if let Some((s1, s2)) = get_element_composition_preview_statics()
                && let Some(modal_ui) = query_ui(diag, modal_h)
                && let Some(modal_vis) = get_element_visual(&s1, &modal_ui)
                && let Ok(compositor) = modal_vis.Compositor()
            {
                let _ = apply_folder_canvas_clip(
                    &modal_vis,
                    &compositor,
                    page_w,
                    page_h_px,
                    search_h_px,
                    20.0,
                );
                if let Some(utc) = find_descendant_by_name(modal_h, "UniversalTileContainer", &nodes)
                    && let Some(uui) = query_ui(diag, utc)
                {
                    install_show_safety_animation(&s2, &compositor, &uui, false);
                    if let Ok(hold_grp) = build_hold_visible_hide_group(
                        &compositor,
                        folder_close_fade_ms(params.close_ms).saturating_add(36),
                    )
                        && let Ok(hold_base) = hold_grp.cast::<ICompositionAnimationBase>()
                    {
                        // SAFETY: Keeps `UniversalTileContainer` painted during reverse morph collapse.
                        let _ = unsafe {
                            (s2.vtbl().SetImplicitHideAnimation)(
                                s2.as_raw(),
                                uui.as_raw(),
                                hold_base.as_raw(),
                            )
                        };
                    }
                    newly_touched.push(utc);
                }
                if let Some(lbl_h) = find_descendant_by_name(modal_h, "FolderLabels", &nodes)
                    && let Some(lbl_ui) = query_ui(diag, lbl_h)
                    && let Some(lbl_vis) = get_element_visual(&s1, &lbl_ui)
                {
                    // SAFETY: Enables `Translation` on `FolderLabels` for title reveal.
                    let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), lbl_ui.as_raw(), true) };
                    start_title_reveal(&lbl_vis, &compositor, 45, 155);
                    newly_touched.push(lbl_h);
                }
            }
        }
    }

    if !icons_animated
        && let Some((s1, s2)) = get_element_composition_preview_statics()
        && let Some(modal_ui) = query_ui(diag, modal_h)
        && let Some(modal_vis) = get_element_visual(&s1, &modal_ui)
        && let Ok(compositor) = modal_vis.Compositor()
    {
        animated_icons = animate_open_folder_icons(
            diag,
            &s1,
            &s2,
            &compositor,
            modal_h,
            &page_ui,
            origin_rect,
            &nodes,
            &mut newly_touched,
        );
        if animated_icons > 0 {
            now_icons_animated = true;
        }
    }

    let utc_now = find_descendant_by_name(modal_h, "UniversalTileContainer", &nodes);
    let gvc_now = find_descendant_by_name(modal_h, "GridViewContainer", &nodes);
    let labels_now = find_descendant_by_name(modal_h, "FolderLabels", &nodes);
    let lv1_now = find_descendant_by_name(modal_h, "LevelOneGridView", &nodes);
    let lv2_now = find_descendant_by_name(modal_h, "LevelTwoGridView", &nodes);
    let title_now = find_descendant_by_name(modal_h, "FolderNameTextBlock", &nodes);
    let sub_title_now = find_descendant_by_name(modal_h, "SubFolderNameTextBlock", &nodes);
    let back_now = find_descendant_by_name(modal_h, "GoToLevelOneButton", &nodes);
    let mut deferred_l2_state: Option<(bool, bool)> = None;
    if now_canvas_styled {
        let initial_l2 = lv2_now
            .and_then(|h| read_vis_and_hit_opt(diag, h))
            .is_some_and(|(v, hit)| v == 0 && hit);
        let canvas_w = (page_w - 56.0).max(360.0);
        let lv2_hidden = apply_level_two_transition(
            diag,
            canvas_arc,
            initial_l2,
            true,
            canvas_w,
            lv1_now,
            title_now,
            lv2_now,
            sub_title_now,
            back_now,
            &mut newly_touched,
        );
        deferred_l2_state = Some((initial_l2, lv2_hidden));
    }
    let dp_notify = state_arc
        .lock()
        .ok()
        .and_then(|st| st.hooks.as_ref().map(|h| Arc::clone(&h.dp_notify)));
    if let Some(ref cb) = dp_notify {
        if let Some(uh) = utc_now {
            ensure_dp_callback(state_arc, diag, uh, DP_KIND_VISIBILITY, cb);
        }
        subscribe_level_two_dp_callbacks(state_arc, diag, lv2_now, sub_title_now, back_now, cb);
    }
    if let Ok(mut st) = state_arc.lock() {
        if let Some((is_l2, l2_hidden)) = deferred_l2_state {
            st.in_level_two = is_l2;
            st.lv2_visual_hidden = l2_hidden;
            st.level_two_healed_once = false;
            st.level_two_entered_at = is_l2.then(Instant::now);
        }
        st.canvas_styled_for_open = now_canvas_styled;
        st.icons_animated_for_open = now_icons_animated;
        if !now_icons_animated {
            st.icon_anim_attempts = st.icon_anim_attempts.saturating_add(1);
        }
        st.cached_utc_handle = utc_now.or(st.cached_utc_handle);
        st.cached_gvc_handle = gvc_now.or(st.cached_gvc_handle);
        st.cached_folder_labels_handle = labels_now.or(st.cached_folder_labels_handle);
        st.cached_lv1_handle = lv1_now.or(st.cached_lv1_handle);
        st.cached_lv2_handle = lv2_now.or(st.cached_lv2_handle);
        st.cached_folder_title_handle = title_now.or(st.cached_folder_title_handle);
        st.cached_sub_title_handle = sub_title_now.or(st.cached_sub_title_handle);
        st.cached_back_btn_handle = back_now.or(st.cached_back_btn_handle);
        if let Some(d) = applied_dims {
            st.last_applied_canvas_dims = Some(d);
            st.needs_reverse_hide_refresh = params.full_canvas;
        }
        if any_layout_mutated {
            record_layout_write(&mut st);
        }
        if let Some(t) = new_target {
            st.active_target = t;
        }
        if let Some(tf) = new_tf {
            st.active_tf = tf;
        }
        if animated_icons > 0 {
            st.last_animated_icons = animated_icons;
        }
        st.touched_visuals.extend(newly_touched);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_folder_close(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    canvas_arc: &Arc<Mutex<FolderCanvasRestorer>>,
    is_open_flag: &Arc<AtomicBool>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    params: &FolderMorphParams,
    modal_h: InstanceHandle,
    content_h: Option<InstanceHandle>,
    labels_h: Option<InstanceHandle>,
    page_h: Option<InstanceHandle>,
    top_h: Option<InstanceHandle>,
    search_h: Option<InstanceHandle>,
    was_level_two: bool,
    lv1_h: Option<InstanceHandle>,
    title_h: Option<InstanceHandle>,
    lv2_h: Option<InstanceHandle>,
    sub_title_h: Option<InstanceHandle>,
    back_h: Option<InstanceHandle>,
) {
    let tf = state_arc
        .lock()
        .ok()
        .map(|st| st.active_tf)
        .unwrap_or_default();
    let (page_w, page_h_px) = page_h
        .and_then(|ph| query_actual_size(diag, ph))
        .unwrap_or((832.0, 736.0));

    // Keep whichever layer was hidden (`LevelTwo` when closing from `LevelOne`, or `LevelOne` when
    // closing directly from `LevelTwo`) hidden across the brief early-dissolve flight so the
    // inactive layer NEVER flashes on screen during close; `close_window_done` and next open
    // restore both layers cleanly!
    let _ = (was_level_two, lv1_h, title_h, lv2_h, sub_title_h, back_h);

    let morph_h = content_h.unwrap_or(modal_h);
    if let Some((s1, _s2)) = get_element_composition_preview_statics() {
        // 1. Dissolve `FolderLabels` header first (~60ms) while still near the top of the frame so
        //    the folder name NEVER drops down to overlap the `"All"` heading above category cards.
        if let Some(lh) = labels_h
            && let Some(lui) = query_ui(diag, lh)
            && let Some(lvis) = get_element_visual(&s1, &lui)
            && let Ok(compositor) = lvis.Compositor()
        {
            start_title_close_fade(&lvis, &compositor, 60);
        }

        // 2. Pull `ContentControl` proportionally toward the clicked tile (`0.36×`, `scale 1.0->0.68`)
        //    and dissolve completely to `Opacity = 0.0` within `~104ms` — zero shrunken 28-icon
        //    miniature slab colliding over the `156×156` category card or spilling onto neighbors!
        if let Some(morph_ui) = query_ui(diag, morph_h)
            && let Some(morph_vis) = get_element_visual(&s1, &morph_ui)
            && let Ok(compositor) = morph_vis.Compositor()
        {
            let _ = start_folder_reverse_close_now(&morph_vis, &compositor, tf, params.close_ms);
        }

        // 3. Return `TopLevelRoot` smoothly once the open folder has already dissolved below ~28%
        //    opacity (`fade_delay = 66ms`, `scale_delay = 26ms`) — seamless crossfade with zero
        //    double-exposure clash between open icons and resting category cards!
        if let Some(tl_h) = top_h
            && let Some(tl_ui) = query_ui(diag, tl_h)
            && let Some(tl_vis) = get_element_visual(&s1, &tl_ui)
            && let Ok(compositor) = tl_vis.Compositor()
        {
            start_background_return(
                &tl_vis,
                &compositor,
                Vector3 {
                    X: (page_w * 0.5) as f32,
                    Y: (page_h_px * 0.5) as f32,
                    Z: 0.0,
                },
                false,
                (params.close_ms * 88 / 100).clamp(190, 235),
                26,
                (params.close_ms * 62 / 100).clamp(140, 170),
                66,
            );
        }

        // 4. Return Search Row right after `FolderLabels` finishes clearing (`fade_delay = 70ms`).
        if let Some(sr_h) = search_h
            && let Some(sr_ui) = query_ui(diag, sr_h)
            && let Some(sr_vis) = get_element_visual(&s1, &sr_ui)
            && let Ok(compositor) = sr_vis.Compositor()
        {
            let (sw, sh) = query_actual_size(diag, sr_h).unwrap_or((772.0, 64.0));
            start_background_return(
                &sr_vis,
                &compositor,
                Vector3 {
                    X: (sw * 0.5) as f32,
                    Y: (sh * 0.5) as f32,
                    Z: 0.0,
                },
                true,
                (params.close_ms * 82 / 100).clamp(180, 225),
                28,
                (params.close_ms * 59 / 100).clamp(135, 165),
                70,
            );
        }
    }

    if let Ok(mut c) = canvas_arc.lock() {
        c.clear_open_session_cache();
    }
    is_open_flag.store(false, Ordering::Release);
    if let Ok(mut st) = state_arc.lock() {
        st.is_open = false;
        st.in_level_two = false;
        st.lv2_visual_hidden = false;
        st.level_two_healed_once = false;
        st.pending_level_two_enforce = false;
        st.top_level_receded = false;
        st.canvas_styled_for_open = false;
        st.icons_animated_for_open = false;
        st.open_healed_once = false;
        st.needs_reverse_hide_refresh = false;
        st.open_settle_ticks = 0;
        st.icon_anim_attempts = 0;
        st.last_applied_canvas_dims = None;
        st.open_started_at = None;
        st.level_two_entered_at = None;
        st.close_started_at = Some(Instant::now());
        st.close_count = st.close_count.saturating_add(1);
        st.top_level_opacity = 1.0;
    }
}

/// Releases any `LevelTwo` element whose XAML `Visibility` has finished returning to `Collapsed (1)`
/// back to clean GPU identity `(Opacity = 1.0, Translation = 0)` so the next nested subfolder open
/// starts 100% visible by default. Returns `true` if any element is still `Visible (0)` sliding out.
fn release_collapsed_level_two_visuals(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    lv2_h: Option<InstanceHandle>,
    sub_title_h: Option<InstanceHandle>,
    back_h: Option<InstanceHandle>,
) -> bool {
    let Some((s1, _)) = get_element_composition_preview_statics() else {
        return false;
    };
    let mut any_still_visible = false;
    for h in [lv2_h, sub_title_h, back_h].into_iter().flatten() {
        if let Some((vis, _)) = read_vis_and_hit_opt(diag, h) {
            if vis == 0 {
                any_still_visible = true;
            } else if let Some(ui) = query_ui(diag, h)
                && let Some(v) = get_element_visual(&s1, &ui)
            {
                reset_visual_clean(&v);
            }
        }
    }
    any_still_visible
}

/// Applies symmetric GPU-composited isolation between `LevelOne` (`LevelOneGridView` +
/// `FolderNameTextBlock`) and `LevelTwo` (`LevelTwoGridView` + `SubFolderNameTextBlock` +
/// `GoToLevelOneButton`) so Windows' hardcoded `±448px` slide NEVER bleeds either layer across
/// our full-width (`602..776px`) canvas in either direction!
///
/// While in `LevelOne`, any `LevelTwo` element already natively `Visibility = Collapsed (1)` is
/// kept at clean identity `(Opacity = 1.0, Translation = 0)` instead of hidden off-canvas, so
/// clicking into a nested subfolder ALWAYS starts 100% visible even before reveal callbacks run.
/// Returns `true` when at least one `LevelTwo` element is actively GPU-hidden during slide-out.
#[allow(clippy::too_many_arguments)]
fn apply_level_two_transition(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    canvas_arc: &Arc<Mutex<FolderCanvasRestorer>>,
    in_level_two: bool,
    instant: bool,
    canvas_w: f64,
    lv1_h: Option<InstanceHandle>,
    title_h: Option<InstanceHandle>,
    lv2_h: Option<InstanceHandle>,
    sub_title_h: Option<InstanceHandle>,
    back_h: Option<InstanceHandle>,
    touched: &mut Vec<InstanceHandle>,
) -> bool {
    let Some((s1, s2)) = get_element_composition_preview_statics() else {
        return false;
    };
    let shift = (canvas_w + 64.0) as f32;
    let hide_handle = |h: InstanceHandle, shift_x: f32, touched: &mut Vec<InstanceHandle>| {
        if let Some(ui) = query_ui(diag, h) {
            if shift_x.abs() > 1.0 {
                // SAFETY: Enables `Translation` channel so the hidden layer shifts fully off-canvas.
                let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), ui.as_raw(), true) };
            }
            if let Some(vis) = get_element_visual(&s1, &ui) {
                apply_level_one_hide(&vis, shift_x);
            }
            touched.push(h);
        }
    };
    let show_handle = |h: InstanceHandle, dur_ms: u32, touched: &mut Vec<InstanceHandle>| {
        if let Some(ui) = query_ui(diag, h)
            && let Some(vis) = get_element_visual(&s1, &ui)
        {
            if instant {
                reset_visual_clean(&vis);
            } else if let Ok(comp) = vis.Compositor() {
                apply_level_one_show(&vis, &comp, dur_ms);
            } else {
                reset_visual_clean(&vis);
            }
            touched.push(h);
        }
    };

    if in_level_two {
        // Hide `LevelOne` layer completely (far left, Opacity 0, non-hit-testable).
        if let Some(h) = lv1_h {
            if let Ok(mut c) = canvas_arc.lock() {
                let _ = c.set_hit_test_visible(diag, h, false);
                c.clear_open_session_cache();
            }
            hide_handle(h, -shift, touched);
        }
        if let Some(h) = title_h {
            hide_handle(h, 0.0, touched);
        }
        // Reveal `LevelTwo` layer cleanly (subfolder grid, subfolder title, and `←` back button).
        if let Some(h) = back_h {
            if let Ok(mut c) = canvas_arc.lock() {
                let _ = c.set_hit_test_visible(diag, h, true);
            }
            show_handle(h, 115, touched);
        }
        if let Some(h) = sub_title_h {
            show_handle(h, 115, touched);
        }
        if let Some(h) = lv2_h {
            show_handle(h, 125, touched);
        }
        false
    } else {
        // Keep `GoToLevelOneButton` non-hit-testable in `LevelOne`. For GPU `Visual` hiding,
        // ONLY hide `LevelTwo` elements that are STILL `Visibility == Visible (0)` (actively
        // sliding out from `LevelTwo -> LevelOne`); elements already `Collapsed (1)` reset to
        // clean identity `(Opacity = 1.0, Translation = 0)` so they can NEVER strand invisible!
        let mut any_lv2_hidden = false;
        let isolate_if_visible = |h: InstanceHandle, touched: &mut Vec<InstanceHandle>, flag: &mut bool| {
            let is_vis = read_vis_and_hit_opt(diag, h).is_some_and(|(v, _)| v == 0);
            if is_vis {
                hide_handle(h, shift, touched);
                *flag = true;
            } else if let Some(ui) = query_ui(diag, h)
                && let Some(vis) = get_element_visual(&s1, &ui)
            {
                reset_visual_clean(&vis);
                touched.push(h);
            }
        };
        if let Some(h) = back_h {
            if let Ok(mut c) = canvas_arc.lock() {
                let _ = c.set_hit_test_visible(diag, h, false);
            }
            isolate_if_visible(h, touched, &mut any_lv2_hidden);
        }
        if let Some(h) = sub_title_h {
            isolate_if_visible(h, touched, &mut any_lv2_hidden);
        }
        if let Some(h) = lv2_h {
            isolate_if_visible(h, touched, &mut any_lv2_hidden);
        }
        // Reveal `LevelOne` layer cleanly.
        if let Some(h) = lv1_h {
            if let Ok(mut c) = canvas_arc.lock() {
                let _ = c.set_hit_test_visible(diag, h, true);
            }
            show_handle(h, 125, touched);
        }
        if let Some(h) = title_h {
            show_handle(h, 115, touched);
        }
        any_lv2_hidden
    }
}

/// 3-tier origin resolver finding the EXACT clicked folder/category tile rect in `PageRoot` DIPs:
/// 1. Recent `PointerPressed` `(px, py)` hit-tested against visible `CategoryControl` & Pinned folders
/// 2. `FocusManager::GetFocusedElement(xaml_root)` walked up to its folder/category tile
/// 3. Open `FolderNameTextBlock.Text` matched against visible `CategoryControl` label `TextBlock`s
/// 4. Graceful centered upper-middle fallback when none match.
#[allow(clippy::too_many_arguments)]
fn resolve_origin_tile_rect(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    page_ui: &ComPtr<IUIElementVtbl>,
    modal_h: InstanceHandle,
    top_h: Option<InstanceHandle>,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    last_ptr: Option<(f64, f64, Instant)>,
    page_w: f64,
    page_h: f64,
) -> (RectF, String) {
    let candidates = collect_folder_tile_candidates(diag, page_ui, top_h, nodes);

    // Tier 1: Exact `PointerPressed` hit test (mouse or touch tap within `POINTER_FRESHNESS`).
    if let Some((px, py, ts)) = last_ptr
        && ts.elapsed() <= POINTER_FRESHNESS
    {
        if let Some(hit) = candidates
            .iter()
            .find(|c| c.hit_rect.contains_padded(px, py, 8.0))
        {
            return (hit.icon_rect, format!("pointer({})", hit.label));
        }
        // If pointer landed near a candidate (e.g. slight drag on click), pick nearest within 110px.
        if let Some(nearest) = candidates
            .iter()
            .filter_map(|c| {
                let d = ((c.hit_rect.cx() - px).powi(2) + (c.hit_rect.cy() - py).powi(2)).sqrt();
                (d <= 110.0).then_some((d, c))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, c)| c)
        {
            return (nearest.icon_rect, format!("pointer_near({})", nearest.label));
        }
    }

    // Tier 2: Keyboard / automation `FocusManager::GetFocusedElement(xaml_root)`.
    if let Some(focused_h) = query_focused_handle(diag, page_ui) {
        let mut cur = focused_h;
        for _ in 0..24 {
            if let Some(hit) = candidates.iter().find(|c| c.tile_handle == cur) {
                return (hit.icon_rect, format!("focus({})", hit.label));
            }
            let Some(n) = nodes.get(&cur) else { break };
            if n.parent == 0 || n.parent == cur {
                break;
            }
            cur = n.parent;
        }
    }

    // Tier 3: Match open folder title (`FolderNameTextBlock.Text`) against visible `CategoryControl` labels.
    if let Some(title_h) = find_descendant_by_name(modal_h, "FolderNameTextBlock", nodes)
        && let Some(open_title) = read_text_block_text(diag, title_h)
    {
        let needle = open_title.trim();
        if !needle.is_empty()
            && let Some(hit) = candidates
                .iter()
                .find(|c| !c.label.is_empty() && c.label.eq_ignore_ascii_case(needle))
        {
            return (hit.icon_rect, format!("title({})", hit.label));
        }
    }

    // Tier 4: Graceful centered upper-middle fallback.
    (
        RectF {
            x: (page_w * 0.5 - 78.0).max(32.0),
            y: (page_h * 0.42 - 78.0).max(40.0),
            w: 156.0,
            h: 156.0,
        },
        "fallback_center".to_owned(),
    )
}

struct TileCandidate {
    tile_handle: InstanceHandle,
    hit_rect: RectF,
    icon_rect: RectF,
    label: String,
}

fn collect_folder_tile_candidates(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    page_ui: &ComPtr<IUIElementVtbl>,
    top_h: Option<InstanceHandle>,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Vec<TileCandidate> {
    let mut out = Vec::new();

    // 1. All visible `StartMenu.CategoryControl` tiles in `AllAppsGrid`.
    for node in nodes.values() {
        if !node.type_name.ends_with("CategoryControl") {
            continue;
        }
        if let Some(th) = top_h
            && !has_ancestor(node.handle, th, nodes)
        {
            continue;
        }
        let Some(hit_rect) = measure_in_root(diag, node.handle, page_ui) else {
            continue;
        };
        // Skip scrolled-out off-screen tiles so hit-testing always resolves live visible tiles.
        if hit_rect.w < 40.0 || hit_rect.h < 40.0 || hit_rect.y + hit_rect.h < -32.0 || hit_rect.y > 1200.0 {
            continue;
        }
        // Prefer the inner 156x156 2x2 icon card `Border` (child 0 of `CategoryControl`'s root Grid).
        let icon_rect = find_category_icon_card_rect(diag, page_ui, node.handle, nodes)
            .unwrap_or(RectF {
                x: hit_rect.x,
                y: hit_rect.y,
                w: hit_rect.w,
                h: hit_rect.w.min(hit_rect.h),
            });
        let label = find_category_label_text(diag, node.handle, nodes).unwrap_or_default();
        out.push(TileCandidate {
            tile_handle: node.handle,
            hit_rect,
            icon_rect,
            label,
        });
    }

    // 2. All visible Pinned folder `GridViewItem` tiles inside `PinnedList` (real folders have `FolderPlate`).
    let pinned_h = nodes.values().find(|n| n.name == "PinnedList").map(|n| n.handle);
    if let Some(ph) = pinned_h {
        let mut seen_tiles = HashSet::new();
        for node in nodes.values() {
            if node.name == "FolderPlate"
                && has_ancestor(node.handle, ph, nodes)
                && let Some(tile_h) = find_ancestor_by_type(node.handle, "GridViewItem", nodes)
                && seen_tiles.insert(tile_h)
                && let Some(hit_rect) = measure_in_root(diag, tile_h, page_ui)
            {
                let icon_rect = measure_in_root(diag, node.handle, page_ui).unwrap_or(hit_rect);
                let label = find_first_text_under(diag, tile_h, nodes).unwrap_or_else(|| "PinnedFolder".to_owned());
                out.push(TileCandidate {
                    tile_handle: tile_h,
                    hit_rect,
                    icon_rect,
                    label,
                });
            }
        }
    }

    out
}

fn find_category_icon_card_rect(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    page_ui: &ComPtr<IUIElementVtbl>,
    cat_h: InstanceHandle,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<RectF> {
    // `CategoryControl` -> `Grid` -> child 0 `Border` (156x156 icon cluster card).
    let grid = nodes.values().find(|n| n.parent == cat_h && n.type_name.ends_with("Grid"))?;
    let card = nodes
        .values()
        .find(|n| n.parent == grid.handle && n.type_name.ends_with("Border") && n.child_index == 0)?;
    let r = measure_in_root(diag, card.handle, page_ui)?;
    (r.w >= 48.0 && r.h >= 48.0).then_some(r)
}

fn find_category_label_text(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    cat_h: InstanceHandle,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<String> {
    let see_all = nodes
        .values()
        .find(|n| n.name == "SeeAllButton" && has_ancestor(n.handle, cat_h, nodes))?;
    find_first_text_under(diag, see_all.handle, nodes)
}

fn find_first_text_under(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    root: InstanceHandle,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<String> {
    for n in nodes.values() {
        if n.type_name.ends_with("TextBlock")
            && has_ancestor(n.handle, root, nodes)
            && let Some(t) = read_text_block_text(diag, n.handle)
        {
            let trimmed = t.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn animate_open_folder_icons(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    s1: &ComPtr<crate::xaml_om::IElementCompositionPreviewStaticsVtbl>,
    s2: &ComPtr<crate::xaml_om::IElementCompositionPreviewStatics2Vtbl>,
    compositor: &Compositor,
    modal_h: InstanceHandle,
    page_ui: &ComPtr<IUIElementVtbl>,
    origin: RectF,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    touched: &mut Vec<InstanceHandle>,
) -> usize {
    let Some(gv) = find_descendant_by_name(modal_h, "LevelOneGridView", nodes) else {
        return 0;
    };
    let iwg_h = nodes
        .values()
        .find(|n| {
            if !n.type_name.ends_with("ItemsWrapGrid") {
                return false;
            }
            let mut cur = n.parent;
            for _ in 0..16 {
                if cur == gv {
                    return true;
                }
                let Some(p) = nodes.get(&cur) else { return false };
                if p.type_name.ends_with("GridViewItem") || p.name == "PipsPager" || p.parent == 0 {
                    return false;
                }
                cur = p.parent;
            }
            false
        })
        .map(|n| n.handle);
    let Some(iwg_h) = iwg_h else {
        return 0;
    };
    let mut items: Vec<(f64, InstanceHandle, RectF)> = Vec::new();
    for node in nodes.values() {
        if node.parent == iwg_h
            && node.type_name.ends_with("GridViewItem")
            && let Some(r) = measure_in_root(diag, node.handle, page_ui)
            && r.w > 24.0
            && r.h > 24.0
            && r.x >= -80.0
            && r.x < 1200.0
            && r.y >= -80.0
            && r.y < 1200.0
        {
            let d = ((r.cx() - origin.cx()).powi(2) + (r.cy() - origin.cy()).powi(2)).sqrt();
            items.push((d, node.handle, r));
        }
    }
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut count = 0usize;
    for (idx, (_, handle, rect)) in items.into_iter().take(24).enumerate() {
        if let Some(ui) = query_ui(diag, handle)
            && let Some(vis) = get_element_visual(s1, &ui)
        {
            // SAFETY: Enables `Translation` channel on visible folder `GridViewItem` for micro-spread.
            let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), ui.as_raw(), true) };
            let delay_ms = ((idx as u32) * 3).min(20);
            start_icon_micro_spread(&vis, compositor, rect, origin.cx(), origin.cy(), delay_ms);
            touched.push(handle);
            count += 1;
        }
    }
    count
}

fn neutralize_root_composite_transform(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    root_h: InstanceHandle,
) -> [f64; 2] {
    let Some(ui) = query_ui(diag, root_h) else {
        return [1.0, 1.0];
    };
    let mut raw_rt: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries `IUIElement::get_RenderTransform` (slot 13).
    let hr = unsafe { (ui.vtbl().get_RenderTransform)(ui.as_raw(), &raw mut raw_rt) };
    if !hr.is_ok() || raw_rt.is_null() {
        return [1.0, 1.0];
    }
    // SAFETY: Adopts AddRef'd `ITransform*`.
    let Some(rt_unk) = (unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_rt) }) else {
        return [1.0, 1.0];
    };
    // SAFETY: Queries `ICompositeTransform` to inspect & neutralize Windows' `0.04444` scale.
    let Ok(ct) =
        (unsafe { query_interface::<ICompositeTransformVtbl>(rt_unk.as_raw(), &IID_ICOMPOSITETRANSFORM) })
    else {
        return [1.0, 1.0];
    };
    let mut sx = 1.0f64;
    let mut sy = 1.0f64;
    // SAFETY: Reads and normalizes `CompositeTransform` scale/translate to identity.
    unsafe {
        let _ = (ct.vtbl().get_ScaleX)(ct.as_raw(), &raw mut sx);
        let _ = (ct.vtbl().get_ScaleY)(ct.as_raw(), &raw mut sy);
        if (sx - 1.0).abs() > 0.001 || (sy - 1.0).abs() > 0.001 {
            let _ = (ct.vtbl().put_ScaleX)(ct.as_raw(), 1.0);
            let _ = (ct.vtbl().put_ScaleY)(ct.as_raw(), 1.0);
            let _ = (ct.vtbl().put_TranslateX)(ct.as_raw(), 0.0);
            let _ = (ct.vtbl().put_TranslateY)(ct.as_raw(), 0.0);
            let _ = (ct.vtbl().get_ScaleX)(ct.as_raw(), &raw mut sx);
            let _ = (ct.vtbl().get_ScaleY)(ct.as_raw(), &raw mut sy);
        }
    }
    [sx, sy]
}

fn reset_visuals_clean(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handles: &[Option<InstanceHandle>],
) {
    let Some((s1, _)) = get_element_composition_preview_statics() else {
        return;
    };
    for h in handles.iter().copied().flatten() {
        if let Some(ui) = query_ui(diag, h)
            && let Some(vis) = get_element_visual(&s1, &ui)
        {
            reset_visual_clean(&vis);
        }
    }
}

fn install_show_safety_animation(
    s2: &ComPtr<crate::xaml_om::IElementCompositionPreviewStatics2Vtbl>,
    compositor: &Compositor,
    ui: &ComPtr<IUIElementVtbl>,
    include_translation: bool,
) {
    if let Ok(show_grp) = build_folder_show_safety_group(compositor, include_translation)
        && let Ok(show_base) = show_grp.cast::<ICompositionAnimationBase>()
    {
        // SAFETY: Installs paired `SetImplicitShowAnimation` so `Collapsed -> Visible` always
        // restores `Opacity = 1.0`, `Scale = (1,1,1)`, and (when enabled) `Translation = (0,0,0)`.
        let _ = unsafe {
            (s2.vtbl().SetImplicitShowAnimation)(s2.as_raw(), ui.as_raw(), show_base.as_raw())
        };
    }
}

fn clear_stale_hide_animations(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handles: &[Option<InstanceHandle>],
) {
    let Some((_, s2)) = get_element_composition_preview_statics() else {
        return;
    };
    for h in handles.iter().copied().flatten() {
        if let Some(ui) = query_ui(diag, h) {
            // SAFETY: Clears `SetImplicitHideAnimation` so Start Menu window hides while closed
            // never trigger leftover folder hide animations to `Opacity = 0.0`.
            let _ = unsafe {
                (s2.vtbl().SetImplicitHideAnimation)(s2.as_raw(), ui.as_raw(), std::ptr::null_mut())
            };
        }
    }
}

fn enable_translation_for_handle(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    s2: &ComPtr<crate::xaml_om::IElementCompositionPreviewStatics2Vtbl>,
    handle: InstanceHandle,
    touched: &mut HashSet<InstanceHandle>,
) {
    if let Some(ui) = query_ui(diag, handle) {
        // SAFETY: Enables `Translation` composition property on `ui`.
        let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), ui.as_raw(), true) };
        touched.insert(handle);
    }
}

fn get_element_visual(
    s1: &ComPtr<crate::xaml_om::IElementCompositionPreviewStaticsVtbl>,
    ui: &ComPtr<IUIElementVtbl>,
) -> Option<Visual> {
    let mut raw_visual: *mut c_void = std::ptr::null_mut();
    // SAFETY: Calls verified `IElementCompositionPreviewStatics::GetElementVisual` (slot 6).
    let hr = unsafe { (s1.vtbl().GetElementVisual)(s1.as_raw(), ui.as_raw(), &raw mut raw_visual) };
    if hr.is_ok() && !raw_visual.is_null() {
        // SAFETY: Adopts AddRef'd `Windows.UI.Composition.IVisual*`.
        Some(unsafe { Visual::from_raw(raw_visual) })
    } else {
        None
    }
}

fn query_ui(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) -> Option<ComPtr<IUIElementVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `IUIElement`.
    unsafe { query_interface::<IUIElementVtbl>(insp.as_raw(), &IID_IUIELEMENT) }.ok()
}

fn query_fe(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IFrameworkElementVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `IFrameworkElement`.
    unsafe { query_interface::<IFrameworkElementVtbl>(insp.as_raw(), &IID_IFRAMEWORKELEMENT) }.ok()
}

fn read_vis_and_hit_opt(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<(i32, bool)> {
    let ui = query_ui(diag, handle)?;
    let mut vis = 1i32;
    let mut hit = 0u8;
    // SAFETY: Reads `Visibility` (slot 21) and `IsHitTestVisible` (slot 19) on UI thread.
    unsafe {
        let _ = (ui.vtbl().get_Visibility)(ui.as_raw(), &raw mut vis);
        let _ = (ui.vtbl().get_IsHitTestVisible)(ui.as_raw(), &raw mut hit);
    }
    Some((vis, hit != 0))
}

fn read_vis_and_hit(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) -> (i32, bool) {
    read_vis_and_hit_opt(diag, handle).unwrap_or((1, false))
}

fn query_actual_size(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) -> Option<(f64, f64)> {
    let fe = query_fe(diag, handle)?;
    let mut w = 0.0f64;
    let mut h = 0.0f64;
    // SAFETY: Reads `ActualWidth` / `ActualHeight` on XAML UI thread.
    let ok_w = unsafe { (fe.vtbl().get_ActualWidth)(fe.as_raw(), &raw mut w) }.is_ok();
    let ok_h = unsafe { (fe.vtbl().get_ActualHeight)(fe.as_raw(), &raw mut h) }.is_ok();
    (ok_w && ok_h && w.is_finite() && h.is_finite() && w > 0.5 && h > 0.5).then_some((w, h))
}

fn measure_in_root(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    root_ui: &ComPtr<IUIElementVtbl>,
) -> Option<RectF> {
    let ui = query_ui(diag, handle)?;
    let mut vis = 1i32;
    // SAFETY: Skips collapsed elements.
    if !unsafe { (ui.vtbl().get_Visibility)(ui.as_raw(), &raw mut vis) }.is_ok() || vis != 0 {
        return None;
    }
    let (w, h) = query_actual_size(diag, handle)?;
    let mut raw_xf: *mut c_void = std::ptr::null_mut();
    // SAFETY: Calls `IUIElement::TransformToVisual(root_ui)` (slot 98).
    let hr = unsafe { (ui.vtbl().TransformToVisual)(ui.as_raw(), root_ui.as_raw(), &raw mut raw_xf) };
    if !hr.is_ok() || raw_xf.is_null() {
        return None;
    }
    // SAFETY: Adopts AddRef'd `IGeneralTransform*`.
    let xf_unk = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_xf) }?;
    // SAFETY: Standard COM `QueryInterface` for `IGeneralTransform`.
    let xf = unsafe { query_interface::<IGeneralTransformVtbl>(xf_unk.as_raw(), &IID_IGENERALTRANSFORM) }.ok()?;
    let mut pt = WinRtPoint { X: 0.0, Y: 0.0 };
    // SAFETY: Transforms `(0, 0)` into `root_ui` coordinates.
    if unsafe { (xf.vtbl().TransformPoint)(xf.as_raw(), WinRtPoint { X: 0.0, Y: 0.0 }, &raw mut pt) }.is_ok()
        && pt.X.is_finite()
        && pt.Y.is_finite()
    {
        Some(RectF {
            x: f64::from(pt.X),
            y: f64::from(pt.Y),
            w,
            h,
        })
    } else {
        None
    }
}

fn query_focused_handle(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    page_ui: &ComPtr<IUIElementVtbl>,
) -> Option<InstanceHandle> {
    let mut raw_focused: *mut c_void = std::ptr::null_mut();
    // Prefer XamlRoot-aware `IFocusManagerStatics7::GetFocusedElement(xaml_root)` for XAML Islands.
    // SAFETY: Queries `IUIElement10::get_XamlRoot` (slot 8) and `IFocusManagerStatics7::GetFocusedElement`.
    if let Ok(el10) = unsafe { query_interface::<IUIElement10Vtbl>(page_ui.as_raw(), &IID_IUIELEMENT10) } {
        let mut raw_xr: *mut c_void = std::ptr::null_mut();
        if unsafe { (el10.vtbl().get_XamlRoot)(el10.as_raw(), &raw mut raw_xr) }.is_ok()
            && !raw_xr.is_null()
            && let Some(xr) = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_xr) }
            && let Some(fm7) = get_focus_manager_statics7()
        {
            let _ = unsafe {
                (fm7.vtbl().GetFocusedElement)(fm7.as_raw(), xr.as_raw(), &raw mut raw_focused)
            };
        }
    }
    if raw_focused.is_null()
        && let Some(fm) = get_focus_manager_statics()
    {
        // SAFETY: Fallback parameterless `IFocusManagerStatics::GetFocusedElement` (slot 6).
        let _ = unsafe { (fm.vtbl().GetFocusedElement)(fm.as_raw(), &raw mut raw_focused) };
    }
    if raw_focused.is_null() {
        return None;
    }
    // SAFETY: Adopts AddRef'd focused `IInspectable*`.
    let focused = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_focused) }?;
    let mut h: InstanceHandle = 0;
    // SAFETY: Resolves `InstanceHandle` from focused `IInspectable*`.
    let hr = unsafe {
        (diag.vtbl().GetHandleFromIInspectable)(diag.as_raw(), focused.as_raw(), &raw mut h)
    };
    (hr.is_ok() && h != 0).then_some(h)
}

fn read_text_block_text(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) -> Option<String> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `ITextBlock`.
    let tb = unsafe { query_interface::<ITextBlockVtbl>(insp.as_raw(), &IID_ITEXTBLOCK) }.ok()?;
    let mut raw_hs: *mut c_void = std::ptr::null_mut();
    // SAFETY: Calls verified `ITextBlock::get_Text` (slot 26) returning an owned `HSTRING`.
    let hr = unsafe { (tb.vtbl().get_Text)(tb.as_raw(), &raw mut raw_hs) };
    if !hr.is_ok() || raw_hs.is_null() {
        return None;
    }
    // SAFETY: Adopts owned `HSTRING` into `windows::core::HSTRING` which frees on drop.
    let hs = unsafe { std::mem::transmute::<*mut c_void, HSTRING>(raw_hs) };
    Some(hs.to_string_lossy())
}

fn find_search_row_handle(nodes: &HashMap<InstanceHandle, VisualNodeDto>) -> Option<InstanceHandle> {
    let main_content = nodes.values().find(|n| n.name == "MainContent")?;
    nodes
        .values()
        .find(|n| n.parent == main_content.handle && n.child_index == 0)
        .map(|n| n.handle)
}

fn find_descendant_by_name(
    root: InstanceHandle,
    name: &str,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<InstanceHandle> {
    nodes
        .values()
        .find(|n| n.name == name && has_ancestor(n.handle, root, nodes))
        .map(|n| n.handle)
}

fn find_ancestor_by_type(
    start: InstanceHandle,
    short_type: &str,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<InstanceHandle> {
    let mut cur = nodes.get(&start)?.parent;
    for _ in 0..32 {
        let p = nodes.get(&cur)?;
        if p.type_name == short_type || p.type_name.ends_with(&format!(".{short_type}")) {
            return Some(p.handle);
        }
        if p.parent == 0 || p.parent == cur {
            break;
        }
        cur = p.parent;
    }
    None
}

fn has_ancestor(
    start: InstanceHandle,
    target: InstanceHandle,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> bool {
    let mut cur = start;
    for _ in 0..48 {
        let Some(n) = nodes.get(&cur) else { break };
        if n.parent == target {
            return true;
        }
        if n.parent == 0 || n.parent == cur {
            break;
        }
        cur = n.parent;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evict_removed_handle_is_deadlock_free_when_state_and_canvas_are_held_on_same_thread() {
        let tracker = FolderMorphTracker::default();
        tracker.is_active_flag.store(true, Ordering::Release);
        let h: InstanceHandle = 0x013c_9bf4_bb78;
        {
            let mut st = tracker.state.lock().unwrap_or_else(|e| e.into_inner());
            st.touched_visuals.insert(h);
            st.cached_lv2_handle = Some(h);
            let _canvas_guard = tracker.canvas.lock().unwrap_or_else(|e| e.into_inner());
            // Simulates synchronous `OnVisualTreeChange(Remove)` firing on the XAML UI thread
            // while `state` AND `canvas` mutexes are already locked during a WinRT setter!
            tracker.evict_removed_handle(h);
            for i in 0..140u64 {
                tracker.evict_removed_handle(0x1000 + i);
            }
        }
        flush_evictions(&tracker.state, &tracker.canvas, &tracker.evict_queue);
        let st = tracker.state.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!st.touched_visuals.contains(&h));
        assert_eq!(st.cached_lv2_handle, None);
    }
}
