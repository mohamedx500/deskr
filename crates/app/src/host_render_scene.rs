//! Per-box geometry sync, lazy icon resolution, scene construction, and DComp submit.
#![cfg(windows)]

use std::collections::BTreeMap;

use deskr_core::{
    BoxId, BoxPlacement, DesktopBox, DesktopDocument, ItemAvailability, ItemId, ItemKind, ItemRef,
    MonitorDescriptor, RectDip, dip_to_px,
};
use deskr_features::box_anim::{BoxAnimRegistry, BoxAnimSnapshot};
use deskr_features::box_interaction::BoxInteractionState;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BOX_HEADER_HEIGHT_DIP, BoxItemView, BoxSceneInput, BoxTabPillView, DesignTokens,
    LayoutDirection, RendererBackend, box_content_rect, build_box_scene,
};

use crate::host_adapter::sync_focus_and_dnd;
use crate::host_dnd::HostDndCoordinator;
use crate::host_render::HostRenderState;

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
    update_window_geometry(
        st,
        manager,
        renderer,
        dbox.id,
        mon,
        dpi,
        sid,
        snap,
        tokens.high_contrast,
    );
    build_and_submit_box_scene(
        st, manager, renderer, dnd, dbox, doc, pl, dpi, sid, snap, tokens, dir,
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
    high_contrast: bool,
) {
    let origin_x = mon.map_or(0, |m| m.work_area_px.x);
    let origin_y = mon.map_or(0, |m| m.work_area_px.y);
    let px_x = origin_x + dip_to_px(snap.x, dpi);
    let px_y = origin_y + dip_to_px(snap.y, dpi);
    let px_w = dip_to_px(snap.width, dpi).max(160);
    let px_h = dip_to_px(snap.expanded_height, dpi).max(36);
    let prev = st.last_px_rects.get(&box_id).copied();
    if prev != Some((px_x, px_y, px_w, px_h, dpi)) {
        let _ = manager.reposition_px(box_id, px_x, px_y, px_w, px_h);
        if prev.is_none_or(|(_, _, ow, oh, odpi)| ow != px_w || oh != px_h || odpi != dpi) {
            let _ = renderer.resize_surface(sid, px_w as u32, px_h as u32, dpi as f32);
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
        win.set_visible(vis_op > 0.02);
    }
}

#[allow(clippy::too_many_arguments)]
fn build_and_submit_box_scene(
    st: &mut HostRenderState,
    manager: &WindowsDesktopManager,
    renderer: &mut D2dRenderer,
    dnd: &HostDndCoordinator,
    dbox: &DesktopBox,
    doc: &DesktopDocument,
    pl: Option<&BoxPlacement>,
    dpi: u32,
    sid: u64,
    snap: BoxAnimSnapshot,
    tokens: &DesignTokens,
    dir: LayoutDirection,
) -> bool {
    let Some(tab) = dbox
        .tabs
        .iter()
        .find(|t| t.id == dbox.active_tab)
        .or_else(|| dbox.tabs.first())
    else {
        return false;
    };
    let inter = st.interactions.entry(dbox.id).or_default();
    inter
        .filter
        .filter_tab_into(tab, &doc.state().items, &mut st.filter_buf);
    let item_refs: Vec<&ItemRef> = st
        .filter_buf
        .iter()
        .filter_map(|id| doc.state().items.get(id))
        .collect();
    let ui_rect = box_content_rect(
        snap.width.max(160.0),
        snap.animated_height
            .clamp(BOX_HEADER_HEIGHT_DIP, snap.expanded_height),
        dbox.title_visibility,
        snap.pointer_inside,
        pl.is_some_and(|p| p.rolled_up),
        dbox.tabs.len(),
        !inter.filter.query().is_empty() || inter.filter_focused,
        dir,
    );
    let content_rect = RectDip::new(ui_rect.x, ui_rect.y, ui_rect.width, ui_rect.height);
    let bitmaps = st.icons.resolve_visible_icons(
        content_rect,
        &item_refs,
        &tab.view,
        inter.scroll_offset_dip,
        dpi as f32,
        renderer,
    );
    submit_scene_for_tab(
        st, manager, renderer, dnd, dbox, tab, &item_refs, &bitmaps, pl, dpi, sid, snap, tokens,
        dir,
    )
}

#[allow(clippy::too_many_arguments)]
fn submit_scene_for_tab(
    st: &mut HostRenderState,
    manager: &WindowsDesktopManager,
    renderer: &mut D2dRenderer,
    dnd: &HostDndCoordinator,
    dbox: &DesktopBox,
    tab: &deskr_core::DesktopTab,
    item_refs: &[&ItemRef],
    bitmaps: &[Option<deskr_ui_kit::BitmapId>],
    pl: Option<&BoxPlacement>,
    dpi: u32,
    sid: u64,
    snap: BoxAnimSnapshot,
    tokens: &DesignTokens,
    dir: LayoutDirection,
) -> bool {
    let (drag_over_box, drop_tile) = {
        let ds = dnd.shared.borrow();
        (ds.active_hover_box == Some(dbox.id), ds.active_hover_tile)
    };
    let inter = st.interactions.entry(dbox.id).or_default();
    let pills: Vec<BoxTabPillView<'_>> = dbox
        .tabs
        .iter()
        .map(|t| BoxTabPillView {
            id: t.id,
            label: &t.name,
        })
        .collect();
    let item_views = build_item_views(item_refs, bitmaps, inter, &st.anim, dbox.id, drop_tile);
    let scene = st.scenes.entry(dbox.id).or_default();
    let input = BoxSceneInput {
        box_id: dbox.id,
        title: &dbox.title,
        width: snap.width,
        height: snap.expanded_height,
        animated_height: snap.animated_height,
        surface_opacity: snap.backdrop_opacity,
        rolled_up: pl.is_some_and(|p| p.rolled_up),
        frozen: pl.is_some_and(|p| p.frozen),
        title_visibility: dbox.title_visibility,
        pointer_inside: snap.pointer_inside,
        tabs: &pills,
        active_tab: tab.id,
        tab_switch_progress: snap.tab_switch_progress,
        items: &item_views,
        view: &tab.view,
        scroll_offset_dip: inter.scroll_offset_dip,
        filter_text: inter.filter.query(),
        filter_focused: inter.filter_focused,
        filter_placeholder: &st.catalog.box_ui.filter_placeholder,
        empty_hint: &st.catalog.box_ui.empty_tab,
        rubber_band: inter.rubber_band.map(|rb| rb.rect()),
        drag_over_box,
    };
    let hit_map = build_box_scene(&input, tokens, dir, &st.catalog.locale, scene);
    sync_focus_and_dnd(manager, dnd, dbox, tab, dpi, item_refs, &hit_map);
    st.hit_maps.insert(dbox.id, hit_map);
    renderer.render_frame_deferred(sid, scene).is_ok()
}

fn build_item_views<'a>(
    item_refs: &[&'a ItemRef],
    bitmaps: &[Option<deskr_ui_kit::BitmapId>],
    inter: &'a BoxInteractionState,
    anim: &BoxAnimRegistry,
    box_id: BoxId,
    drop_tile: Option<ItemId>,
) -> Vec<BoxItemView<'a>> {
    item_refs
        .iter()
        .zip(bitmaps.iter())
        .map(|(it, bmp)| {
            let renaming = inter.rename.as_ref().filter(|r| r.item_id == it.id);
            BoxItemView {
                id: it.id,
                label: renaming.map_or(it.display_name.as_str(), |r| r.buffer.as_str()),
                icon: *bmp,
                is_missing: matches!(it.availability, ItemAvailability::Missing { .. }),
                is_selected: inter.selected.contains(&it.id),
                is_focused: inter.focused == Some(it.id),
                hover_alpha: anim.item_hover_alpha(box_id, it.id),
                is_renaming: renaming.is_some(),
                is_executable: it.kind == ItemKind::Application,
                is_drop_target: drop_tile == Some(it.id),
            }
        })
        .collect()
}
