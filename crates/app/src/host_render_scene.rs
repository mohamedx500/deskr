//! Per-box geometry sync, lazy icon resolution, scene construction, and DComp submit.
#![cfg(windows)]

#[path = "host_render_views.rs"]
mod views;

use std::collections::BTreeMap;

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopBox, DesktopDocument, ItemRef, MonitorDescriptor, RectDip,
    RectI32, TitleVisibility, dip_to_px,
};
use deskr_features::box_anim::BoxAnimSnapshot;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BOX_HEADER_HEIGHT_DIP, BoxBackdropView, DesignTokens, LayoutDirection, RendererBackend,
    box_content_rect_for_header, build_box_scene_styled, effective_header_height,
};

use crate::host_adapter::sync_focus_and_dnd;
use crate::host_dnd::HostDndCoordinator;
use crate::host_render::HostRenderState;
use views::{build_item_views, build_scene_input, build_tab_pills};

struct BoxFrameCtx<'a> {
    dbox: &'a DesktopBox,
    pl: Option<&'a BoxPlacement>,
    dpi: u32,
    sid: u64,
    snap: BoxAnimSnapshot,
    config: &'a Config,
    tokens: &'a DesignTokens,
    dir: LayoutDirection,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_box_entry(
    st: &mut HostRenderState,
    manager: &WindowsDesktopManager,
    renderer: &mut D2dRenderer,
    dnd: &HostDndCoordinator,
    dbox: &DesktopBox,
    doc: &DesktopDocument,
    surface_ids: &BTreeMap<BoxId, u64>,
    placements: &BTreeMap<BoxId, BoxPlacement>,
    monitors: &[MonitorDescriptor],
    fallback_mon: Option<&MonitorDescriptor>,
    config: &Config,
    boxes_visible: bool,
    tokens: &DesignTokens,
    dir: LayoutDirection,
) -> bool {
    let Some(&sid) = surface_ids.get(&dbox.id) else {
        return false;
    };
    let Some(snap) = st.anim.snapshot(dbox.id) else {
        return false;
    };
    let pl = placements.get(&dbox.id);
    let mon = pl
        .and_then(|p| monitors.iter().find(|m| m.stable_id == p.monitor_id))
        .or(fallback_mon);
    let dpi = mon.map_or(96, |m| m.dpi.max(96));
    let box_px = update_window_geometry(
        st,
        manager,
        renderer,
        dbox.id,
        mon,
        dpi,
        sid,
        snap,
        boxes_visible && pl.is_none_or(|p| p.visible),
        tokens.high_contrast,
    );
    let fctx = BoxFrameCtx {
        dbox,
        pl,
        dpi,
        sid,
        snap,
        config,
        tokens,
        dir,
    };
    build_and_submit_box_scene(st, manager, renderer, dnd, doc, fctx, box_px, boxes_visible)
}

