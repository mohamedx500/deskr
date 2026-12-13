//! Full-width, balanced open-folder layout engine & 100%-lossless first-touch baseline restorer
//! for Windows 11 Build `26200+` `StartMenu.FolderModal > UniversalTileContainer`.
//!
//! Solves the narrow 4-column left-cramped layout, 252px 3-row viewport cap, stray floating
//! `PipsPager` dots, tiny 32px icons, and repetitive `System`/`New` subtitle clutter directly via
//! verified WinRT `IItemsWrapGrid`, `IGrid`, `IGrid2`, `IRowDefinition`, `IColumnDefinition`,
//! `IScrollViewer`, and `ITextBlock` vtables — with exact first-touch restoration on `RevertAll`.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

use crate::brush_ops::pin_inspectable_handle;
use crate::protocol::VisualNodeDto;
use crate::xaml_om::{
    ComPtr, IColumnDefinitionVtbl, IFrameworkElementVtbl, IGrid2Vtbl, IGridVtbl,
    IID_ICOLUMNDEFINITION, IID_IFRAMEWORKELEMENT, IID_IGRID, IID_IGRID2, IID_IITEMSWRAPGRID,
    IID_IROWDEFINITION, IID_ISCROLLVIEWER, IID_ITEXTBLOCK, IID_IUIELEMENT, IItemsWrapGridVtbl,
    IRowDefinitionVtbl, IScrollViewerVtbl, ITextBlockVtbl, IUIElementVtbl, IUnknownVtbl,
    IVectorComPtrVtbl, IVisualTreeService3Vtbl, IXamlDiagnosticsVtbl, InstanceHandle,
    WinRtGridLength, WinRtThickness, query_interface,
};

struct SavedRowDef {
    def: ComPtr<IRowDefinitionVtbl>,
    orig_height: Option<WinRtGridLength>,
    orig_max_h: Option<f64>,
}

struct SavedColDef {
    def: ComPtr<IColumnDefinitionVtbl>,
    orig: WinRtGridLength,
}

struct SavedItemsWrapGrid {
    handle: InstanceHandle,
    orig_max_rc: i32,
    orig_item_w: f64,
    orig_item_h: f64,
}

struct SavedGridPadding {
    handle: InstanceHandle,
    orig: WinRtThickness,
}

struct SavedFontSize {
    handle: InstanceHandle,
    orig: f64,
}

struct SavedVisibility {
    handle: InstanceHandle,
    orig: i32,
}

struct SavedHitTest {
    orig: bool,
}

struct SavedOpacity {
    orig: f64,
}

struct SavedFeState {
    orig_w: f64,
    orig_h: f64,
    orig_mw: f64,
    orig_mh: f64,
    orig_ha: i32,
    orig_va: i32,
    orig_margin: WinRtThickness,
}

struct SavedScrollViewer {
    orig_h_mode: i32,
    orig_v_mode: i32,
    orig_v_bar: i32,
}

/// Tracks every first-touch native value mutated on dynamically-mounted `UniversalTileContainer`
/// elements so `Initial Setting` and toggle-off restore 100% losslessly.
#[derive(Default)]
pub struct FolderCanvasRestorer {
    fe_states: HashMap<InstanceHandle, SavedFeState>,
    scroll_viewers: HashMap<InstanceHandle, SavedScrollViewer>,
    row_defs: Vec<SavedRowDef>,
    col_defs: Vec<SavedColDef>,
    unlocked_grids: HashSet<InstanceHandle>,
    /// `ItemsPresenter` handles already unlocked from Windows' fixed `252`/`504`/`756` height lock
    /// ONCE per handle lifetime so we never fight `StartMenu.dll` when it writes computed heights
    /// (`636px`/`600px`) during Measure (prevents `put_Height(NaN) <-> 636px` layout loops!).
    unlocked_presenters: HashSet<InstanceHandle>,
    wrap_grids: HashMap<InstanceHandle, SavedItemsWrapGrid>,
    grid_paddings: HashMap<InstanceHandle, SavedGridPadding>,
    font_sizes: HashMap<InstanceHandle, SavedFontSize>,
    visibilities: HashMap<InstanceHandle, SavedVisibility>,
    hit_tests: HashMap<InstanceHandle, SavedHitTest>,
    opacities: HashMap<InstanceHandle, SavedOpacity>,
    /// Tracks already-styled `GridViewItem` handles mapped to their applied `(tile_w, tile_h)` DIPs
    /// so `enforce_while_open` never re-mutates already-styled items inside `LayoutUpdated`.
    styled_items: HashMap<InstanceHandle, (i32, i32)>,
    /// Fast O(1) membership gate so `evict_handle` skips all 11 inner maps for untracked handles.
    tracked: HashSet<InstanceHandle>,
}

/// NaN- and infinity-safe XAML `Double` equality check (`NaN == NaN` -> `true`) so setters never
/// redundantly invoke `put_Width(NaN)` / `put_Height(NaN)` inside `LayoutUpdated` (which would
/// dirty Measure and trigger `AG_E_LAYOUT_CYCLE` `0x88000FA8`).
pub(crate) fn f64_xaml_eq(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan())
        || (a.is_infinite() && b.is_infinite() && a.is_sign_positive() == b.is_sign_positive())
        || (a.is_finite() && b.is_finite() && (a - b).abs() < 0.5)
}

/// Tolerance-aware XAML `Thickness` equality check (`< 0.5` DIPs per edge).
pub(crate) fn thickness_eq(a: WinRtThickness, b: WinRtThickness) -> bool {
    (a.left - b.left).abs() < 0.5
        && (a.top - b.top).abs() < 0.5
        && (a.right - b.right).abs() < 0.5
        && (a.bottom - b.bottom).abs() < 0.5
}

/// Computes symmetric full-width column count & cell dimensions for any active Start Menu canvas
/// size (full-size `834×866`, compact `660×640` / `680×620` / `700×620`, or pinned focus `834×400`).
pub fn compute_folder_grid_metrics(avail_w: f64, avail_h: f64) -> (i32, f64, f64) {
    let w = avail_w.clamp(380.0, 1200.0);
    let cols = (w / 118.0).floor().clamp(4.0, 6.0) as i32;
    let item_w = (w / f64::from(cols)).floor().clamp(96.0, 152.0);
    let item_h = if avail_h >= 620.0 { 106.0 } else { 100.0 };
    (cols, item_w, item_h)
}

impl FolderCanvasRestorer {
    /// Clears per-open-session item styling cache on folder close or `LevelTwo` subfolder switch so
    /// recycled `GridViewItem` containers are verified once while preserving first-touch baselines.
    pub fn clear_open_session_cache(&mut self) {
        self.styled_items.clear();
    }

    /// Evicts a removed XAML element's `InstanceHandle` so recycled heap addresses can never
    /// inherit stale saved baselines (`O(1)` fast bail when `handle` was never touched!).
    pub fn evict_handle(&mut self, handle: InstanceHandle) {
        if !self.tracked.remove(&handle) {
            return;
        }
        self.fe_states.remove(&handle);
        self.scroll_viewers.remove(&handle);
        self.unlocked_grids.remove(&handle);
        self.unlocked_presenters.remove(&handle);
        self.wrap_grids.remove(&handle);
        self.grid_paddings.remove(&handle);
        self.font_sizes.remove(&handle);
        self.visibilities.remove(&handle);
        self.hit_tests.remove(&handle);
        self.opacities.remove(&handle);
        self.styled_items.remove(&handle);
    }

