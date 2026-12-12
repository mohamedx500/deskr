//! View-model input structs for [`crate::box_scene::build_box_scene`].

use deskr_core::{BoxId, ItemId, TabId, TitleVisibility, ViewMode};

use crate::geometry::Rect;
use crate::scene::BitmapId;

/// Tab pill projection passed into [`crate::box_scene::build_box_scene`].
#[derive(Debug, Clone)]
pub struct BoxTabPillView<'a> {
    /// Tab identifier.
    pub id: TabId,
    /// Localized or user-assigned tab label.
    pub label: &'a str,
}

/// Item tile projection passed into [`crate::box_scene::build_box_scene`].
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
