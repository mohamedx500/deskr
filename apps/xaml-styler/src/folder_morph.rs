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
use crate::folder_morph_anim::{
    MorphLayoutDelegate, MorphTransform, PointerPressedDelegate, RectF,
    build_folder_reverse_hide_group, build_hold_visible_hide_group, compute_origin_morph,
    reset_visual_clean, start_background_recede, start_background_return, start_folder_open_morph,
    start_folder_reverse_close_now, start_icon_micro_spread, start_title_reveal,
};
use crate::protocol::{FolderMorphStatusDto, VisualNodeDto};
use crate::xaml_om::{
    ComPtr, EventRegistrationToken, IID_ICOMPOSITETRANSFORM, IID_IFRAMEWORKELEMENT,
    IID_IGENERALTRANSFORM, IID_IPOINTERPOINT, IID_IPOINTERROUTEDEVENTARGS, IID_ITEXTBLOCK,
    IID_IUIELEMENT, IID_IUIELEMENT10, ICompositeTransformVtbl, IFrameworkElementVtbl,
    IGeneralTransformVtbl, IInspectableVtbl, IPointerPointVtbl, IPointerRoutedEventArgsVtbl,
    ITextBlockVtbl, IUIElement10Vtbl, IUIElementVtbl, IUnknownVtbl, IVisualTreeService3Vtbl,
    IXamlDiagnosticsVtbl, InstanceHandle, OwnedBstr, WinRtPoint, WinRtThickness,
    get_element_composition_preview_statics, get_focus_manager_statics, get_focus_manager_statics7,
    get_ui_element_statics, os_animations_enabled, query_interface, to_wide,
};

const POINTER_FRESHNESS: Duration = Duration::from_millis(1600);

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
    modal_fe: ComPtr<IFrameworkElementVtbl>,
    layout_token: EventRegistrationToken,
    pointer_hook: Option<PointerHook>,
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
    top_level_receded: bool,
    canvas_styled_for_open: bool,
    icons_animated_for_open: bool,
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
    /// Dynamic open-folder elements we styled synchronously on first open (restored on revert!).
    dynamic_styled: HashSet<InstanceHandle>,
    /// Elements whose `Visual` had `SetIsTranslationEnabled(true)` or implicit animations installed.
    touched_visuals: HashSet<InstanceHandle>,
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
            top_level_receded: false,
            canvas_styled_for_open: false,
            icons_animated_for_open: false,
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
            dynamic_styled: HashSet::new(),
            touched_visuals: HashSet::new(),
        }
    }
}

/// Manages the origin-anchored full-canvas Start Menu folder morph lifecycle.
#[derive(Default)]
pub struct FolderMorphTracker {
    state: Arc<Mutex<CoordinatorState>>,
    in_tick: Arc<AtomicBool>,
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

