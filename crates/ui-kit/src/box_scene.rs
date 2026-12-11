//! Pure RTL-mirrored [`FrameScene`] and [`BoxHitMap`] builder for desktop boxes.

use deskr_core::{BoxId, DesktopIconStyleConfig, ItemId, TabId, TitleVisibility, ViewMode};

use crate::LayoutDirection;
use crate::box_hit::BoxHitMap;
use crate::box_scene_backdrop::{
    build_title_bar, effective_header_height, push_box_backdrop, resolve_box_tokens,
};
use crate::box_scene_chrome::{build_filter_bar, build_tab_strip};
use crate::box_scene_items::{build_items_area, push_resize_hits};
use crate::geometry::{Rect, mirror_rect};
use crate::scene::{BitmapId, DrawOp, FrameScene};
use crate::tokens::{Color, DesignTokens};

/// Title bar height in DIPs (`4 px` grid aligned).
pub const BOX_HEADER_HEIGHT_DIP: f32 = 36.0;
/// Tab strip height in DIPs.
pub const BOX_TAB_STRIP_HEIGHT_DIP: f32 = 28.0;
/// Instant filter bar height in DIPs when visible.
pub const BOX_FILTER_HEIGHT_DIP: f32 = 28.0;

/// Tab pill projection passed into [`build_box_scene`].
#[derive(Debug, Clone)]
pub struct BoxTabPillView<'a> {
    /// Tab identifier.
    pub id: TabId,
    /// Localized or user-assigned tab label.
    pub label: &'a str,
}

/// Item tile projection passed into [`build_box_scene`].
#[derive(Debug, Clone)]
pub struct BoxItemView<'a> {
    /// Item identifier.
    pub id: ItemId,
    /// Display name (or active inline-rename buffer when `is_renaming`).
    pub label: &'a str,
    /// Optional uploaded GPU icon handle (`None` draws clean vector placeholder).
    pub icon: Option<BitmapId>,
    /// True when the underlying item is missing on disk.
    pub is_missing: bool,
    /// True when the item is selected.
    pub is_selected: bool,
    /// True when the item has keyboard focus.
    pub is_focused: bool,
    /// Hover highlight intensity (`0.0..=1.0`).
    pub hover_alpha: f32,
    /// True when the item is currently in inline rename mode.
    pub is_renaming: bool,
    /// True when the item is an executable supporting drop-to-open-with.
    pub is_executable: bool,
    /// True when an active OLE drag hovers this executable tile.
    pub is_drop_target: bool,
}

/// Optional pre-blurred wallpaper bitmap crop drawn behind a frosted desktop box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxBackdropView {
    /// Registered GPU bitmap handle.
    pub bitmap: BitmapId,
    /// Source rectangle in bitmap pixels (`None` uses the full bitmap).
    pub src: Option<Rect>,
}

/// Complete immutable snapshot used to build a desktop box frame and hit map.
pub struct BoxSceneInput<'a> {
    /// Box identifier.
    pub box_id: BoxId,
    /// Box title text.
    pub title: &'a str,
    /// Full box width in DIPs.
    pub width: f32,
    /// Full expanded box height in DIPs.
    pub height: f32,
    /// Current animated visual height in DIPs (`BOX_HEADER_HEIGHT_DIP..=height`).
    pub animated_height: f32,
    /// Combined surface opacity (`open_opacity * cursor_opacity`).
    pub surface_opacity: f32,
    /// Whether the box is currently rolled up.
    pub rolled_up: bool,
    /// Whether position/resize is frozen.
    pub frozen: bool,
    /// Title bar visibility mode.
    pub title_visibility: TitleVisibility,
    /// True when pointer is currently inside the box.
    pub pointer_inside: bool,
    /// Optional per-box surface color override (`0xRRGGBB`).
    pub box_color_rgb: Option<u32>,
    /// Optional per-box title font family override.
    pub title_font_family: Option<&'a str>,
    /// Optional per-box title font size override in DIPs (`8.0..=32.0`).
    pub title_font_size_dip: Option<f32>,
    /// Optional pre-blurred wallpaper backdrop crop.
    pub backdrop: Option<BoxBackdropView>,
    /// Tab pills owned by this box.
    pub tabs: &'a [BoxTabPillView<'a>],
    /// Currently active tab ID.
    pub active_tab: TabId,
    /// Active tab switch tween progress (`0.0..=1.0`).
    pub tab_switch_progress: f32,
    /// True when the active tab pill is currently in inline rename mode.
    pub tab_renaming: bool,
    /// Visible/filtered items for the active tab.
    pub items: &'a [BoxItemView<'a>],
    /// Active tab view mode.
    pub view: &'a ViewMode,
    /// Vertical scroll offset in DIPs.
    pub scroll_offset_dip: f32,
    /// Instant filter query (`None` hides the bar unless `filter_focused` is true).
    pub filter_text: &'a str,
    /// Whether the instant filter bar is open/focused.
    pub filter_focused: bool,
    /// Localized placeholder string for the filter bar.
    pub filter_placeholder: &'a str,
    /// Localized empty-tab hint string.
    pub empty_hint: &'a str,
    /// Optional active rubber-band selection rectangle in box-local DIPs.
    pub rubber_band: Option<Rect>,
    /// True when box is accepting an external OLE drag-over.
    pub drag_over_box: bool,
}