    /// Strictly read-before-write `UIElement.IsHitTestVisible` override with exact first-touch
    /// baseline preservation (used to isolate `LevelOneGridView` while inside a `LevelTwo` subfolder).
    pub fn set_hit_test_visible(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
        visible: bool,
    ) -> bool {
        let Some(ui) = query_ui(diag, handle) else {
            return false;
        };
        let mut cur = 1u8;
        // SAFETY: Reads live `UIElement.IsHitTestVisible` (slot 19) on XAML UI thread.
        let read_ok =
            unsafe { (ui.vtbl().get_IsHitTestVisible)(ui.as_raw(), &raw mut cur) }.is_ok();
        let cur_bool = cur != 0;
        if read_ok {
            self.tracked.insert(handle);
            self.hit_tests
                .entry(handle)
                .or_insert(SavedHitTest { orig: cur_bool });
        }
        if read_ok && cur_bool == visible {
            return false;
        }
        // SAFETY: Writes `UIElement.IsHitTestVisible` (slot 20) only when value changed.
        let _ = unsafe { (ui.vtbl().put_IsHitTestVisible)(ui.as_raw(), u8::from(visible)) };
        true
    }

    /// Applies full-width symmetric 5–6 column layout, unlocks the 252px 3-row viewport cap,
    /// hides stray floating `PipsPager` dots, scales icons to crisp 40×40, and collapses
    /// repetitive `System`/`New` subtitle clutter — saving every first-touch original.
    ///
    /// Returns `(found_grid_view_container, any_layout_property_mutated)`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_open_canvas(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        modal_h: InstanceHandle,
        canvas_w: f64,
        max_canvas_h: f64,
        nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) -> (bool, bool) {
        let children = build_children_index(nodes);
        let Some(gvc_h) =
            find_descendant_by_name_idx(modal_h, "GridViewContainer", nodes, &children)
        else {
            return (false, false);
        };
        // Re-check recycled `GridViewItem` containers once on each newly opened folder.
        self.styled_items.clear();
        let mut mutated = false;

        // 1. Stretch `UniversalTileContainer` & `GridViewContainer` across full glass width.
        if let Some(utc) =
            find_descendant_by_name_idx(modal_h, "UniversalTileContainer", nodes, &children)
        {
            mutated |= self.set_fe_stretch_top(diag, utc, f64::NAN, f64::INFINITY, None);
        }
        mutated |= self.set_fe_stretch_top(
            diag,
            gvc_h,
            f64::NAN,
            max_canvas_h,
            Some(WinRtThickness::default()),
        );
        mutated |= self.set_grid_padding(
            diag,
            gvc_h,
            WinRtThickness {
                left: 0.0,
                top: 14.0,
                right: 0.0,
                bottom: 10.0,
            },
        );
        mutated |= self.unlock_grid_rows(diag, gvc_h, 1);

        // 2. Clean editorial left-aligned folder header (`FolderLabels` & `FolderNameTextBlock`).
        if let Some(lbl) = find_descendant_by_name_idx(gvc_h, "FolderLabels", nodes, &children) {
            mutated |= self.set_fe_align_and_margin(
                diag,
                lbl,
                Some(0),
                None,
                Some(WinRtThickness {
                    left: 16.0,
                    top: 2.0,
                    right: 16.0,
                    bottom: 14.0,
                }),
            );
        }
        if let Some(title_tb) =
            find_descendant_by_name_idx(gvc_h, "FolderNameTextBlock", nodes, &children)
        {
            mutated |= self.set_fe_align_and_margin(diag, title_tb, Some(0), None, None);
            mutated |= self.set_text_font_size(diag, title_tb, 22.0);
        }
        if let Some(sub_title_tb) =
            find_descendant_by_name_idx(gvc_h, "SubFolderNameTextBlock", nodes, &children)
        {
            mutated |= self.set_text_font_size(diag, sub_title_tb, 22.0);
        }
        if let Some(edit_tb) =
            find_descendant_by_name_idx(gvc_h, "MutableFolderNameTextBox", nodes, &children)
        {
            mutated |= self.set_fe_align_and_margin(diag, edit_tb, Some(0), None, None);
        }

        // 3. Reclaim inner host `Grid[idx=1]` full width (remove left-only `Margin=28,0,0,0` &
        //    right `PipsPager` column, and unlock its 252px row cap!).
        if let Some(host_grid) = children.get(&gvc_h).and_then(|kids| {
            kids.iter().copied().find(|kh| {
                nodes
                    .get(kh)
                    .is_some_and(|n| n.child_index == 1 && n.type_name.ends_with("Grid"))
            })
        }) {
            mutated |= self.set_fe_align_and_margin(
                diag,
                host_grid,
                Some(3),
                Some(0),
                Some(WinRtThickness::default()),
            );
            mutated |= self.unlock_grid_rows(diag, host_grid, 0);
            mutated |= self.collapse_trailing_grid_columns(diag, host_grid, 1);
        }

        // 4. Hide stray floating `PipsPager` dots cleanly via `Opacity = 0` + `IsHitTestVisible = false`
        //    (paired with the `0px` collapsed column above) rather than `Visibility = Collapsed`, because
        //    `StartMenu.dll` actively resets `PipsPager.Visibility = Visible` on every multi-page layout
        //    pass while NEVER touching `Opacity` or `IsHitTestVisible` — zero layout-cycle tug-of-war!
        if let Some(pips) = find_descendant_by_name_idx(gvc_h, "PipsPager", nodes, &children) {
            mutated |= self.set_element_opacity(diag, pips, 0.0);
            mutated |= self.set_hit_test_visible(diag, pips, false);
        }

        // 5. Expand `LevelOneGridView` / `LevelTwoGridView`, unlock each `ItemsPresenter` ONCE per
        //    handle lifetime (never fighting `StartMenu.dll`'s computed `636px`/`600px` height!),
        //    enable clean vertical wheel scrolling on `ScrollViewer`, and set symmetric `IItemsWrapGrid`
        //    columns (`MaximumRowsOrColumns = 5..6`, `ItemWidth`, `ItemHeight`) adapting cleanly to
        //    BOTH full-size (`834×866`) and compact (`660×640` / `680×620` / `700×620` / `834×400`) themes!
        let (cols, item_w, item_h) = compute_folder_grid_metrics(canvas_w, max_canvas_h);
        let max_grid_h = (max_canvas_h - 72.0).clamp(180.0, 720.0);

        for gv_name in ["LevelOneGridView", "LevelTwoGridView"] {
            let Some(gv) = find_descendant_by_name_idx(gvc_h, gv_name, nodes, &children) else {
                continue;
            };
            mutated |= self.set_fe_stretch_top(diag, gv, f64::NAN, max_grid_h, None);

            // Unlock `ScrollViewer` vertical wheel/touch scroll with scrollbar completely hidden
            // (both `VerticalScrollBarVisibility = Hidden (2)` AND `VerticalScrollBar` opacity 0).
            if let Some(sv_h) = find_direct_gridview_part_idx(gv, "ScrollViewer", nodes, &children)
            {
                mutated |= self.configure_scroll_viewer(diag, sv_h);
            }
            if let Some(vsb_h) =
                find_direct_gridview_named_idx(gv, "VerticalScrollBar", nodes, &children)
            {
                mutated |= self.set_element_opacity(diag, vsb_h, 0.0);
                mutated |= self.set_hit_test_visible(diag, vsb_h, false);
            }

            // Clear hardcoded `ItemsPresenter.Height` (`252`/`504`/`756`) -> `Auto (NaN)` ONCE per
            // handle lifetime so `StartMenu.dll`'s computed `636px`/`600px` height never loops!
            if let Some(ip_h) =
                find_direct_gridview_part_idx(gv, "ItemsPresenter", nodes, &children)
            {
                mutated |= self.unlock_items_presenter_once(diag, ip_h);
            }

            // Directly configure `IItemsWrapGrid` (`MaximumRowsOrColumns`, `ItemWidth`, `ItemHeight`)!
            if let Some(iwg_h) =
                find_direct_gridview_part_idx(gv, "ItemsWrapGrid", nodes, &children)
            {
                mutated |= self.configure_items_wrap_grid(diag, iwg_h, cols, item_w, item_h);
                // Refine every materialized top-level `GridViewItem` inside this `ItemsWrapGrid` in O(items).
                mutated |=
                    self.style_grid_view_items(diag, iwg_h, item_w, item_h, nodes, &children);
            }
        }

        (true, mutated)
    }

    /// Strictly idempotent re-enforcement called ONLY when virtualized items materialize or canvas
    /// bounds actually change while open: every setter reads live state first, unlocks each
    /// `ItemsPresenter` at most once per handle lifetime, and indexes direct children in O(N) once.
    pub fn enforce_while_open(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        modal_h: InstanceHandle,
        canvas_w: f64,
        max_canvas_h: f64,
        nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) -> bool {
        let children = build_children_index(nodes);
        let Some(gvc_h) =
            find_descendant_by_name_idx(modal_h, "GridViewContainer", nodes, &children)
        else {
            return false;
        };
        let mut mutated = false;
        let (cols, item_w, item_h) = compute_folder_grid_metrics(canvas_w, max_canvas_h);
        let max_grid_h = (max_canvas_h - 72.0).clamp(180.0, 720.0);
        mutated |= self.set_fe_stretch_top(
            diag,
            gvc_h,
            f64::NAN,
            max_canvas_h,
            Some(WinRtThickness::default()),
        );
        if let Some(pips) = find_descendant_by_name_idx(gvc_h, "PipsPager", nodes, &children) {
            mutated |= self.set_element_opacity(diag, pips, 0.0);
            mutated |= self.set_hit_test_visible(diag, pips, false);
        }
        if let Some(sub_title_tb) =
            find_descendant_by_name_idx(gvc_h, "SubFolderNameTextBlock", nodes, &children)
        {
            mutated |= self.set_text_font_size(diag, sub_title_tb, 22.0);
        }
        for gv_name in ["LevelOneGridView", "LevelTwoGridView"] {
            let Some(gv) = find_descendant_by_name_idx(gvc_h, gv_name, nodes, &children) else {
                continue;
            };
            mutated |= self.set_fe_stretch_top(diag, gv, f64::NAN, max_grid_h, None);
            if let Some(sv_h) = find_direct_gridview_part_idx(gv, "ScrollViewer", nodes, &children)
            {
                mutated |= self.configure_scroll_viewer(diag, sv_h);
            }
            if let Some(vsb_h) =
                find_direct_gridview_named_idx(gv, "VerticalScrollBar", nodes, &children)
            {
                mutated |= self.set_element_opacity(diag, vsb_h, 0.0);
                mutated |= self.set_hit_test_visible(diag, vsb_h, false);
            }
            if let Some(ip_h) =
                find_direct_gridview_part_idx(gv, "ItemsPresenter", nodes, &children)
            {
                mutated |= self.unlock_items_presenter_once(diag, ip_h);
            }
            if let Some(iwg_h) =
                find_direct_gridview_part_idx(gv, "ItemsWrapGrid", nodes, &children)
            {
                mutated |= self.configure_items_wrap_grid(diag, iwg_h, cols, item_w, item_h);
                mutated |=
                    self.style_grid_view_items(diag, iwg_h, item_w, item_h, nodes, &children);
            }
        }
        mutated
    }

    /// Restores EVERY mutated open-folder canvas property back to its exact first-touch baseline,
    /// strictly restricted to elements still live inside `modal_h`'s visual subtree (never touching
    /// recycled heap addresses owned by `CategoryControl` or other Start Menu regions!).
    pub fn restore_all(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        _vts: &ComPtr<IVisualTreeService3Vtbl>,
        modal_h: InstanceHandle,
        live_nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) {
        let is_live_in_modal = |h: InstanceHandle| -> bool {
            h == modal_h || (live_nodes.contains_key(&h) && has_ancestor(h, modal_h, live_nodes))
        };
        for r in self.row_defs.drain(..) {
            if let Some(orig) = r.orig_height {
                // SAFETY: Restores original `RowDefinition.Height` `GridLength` on XAML UI thread.
                let _ = unsafe { (r.def.vtbl().put_Height)(r.def.as_raw(), orig) };
            }
            if let Some(orig_mh) = r.orig_max_h {
                // SAFETY: Restores original `RowDefinition.MaxHeight` on XAML UI thread.
                let _ = unsafe { (r.def.vtbl().put_MaxHeight)(r.def.as_raw(), orig_mh) };
            }
        }
        for c in self.col_defs.drain(..) {
            // SAFETY: Restores original `ColumnDefinition.Width` `GridLength` on XAML UI thread.
            let _ = unsafe { (c.def.vtbl().put_Width)(c.def.as_raw(), c.orig) };
        }
        self.unlocked_grids.clear();
        self.unlocked_presenters.clear();

        for (_, saved) in self.wrap_grids.drain() {
            if is_live_in_modal(saved.handle)
                && let Some(iwg) = query_items_wrap_grid(diag, saved.handle)
            {
                // SAFETY: Restores original `MaximumRowsOrColumns`, `ItemWidth`, `ItemHeight`.
                unsafe {
                    let _ = (iwg.vtbl().put_MaximumRowsOrColumns)(iwg.as_raw(), saved.orig_max_rc);
                    let _ = (iwg.vtbl().put_ItemWidth)(iwg.as_raw(), saved.orig_item_w);
                    let _ = (iwg.vtbl().put_ItemHeight)(iwg.as_raw(), saved.orig_item_h);
                }
            }
        }

        for (h, saved) in self.scroll_viewers.drain() {
            if is_live_in_modal(h)
                && let Some(sv) = query_scroll_viewer(diag, h)
            {
                // SAFETY: Restores original `ScrollViewer` modes & scrollbar visibility.
                unsafe {
                    let _ = (sv.vtbl().put_HorizontalScrollMode)(sv.as_raw(), saved.orig_h_mode);
                    let _ = (sv.vtbl().put_VerticalScrollMode)(sv.as_raw(), saved.orig_v_mode);
                    let _ =
                        (sv.vtbl().put_VerticalScrollBarVisibility)(sv.as_raw(), saved.orig_v_bar);
                }
            }
        }

        for (_, saved) in self.grid_paddings.drain() {
            if is_live_in_modal(saved.handle)
                && let Some(g2) = query_grid2(diag, saved.handle)
            {
                // SAFETY: Restores original `Grid.Padding` thickness.
                let _ = unsafe { (g2.vtbl().put_Padding)(g2.as_raw(), saved.orig) };
            }
        }

        for (_, saved) in self.font_sizes.drain() {
            if is_live_in_modal(saved.handle)
                && let Some(tb) = query_text_block(diag, saved.handle)
            {
                // SAFETY: Restores original `TextBlock.FontSize`.
                let _ = unsafe { (tb.vtbl().put_FontSize)(tb.as_raw(), saved.orig) };
            }
        }

        for (_, saved) in self.visibilities.drain() {
            if is_live_in_modal(saved.handle)
                && let Some(ui) = query_ui(diag, saved.handle)
            {
                // SAFETY: Restores original `UIElement.Visibility`.
                let _ = unsafe { (ui.vtbl().put_Visibility)(ui.as_raw(), saved.orig) };
            }
        }

        for (h, saved) in self.hit_tests.drain() {
            if is_live_in_modal(h)
                && let Some(ui) = query_ui(diag, h)
            {
                // SAFETY: Restores exact first-touch `UIElement.IsHitTestVisible`.
                let _ =
                    unsafe { (ui.vtbl().put_IsHitTestVisible)(ui.as_raw(), u8::from(saved.orig)) };
            }
        }

        for (h, saved) in self.opacities.drain() {
            if is_live_in_modal(h)
                && let Some(ui) = query_ui(diag, h)
            {
                // SAFETY: Restores exact first-touch `UIElement.Opacity`.
                let _ = unsafe { (ui.vtbl().put_Opacity)(ui.as_raw(), saved.orig) };
            }
        }

        for (h, s) in self.fe_states.drain() {
            if is_live_in_modal(h)
                && let Some(fe) = query_fe(diag, h)
            {
                // SAFETY: Restores exact first-touch `FrameworkElement` layout properties on XAML UI thread.
                unsafe {
                    let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), s.orig_ha);
                    let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), s.orig_va);
                    let _ = (fe.vtbl().put_Width)(fe.as_raw(), s.orig_w);
                    let _ = (fe.vtbl().put_Height)(fe.as_raw(), s.orig_h);
                    let _ = (fe.vtbl().put_MaxWidth)(fe.as_raw(), s.orig_mw);
                    let _ = (fe.vtbl().put_MaxHeight)(fe.as_raw(), s.orig_mh);
                    let _ = (fe.vtbl().put_Margin)(fe.as_raw(), s.orig_margin);
                }
            }
        }
        self.styled_items.clear();
        self.tracked.clear();
    }

    fn read_and_capture_fe(
        &mut self,
        handle: InstanceHandle,
        fe: &ComPtr<IFrameworkElementVtbl>,
    ) -> SavedFeState {
        let mut cur = SavedFeState {
            orig_w: f64::NAN,
            orig_h: f64::NAN,
            orig_mw: f64::INFINITY,
            orig_mh: f64::INFINITY,
            orig_ha: 3,
            orig_va: 3,
            orig_margin: WinRtThickness::default(),
        };
        // SAFETY: Reads exact live `FrameworkElement` layout properties on XAML UI thread.
        unsafe {
            let _ = (fe.vtbl().get_Width)(fe.as_raw(), &raw mut cur.orig_w);
            let _ = (fe.vtbl().get_Height)(fe.as_raw(), &raw mut cur.orig_h);
            let _ = (fe.vtbl().get_MaxWidth)(fe.as_raw(), &raw mut cur.orig_mw);
            let _ = (fe.vtbl().get_MaxHeight)(fe.as_raw(), &raw mut cur.orig_mh);
            let _ = (fe.vtbl().get_HorizontalAlignment)(fe.as_raw(), &raw mut cur.orig_ha);
            let _ = (fe.vtbl().get_VerticalAlignment)(fe.as_raw(), &raw mut cur.orig_va);
            let _ = (fe.vtbl().get_Margin)(fe.as_raw(), &raw mut cur.orig_margin);
        }
        self.tracked.insert(handle);
        self.fe_states.entry(handle).or_insert(SavedFeState {
            orig_w: cur.orig_w,
            orig_h: cur.orig_h,
            orig_mw: cur.orig_mw,
            orig_mh: cur.orig_mh,
            orig_ha: cur.orig_ha,
            orig_va: cur.orig_va,
            orig_margin: cur.orig_margin,
        });
        cur
    }

    fn configure_scroll_viewer(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
    ) -> bool {
        let Some(sv) = query_scroll_viewer(diag, handle) else {
            return false;
        };
        let mut cur_h = 0i32;
        let mut cur_v = 1i32;
        let mut cur_bar = 1i32;
        // SAFETY: Reads exact live `IScrollViewer` modes before overriding.
        unsafe {
            let _ = (sv.vtbl().get_HorizontalScrollMode)(sv.as_raw(), &raw mut cur_h);
            let _ = (sv.vtbl().get_VerticalScrollMode)(sv.as_raw(), &raw mut cur_v);
            let _ = (sv.vtbl().get_VerticalScrollBarVisibility)(sv.as_raw(), &raw mut cur_bar);
        }
        self.tracked.insert(handle);
        self.scroll_viewers
            .entry(handle)
            .or_insert(SavedScrollViewer {
                orig_h_mode: cur_h,
                orig_v_mode: cur_v,
                orig_v_bar: cur_bar,
            });
        let mut mutated = false;
        // SAFETY: Enables smooth vertical wheel/touch scroll (`1`) and hides the vertical scrollbar
        // chrome (`2 = ScrollBarVisibility::Hidden`) so it never cuts across open-folder or nested
        // subfolder tiles — strictly read-before-write.
        unsafe {
            if cur_h != 0 {
                let _ = (sv.vtbl().put_HorizontalScrollMode)(sv.as_raw(), 0);
                mutated = true;
            }
            if cur_v != 1 {
                let _ = (sv.vtbl().put_VerticalScrollMode)(sv.as_raw(), 1);
                mutated = true;
            }
            if cur_bar != 2 {
                let _ = (sv.vtbl().put_VerticalScrollBarVisibility)(sv.as_raw(), 2);
                mutated = true;
            }
        }
        mutated
    }

    fn set_fe_stretch_top(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
        height: f64,
        max_height: f64,
        margin: Option<WinRtThickness>,
    ) -> bool {
        let Some(fe) = query_fe(diag, handle) else {
            return false;
        };
        let cur = self.read_and_capture_fe(handle, &fe);
        let mut mutated = false;
        // SAFETY: Strictly read-before-write (NaN-safe!) `FrameworkElement` setters so unchanged
        // values NEVER dirty Measure/Arrange inside `LayoutUpdated`.
        unsafe {
            if cur.orig_ha != 3 {
                let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 3);
                mutated = true;
            }
            if cur.orig_va != 0 {
                let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), 0);
                mutated = true;
            }
            if !f64_xaml_eq(cur.orig_w, f64::NAN) {
                let _ = (fe.vtbl().put_Width)(fe.as_raw(), f64::NAN);
                mutated = true;
            }
            if !f64_xaml_eq(cur.orig_h, height) {
                let _ = (fe.vtbl().put_Height)(fe.as_raw(), height);
                mutated = true;
            }
            if !f64_xaml_eq(cur.orig_mw, f64::INFINITY) {
                let _ = (fe.vtbl().put_MaxWidth)(fe.as_raw(), f64::INFINITY);
                mutated = true;
            }
            if !f64_xaml_eq(cur.orig_mh, max_height) {
                let _ = (fe.vtbl().put_MaxHeight)(fe.as_raw(), max_height);
                mutated = true;
            }
            if let Some(m) = margin
                && !thickness_eq(cur.orig_margin, m)
            {
                let _ = (fe.vtbl().put_Margin)(fe.as_raw(), m);
                mutated = true;
            }
        }
        mutated
    }

    fn unlock_items_presenter_once(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
    ) -> bool {
        if !self.unlocked_presenters.insert(handle) {
            return false;
        }
        self.tracked.insert(handle);
        self.set_fe_height_auto(diag, handle)
    }

    fn set_fe_height_auto(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
    ) -> bool {
        let Some(fe) = query_fe(diag, handle) else {
            return false;
        };
        let cur = self.read_and_capture_fe(handle, &fe);
        if cur.orig_h.is_nan() {
            return false;
        }
        // SAFETY: Unlocks `ItemsPresenter` height from Windows' fixed `756px` lock to `Auto (NaN)`.
        let _ = unsafe { (fe.vtbl().put_Height)(fe.as_raw(), f64::NAN) };
        true
    }

    fn set_fe_align_and_margin(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
        ha: Option<i32>,
        va: Option<i32>,
        margin: Option<WinRtThickness>,
    ) -> bool {
        let Some(fe) = query_fe(diag, handle) else {
            return false;
        };
        let cur = self.read_and_capture_fe(handle, &fe);
        let mut mutated = false;
        // SAFETY: Strictly read-before-write alignment & margin setters on XAML UI thread.
        unsafe {
            if let Some(want_ha) = ha
                && cur.orig_ha != want_ha
            {
                let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), want_ha);
                mutated = true;
            }
            if let Some(want_va) = va
                && cur.orig_va != want_va
            {
                let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), want_va);
                mutated = true;
            }
            if let Some(want_m) = margin
                && !thickness_eq(cur.orig_margin, want_m)
            {
                let _ = (fe.vtbl().put_Margin)(fe.as_raw(), want_m);
                mutated = true;
            }
        }
        mutated
    }

    fn set_fe_size_and_align(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
        w: f64,
        h: f64,
        ha: Option<i32>,
    ) -> bool {
        let Some(fe) = query_fe(diag, handle) else {
            return false;
        };
        let cur = self.read_and_capture_fe(handle, &fe);
        let mut mutated = false;
        // SAFETY: Strictly read-before-write width/height/alignment setters on XAML UI thread.
        unsafe {
            if !f64_xaml_eq(cur.orig_w, w) {
                let _ = (fe.vtbl().put_Width)(fe.as_raw(), w);
                mutated = true;
            }
            if !f64_xaml_eq(cur.orig_h, h) {
                let _ = (fe.vtbl().put_Height)(fe.as_raw(), h);
                mutated = true;
            }
            if let Some(want_ha) = ha
                && cur.orig_ha != want_ha
            {
                let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), want_ha);
                mutated = true;
            }
        }
        mutated
    }

    fn configure_items_wrap_grid(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        iwg_h: InstanceHandle,
        cols: i32,
        item_w: f64,
        item_h: f64,
    ) -> bool {
        let Some(iwg) = query_items_wrap_grid(diag, iwg_h) else {
            return false;
        };
        let mut cur_rc = 0i32;
        let mut cur_iw = f64::NAN;
        let mut cur_ih = f64::NAN;
        // SAFETY: Reads current `IItemsWrapGrid` values (slots 10, 12, 14) on XAML UI thread.
        unsafe {
            let _ = (iwg.vtbl().get_MaximumRowsOrColumns)(iwg.as_raw(), &raw mut cur_rc);
            let _ = (iwg.vtbl().get_ItemWidth)(iwg.as_raw(), &raw mut cur_iw);
            let _ = (iwg.vtbl().get_ItemHeight)(iwg.as_raw(), &raw mut cur_ih);
        }
        self.tracked.insert(iwg_h);
        self.wrap_grids.entry(iwg_h).or_insert(SavedItemsWrapGrid {
            handle: iwg_h,
            orig_max_rc: cur_rc,
            orig_item_w: cur_iw,
            orig_item_h: cur_ih,
        });
        // Skip redundant writes when already configured identically.
        if cur_rc == cols && f64_xaml_eq(cur_iw, item_w) && f64_xaml_eq(cur_ih, item_h) {
            return false;
        }
        // SAFETY: Applies symmetric full-width columns & cell dimensions via `IItemsWrapGrid`.
        unsafe {
            if cur_rc != cols {
                let _ = (iwg.vtbl().put_MaximumRowsOrColumns)(iwg.as_raw(), cols);
            }
            if !f64_xaml_eq(cur_iw, item_w) {
                let _ = (iwg.vtbl().put_ItemWidth)(iwg.as_raw(), item_w);
            }
            if !f64_xaml_eq(cur_ih, item_h) {
                let _ = (iwg.vtbl().put_ItemHeight)(iwg.as_raw(), item_h);
            }
        }
        true
    }

    fn style_grid_view_items(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        iwg_h: InstanceHandle,
        item_w: f64,
        item_h: f64,
        nodes: &HashMap<InstanceHandle, VisualNodeDto>,
        children: &HashMap<InstanceHandle, Vec<InstanceHandle>>,
    ) -> bool {
        let Some(iwg_kids) = children.get(&iwg_h) else {
            return false;
        };
        let tile_w = (item_w - 8.0).clamp(96.0, 122.0);
        let tile_h = (item_h - 4.0).clamp(88.0, 98.0);
        let dims = (tile_w.round() as i32, tile_h.round() as i32);
        let mut mutated = false;

        for &gvi_h in iwg_kids {
            let Some(gvi) = nodes.get(&gvi_h) else {
                continue;
            };
            if !gvi.type_name.ends_with("GridViewItem") {
                continue;
            }
            // Fast O(1) skip: never re-touch items already styled for the current `(tile_w, tile_h)`!
            if self.styled_items.get(&gvi_h) == Some(&dims) {
                continue;
            }
            // Walk ONLY inside this `GridViewItem`'s tiny (~8-node) subtree — O(1) vs full-tree scan!
            let Some(cp_h) =
                find_descendant_by_type_idx(gvi_h, "ContentPresenter", nodes, children)
            else {
                continue;
            };
            let Some(tile_grid_h) = children.get(&cp_h).and_then(|kids| {
                kids.iter().copied().find(|kh| {
                    nodes
                        .get(kh)
                        .is_some_and(|n| n.child_index == 0 && n.type_name.ends_with("Grid"))
                })
            }) else {
                continue;
            };

            // Center `ContentPresenter` horizontally inside the expanded `item_w` cell.
            mutated |= self.set_fe_align_and_margin(diag, cp_h, Some(1), None, None);

            // Expand inner tile `Grid` (`96x84` -> `tile_w x tile_h`) with clean vertical breathing room.
            mutated |= self.unlock_grid_rows(diag, tile_grid_h, 0);
            mutated |= self.set_fe_size_and_align(diag, tile_grid_h, tile_w, tile_h, Some(1));
            mutated |= self.set_grid_padding(
                diag,
                tile_grid_h,
                WinRtThickness {
                    left: 6.0,
                    top: 10.0,
                    right: 6.0,
                    bottom: 6.0,
                },
            );

            if let Some(tg_kids) = children.get(&tile_grid_h) {
                for &kh in tg_kids {
                    let Some(kn) = nodes.get(&kh) else { continue };
                    if kn.name == "LogoContainer" {
                        // Scale single app icons (`32x32` -> `40x40`) while leaving nested subfolder
                        // 2×2 mini-grid previews (`LogosRepeater` / `FolderPlate` / multi-`Image`)
                        // strictly untouched — inspecting only `LogoContainer`'s ~2–5 descendants!
                        if let Some(only_img) = find_single_app_logo_image(kh, nodes, children) {
                            mutated |= self.set_fe_size_and_align(diag, kh, 40.0, 40.0, None);
                            mutated |= self.set_fe_size_and_align(diag, only_img, 40.0, 40.0, None);
                        }
                    } else if kn.child_index == 1 && kn.type_name.ends_with("TextBlock") {
                        // Crisp breathing room between 40px icon and main app title.
                        mutated |= self.set_fe_align_and_margin(
                            diag,
                            kh,
                            None,
                            None,
                            Some(WinRtThickness {
                                left: 4.0,
                                top: 7.0,
                                right: 4.0,
                                bottom: 0.0,
                            }),
                        );
                    } else if kn.child_index == 3 && kn.type_name.ends_with("TextBlock") {
                        // Collapse repetitive `System` / `New` subtitle `TextBlock` (Row 2).
                        mutated |= self.hide_element(diag, kh);
                    }
                }
            }

            self.tracked.insert(gvi_h);
            self.styled_items.insert(gvi_h, dims);
        }
        mutated
    }

    fn unlock_grid_rows(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        grid_h: InstanceHandle,
        start_row: u32,
    ) -> bool {
        if !self.unlocked_grids.insert(grid_h) {
            return false;
        }
        self.tracked.insert(grid_h);
        let Some(grid) = query_grid(diag, grid_h) else {
            return false;
        };
        let mut raw_vec: *mut c_void = std::ptr::null_mut();
        // SAFETY: Calls `IGrid::get_RowDefinitions` (slot 6) on XAML UI thread.
        if !unsafe { (grid.vtbl().get_RowDefinitions)(grid.as_raw(), &raw mut raw_vec) }.is_ok()
            || raw_vec.is_null()
        {
            return false;
        }
        // SAFETY: Adopts `IVector<RowDefinition>*`.
        let Some(vec_ptr) = (unsafe { ComPtr::<IVectorComPtrVtbl>::from_raw(raw_vec) }) else {
            return false;
        };
        let mut count = 0u32;
        // SAFETY: Calls `IVector::get_Size` (slot 7).
        if !unsafe { (vec_ptr.vtbl().get_Size)(vec_ptr.as_raw(), &raw mut count) }.is_ok() {
            return false;
        }
        let mut mutated = false;
        for i in start_row..count {
            let mut raw_row: *mut c_void = std::ptr::null_mut();
            // SAFETY: Calls `IVector::GetAt(i)` (slot 6).
            if !unsafe { (vec_ptr.vtbl().GetAt)(vec_ptr.as_raw(), i, &raw mut raw_row) }.is_ok()
                || raw_row.is_null()
            {
                continue;
            }
            // SAFETY: Adopts `IRowDefinition*` COM pointer.
            let Some(row_unk) = (unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_row) }) else {
                continue;
            };
            // SAFETY: Queries `IRowDefinition`.
            let Ok(rd) = (unsafe {
                query_interface::<IRowDefinitionVtbl>(row_unk.as_raw(), &IID_IROWDEFINITION)
            }) else {
                continue;
            };
            let mut gl = WinRtGridLength::default();
            let mut mh = f64::INFINITY;
            let mut saved_h = None;
            let mut saved_mh = None;
            // SAFETY: Reads original `RowDefinition.Height` & `MaxHeight`.
            if unsafe { (rd.vtbl().get_Height)(rd.as_raw(), &raw mut gl) }.is_ok()
                && gl.unit_type == 1
                && gl.value > 0.0
            {
                let auto = WinRtGridLength {
                    value: 1.0,
                    unit_type: 0, // GridUnitType::Auto
                };
                // SAFETY: Unlocks fixed-pixel row height (`252px`) to `Auto` so multi-row folder grids expand cleanly.
                if unsafe { (rd.vtbl().put_Height)(rd.as_raw(), auto) }.is_ok() {
                    saved_h = Some(gl);
                    mutated = true;
                }
            }
            if unsafe { (rd.vtbl().get_MaxHeight)(rd.as_raw(), &raw mut mh) }.is_ok()
                && mh.is_finite()
                && mh < 10_000.0
            {
                // SAFETY: Unlocks finite `RowDefinition.MaxHeight` (`252px`) to `Infinity`.
                if unsafe { (rd.vtbl().put_MaxHeight)(rd.as_raw(), f64::INFINITY) }.is_ok() {
                    saved_mh = Some(mh);
                    mutated = true;
                }
            }
            if saved_h.is_some() || saved_mh.is_some() {
                self.row_defs.push(SavedRowDef {
                    def: rd,
                    orig_height: saved_h,
                    orig_max_h: saved_mh,
                });
            }
        }
        mutated
    }

    fn collapse_trailing_grid_columns(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        grid_h: InstanceHandle,
        start_col: u32,
    ) -> bool {
        let Some(grid) = query_grid(diag, grid_h) else {
            return false;
        };
        let mut raw_vec: *mut c_void = std::ptr::null_mut();
        // SAFETY: Calls `IGrid::get_ColumnDefinitions` (slot 7) on XAML UI thread.
        if !unsafe { (grid.vtbl().get_ColumnDefinitions)(grid.as_raw(), &raw mut raw_vec) }.is_ok()
            || raw_vec.is_null()
        {
            return false;
        }
        // SAFETY: Adopts `IVector<ColumnDefinition>*`.
        let Some(vec_ptr) = (unsafe { ComPtr::<IVectorComPtrVtbl>::from_raw(raw_vec) }) else {
            return false;
        };
        let mut count = 0u32;
        // SAFETY: Calls `IVector::get_Size` (slot 7).
        if !unsafe { (vec_ptr.vtbl().get_Size)(vec_ptr.as_raw(), &raw mut count) }.is_ok() {
            return false;
        }
        let mut mutated = false;
        for i in start_col..count {
            let mut raw_col: *mut c_void = std::ptr::null_mut();
            // SAFETY: Calls `IVector::GetAt(i)` (slot 6).
            if !unsafe { (vec_ptr.vtbl().GetAt)(vec_ptr.as_raw(), i, &raw mut raw_col) }.is_ok()
                || raw_col.is_null()
            {
                continue;
            }
            // SAFETY: Adopts `IColumnDefinition*` COM pointer.
            let Some(col_unk) = (unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_col) }) else {
                continue;
            };
            // SAFETY: Queries `IColumnDefinition`.
            let Ok(cd) = (unsafe {
                query_interface::<IColumnDefinitionVtbl>(col_unk.as_raw(), &IID_ICOLUMNDEFINITION)
            }) else {
                continue;
            };
            let mut gl = WinRtGridLength::default();
            // SAFETY: Reads original `ColumnDefinition.Width` and collapses trailing `PipsPager` track to 0px.
            if unsafe { (cd.vtbl().get_Width)(cd.as_raw(), &raw mut gl) }.is_ok()
                && (gl.unit_type != 1 || gl.value > 0.1)
            {
                let zero = WinRtGridLength {
                    value: 0.0,
                    unit_type: 1, // GridUnitType::Pixel
                };
                if unsafe { (cd.vtbl().put_Width)(cd.as_raw(), zero) }.is_ok() {
                    self.col_defs.push(SavedColDef { def: cd, orig: gl });
                    mutated = true;
                }
            }
        }
        mutated
    }

    fn set_grid_padding(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        grid_h: InstanceHandle,
        padding: WinRtThickness,
    ) -> bool {
        let Some(g2) = query_grid2(diag, grid_h) else {
            return false;
        };
        let mut cur = WinRtThickness::default();
        // SAFETY: Reads live `Grid.Padding` (slot 12) before mutating.
        let read_ok = unsafe { (g2.vtbl().get_Padding)(g2.as_raw(), &raw mut cur) }.is_ok();
        if read_ok && let Entry::Vacant(e) = self.grid_paddings.entry(grid_h) {
            self.tracked.insert(grid_h);
            e.insert(SavedGridPadding {
                handle: grid_h,
                orig: cur,
            });
        }
        if read_ok && thickness_eq(cur, padding) {
            return false;
        }
        // SAFETY: Applies `Grid.Padding` (slot 13) on XAML UI thread only when changed.
        let _ = unsafe { (g2.vtbl().put_Padding)(g2.as_raw(), padding) };
        true
    }

    fn set_text_font_size(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        tb_h: InstanceHandle,
        size: f64,
    ) -> bool {
        let Some(tb) = query_text_block(diag, tb_h) else {
            return false;
        };
        let mut cur = 20.0f64;
        // SAFETY: Reads live `TextBlock.FontSize` (slot 6) before mutating.
        let read_ok = unsafe { (tb.vtbl().get_FontSize)(tb.as_raw(), &raw mut cur) }.is_ok();
        if read_ok && let Entry::Vacant(e) = self.font_sizes.entry(tb_h) {
            self.tracked.insert(tb_h);
            e.insert(SavedFontSize {
                handle: tb_h,
                orig: cur,
            });
        }
        if read_ok && f64_xaml_eq(cur, size) {
            return false;
        }
        // SAFETY: Applies refined folder heading `FontSize` (slot 7) only when changed.
        let _ = unsafe { (tb.vtbl().put_FontSize)(tb.as_raw(), size) };
        true
    }

    fn set_element_opacity(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
        opacity: f64,
    ) -> bool {
        let Some(ui) = query_ui(diag, handle) else {
            return false;
        };
        let mut cur = 1.0f64;
        // SAFETY: Reads live `UIElement.Opacity` (slot 9) before mutating.
        let read_ok = unsafe { (ui.vtbl().get_Opacity)(ui.as_raw(), &raw mut cur) }.is_ok();
        if read_ok {
            self.tracked.insert(handle);
            self.opacities
                .entry(handle)
                .or_insert(SavedOpacity { orig: cur });
        }
        if read_ok && (cur - opacity).abs() < 0.005 {
            return false;
        }
        // SAFETY: Sets `UIElement.Opacity` (slot 10) without triggering XAML Measure/Arrange.
        let _ = unsafe { (ui.vtbl().put_Opacity)(ui.as_raw(), opacity) };
        true
    }

    fn hide_element(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
    ) -> bool {
        let Some(ui) = query_ui(diag, handle) else {
            return false;
        };
        let mut cur = 0i32;
        // SAFETY: Reads live `UIElement.Visibility` (slot 21) before mutating.
        let read_ok = unsafe { (ui.vtbl().get_Visibility)(ui.as_raw(), &raw mut cur) }.is_ok();
        if read_ok && let Entry::Vacant(e) = self.visibilities.entry(handle) {
            self.tracked.insert(handle);
            e.insert(SavedVisibility { handle, orig: cur });
        }
        if read_ok && cur == 1 {
            return false;
        }
        // SAFETY: Collapses `PipsPager` or `System`/`New` subtitle badge (`1 = Collapsed`) only when visible.
        let _ = unsafe { (ui.vtbl().put_Visibility)(ui.as_raw(), 1) };
        true
    }
}