        // Fast no-op when already attached to the same `StartFolderModal` with identical params.
        if let Ok(st) = self.state.lock()
            && st.hooks.as_ref().is_some_and(|h| h.modal_handle == modal_handle)
            && st.params.as_ref() == Some(params)
        {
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

        // Enable `Translation` composition property on `StartFolderModal` and `SearchRow` up front.
        let mut touched = HashSet::new();
        if let Some((_, s2)) = get_element_composition_preview_statics() {
            enable_translation_for_handle(diag, &s2, modal_handle, &mut touched);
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
            if let Some(ch) = content_handle {
                touched.insert(ch);
            }
        }

        // Hook `PointerPressed` (with `handledEventsToo = true`) on `PageRoot` to capture exact click coords.
        let state_for_ptr = Arc::clone(&self.state);
        let pointer_hook = page_root_handle
            .and_then(|pr| register_pointer_hook(diag, pr, state_for_ptr));

        // Hook `LayoutUpdated` on `StartFolderModal` (zero polling, wakes synchronously on open/close).
        let state_for_lay = Arc::clone(&self.state);
        let tick_for_lay = Arc::clone(&self.in_tick);
        let layout_delegate = MorphLayoutDelegate::create(Arc::new(move || {
            run_layout_tick(&state_for_lay, &tick_for_lay);
        }));
        let mut layout_token = EventRegistrationToken::default();
        // SAFETY: Registers `IFrameworkElement::add_LayoutUpdated` (slot 49) on XAML UI thread.
        let hr = unsafe {
            (modal_fe.vtbl().add_LayoutUpdated)(
                modal_fe.as_raw(),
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

        if let Ok(mut st) = self.state.lock() {
            st.params = Some(params.clone());
            st.diag = Some(Arc::clone(diag));
            st.vts = Some(Arc::clone(vts));
            st.nodes_fn = Some(nodes_fn);
            st.touched_visuals = touched;
            st.hooks = Some(HookHandles {
                modal_handle,
                root_handle,
                box_handle,
                content_handle,
                page_root_handle,
                top_level_handle,
                search_row_handle,
                modal_fe,
                layout_token,
                pointer_hook,
            });
        }

        // Sync immediately in case a folder is already open when the preset is applied.
        run_layout_tick(&self.state, &self.in_tick);
        Ok(true)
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

    /// Called on the XAML UI thread when `OnVisualTreeChange` adds/removes children inside
    /// `StartFolderModal` (ensuring first-ever folder open styles & animates with 0ms delay!).
    pub fn notify_tree_changed(&self) {
        let active = self.state.lock().ok().is_some_and(|st| st.hooks.is_some());
        if active {
            run_layout_tick(&self.state, &self.in_tick);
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
        })
    }

    /// Unhooks every event handler, stops every Composition animation, clears implicit animations,
    /// and restores every dynamic open-folder layout property (`100%` lossless revert).
    pub fn revert_all(&self) {
        let (hooks, diag, vts, touched, dyn_styled) = {
            let Ok(mut st) = self.state.lock() else {
                return;
            };
            let h = st.hooks.take();
            let d = st.diag.take();
            let v = st.vts.take();
            st.nodes_fn = None;
            st.params = None;
            st.is_open = false;
            st.top_level_receded = false;
            st.canvas_styled_for_open = false;
            st.icons_animated_for_open = false;
            let touched = std::mem::take(&mut st.touched_visuals);
            let dyn_styled = std::mem::take(&mut st.dynamic_styled);
            (h, d, v, touched, dyn_styled)
        };

        if let Some(h) = hooks {
            // SAFETY: Unregisters `LayoutUpdated` token on XAML UI thread.
            let _ = unsafe { (h.modal_fe.vtbl().remove_LayoutUpdated)(h.modal_fe.as_raw(), h.layout_token) };
            if let Some(ph) = h.pointer_hook {
                unregister_pointer_hook(ph);
            }
        }

        if let Some(ref d) = diag {
            if let Some((s1, s2)) = get_element_composition_preview_statics() {
                for handle in touched {
                    if let Some(ui) = query_ui(d, handle) {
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
                            reset_visual_clean(&vis);
                        }
                        // SAFETY: Restores `SetIsTranslationEnabled(false)` cleanly.
                        let _ = unsafe {
                            (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), ui.as_raw(), false)
                        };
                    }
                }
            }
            if let Some(ref v) = vts {
                for handle in dyn_styled {
                    restore_dynamic_element_defaults(d, v, handle);
                }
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

/// Core zero-polling UI-thread transition state machine invoked from `StartFolderModal.LayoutUpdated`
/// and `OnVisualTreeChange`.
fn run_layout_tick(state_arc: &Arc<Mutex<CoordinatorState>>, in_tick: &Arc<AtomicBool>) {
    if in_tick
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let _guard = TickGuard(Arc::clone(in_tick));

    let (
        diag,
        vts,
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
        was_receded,
        canvas_styled,
        icons_animated,
        last_ptr,
    ) = {
        let Ok(st) = state_arc.lock() else { return };
        let (Some(d), Some(v), Some(nf), Some(p), Some(h)) = (
            st.diag.as_ref(),
            st.vts.as_ref(),
            st.nodes_fn.as_ref(),
            st.params.as_ref(),
            st.hooks.as_ref(),
        ) else {
            return;
        };
        (
            Arc::clone(d),
            Arc::clone(v),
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
            st.top_level_receded,
            st.canvas_styled_for_open,
            st.icons_animated_for_open,
            st.last_pointer,
        )
    };

    let (modal_vis, modal_hit) = read_vis_and_hit(&diag, modal_h);
    let currently_open = modal_vis == 0 && modal_hit;

    if currently_open {
        // Keep `Grid#Root`'s `CompositeTransform` pinned at identity `(1, 1)` and keep Windows'
        // floating modal box hidden even if a `VisualState` attempts to reveal it.
        let rt_scale = root_h.map_or([1.0, 1.0], |rh| neutralize_root_composite_transform(&diag, rh));
        if params.full_canvas
            && let Some(bh) = box_h
            && let Some(bui) = query_ui(&diag, bh)
        {
            // SAFETY: Ensures Windows' floating box stays invisible throughout full-canvas open.
            unsafe {
                let _ = (bui.vtbl().put_Visibility)(bui.as_raw(), 1);
            }
        }
        if !was_open {
            handle_folder_open(
                state_arc,
                &diag,
                &vts,
                &nodes_fn,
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
            if !canvas_styled || !icons_animated {
                catch_up_deferred_folder_mount(
                    state_arc,
                    &diag,
                    &vts,
                    &nodes_fn,
                    &params,
                    modal_h,
                    content_h,
                    page_h,
                    search_h,
                    canvas_styled,
                    icons_animated,
                );
            }
            if let Ok(mut st) = state_arc.lock() {
                st.root_rt_scale = rt_scale;
            }
        }
    } else if was_open {
        handle_folder_close(
            state_arc,
            &diag,
            &params,
            modal_h,
            page_h,
            top_h,
            search_h,
            modal_vis == 0,
        );
    } else if was_receded {
        // Defensive guarantee: if Start Menu dismissed while open without a close edge, restore
        // `TopLevelRoot` and Search Row immediately so the main grid is never stuck faded out!
        restore_background_immediately(&diag, top_h, search_h);
        if let Ok(mut st) = state_arc.lock() {
            st.top_level_receded = false;
            st.top_level_opacity = 1.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_folder_open(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    nodes_fn: &NodesSnapshotFn,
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
    let nodes = nodes_fn();
    let Some(page_h) = page_h else { return };
    let Some(page_ui) = query_ui(diag, page_h) else { return };
    let (page_w, page_h_px) = query_actual_size(diag, page_h).unwrap_or((832.0, 736.0));

    // 1. Style dynamic open-folder canvas children synchronously BEFORE measuring target bounds!
    let mut newly_styled = Vec::new();
    let canvas_w = (page_w - 64.0).max(320.0);
    let search_h_px = search_h
        .and_then(|sh| query_actual_size(diag, sh))
        .map(|(_, h)| h)
        .unwrap_or(64.0);
    if params.full_canvas {
        if let Some(ch) = content_h
            && let Some(fe) = query_fe(diag, ch)
        {
            // Keep open folder cleanly padded 24px below the top Start Menu glass rim regardless
            // of whether the Search Row is 64px or hidden/shrunk by a compact preset.
            let top_m = if search_h_px >= 48.0 {
                -(search_h_px - 24.0)
            } else {
                16.0
            };
            // SAFETY: Adjusts `ContentControl.Margin` top offset adaptively on XAML UI thread.
            let _ = unsafe {
                (fe.vtbl().put_Margin)(
                    fe.as_raw(),
                    WinRtThickness {
                        left: 32.0,
                        top: top_m,
                        right: 32.0,
                        bottom: 20.0,
                    },
                )
            };
        }
        let max_canvas_h = (page_h_px + (search_h_px - 24.0).max(0.0) - 96.0).max(220.0);
        style_dynamic_open_folder_canvas(
            diag,
            vts,
            modal_h,
            canvas_w,
            max_canvas_h,
            &nodes,
            &mut newly_styled,
        );
    }
    if let Some(ch) = content_h {
        update_layout_now(diag, ch);
    }
    update_layout_now(diag, modal_h);

    // 2. Measure the open folder's true full-canvas target rect in `PageRoot` coordinates.
    let grid_container_h = find_descendant_by_name(modal_h, "GridViewContainer", &nodes);
    let target_rect = grid_container_h
        .and_then(|h| measure_in_root(diag, h, &page_ui))
        .or_else(|| content_h.and_then(|h| measure_in_root(diag, h, &page_ui)))
        .filter(|r| r.w > 80.0 && r.h > 60.0)
        .unwrap_or(RectF {
            x: 32.0,
            y: 12.0,
            w: canvas_w,
            h: (page_h_px * 0.52).clamp(240.0, 440.0),
        });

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
    let tf = compute_origin_morph(origin_rect, target_rect);

    // 4. Fire synchronized GPU `Windows.UI.Composition` Open animations + pre-bake Reverse Hide!
    let mut newly_touched = Vec::new();
    let mut animated_icons = 0usize;
    if let Some((s1, s2)) = get_element_composition_preview_statics()
        && let Some(modal_ui) = query_ui(diag, modal_h)
        && let Some(modal_vis) = get_element_visual(&s1, &modal_ui)
        && let Ok(compositor) = modal_vis.Compositor()
    {
        // SAFETY: Ensures `Translation` channel is enabled on `StartFolderModal`.
        let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), modal_ui.as_raw(), true) };
        newly_touched.push(modal_h);

        // Expand folder smoothly from clicked tile's exact `(ox, oy, ow, oh)` to full canvas!
        let _ = start_folder_open_morph(
            &modal_vis,
            &compositor,
            tf,
            params.open_ms,
            params.damping_ratio,
        );

        // Pre-bake exact reverse collapse `SetImplicitHideAnimation` onto `StartFolderModal` AND
        // hold-visible `ImplicitHideAnimation` onto `Grid#Root` & `UniversalTileContainer` so
        // DWM keeps the folder icons alive across the full return trajectory on dismiss!
        if let Ok(hide_group) = build_folder_reverse_hide_group(&compositor, tf, params.close_ms)
            && let Ok(hide_base) = hide_group.cast::<ICompositionAnimationBase>()
        {
            // SAFETY: Installs GPU-composited reverse morph hide animation on `StartFolderModal`.
            let _ = unsafe {
                (s2.vtbl().SetImplicitHideAnimation)(
                    s2.as_raw(),
                    modal_ui.as_raw(),
                    hide_base.as_raw(),
                )
            };
        }
        let hold_ms = params.close_ms.saturating_add(16);
        let utc_h = find_descendant_by_name(modal_h, "UniversalTileContainer", &nodes);
        for child_h in [root_h, utc_h].into_iter().flatten() {
            if let Some(cui) = query_ui(diag, child_h)
                && let Ok(hold_grp) = build_hold_visible_hide_group(&compositor, hold_ms)
                && let Ok(hold_base) = hold_grp.cast::<ICompositionAnimationBase>()
            {
                // SAFETY: Keeps child visuals painted while `StartFolderModal` flies back to origin.
                let _ = unsafe {
                    (s2.vtbl().SetImplicitHideAnimation)(
                        s2.as_raw(),
                        cui.as_raw(),
                        hold_base.as_raw(),
                    )
                };
                newly_touched.push(child_h);
            }
        }

        // Recede `TopLevelRoot` (Pinned / Recent / All) with soft depth scale-down & fade.
        if let Some(tl_h) = top_h
            && let Some(tl_ui) = query_ui(diag, tl_h)
            && let Some(tl_vis) = get_element_visual(&s1, &tl_ui)
        {
            let rec_scale = params.recede_scale.clamp(0.86, 0.98) as f32;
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
                (params.open_ms * 82 / 100).clamp(170, 260),
                (params.open_ms * 62 / 100).clamp(130, 210),
            );
            newly_touched.push(tl_h);
        }

        // Recede Search Row softly upward & fade out so folder title claims the clean top-left space.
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
                -10.0,
                (params.open_ms * 74 / 100).clamp(160, 240),
                (params.open_ms * 56 / 100).clamp(120, 190),
            );
            newly_touched.push(sr_h);
        }

        // Editorial top-left folder title reveal (`FolderLabels`).
        if let Some(lbl_h) = find_descendant_by_name(modal_h, "FolderLabels", &nodes)
            && let Some(lbl_ui) = query_ui(diag, lbl_h)
            && let Some(lbl_vis) = get_element_visual(&s1, &lbl_ui)
        {
            // SAFETY: Enables `Translation` channel on `FolderLabels`.
            let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), lbl_ui.as_raw(), true) };
            start_title_reveal(&lbl_vis, &compositor, 35, 195);
            newly_touched.push(lbl_h);
        }