#[allow(clippy::too_many_arguments)]
fn resolve_box_backdrop(
    st: &mut HostRenderState,
    renderer: &mut D2dRenderer,
    box_px: RectI32,
    dpi: u32,
    snap: BoxAnimSnapshot,
    config: &Config,
    boxes_visible: bool,
    tokens: &DesignTokens,
) -> Option<BoxBackdropView> {
    let should_render_glass = boxes_visible
        && config.appearance.frosted_glass_enabled
        && tokens.allow_transparency
        && !tokens.high_contrast
        && snap.backdrop_opacity < 0.99;
    if !should_render_glass {
        return None;
    }
    let visible_ratio = (snap.animated_height / snap.expanded_height.max(1.0)).clamp(0.02, 1.0);
    st.preblur_cache.resolve_box_backdrop(
        &st.wallpaper_query,
        &st.preblur_codec,
        renderer,
        box_px,
        visible_ratio,
        dpi,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn update_window_geometry(
    st: &mut HostRenderState,
    manager: &WindowsDesktopManager,
    renderer: &mut D2dRenderer,
    box_id: BoxId,
    mon: Option<&MonitorDescriptor>,
    dpi: u32,
    sid: u64,
    snap: BoxAnimSnapshot,
    target_visible: bool,
    high_contrast: bool,
) -> RectI32 {
    let origin_x = mon.map_or(0, |m| m.work_area_px.x);
    let origin_y = mon.map_or(0, |m| m.work_area_px.y);
    let (px_x, px_y) = if crate::host_adapter::is_headless_test_desktop() {
        (-32_000, -32_000)
    } else {
        (
            origin_x + dip_to_px(snap.x, dpi),
            origin_y + dip_to_px(snap.y, dpi),
        )
    };
    let px_w = dip_to_px(snap.width, dpi).max(160);
    let px_h = dip_to_px(snap.expanded_height, dpi).max(36);
    let prev = st.last_px_rects.get(&box_id).copied();
    if prev != Some((px_x, px_y, px_w, px_h, dpi)) {
        let size_or_dpi_changed =
            prev.is_none_or(|(_, _, ow, oh, odpi)| ow != px_w || oh != px_h || odpi != dpi);
        if size_or_dpi_changed {
            let _ = manager.reposition_px(box_id, px_x, px_y, px_w, px_h);
            let _ = renderer.resize_surface(sid, px_w as u32, px_h as u32, dpi as f32);
        } else {
            let _ = manager.move_origin_px(box_id, px_x, px_y);
        }
        st.last_px_rects
            .insert(box_id, (px_x, px_y, px_w, px_h, dpi));
    }
    let vis_op = if high_contrast {
        snap.open_opacity
    } else {
        snap.visual_opacity
    };
    let _ = renderer.set_surface_opacity(sid, vis_op);
    if let Some(win) = manager.get(box_id) {
        let vis_h = (snap.animated_height + 0.5 < snap.expanded_height)
            .then(|| dip_to_px(snap.animated_height, dpi));
        win.set_animated_hit_height_px(vis_h);
        let show_now = vis_op > 0.02 || target_visible;
        if win.set_visible(show_now) && show_now {
            st.visibility_restack_needed = true;
        }
    }
    RectI32 {
        x: px_x,
        y: px_y,
        width: px_w,
        height: px_h,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_and_submit_box_scene(
    st: &mut HostRenderState,
    manager: &WindowsDesktopManager,
    renderer: &mut D2dRenderer,
    dnd: &HostDndCoordinator,
    doc: &DesktopDocument,
    fctx: BoxFrameCtx<'_>,
    box_px: RectI32,
    boxes_visible: bool,
) -> bool {
    let backdrop = resolve_box_backdrop(
        st,
        renderer,
        box_px,
        fctx.dpi,
        fctx.snap,
        fctx.config,
        boxes_visible,
        fctx.tokens,
    );
    let Some(tab) = fctx
        .dbox
        .tabs
        .iter()
        .find(|t| t.id == fctx.dbox.active_tab)
        .or_else(|| fctx.dbox.tabs.first())
    else {
        return false;
    };
    let inter = st.interactions.entry(fctx.dbox.id).or_default();
    inter
        .filter
        .filter_tab_into(tab, &doc.state().items, &mut st.filter_buf);
    let item_refs: Vec<&ItemRef> = st
        .filter_buf
        .iter()
        .filter_map(|id| doc.state().items.get(id))
        .collect();
    let content_rect = compute_box_content_rect(
        fctx.dbox,
        fctx.pl,
        fctx.snap,
        fctx.tokens,
        fctx.dir,
        !inter.filter.query().is_empty() || inter.filter_focused,
    );
    let max_scroll = deskr_core::compute_max_scroll_dip(content_rect, item_refs.len(), &tab.view);
    inter.scroll_offset_dip = inter.scroll_offset_dip.clamp(0.0, max_scroll);
    let bitmaps = st.icons.resolve_visible_icons(
        content_rect,
        &item_refs,
        &tab.view,
        inter.scroll_offset_dip,
        fctx.dpi as f32,
        renderer,
    );
    submit_scene_for_tab(
        st, manager, renderer, dnd, tab, &item_refs, &bitmaps, fctx, backdrop,
    )
}

fn compute_box_content_rect(
    dbox: &DesktopBox,
    pl: Option<&BoxPlacement>,
    snap: BoxAnimSnapshot,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    filter_active: bool,
) -> RectDip {
    let header_h = if dbox.title_visibility == TitleVisibility::InTabMode {
        BOX_HEADER_HEIGHT_DIP
    } else {
        effective_header_height(
            dbox.title_font_size_dip
                .unwrap_or(tokens.title_font_size_dip),
            tokens.text_scale,
        )
    };
    let ui_rect = box_content_rect_for_header(
        snap.width.max(160.0),
        snap.animated_height.clamp(header_h, snap.expanded_height),
        dbox.title_visibility,
        snap.pointer_inside,
        pl.is_some_and(|p| p.rolled_up) || snap.is_rolled_up,
        dbox.tabs.len(),
        filter_active,
        dir,
        header_h,
    );
    RectDip::new(ui_rect.x, ui_rect.y, ui_rect.width, ui_rect.height)
}

#[allow(clippy::too_many_arguments)]
fn submit_scene_for_tab(
    st: &mut HostRenderState,
    manager: &WindowsDesktopManager,
    renderer: &mut D2dRenderer,
    dnd: &HostDndCoordinator,
    tab: &deskr_core::DesktopTab,
    item_refs: &[&ItemRef],
    bitmaps: &[Option<deskr_ui_kit::BitmapId>],
    fctx: BoxFrameCtx<'_>,
    backdrop: Option<BoxBackdropView>,
) -> bool {
    let (drag_over_box, drop_tile) = {
        let ds = dnd.shared.borrow();
        (
            ds.active_hover_box == Some(fctx.dbox.id),
            ds.active_hover_tile,
        )
    };
    let inter = st.interactions.entry(fctx.dbox.id).or_default();
    let is_dragging = inter.is_dragging_box();
    let tab_rename_buf = inter
        .tab_rename
        .as_ref()
        .map(|r| (r.tab_id, format!("{}|", r.buffer)));
    let tab_renaming = tab_rename_buf
        .as_ref()
        .is_some_and(|(tid, _)| *tid == tab.id);
    let pills = build_tab_pills(fctx.dbox, tab_rename_buf.as_ref());
    let item_views = build_item_views(item_refs, bitmaps, inter, &st.anim, fctx.dbox.id, drop_tile);
    let scene = st.scenes.entry(fctx.dbox.id).or_default();
    let input = build_scene_input(
        &fctx,
        tab,
        inter,
        &pills,
        &item_views,
        &st.catalog,
        backdrop,
        tab_renaming,
        drag_over_box,
    );
    let icon_st = &fctx.config.themes.personalization.desktop_icon_style;
    let hit_map = build_box_scene_styled(
        &input,
        icon_st,
        fctx.tokens,
        fctx.dir,
        &st.catalog.locale,
        scene,
    );
    if !is_dragging {
        sync_focus_and_dnd(manager, dnd, fctx.dbox, tab, fctx.dpi, item_refs, &hit_map);
    }
    st.hit_maps.insert(fctx.dbox.id, hit_map);
    renderer.render_frame_deferred(fctx.sid, scene).is_ok()
}