/// Computes total vertical chrome height (title bar + tab strip + filter bar) in DIPs.
#[must_use]
pub fn box_chrome_height(
    title_visibility: TitleVisibility, pointer_inside: bool, rolled_up: bool,
    tab_count: usize, has_filter: bool, anim_h: f32,
) -> f32 {
    box_chrome_height_for_header(
        title_visibility, pointer_inside, rolled_up, tab_count, has_filter, anim_h,
        BOX_HEADER_HEIGHT_DIP,
    )
}

/// Computes total vertical chrome height using an explicit `header_height_dip`.
#[must_use]
pub fn box_chrome_height_for_header(
    title_visibility: TitleVisibility,
    pointer_inside: bool,
    rolled_up: bool,
    tab_count: usize,
    has_filter: bool,
    anim_h: f32,
    header_height_dip: f32,
) -> f32 {
    let mut y = 0.0f32;
    let show_title = should_show_title_flags(title_visibility, pointer_inside, rolled_up);
    let in_tab_mode = title_visibility == TitleVisibility::InTabMode;
    if show_title {
        y = if in_tab_mode {
            4.0 + BOX_TAB_STRIP_HEIGHT_DIP
        } else {
            header_height_dip.max(BOX_HEADER_HEIGHT_DIP)
        };
    }
    if !in_tab_mode && (tab_count > 1 || show_title) && anim_h > y + 8.0 {
        y += BOX_TAB_STRIP_HEIGHT_DIP;
    }
    if has_filter && anim_h > y + 8.0 {
        y += BOX_FILTER_HEIGHT_DIP;
    }
    y
}

/// Computes the mirrored items content viewport rectangle in box-local DIPs.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn box_content_rect(
    width: f32,
    anim_h: f32,
    title_visibility: TitleVisibility,
    pointer_inside: bool,
    rolled_up: bool,
    tab_count: usize,
    has_filter: bool,
    direction: LayoutDirection,
) -> Rect {
    box_content_rect_for_header(
        width,
        anim_h,
        title_visibility,
        pointer_inside,
        rolled_up,
        tab_count,
        has_filter,
        direction,
        BOX_HEADER_HEIGHT_DIP,
    )
}

/// Computes the mirrored items content viewport rectangle using an explicit `header_height_dip`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn box_content_rect_for_header(
    width: f32,
    anim_h: f32,
    title_visibility: TitleVisibility,
    pointer_inside: bool,
    rolled_up: bool,
    tab_count: usize,
    has_filter: bool,
    direction: LayoutDirection,
    header_height_dip: f32,
) -> Rect {
    let w = width.max(160.0);
    let y = box_chrome_height_for_header(
        title_visibility,
        pointer_inside,
        rolled_up,
        tab_count,
        has_filter,
        anim_h,
        header_height_dip,
    );
    let logical = Rect::new(
        8.0,
        y + 4.0,
        (w - 22.0).max(40.0),
        (anim_h - y - 12.0).max(0.0),
    );
    mirror_rect(w, logical, direction)
}

/// Builds a reusable RTL-mirrored [`FrameScene`] and matching [`BoxHitMap`] for a desktop box.
pub fn build_box_scene(
    input: &BoxSceneInput<'_>,
    tokens: &DesignTokens,
    direction: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) -> BoxHitMap {
    let default_style = DesktopIconStyleConfig::default();
    build_box_scene_styled(input, &default_style, tokens, direction, locale, scene)
}