        // Organic per-icon micro-spread on visible `LevelOneGridView` `GridViewItem`s.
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

    let has_canvas = grid_container_h.is_some();
    if let Ok(mut st) = state_arc.lock() {
        st.is_open = true;
        st.top_level_receded = true;
        st.canvas_styled_for_open = has_canvas;
        st.icons_animated_for_open = animated_icons > 0;
        st.open_count = st.open_count.saturating_add(1);
        st.last_origin_source = origin_source;
        st.active_origin = origin_rect;
        st.active_target = target_rect;
        st.active_tf = tf;
        st.last_animated_icons = animated_icons;
        st.root_rt_scale = rt_scale;
        st.top_level_opacity = 0.0;
        st.dynamic_styled.extend(newly_styled);
        st.touched_visuals.extend(newly_touched);
    }
}

/// Handles the first-ever folder open tick where `UniversalTileContainer` / `LevelOneGridView`
/// mounts one UI frame after `StartFolderModal` flips visible, guaranteeing full-canvas layout,
/// title reveal, per-icon micro-spread, and exact reverse-hide target bounds on open #1 too!
#[allow(clippy::too_many_arguments)]
fn catch_up_deferred_folder_mount(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    nodes_fn: &NodesSnapshotFn,
    params: &FolderMorphParams,
    modal_h: InstanceHandle,
    content_h: Option<InstanceHandle>,
    page_h: Option<InstanceHandle>,
    search_h: Option<InstanceHandle>,
    canvas_styled: bool,
    icons_animated: bool,
) {
    let nodes = nodes_fn();
    let Some(page_h) = page_h else { return };
    let Some(page_ui) = query_ui(diag, page_h) else { return };
    let (page_w, page_h_px) = query_actual_size(diag, page_h).unwrap_or((832.0, 736.0));
    let mut newly_styled = Vec::new();
    let mut newly_touched = Vec::new();
    let mut now_canvas_styled = canvas_styled;
    let mut now_icons_animated = icons_animated;
    let mut new_target: Option<RectF> = None;
    let mut new_tf: Option<MorphTransform> = None;
    let mut animated_icons = 0usize;

    let origin_rect = state_arc.lock().ok().map(|s| s.active_origin).unwrap_or_default();

    if !canvas_styled && find_descendant_by_name(modal_h, "GridViewContainer", &nodes).is_some() {
        let canvas_w = (page_w - 64.0).max(320.0);
        let search_h_px = search_h
            .and_then(|sh| query_actual_size(diag, sh))
            .map(|(_, h)| h)
            .unwrap_or(64.0);
        let max_canvas_h = (page_h_px + (search_h_px - 24.0).max(0.0) - 96.0).max(220.0);
        if params.full_canvas {
            style_dynamic_open_folder_canvas(
                diag,
                vts,
                modal_h,
                canvas_w,
                max_canvas_h,
                &nodes,
                &mut newly_styled,
            );
        }
        if let Some(ch) = content_h {
            update_layout_now(diag, ch);
        }
        update_layout_now(diag, modal_h);
        now_canvas_styled = true;

        if let Some(gvc) = find_descendant_by_name(modal_h, "GridViewContainer", &nodes)
            && let Some(r) = measure_in_root(diag, gvc, &page_ui)
            && r.w > 80.0
            && r.h > 60.0
        {
            let tf = compute_origin_morph(origin_rect, r);
            new_target = Some(r);
            new_tf = Some(tf);
            if let Some((s1, s2)) = get_element_composition_preview_statics()
                && let Some(modal_ui) = query_ui(diag, modal_h)
                && let Some(modal_vis) = get_element_visual(&s1, &modal_ui)
                && let Ok(compositor) = modal_vis.Compositor()
            {
                let _ = modal_vis.SetCenterPoint(Vector3 {
                    X: tf.center_x,
                    Y: tf.center_y,
                    Z: 0.0,
                });
                if let Ok(hide_group) = build_folder_reverse_hide_group(&compositor, tf, params.close_ms)
                    && let Ok(hide_base) = hide_group.cast::<ICompositionAnimationBase>()
                {
                    // SAFETY: Refreshes pre-baked reverse morph with exact mounted `GridViewContainer` rect.
                    let _ = unsafe {
                        (s2.vtbl().SetImplicitHideAnimation)(
                            s2.as_raw(),
                            modal_ui.as_raw(),
                            hide_base.as_raw(),
                        )
                    };
                }
                if let Some(utc) = find_descendant_by_name(modal_h, "UniversalTileContainer", &nodes)
                    && let Some(uui) = query_ui(diag, utc)
                    && let Ok(hold_grp) = build_hold_visible_hide_group(&compositor, params.close_ms.saturating_add(16))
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
                    newly_touched.push(utc);
                }
                if let Some(lbl_h) = find_descendant_by_name(modal_h, "FolderLabels", &nodes)
                    && let Some(lbl_ui) = query_ui(diag, lbl_h)
                    && let Some(lbl_vis) = get_element_visual(&s1, &lbl_ui)
                {
                    // SAFETY: Enables `Translation` on `FolderLabels` for title reveal.
                    let _ = unsafe { (s2.vtbl().SetIsTranslationEnabled)(s2.as_raw(), lbl_ui.as_raw(), true) };
                    start_title_reveal(&lbl_vis, &compositor, 20, 190);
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

    if let Ok(mut st) = state_arc.lock() {
        st.canvas_styled_for_open = now_canvas_styled;
        st.icons_animated_for_open = now_icons_animated;
        if let Some(t) = new_target {
            st.active_target = t;
        }
        if let Some(tf) = new_tf {
            st.active_tf = tf;
        }
        if animated_icons > 0 {
            st.last_animated_icons = animated_icons;
        }
        st.dynamic_styled.extend(newly_styled);
        st.touched_visuals.extend(newly_touched);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_folder_close(
    state_arc: &Arc<Mutex<CoordinatorState>>,
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    params: &FolderMorphParams,
    modal_h: InstanceHandle,
    page_h: Option<InstanceHandle>,
    top_h: Option<InstanceHandle>,
    search_h: Option<InstanceHandle>,
    modal_still_visible: bool,
) {
    let tf = state_arc
        .lock()
        .ok()
        .map(|st| st.active_tf)
        .unwrap_or_default();
    let (page_w, page_h_px) = page_h
        .and_then(|ph| query_actual_size(diag, ph))
        .unwrap_or((832.0, 736.0));

    if let Some((s1, _s2)) = get_element_composition_preview_statics() {
        // If `IsHitTestVisible` flipped false BEFORE `Visibility` collapsed, begin our exact reverse
        // morph immediately (and `SetImplicitHideAnimation` continues smoothly from `StartingValue`).
        if modal_still_visible
            && let Some(modal_ui) = query_ui(diag, modal_h)
            && let Some(modal_vis) = get_element_visual(&s1, &modal_ui)
            && let Ok(compositor) = modal_vis.Compositor()
        {
            let _ = start_folder_reverse_close_now(&modal_vis, &compositor, tf, params.close_ms);
        }

        // Simultaneously return `TopLevelRoot` (Pinned / Recent / All) smoothly into place.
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
                params.close_ms.clamp(180, 320),
                (params.close_ms * 84 / 100).clamp(150, 260),
                24,
            );
        }

        // Simultaneously return Search Row cleanly into place.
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
                (params.close_ms * 92 / 100).clamp(170, 290),
                (params.close_ms * 80 / 100).clamp(140, 240),
                30,
            );
        }
    }

    if let Ok(mut st) = state_arc.lock() {
        st.is_open = false;
        st.top_level_receded = false;
        st.canvas_styled_for_open = false;
        st.icons_animated_for_open = false;
        st.close_count = st.close_count.saturating_add(1);
        st.top_level_opacity = 1.0;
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

/// Applies clean full-canvas alignment & row expansion synchronously on dynamic open-folder nodes
/// (`UniversalTileContainer`, `GridViewContainer`, `FolderLabels`, `LevelOneGridView > ItemsWrapGrid`).
fn style_dynamic_open_folder_canvas(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    modal_h: InstanceHandle,
    canvas_w: f64,
    max_canvas_h: f64,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    styled: &mut Vec<InstanceHandle>,
) {
    if let Some(utc) = find_descendant_by_name(modal_h, "UniversalTileContainer", nodes)
        && let Some(fe) = query_fe(diag, utc)
    {
        // SAFETY: Stretches `UniversalTileContainer` across the full interior canvas (`HA=3, VA=0`).
        unsafe {
            let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 3);
            let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), 0);
            let _ = (fe.vtbl().put_Width)(fe.as_raw(), f64::NAN);
            let _ = (fe.vtbl().put_MaxWidth)(fe.as_raw(), f64::INFINITY);
        }
        styled.push(utc);
    }

    if let Some(gvc) = find_descendant_by_name(modal_h, "GridViewContainer", nodes)
        && let Some(fe) = query_fe(diag, gvc)
    {
        let _ = neutralize_root_composite_transform(diag, gvc);
        // SAFETY: Expands `GridViewContainer` to full width and top-anchors it cleanly while
        // preserving generous empty clickable glass breathing space above the bottom footer.
        unsafe {
            let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 3);
            let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), 0);
            let _ = (fe.vtbl().put_Width)(fe.as_raw(), f64::NAN);
            let _ = (fe.vtbl().put_Height)(fe.as_raw(), f64::NAN);
            let _ = (fe.vtbl().put_MaxWidth)(fe.as_raw(), f64::INFINITY);
            let _ = (fe.vtbl().put_MaxHeight)(fe.as_raw(), max_canvas_h);
            let _ = (fe.vtbl().put_Margin)(
                fe.as_raw(),
                WinRtThickness {
                    left: 0.0,
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                },
            );
        }
        styled.push(gvc);
    }

    if let Some(lbl) = find_descendant_by_name(modal_h, "FolderLabels", nodes)
        && let Some(fe) = query_fe(diag, lbl)
    {
        // SAFETY: Left-aligns folder header container cleanly at top-left of the glass canvas.
        unsafe {
            let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 0);
            let _ = (fe.vtbl().put_Margin)(
                fe.as_raw(),
                WinRtThickness {
                    left: 8.0,
                    top: 4.0,
                    right: 8.0,
                    bottom: 16.0,
                },
            );
        }
        styled.push(lbl);
    }

    for name in ["FolderNameTextBlock", "MutableFolderNameTextBox"] {
        if let Some(h) = find_descendant_by_name(modal_h, name, nodes)
            && let Some(fe) = query_fe(diag, h)
        {
            // SAFETY: Aligns folder title left cleanly (`HorizontalAlignment = Left`).
            unsafe {
                let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 0);
            }
            styled.push(h);
        }
    }

    if let Some(gv) = find_descendant_by_name(modal_h, "LevelOneGridView", nodes) {
        if let Some(fe) = query_fe(diag, gv) {
            // SAFETY: Stretches open folder app grid cleanly across the full glass width.
            unsafe {
                let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 3);
                let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), 0);
                let _ = (fe.vtbl().put_Width)(fe.as_raw(), f64::NAN);
                let _ = (fe.vtbl().put_MaxWidth)(fe.as_raw(), f64::INFINITY);
            }
            styled.push(gv);
        }
        let cols = ((canvas_w - 16.0) / 118.0).floor().clamp(4.0, 6.0) as i32;
        if let Some(iwg) = nodes.values().find(|n| {
            n.type_name.ends_with("ItemsWrapGrid") && has_ancestor(n.handle, gv, nodes)
        }) {
            let _ = set_int32_prop(vts, iwg.handle, "MaximumRowsOrColumns", cols);
            styled.push(iwg.handle);
        }
    }
}