fn query_ui(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IUIElementVtbl>> {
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

fn query_grid(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IGridVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `IGrid`.
    unsafe { query_interface::<IGridVtbl>(insp.as_raw(), &IID_IGRID) }.ok()
}

fn query_grid2(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IGrid2Vtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `IGrid2`.
    unsafe { query_interface::<IGrid2Vtbl>(insp.as_raw(), &IID_IGRID2) }.ok()
}

fn query_items_wrap_grid(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IItemsWrapGridVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `IItemsWrapGrid`.
    unsafe { query_interface::<IItemsWrapGridVtbl>(insp.as_raw(), &IID_IITEMSWRAPGRID) }.ok()
}

fn query_scroll_viewer(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<IScrollViewerVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `IScrollViewer`.
    unsafe { query_interface::<IScrollViewerVtbl>(insp.as_raw(), &IID_ISCROLLVIEWER) }.ok()
}

fn query_text_block(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
) -> Option<ComPtr<ITextBlockVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `ITextBlock`.
    unsafe { query_interface::<ITextBlockVtbl>(insp.as_raw(), &IID_ITEXTBLOCK) }.ok()
}

fn build_children_index(
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> HashMap<InstanceHandle, Vec<InstanceHandle>> {
    let mut map: HashMap<InstanceHandle, Vec<InstanceHandle>> =
        HashMap::with_capacity(nodes.len() / 2);
    for n in nodes.values() {
        if n.parent != 0 && n.parent != n.handle {
            map.entry(n.parent).or_default().push(n.handle);
        }
    }
    map
}

fn find_descendant_by_name_idx(
    root: InstanceHandle,
    name: &str,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    children: &HashMap<InstanceHandle, Vec<InstanceHandle>>,
) -> Option<InstanceHandle> {
    let mut stack = Vec::with_capacity(32);
    if let Some(kids) = children.get(&root) {
        stack.extend_from_slice(kids);
    }
    while let Some(h) = stack.pop() {
        let Some(n) = nodes.get(&h) else { continue };
        if n.name == name {
            return Some(h);
        }
        if let Some(kids) = children.get(&h) {
            stack.extend_from_slice(kids);
        }
    }
    None
}

fn find_descendant_by_type_idx(
    root: InstanceHandle,
    type_suffix: &str,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    children: &HashMap<InstanceHandle, Vec<InstanceHandle>>,
) -> Option<InstanceHandle> {
    let mut stack = Vec::with_capacity(16);
    if let Some(kids) = children.get(&root) {
        stack.extend_from_slice(kids);
    }
    while let Some(h) = stack.pop() {
        let Some(n) = nodes.get(&h) else { continue };
        if n.type_name.ends_with(type_suffix) {
            return Some(h);
        }
        if let Some(kids) = children.get(&h) {
            stack.extend_from_slice(kids);
        }
    }
    None
}

fn find_direct_gridview_named_idx(
    gv_h: InstanceHandle,
    name: &str,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    children: &HashMap<InstanceHandle, Vec<InstanceHandle>>,
) -> Option<InstanceHandle> {
    let mut stack = Vec::with_capacity(24);
    if let Some(kids) = children.get(&gv_h) {
        stack.extend_from_slice(kids);
    }
    while let Some(h) = stack.pop() {
        let Some(n) = nodes.get(&h) else { continue };
        if n.name == name {
            return Some(h);
        }
        if n.type_name.ends_with("GridViewItem")
            || n.type_name.ends_with("ListViewItem")
            || n.name == "PipsPager"
        {
            continue;
        }
        if let Some(kids) = children.get(&h) {
            stack.extend_from_slice(kids);
        }
    }
    None
}

fn find_direct_gridview_part_idx(
    gv_h: InstanceHandle,
    type_suffix: &str,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    children: &HashMap<InstanceHandle, Vec<InstanceHandle>>,
) -> Option<InstanceHandle> {
    let mut stack = Vec::with_capacity(24);
    if let Some(kids) = children.get(&gv_h) {
        stack.extend_from_slice(kids);
    }
    while let Some(h) = stack.pop() {
        let Some(n) = nodes.get(&h) else { continue };
        if n.type_name.ends_with(type_suffix) {
            return Some(h);
        }
        if n.type_name.ends_with("GridViewItem")
            || n.type_name.ends_with("ListViewItem")
            || n.name == "PipsPager"
        {
            continue;
        }
        if let Some(kids) = children.get(&h) {
            stack.extend_from_slice(kids);
        }
    }
    None
}

/// Returns `Some(img_handle)` if `logo_h` contains a single standard app `Image` and NO nested
/// subfolder mini-grid preview (`LogosRepeater` / `FolderPlate` / multiple `Image`s).
fn find_single_app_logo_image(
    logo_h: InstanceHandle,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    children: &HashMap<InstanceHandle, Vec<InstanceHandle>>,
) -> Option<InstanceHandle> {
    let mut found_img: Option<InstanceHandle> = None;
    let mut stack = Vec::with_capacity(8);
    if let Some(kids) = children.get(&logo_h) {
        stack.extend_from_slice(kids);
    }
    while let Some(h) = stack.pop() {
        let Some(n) = nodes.get(&h) else { continue };
        if n.name == "LogosRepeater" || n.name == "FolderPlate" {
            return None;
        }
        if n.type_name.ends_with("Image") {
            if found_img.is_some() {
                return None;
            }
            found_img = Some(h);
        }
        if let Some(kids) = children.get(&h) {
            stack.extend_from_slice(kids);
        }
    }
    found_img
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
    fn folder_grid_metrics_fill_full_width_symmetrically() {
        // Full-size 834x866 Start Menu (canvas 776x752) -> 6 cols x 129px = 774px (99.7% fill)
        let (c_full, iw_full, ih_full) = compute_folder_grid_metrics(776.0, 752.0);
        assert_eq!(c_full, 6);
        assert!((f64::from(c_full) * iw_full - 776.0).abs() <= 6.0);
        assert_eq!(ih_full, 106.0);

        // Compact Down Aero 700x620 (canvas 642x508) -> 5 cols x 128px = 640px (99.7% fill)
        let (c_aero, iw_aero, ih_aero) = compute_folder_grid_metrics(642.0, 508.0);
        assert_eq!(c_aero, 5);
        assert!((f64::from(c_aero) * iw_aero - 642.0).abs() <= 6.0);
        assert_eq!(ih_aero, 100.0);

        // Compact University Menu 680x620 (canvas 622x508) -> 5 cols x 124px = 620px (99.7% fill)
        let (c_univ, iw_univ, _) = compute_folder_grid_metrics(622.0, 508.0);
        assert_eq!(c_univ, 5);
        assert!((f64::from(c_univ) * iw_univ - 622.0).abs() <= 6.0);

        // Compact Minimal Compact 660x640 (canvas 602x528) -> 5 cols x 120px = 600px (99.7% fill)
        let (c_min, iw_min, _) = compute_folder_grid_metrics(602.0, 528.0);
        assert_eq!(c_min, 5);
        assert!((f64::from(c_min) * iw_min - 602.0).abs() <= 6.0);
    }

    #[test]
    fn xaml_equality_helpers_treat_nan_auto_and_infinity_as_idempotent() {
        assert!(f64_xaml_eq(f64::NAN, f64::NAN));
        assert!(!f64_xaml_eq(f64::NAN, 756.0));
        assert!(!f64_xaml_eq(756.0, f64::NAN));
        assert!(f64_xaml_eq(f64::INFINITY, f64::INFINITY));
        assert!(!f64_xaml_eq(f64::INFINITY, 252.0));
        assert!(f64_xaml_eq(129.0, 129.2));
        assert!(!f64_xaml_eq(129.0, 130.0));
        assert!(thickness_eq(
            WinRtThickness {
                left: 6.0,
                top: 10.0,
                right: 6.0,
                bottom: 6.0
            },
            WinRtThickness {
                left: 6.1,
                top: 9.9,
                right: 6.0,
                bottom: 6.2
            },
        ));
        assert!(!thickness_eq(
            WinRtThickness::default(),
            WinRtThickness {
                left: 28.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0
            },
        ));
    }

    #[test]
    fn evict_handle_clears_all_saved_maps_preventing_pointer_reuse_corruption() {
        let mut r = FolderCanvasRestorer::default();
        let h: InstanceHandle = 0x013c_9bf4_bb78;
        let keep: InstanceHandle = 0x013c_9000_0001;
        r.fe_states.insert(
            h,
            SavedFeState {
                orig_w: 96.0,
                orig_h: 84.0,
                orig_mw: f64::INFINITY,
                orig_mh: f64::INFINITY,
                orig_ha: 1,
                orig_va: 0,
                orig_margin: WinRtThickness::default(),
            },
        );
        r.fe_states.insert(
            keep,
            SavedFeState {
                orig_w: 32.0,
                orig_h: 32.0,
                orig_mw: f64::INFINITY,
                orig_mh: f64::INFINITY,
                orig_ha: 1,
                orig_va: 1,
                orig_margin: WinRtThickness::default(),
            },
        );
        r.tracked.insert(h);
        r.tracked.insert(keep);
        r.unlocked_presenters.insert(h);
        r.visibilities
            .insert(h, SavedVisibility { handle: h, orig: 1 });
        r.hit_tests.insert(h, SavedHitTest { orig: true });
        r.opacities.insert(h, SavedOpacity { orig: 1.0 });
        r.styled_items.insert(h, (121, 102));
        r.unlocked_grids.insert(h);
        r.evict_handle(h);
        assert!(!r.tracked.contains(&h));
        assert!(!r.unlocked_presenters.contains(&h));
        assert!(!r.fe_states.contains_key(&h));
        assert!(!r.visibilities.contains_key(&h));
        assert!(!r.hit_tests.contains_key(&h));
        assert!(!r.opacities.contains_key(&h));
        assert!(!r.styled_items.contains_key(&h));
        assert!(!r.unlocked_grids.contains(&h));
        assert!(r.fe_states.contains_key(&keep));
        assert!(r.tracked.contains(&keep));
    }
}