/// Builds a desktop box [`FrameScene`] applying non-destructive super-ellipse icon styling.
pub fn build_box_scene_styled(
    input: &BoxSceneInput<'_>,
    icon_style: &DesktopIconStyleConfig,
    tokens: &DesignTokens,
    direction: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) -> BoxHitMap {
    let box_tokens = resolve_box_tokens(input, tokens);
    let header_h = if input.title_visibility == TitleVisibility::InTabMode {
        BOX_HEADER_HEIGHT_DIP
    } else {
        effective_header_height(box_tokens.title_font_size_dip, box_tokens.text_scale)
    };
    let w = input.width.max(160.0);
    let h = input.height.max(header_h);
    let anim_h = input.animated_height.clamp(header_h, h);
    scene.clear_preserving_capacity(w, h, direction);
    let mut hit = BoxHitMap {
        width: w,
        animated_height: anim_h,
        ..BoxHitMap::default()
    };

    scene.push(DrawOp::PushClip {
        rect: Rect::new(0.0, 0.0, w, anim_h),
    });
    push_box_backdrop(scene, input, w, anim_h, &box_tokens);

    let _y = build_box_chrome(
        input,
        &box_tokens,
        direction,
        locale,
        anim_h,
        header_h,
        scene,
        &mut hit,
    );
    populate_box_content(
        input,
        icon_style,
        &box_tokens,
        direction,
        locale,
        (w, anim_h, header_h),
        scene,
        &mut hit,
    );
    scene.push(DrawOp::PopClip);
    hit
}

#[allow(clippy::too_many_arguments)]
fn populate_box_content(
    input: &BoxSceneInput<'_>,
    icon_style: &DesktopIconStyleConfig,
    tokens: &DesignTokens,
    direction: LayoutDirection,
    locale: &str,
    (w, anim_h, header_h): (f32, f32, f32),
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) {
    let has_filter = !input.filter_text.is_empty() || input.filter_focused;
    let content_rect = box_content_rect_for_header(
        w,
        anim_h,
        input.title_visibility,
        input.pointer_inside,
        input.rolled_up,
        input.tabs.len(),
        has_filter,
        direction,
        header_h,
    );
    hit.content_rect = content_rect;
    if content_rect.height > 4.0 {
        build_items_area(input, icon_style, tokens, direction, locale, content_rect, scene, hit);
    }
    if !input.frozen && !input.rolled_up {
        push_resize_hits(w, anim_h, direction, hit);
    }
}

#[allow(clippy::too_many_arguments)]
fn build_box_chrome(
    input: &BoxSceneInput<'_>,
    tokens: &DesignTokens,
    direction: LayoutDirection,
    locale: &str,
    anim_h: f32,
    header_h: f32,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) -> f32 {
    let mut y = 0.0f32;
    let show_title = should_show_title(input);
    let in_tab_mode = input.title_visibility == TitleVisibility::InTabMode;
    if show_title {
        y = build_title_bar(
            input,
            tokens,
            direction,
            locale,
            header_h,
            scene,
            hit,
            in_tab_mode,
        );
    }
    if !in_tab_mode && (input.tabs.len() > 1 || show_title) && anim_h > y + 8.0 {
        y = build_tab_strip(input, tokens, direction, locale, y, scene, hit);
    }
    if (!input.filter_text.is_empty() || input.filter_focused) && anim_h > y + 8.0 {
        y = build_filter_bar(input, tokens, direction, locale, y, scene, hit);
    }
    y
}

fn should_show_title(input: &BoxSceneInput<'_>) -> bool {
    should_show_title_flags(
        input.title_visibility,
        input.pointer_inside,
        input.rolled_up,
    )
}

fn should_show_title_flags(
    title_visibility: TitleVisibility,
    pointer_inside: bool,
    rolled_up: bool,
) -> bool {
    match title_visibility {
        TitleVisibility::Always | TitleVisibility::InTabMode => true,
        TitleVisibility::Mouseover => pointer_inside || rolled_up,
        TitleVisibility::Never => rolled_up,
    }
}

pub(crate) fn scale_alpha(mut c: Color, factor: f32) -> Color {
    let f = factor.clamp(0.05, 1.0);
    c.a = ((f32::from(c.a) * f).round()).clamp(1.0, 255.0) as u8;
    c
}

#[cfg(test)]
#[path = "box_scene_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "box_scene_contrast_tests.rs"]
mod contrast_tests;