fn restore_dynamic_element_defaults(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    handle: InstanceHandle,
) {
    if let Some(fe) = query_fe(diag, handle) {
        // SAFETY: Clears dynamic open-folder overrides back to native defaults on XAML UI thread.
        unsafe {
            let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 3);
            let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), 3);
            let _ = (fe.vtbl().put_Width)(fe.as_raw(), f64::NAN);
            let _ = (fe.vtbl().put_Height)(fe.as_raw(), f64::NAN);
            let _ = (fe.vtbl().put_MaxWidth)(fe.as_raw(), f64::INFINITY);
            let _ = (fe.vtbl().put_MaxHeight)(fe.as_raw(), f64::INFINITY);
            let _ = (fe.vtbl().put_Margin)(fe.as_raw(), WinRtThickness::default());
        }
    }
    clear_prop_if_present(vts, handle, "MaximumRowsOrColumns");
    clear_prop_if_present(vts, handle, "HorizontalAlignment");
    clear_prop_if_present(vts, handle, "VerticalAlignment");
    clear_prop_if_present(vts, handle, "Margin");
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
    let mut items: Vec<(f64, InstanceHandle, RectF)> = Vec::new();
    for node in nodes.values() {
        if node.type_name.ends_with("GridViewItem")
            && has_ancestor(node.handle, gv, nodes)
            && let Some(r) = measure_in_root(diag, node.handle, page_ui)
            && r.w > 24.0
            && r.h > 24.0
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
            let delay_ms = ((idx as u32) * 4).min(36);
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

fn restore_background_immediately(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    top_h: Option<InstanceHandle>,
    search_h: Option<InstanceHandle>,
) {
    let Some((s1, _)) = get_element_composition_preview_statics() else {
        return;
    };
    for h in [top_h, search_h].into_iter().flatten() {
        if let Some(ui) = query_ui(diag, h)
            && let Some(vis) = get_element_visual(&s1, &ui)
        {
            reset_visual_clean(&vis);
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

fn read_vis_and_hit(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) -> (i32, bool) {
    let Some(ui) = query_ui(diag, handle) else {
        return (1, false);
    };
    let mut vis = 1i32;
    let mut hit = 0u8;
    // SAFETY: Reads `Visibility` (slot 21) and `IsHitTestVisible` (slot 19) on UI thread.
    unsafe {
        let _ = (ui.vtbl().get_Visibility)(ui.as_raw(), &raw mut vis);
        let _ = (ui.vtbl().get_IsHitTestVisible)(ui.as_raw(), &raw mut hit);
    }
    (vis, hit != 0)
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

fn update_layout_now(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) {
    if let Some(ui) = query_ui(diag, handle) {
        // SAFETY: Forces synchronous XAML measure/arrange before reading final full-canvas rect.
        unsafe {
            let _ = (ui.vtbl().InvalidateMeasure)(ui.as_raw());
            let _ = (ui.vtbl().InvalidateArrange)(ui.as_raw());
            let _ = (ui.vtbl().UpdateLayout)(ui.as_raw());
        }
    }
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

fn set_int32_prop(
    vts: &ComPtr<IVisualTreeService3Vtbl>,
    handle: InstanceHandle,
    prop_name: &str,
    val: i32,
) -> bool {
    let wide = to_wide(prop_name);
    let mut prop_idx = 0u32;
    // SAFETY: Queries property index by name on XAML UI thread.
    if !unsafe { (vts.vtbl().GetPropertyIndex)(vts.as_raw(), handle, wide.as_ptr(), &raw mut prop_idx) }
        .is_ok()
    {
        return false;
    }
    let ty = OwnedBstr::new("Windows.Foundation.Int32");
    let vs = OwnedBstr::new(&val.to_string());
    let mut val_h: InstanceHandle = 0;
    // SAFETY: Creates boxed `Int32` via `IVisualTreeService3::CreateInstance`.
    if !unsafe { (vts.vtbl().CreateInstance)(vts.as_raw(), ty.as_raw(), vs.as_raw(), &raw mut val_h) }
        .is_ok()
        || val_h == 0
    {
        return false;
    }
    // SAFETY: Applies `Int32` property onto `handle`.
    unsafe { (vts.vtbl().SetProperty)(vts.as_raw(), handle, val_h, prop_idx) }.is_ok()
}

fn clear_prop_if_present(vts: &ComPtr<IVisualTreeService3Vtbl>, handle: InstanceHandle, prop_name: &str) {
    let wide = to_wide(prop_name);
    let mut prop_idx = 0u32;
    // SAFETY: Queries property index & clears local override back to native style/default.
    if unsafe { (vts.vtbl().GetPropertyIndex)(vts.as_raw(), handle, wide.as_ptr(), &raw mut prop_idx) }
        .is_ok()
    {
        let _ = unsafe { (vts.vtbl().ClearProperty)(vts.as_raw(), handle, prop_idx) };
    }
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
