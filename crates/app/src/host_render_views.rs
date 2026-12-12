//! Tab-pill, item-tile, and `BoxSceneInput` view-model builders for `host_render_scene`.
#![cfg(windows)]

use deskr_core::{
    BoxId, DesktopBox, DesktopTab, ItemAvailability, ItemId, ItemKind, ItemRef, TabId,
};
use deskr_features::box_anim::BoxAnimRegistry;
use deskr_features::box_interaction::BoxInteractionState;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{BitmapId, BoxBackdropView, BoxItemView, BoxSceneInput, BoxTabPillView};

use super::BoxFrameCtx;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_scene_input<'a>(
    fctx: &'a BoxFrameCtx<'a>,
    tab: &'a DesktopTab,
    inter: &'a BoxInteractionState,
    pills: &'a [BoxTabPillView<'a>],
    item_views: &'a [BoxItemView<'a>],
    catalog: &'a LocaleCatalog,
    backdrop: Option<BoxBackdropView>,
    tab_renaming: bool,
    drag_over_box: bool,
) -> BoxSceneInput<'a> {
    BoxSceneInput {
        box_id: fctx.dbox.id,
        title: &fctx.dbox.title,
        width: fctx.snap.width,
        height: fctx.snap.expanded_height,
        animated_height: fctx.snap.animated_height,
        surface_opacity: fctx.snap.backdrop_opacity,
        rolled_up: fctx.pl.is_some_and(|p| p.rolled_up) || fctx.snap.is_rolled_up,
        frozen: fctx.pl.is_some_and(|p| p.frozen),
        title_visibility: fctx.dbox.title_visibility,
        pointer_inside: fctx.snap.pointer_inside,
        box_color_rgb: fctx.dbox.color_rgb,
        title_font_family: fctx.dbox.title_font_family.as_deref(),
        title_font_size_dip: fctx.dbox.title_font_size_dip,
        backdrop,
        tabs: pills,
        active_tab: tab.id,
        tab_switch_progress: fctx.snap.tab_switch_progress,
        tab_renaming,
        items: item_views,
        view: &tab.view,
        scroll_offset_dip: inter.scroll_offset_dip,
        filter_text: inter.filter.query(),
        filter_focused: inter.filter_focused,
        filter_placeholder: &catalog.box_ui.filter_placeholder,
        empty_hint: &catalog.box_ui.empty_tab,
        rubber_band: inter.rubber_band.map(|rb| rb.rect()),
        drag_over_box,
    }
}

pub(super) fn build_tab_pills<'a>(
    dbox: &'a DesktopBox,
    renaming: Option<&'a (TabId, String)>,
) -> Vec<BoxTabPillView<'a>> {
    dbox.tabs
        .iter()
        .map(|t| BoxTabPillView {
            id: t.id,
            label: renaming
                .filter(|(tid, _)| *tid == t.id)
                .map_or(t.name.as_str(), |(_, buf)| buf.as_str()),
        })
        .collect()
}

pub(super) fn build_item_views<'a>(
    item_refs: &[&'a ItemRef],
    bitmaps: &[Option<BitmapId>],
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
