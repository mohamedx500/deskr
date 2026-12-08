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
    ComPtr, IID_ICOLUMNDEFINITION, IID_IFRAMEWORKELEMENT, IID_IGRID, IID_IGRID2,
    IID_IITEMSWRAPGRID, IID_IROWDEFINITION, IID_ISCROLLVIEWER, IID_ITEXTBLOCK, IID_IUIELEMENT,
    IColumnDefinitionVtbl, IFrameworkElementVtbl, IGrid2Vtbl, IGridVtbl, IItemsWrapGridVtbl,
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
    wrap_grids: HashMap<InstanceHandle, SavedItemsWrapGrid>,
    grid_paddings: HashMap<InstanceHandle, SavedGridPadding>,
    font_sizes: HashMap<InstanceHandle, SavedFontSize>,
    visibilities: HashMap<InstanceHandle, SavedVisibility>,
    styled_items: HashSet<InstanceHandle>,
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
    /// Applies full-width symmetric 5–6 column layout, unlocks the 252px 3-row viewport cap,
    /// hides stray floating `PipsPager` dots, scales icons to crisp 40×40, and collapses
    /// repetitive `System`/`New` subtitle clutter — saving every first-touch original.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_open_canvas(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        modal_h: InstanceHandle,
        canvas_w: f64,
        max_canvas_h: f64,
        nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) -> bool {
        let Some(gvc_h) = find_descendant_by_name(modal_h, "GridViewContainer", nodes) else {
            return false;
        };

        // 1. Stretch `UniversalTileContainer` & `GridViewContainer` across full glass width.
        if let Some(utc) = find_descendant_by_name(modal_h, "UniversalTileContainer", nodes) {
            self.set_fe_stretch_top(diag, utc, f64::NAN, f64::INFINITY, None);
        }
        self.set_fe_stretch_top(
            diag,
            gvc_h,
            f64::NAN,
            max_canvas_h,
            Some(WinRtThickness::default()),
        );
        self.set_grid_padding(
            diag,
            gvc_h,
            WinRtThickness {
                left: 0.0,
                top: 14.0,
                right: 0.0,
                bottom: 10.0,
            },
        );
        self.unlock_grid_rows(diag, gvc_h, 1);

        // 2. Clean editorial left-aligned folder header (`FolderLabels` & `FolderNameTextBlock`).
        if let Some(lbl) = find_descendant_by_name(modal_h, "FolderLabels", nodes)
            && let Some(fe) = query_fe(diag, lbl)
        {
            self.capture_fe_baseline(lbl, &fe);
            // SAFETY: Left-aligns folder title with crisp horizontal alignment matching icons below.
            unsafe {
                let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 0);
                let _ = (fe.vtbl().put_Margin)(
                    fe.as_raw(),
                    WinRtThickness {
                        left: 16.0,
                        top: 2.0,
                        right: 16.0,
                        bottom: 14.0,
                    },
                );
            }
        }
        if let Some(title_tb) = find_descendant_by_name(modal_h, "FolderNameTextBlock", nodes) {
            if let Some(fe) = query_fe(diag, title_tb) {
                self.capture_fe_baseline(title_tb, &fe);
                // SAFETY: Left-aligns `FolderNameTextBlock` (`HorizontalAlignment = Left`).
                let _ = unsafe { (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 0) };
            }
            self.set_text_font_size(diag, title_tb, 22.0);
        }
        if let Some(edit_tb) = find_descendant_by_name(modal_h, "MutableFolderNameTextBox", nodes)
            && let Some(fe) = query_fe(diag, edit_tb)
        {
            self.capture_fe_baseline(edit_tb, &fe);
            // SAFETY: Left-aligns mutable folder title box.
            let _ = unsafe { (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 0) };
        }

        // 3. Reclaim inner host `Grid[idx=1]` full width (remove left-only `Margin=28,0,0,0` &
        //    right `PipsPager` column, and unlock its 252px row cap!).
        if let Some(host_grid) = nodes
            .values()
            .find(|n| n.parent == gvc_h && n.child_index == 1 && n.type_name.ends_with("Grid"))
            .map(|n| n.handle)
        {
            if let Some(fe) = query_fe(diag, host_grid) {
                self.capture_fe_baseline(host_grid, &fe);
                // SAFETY: Clears asymmetric `28,0,0,0` margin so left & right edges match evenly.
                unsafe {
                    let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 3);
                    let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), 0);
                    let _ = (fe.vtbl().put_Margin)(fe.as_raw(), WinRtThickness::default());
                }
            }
            self.unlock_grid_rows(diag, host_grid, 0);
            self.collapse_trailing_grid_columns(diag, host_grid, 1);
        }

        // 4. Hide stray floating `PipsPager` dots cleanly.
        if let Some(pips) = find_descendant_by_name(modal_h, "PipsPager", nodes) {
            self.hide_element(diag, pips);
        }

        // 5. Expand `LevelOneGridView` / `LevelTwoGridView`, unlock `ItemsPresenter` (`H=756` -> Auto),
        //    enable clean vertical wheel scrolling on `ScrollViewer`, and set symmetric `IItemsWrapGrid`
        //    columns (`MaximumRowsOrColumns = 5..6`, `ItemWidth`, `ItemHeight`) adapting cleanly to
        //    BOTH full-size (`834×866`) and compact (`660×640` / `680×620` / `700×620` / `834×400`) themes!
        let (cols, item_w, item_h) = compute_folder_grid_metrics(canvas_w, max_canvas_h);
        let max_grid_h = (max_canvas_h - 72.0).clamp(180.0, 720.0);

        for gv_name in ["LevelOneGridView", "LevelTwoGridView"] {
            let Some(gv) = find_descendant_by_name(modal_h, gv_name, nodes) else {
                continue;
            };
            self.set_fe_stretch_top(diag, gv, f64::NAN, max_grid_h, None);

            // Unlock `ScrollViewer` vertical scroll with clean auto-hidden scrollbar.
            if let Some(sv_h) = find_direct_gridview_part(gv, "ScrollViewer", nodes)
                && let Some(sv) = query_scroll_viewer(diag, sv_h)
            {
                self.capture_scroll_baseline(sv_h, &sv);
                // SAFETY: Enables smooth vertical wheel scroll (`1`) and auto-hidden scrollbar (`1`).
                unsafe {
                    let _ = (sv.vtbl().put_HorizontalScrollMode)(sv.as_raw(), 0);
                    let _ = (sv.vtbl().put_VerticalScrollMode)(sv.as_raw(), 1);
                    let _ = (sv.vtbl().put_VerticalScrollBarVisibility)(sv.as_raw(), 1);
                }
            }

            // Clear hardcoded `ItemsPresenter.Height = 756` -> `Auto (NaN)`!
            if let Some(ip_h) = find_direct_gridview_part(gv, "ItemsPresenter", nodes)
                && let Some(fe) = query_fe(diag, ip_h)
            {
                self.capture_fe_baseline(ip_h, &fe);
                // SAFETY: Unlocks `ItemsPresenter` height from Windows' fixed 3-page `756px` lock.
                unsafe {
                    let _ = (fe.vtbl().put_Height)(fe.as_raw(), f64::NAN);
                }
            }

            // Directly configure `IItemsWrapGrid` (`MaximumRowsOrColumns`, `ItemWidth`, `ItemHeight`)!
            if let Some(iwg_h) = find_direct_gridview_part(gv, "ItemsWrapGrid", nodes) {
                self.configure_items_wrap_grid(diag, iwg_h, cols, item_w, item_h);
                // Refine every materialized top-level `GridViewItem` inside this `ItemsWrapGrid`.
                self.style_grid_view_items(diag, iwg_h, item_w, item_h, nodes);
            }
        }

        true
    }

    /// Fast re-enforcement called on subsequent layout ticks / virtualized item mounts while open:
    /// guarantees `StartMenu.dll` never resets `MaximumRowsOrColumns` back to 4 and cleans any
    /// newly materialized `GridViewItem`s (icon sizing + hiding `System`/`New` tags).
    pub fn enforce_while_open(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        modal_h: InstanceHandle,
        canvas_w: f64,
        max_canvas_h: f64,
        nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) {
        let (cols, item_w, item_h) = compute_folder_grid_metrics(canvas_w, max_canvas_h);
        let max_grid_h = (max_canvas_h - 72.0).clamp(180.0, 720.0);
        if let Some(gvc_h) = find_descendant_by_name(modal_h, "GridViewContainer", nodes) {
            self.set_fe_stretch_top(
                diag,
                gvc_h,
                f64::NAN,
                max_canvas_h,
                Some(WinRtThickness::default()),
            );
        }
        if let Some(pips) = find_descendant_by_name(modal_h, "PipsPager", nodes) {
            self.hide_element(diag, pips);
        }
        for gv_name in ["LevelOneGridView", "LevelTwoGridView"] {
            let Some(gv) = find_descendant_by_name(modal_h, gv_name, nodes) else {
                continue;
            };
            self.set_fe_stretch_top(diag, gv, f64::NAN, max_grid_h, None);
            if let Some(ip_h) = find_direct_gridview_part(gv, "ItemsPresenter", nodes)
                && let Some(fe) = query_fe(diag, ip_h)
            {
                self.capture_fe_baseline(ip_h, &fe);
                // SAFETY: Ensures `ItemsPresenter.Height` stays Auto (`NaN`) when switching categories.
                let _ = unsafe { (fe.vtbl().put_Height)(fe.as_raw(), f64::NAN) };
            }
            if let Some(iwg_h) = find_direct_gridview_part(gv, "ItemsWrapGrid", nodes) {
                self.configure_items_wrap_grid(diag, iwg_h, cols, item_w, item_h);
                self.style_grid_view_items(diag, iwg_h, item_w, item_h, nodes);
            }
        }
    }

    /// Restores EVERY mutated open-folder canvas property back to its exact first-touch baseline.
    pub fn restore_all(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        _vts: &ComPtr<IVisualTreeService3Vtbl>,
    ) {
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

        for (_, saved) in self.wrap_grids.drain() {
            if let Some(iwg) = query_items_wrap_grid(diag, saved.handle) {
                // SAFETY: Restores original `MaximumRowsOrColumns`, `ItemWidth`, `ItemHeight`.
                unsafe {
                    let _ = (iwg.vtbl().put_MaximumRowsOrColumns)(iwg.as_raw(), saved.orig_max_rc);
                    let _ = (iwg.vtbl().put_ItemWidth)(iwg.as_raw(), saved.orig_item_w);
                    let _ = (iwg.vtbl().put_ItemHeight)(iwg.as_raw(), saved.orig_item_h);
                }
            }
        }

        for (h, saved) in self.scroll_viewers.drain() {
            if let Some(sv) = query_scroll_viewer(diag, h) {
                // SAFETY: Restores original `ScrollViewer` modes & scrollbar visibility.
                unsafe {
                    let _ = (sv.vtbl().put_HorizontalScrollMode)(sv.as_raw(), saved.orig_h_mode);
                    let _ = (sv.vtbl().put_VerticalScrollMode)(sv.as_raw(), saved.orig_v_mode);
                    let _ = (sv.vtbl().put_VerticalScrollBarVisibility)(sv.as_raw(), saved.orig_v_bar);
                }
            }
        }

        for (_, saved) in self.grid_paddings.drain() {
            if let Some(g2) = query_grid2(diag, saved.handle) {
                // SAFETY: Restores original `Grid.Padding` thickness.
                let _ = unsafe { (g2.vtbl().put_Padding)(g2.as_raw(), saved.orig) };
            }
        }

        for (_, saved) in self.font_sizes.drain() {
            if let Some(tb) = query_text_block(diag, saved.handle) {
                // SAFETY: Restores original `TextBlock.FontSize`.
                let _ = unsafe { (tb.vtbl().put_FontSize)(tb.as_raw(), saved.orig) };
            }
        }

        for (_, saved) in self.visibilities.drain() {
            if let Some(ui) = query_ui(diag, saved.handle) {
                // SAFETY: Restores original `UIElement.Visibility`.
                let _ = unsafe { (ui.vtbl().put_Visibility)(ui.as_raw(), saved.orig) };
            }
        }

        for (h, s) in self.fe_states.drain() {
            if let Some(fe) = query_fe(diag, h) {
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
    }

    fn capture_fe_baseline(&mut self, handle: InstanceHandle, fe: &ComPtr<IFrameworkElementVtbl>) {
        if self.fe_states.contains_key(&handle) {
            return;
        }
        let mut s = SavedFeState {
            orig_w: f64::NAN,
            orig_h: f64::NAN,
            orig_mw: f64::INFINITY,
            orig_mh: f64::INFINITY,
            orig_ha: 3,
            orig_va: 3,
            orig_margin: WinRtThickness::default(),
        };
        // SAFETY: Reads exact native `FrameworkElement` layout properties on XAML UI thread.
        unsafe {
            let _ = (fe.vtbl().get_Width)(fe.as_raw(), &raw mut s.orig_w);
            let _ = (fe.vtbl().get_Height)(fe.as_raw(), &raw mut s.orig_h);
            let _ = (fe.vtbl().get_MaxWidth)(fe.as_raw(), &raw mut s.orig_mw);
            let _ = (fe.vtbl().get_MaxHeight)(fe.as_raw(), &raw mut s.orig_mh);
            let _ = (fe.vtbl().get_HorizontalAlignment)(fe.as_raw(), &raw mut s.orig_ha);
            let _ = (fe.vtbl().get_VerticalAlignment)(fe.as_raw(), &raw mut s.orig_va);
            let _ = (fe.vtbl().get_Margin)(fe.as_raw(), &raw mut s.orig_margin);
        }
        self.fe_states.insert(handle, s);
    }

    fn capture_scroll_baseline(&mut self, handle: InstanceHandle, sv: &ComPtr<IScrollViewerVtbl>) {
        if self.scroll_viewers.contains_key(&handle) {
            return;
        }
        let mut s = SavedScrollViewer {
            orig_h_mode: 0,
            orig_v_mode: 1,
            orig_v_bar: 1,
        };
        // SAFETY: Reads exact native `IScrollViewer` modes before overriding.
        unsafe {
            let _ = (sv.vtbl().get_HorizontalScrollMode)(sv.as_raw(), &raw mut s.orig_h_mode);
            let _ = (sv.vtbl().get_VerticalScrollMode)(sv.as_raw(), &raw mut s.orig_v_mode);
            let _ = (sv.vtbl().get_VerticalScrollBarVisibility)(sv.as_raw(), &raw mut s.orig_v_bar);
        }
        self.scroll_viewers.insert(handle, s);
    }

    fn set_fe_stretch_top(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        handle: InstanceHandle,
        height: f64,
        max_height: f64,
        margin: Option<WinRtThickness>,
    ) {
        let Some(fe) = query_fe(diag, handle) else {
            return;
        };
        self.capture_fe_baseline(handle, &fe);
        // SAFETY: Sets `FrameworkElement` layout properties on XAML UI thread.
        unsafe {
            let _ = (fe.vtbl().put_HorizontalAlignment)(fe.as_raw(), 3);
            let _ = (fe.vtbl().put_VerticalAlignment)(fe.as_raw(), 0);
            let _ = (fe.vtbl().put_Width)(fe.as_raw(), f64::NAN);
            let _ = (fe.vtbl().put_Height)(fe.as_raw(), height);
            let _ = (fe.vtbl().put_MaxWidth)(fe.as_raw(), f64::INFINITY);
            let _ = (fe.vtbl().put_MaxHeight)(fe.as_raw(), max_height);
            if let Some(m) = margin {
                let _ = (fe.vtbl().put_Margin)(fe.as_raw(), m);
            }
        }
    }

    fn configure_items_wrap_grid(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        iwg_h: InstanceHandle,
        cols: i32,
        item_w: f64,
        item_h: f64,
    ) {
        let Some(iwg) = query_items_wrap_grid(diag, iwg_h) else {
            return;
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
        self.wrap_grids.entry(iwg_h).or_insert(SavedItemsWrapGrid {
            handle: iwg_h,
            orig_max_rc: cur_rc,
            orig_item_w: cur_iw,
            orig_item_h: cur_ih,
        });
        // Skip redundant writes when already configured identically.
        if cur_rc == cols && (cur_iw - item_w).abs() < 0.5 && (cur_ih - item_h).abs() < 0.5 {
            return;
        }
        // SAFETY: Applies symmetric full-width columns & cell dimensions via `IItemsWrapGrid`.
        unsafe {
            let _ = (iwg.vtbl().put_MaximumRowsOrColumns)(iwg.as_raw(), cols);
            let _ = (iwg.vtbl().put_ItemWidth)(iwg.as_raw(), item_w);
            let _ = (iwg.vtbl().put_ItemHeight)(iwg.as_raw(), item_h);
        }
    }

    fn style_grid_view_items(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        iwg_h: InstanceHandle,
        item_w: f64,
        item_h: f64,
        nodes: &HashMap<InstanceHandle, VisualNodeDto>,
    ) {
        let tile_w = (item_w - 8.0).clamp(96.0, 122.0);
        let tile_h = (item_h - 4.0).clamp(88.0, 98.0);

        for gvi in nodes
            .values()
            .filter(|n| n.parent == iwg_h && n.type_name.ends_with("GridViewItem"))
        {
            // Find inner tile `Grid` (child of `ContentPresenter` inside this `GridViewItem`).
            let Some(cp) = nodes.values().find(|n| {
                n.type_name.ends_with("ContentPresenter") && has_ancestor(n.handle, gvi.handle, nodes)
            }) else {
                continue;
            };
            let Some(tile_grid) = nodes
                .values()
                .find(|n| n.parent == cp.handle && n.child_index == 0 && n.type_name.ends_with("Grid"))
            else {
                continue;
            };

            // Center `ContentPresenter` horizontally inside the expanded `item_w` cell.
            if let Some(cp_fe) = query_fe(diag, cp.handle) {
                self.capture_fe_baseline(cp.handle, &cp_fe);
                // SAFETY: Centers each tile cleanly inside its wider symmetric column cell.
                let _ = unsafe { (cp_fe.vtbl().put_HorizontalAlignment)(cp_fe.as_raw(), 1) };
            }

            // Expand inner tile `Grid` (`96x84` -> `tile_w x tile_h`) with clean vertical breathing room.
            self.unlock_grid_rows(diag, tile_grid.handle, 0);
            if let Some(tg_fe) = query_fe(diag, tile_grid.handle) {
                self.capture_fe_baseline(tile_grid.handle, &tg_fe);
                // SAFETY: Applies balanced full-width tile dimensions on XAML UI thread.
                unsafe {
                    let _ = (tg_fe.vtbl().put_Width)(tg_fe.as_raw(), tile_w);
                    let _ = (tg_fe.vtbl().put_Height)(tg_fe.as_raw(), tile_h);
                    let _ = (tg_fe.vtbl().put_HorizontalAlignment)(tg_fe.as_raw(), 1);
                }
                self.set_grid_padding(
                    diag,
                    tile_grid.handle,
                    WinRtThickness {
                        left: 6.0,
                        top: 10.0,
                        right: 6.0,
                        bottom: 6.0,
                    },
                );
            }

            // Upgrade `LogoContainer` & its inner `Image` from cramped `32x32` -> crisp `40x40`!
            if let Some(logo) = nodes
                .values()
                .find(|n| n.parent == tile_grid.handle && n.name == "LogoContainer")
            {
                if let Some(lfe) = query_fe(diag, logo.handle) {
                    self.capture_fe_baseline(logo.handle, &lfe);
                    // SAFETY: Scales `LogoContainer` cleanly to `40x40` DIPs on XAML UI thread.
                    unsafe {
                        let _ = (lfe.vtbl().put_Width)(lfe.as_raw(), 40.0);
                        let _ = (lfe.vtbl().put_Height)(lfe.as_raw(), 40.0);
                    }
                }
                if let Some(img) = nodes.values().find(|n| {
                    n.type_name.ends_with("Image") && has_ancestor(n.handle, logo.handle, nodes)
                }) && let Some(ife) = query_fe(diag, img.handle)
                {
                    self.capture_fe_baseline(img.handle, &ife);
                    // SAFETY: Ensures `Image#AllAppsTileLogo` scales cleanly to `40x40` DIPs.
                    unsafe {
                        let _ = (ife.vtbl().put_Width)(ife.as_raw(), 40.0);
                        let _ = (ife.vtbl().put_Height)(ife.as_raw(), 40.0);
                    }
                }
            }

            // Give the main app title `TextBlock` (`child_index == 1`) crisp breathing room below the 40px icon.
            if let Some(title) = nodes.values().find(|n| {
                n.parent == tile_grid.handle && n.child_index == 1 && n.type_name.ends_with("TextBlock")
            }) && let Some(tfe) = query_fe(diag, title.handle)
            {
                self.capture_fe_baseline(title.handle, &tfe);
                // SAFETY: Adds clean `7px` gap between icon and app label.
                let _ = unsafe {
                    (tfe.vtbl().put_Margin)(
                        tfe.as_raw(),
                        WinRtThickness {
                            left: 4.0,
                            top: 7.0,
                            right: 4.0,
                            bottom: 0.0,
                        },
                    )
                };
            }

            // Collapse repetitive `System` / `New` subtitle `TextBlock` (`child_index == 3`, Row 2)!
            if let Some(sub) = nodes.values().find(|n| {
                n.parent == tile_grid.handle && n.child_index == 3 && n.type_name.ends_with("TextBlock")
            }) {
                self.hide_element(diag, sub.handle);
            }

            self.styled_items.insert(gvi.handle);
        }
    }

    fn unlock_grid_rows(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        grid_h: InstanceHandle,
        start_row: u32,
    ) {
        if !self.unlocked_grids.insert(grid_h) {
            return;
        }
        let Some(grid) = query_grid(diag, grid_h) else {
            return;
        };
        let mut raw_vec: *mut c_void = std::ptr::null_mut();
        // SAFETY: Calls `IGrid::get_RowDefinitions` (slot 6) on XAML UI thread.
        if !unsafe { (grid.vtbl().get_RowDefinitions)(grid.as_raw(), &raw mut raw_vec) }.is_ok()
            || raw_vec.is_null()
        {
            return;
        }
        // SAFETY: Adopts `IVector<RowDefinition>*`.
        let Some(vec_ptr) = (unsafe { ComPtr::<IVectorComPtrVtbl>::from_raw(raw_vec) }) else {
            return;
        };
        let mut count = 0u32;
        // SAFETY: Calls `IVector::get_Size` (slot 7).
        if !unsafe { (vec_ptr.vtbl().get_Size)(vec_ptr.as_raw(), &raw mut count) }.is_ok() {
            return;
        }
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
            let Ok(rd) = (unsafe { query_interface::<IRowDefinitionVtbl>(row_unk.as_raw(), &IID_IROWDEFINITION) }) else {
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
                }
            }
            if unsafe { (rd.vtbl().get_MaxHeight)(rd.as_raw(), &raw mut mh) }.is_ok()
                && mh.is_finite()
                && mh < 10_000.0
            {
                // SAFETY: Unlocks finite `RowDefinition.MaxHeight` (`252px`) to `Infinity`.
                if unsafe { (rd.vtbl().put_MaxHeight)(rd.as_raw(), f64::INFINITY) }.is_ok() {
                    saved_mh = Some(mh);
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
    }

    fn collapse_trailing_grid_columns(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        grid_h: InstanceHandle,
        start_col: u32,
    ) {
        let Some(grid) = query_grid(diag, grid_h) else {
            return;
        };
        let mut raw_vec: *mut c_void = std::ptr::null_mut();
        // SAFETY: Calls `IGrid::get_ColumnDefinitions` (slot 7) on XAML UI thread.
        if !unsafe { (grid.vtbl().get_ColumnDefinitions)(grid.as_raw(), &raw mut raw_vec) }.is_ok()
            || raw_vec.is_null()
        {
            return;
        }
        // SAFETY: Adopts `IVector<ColumnDefinition>*`.
        let Some(vec_ptr) = (unsafe { ComPtr::<IVectorComPtrVtbl>::from_raw(raw_vec) }) else {
            return;
        };
        let mut count = 0u32;
        // SAFETY: Calls `IVector::get_Size` (slot 7).
        if !unsafe { (vec_ptr.vtbl().get_Size)(vec_ptr.as_raw(), &raw mut count) }.is_ok() {
            return;
        }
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
            let Ok(cd) = (unsafe { query_interface::<IColumnDefinitionVtbl>(col_unk.as_raw(), &IID_ICOLUMNDEFINITION) }) else {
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
                }
            }
        }
    }

    fn set_grid_padding(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        grid_h: InstanceHandle,
        padding: WinRtThickness,
    ) {
        let Some(g2) = query_grid2(diag, grid_h) else {
            return;
        };
        if let Entry::Vacant(e) = self.grid_paddings.entry(grid_h) {
            let mut orig = WinRtThickness::default();
            // SAFETY: Reads original `Grid.Padding` (slot 12) before mutating.
            if unsafe { (g2.vtbl().get_Padding)(g2.as_raw(), &raw mut orig) }.is_ok() {
                e.insert(SavedGridPadding { handle: grid_h, orig });
            }
        }
        // SAFETY: Applies `Grid.Padding` (slot 13) on XAML UI thread.
        let _ = unsafe { (g2.vtbl().put_Padding)(g2.as_raw(), padding) };
    }

    fn set_text_font_size(
        &mut self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        tb_h: InstanceHandle,
        size: f64,
    ) {
        let Some(tb) = query_text_block(diag, tb_h) else {
            return;
        };
        if let Entry::Vacant(e) = self.font_sizes.entry(tb_h) {
            let mut orig = 20.0f64;
            // SAFETY: Reads original `TextBlock.FontSize` (slot 6).
            if unsafe { (tb.vtbl().get_FontSize)(tb.as_raw(), &raw mut orig) }.is_ok() {
                e.insert(SavedFontSize { handle: tb_h, orig });
            }
        }
        // SAFETY: Applies refined folder heading `FontSize` (slot 7).
        let _ = unsafe { (tb.vtbl().put_FontSize)(tb.as_raw(), size) };
    }

    fn hide_element(&mut self, diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) {
        let Some(ui) = query_ui(diag, handle) else {
            return;
        };
        if let Entry::Vacant(e) = self.visibilities.entry(handle) {
            let mut orig = 0i32;
            // SAFETY: Reads original `UIElement.Visibility` (slot 21).
            if unsafe { (ui.vtbl().get_Visibility)(ui.as_raw(), &raw mut orig) }.is_ok() {
                e.insert(SavedVisibility { handle, orig });
            }
        }
        // SAFETY: Collapses `PipsPager` or `System`/`New` subtitle badge (`1 = Collapsed`).
        let _ = unsafe { (ui.vtbl().put_Visibility)(ui.as_raw(), 1) };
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

fn query_grid(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) -> Option<ComPtr<IGridVtbl>> {
    let insp = pin_inspectable_handle(diag, handle)?;
    // SAFETY: Standard COM `QueryInterface` for `IGrid`.
    unsafe { query_interface::<IGridVtbl>(insp.as_raw(), &IID_IGRID) }.ok()
}

fn query_grid2(diag: &ComPtr<IXamlDiagnosticsVtbl>, handle: InstanceHandle) -> Option<ComPtr<IGrid2Vtbl>> {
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

fn find_direct_gridview_part(
    gv_h: InstanceHandle,
    type_suffix: &str,
    nodes: &HashMap<InstanceHandle, VisualNodeDto>,
) -> Option<InstanceHandle> {
    nodes
        .values()
        .find(|n| {
            if !n.type_name.ends_with(type_suffix) {
                return false;
            }
            let mut cur = n.parent;
            for _ in 0..16 {
                if cur == gv_h {
                    return true;
                }
                let Some(p) = nodes.get(&cur) else {
                    return false;
                };
                // Reject nested mini-folder previews inside items or `PipsPager`.
                if p.type_name.ends_with("GridViewItem")
                    || p.type_name.ends_with("ListViewItem")
                    || p.name == "PipsPager"
                {
                    return false;
                }
                if p.parent == 0 {
                    return false;
                }
                cur = p.parent;
            }
            false
        })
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
}
