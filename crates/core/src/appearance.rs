//! Per-box appearance configuration, validation, and normalization.

use serde::{Deserialize, Serialize};

use crate::document::DesktopDocument;
use crate::error::CoreError;
use crate::layout::BoxPlacement;
use crate::model::{BoxId, TabId, TabSort, validate_non_empty_name};
use crate::snapshot::{DesktopBox, TitleVisibility};
use crate::tabs::{DesktopTab, TabSource, ViewMode};

/// Minimum allowed box surface opacity (`prompt.md` §5.1).
pub const MIN_BOX_OPACITY: f32 = 0.05;
/// Maximum allowed box surface opacity.
pub const MAX_BOX_OPACITY: f32 = 1.0;
/// Minimum allowed per-box or global title font size in DIPs.
pub const MIN_TITLE_FONT_SIZE_DIP: f32 = 8.0;
/// Maximum allowed per-box or global title font size in DIPs.
pub const MAX_TITLE_FONT_SIZE_DIP: f32 = 32.0;
/// Maximum valid 24-bit RGB color value (`0x00RRGGBB`).
pub const MAX_RGB_U32: u32 = 0x00FF_FFFF;

/// Validated per-box visual appearance settings (`prompt.md` §3, §4, §5.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoxAppearance {
    /// Box title bar visibility preference.
    pub title_visibility: TitleVisibility,
    /// Active box surface opacity (`0.05..=1.0`).
    pub opacity: f32,
    /// Cursor-away faded opacity (`0.05..=1.0`).
    pub away_opacity: f32,
    /// Optional per-box surface tint color (`0xRRGGBB`), overriding theme surface color.
    pub color_rgb: Option<u32>,
    /// Optional per-box title font family override.
    pub title_font_family: Option<String>,
    /// Optional per-box title font size override in DIPs (`8.0..=32.0`).
    pub title_font_size_dip: Option<f32>,
    /// Roll up automatically to title bar when cursor leaves, expanding smoothly on hover.
    pub auto_rollup: bool,
}

impl Default for BoxAppearance {
    fn default() -> Self {
        Self {
            title_visibility: TitleVisibility::Always,
            opacity: 0.82,
            away_opacity: 0.45,
            color_rgb: None,
            title_font_family: None,
            title_font_size_dip: None,
            auto_rollup: false,
        }
    }
}

impl BoxAppearance {
    /// Validates all fields and returns an error if any bound or invariant is violated.
    pub fn validate(&self) -> Result<(), CoreError> {
        validate_opacity_pair(self.opacity, self.away_opacity)?;
        validate_color_rgb("box.color_rgb", self.color_rgb)?;
        validate_title_font(self.title_font_family.as_deref(), self.title_font_size_dip)
    }

    /// Validates and trims optional string fields in-place, returning the normalized value.
    pub fn normalized(mut self) -> Result<Self, CoreError> {
        self.validate()?;
        if let Some(ref mut fam) = self.title_font_family {
            *fam = fam.trim().to_owned();
        }
        Ok(self)
    }
}

/// Validates an active/cursor-away opacity pair (`0.05..=1.0`, finite).
pub fn validate_opacity_pair(opacity: f32, away_opacity: f32) -> Result<(), CoreError> {
    if !opacity.is_finite()
        || !(MIN_BOX_OPACITY..=MAX_BOX_OPACITY).contains(&opacity)
        || !away_opacity.is_finite()
        || !(MIN_BOX_OPACITY..=MAX_BOX_OPACITY).contains(&away_opacity)
    {
        return Err(CoreError::Validation {
            field: "box.opacity",
            reason: "opacity and away_opacity must be finite within 0.05..=1.0".to_owned(),
        });
    }
    Ok(())
}

/// Validates an optional 24-bit RGB integer (`0x000000..=0xFFFFFF`).
pub fn validate_color_rgb(field: &'static str, color_rgb: Option<u32>) -> Result<(), CoreError> {
    if let Some(rgb) = color_rgb
        && rgb > MAX_RGB_U32
    {
        return Err(CoreError::Validation {
            field,
            reason: "color_rgb must be a 24-bit RGB value <= 0x00FFFFFF".to_owned(),
        });
    }
    Ok(())
}

/// Validates optional per-box title font family and DIP size.
pub fn validate_title_font(
    title_font_family: Option<&str>,
    title_font_size_dip: Option<f32>,
) -> Result<(), CoreError> {
    if let Some(family) = title_font_family
        && family.trim().is_empty()
    {
        return Err(CoreError::Validation {
            field: "box.title_font_family",
            reason: "title_font_family must not be blank when specified".to_owned(),
        });
    }
    if let Some(size) = title_font_size_dip
        && (!size.is_finite()
            || !(MIN_TITLE_FONT_SIZE_DIP..=MAX_TITLE_FONT_SIZE_DIP).contains(&size))
    {
        return Err(CoreError::Validation {
            field: "box.title_font_size_dip",
            reason: "title_font_size_dip must be finite within 8.0..=32.0".to_owned(),
        });
    }
    Ok(())
}

impl DesktopDocument {
    /// Creates a new box with one default manual tab, initial placement, and explicit appearance.
    pub fn create_box_with_appearance(
        &mut self,
        title: &str,
        default_tab_name: &str,
        placement: BoxPlacement,
        appearance: BoxAppearance,
    ) -> Result<(BoxId, TabId), CoreError> {
        let box_title = validate_non_empty_name(title)?;
        let tab_name = validate_non_empty_name(default_tab_name)?;
        if !placement.rect_dip.is_finite_non_neg() {
            return Err(CoreError::Layout("invalid initial box placement".into()));
        }
        let app = appearance.normalized()?;
        let box_id = BoxId(self.state.next_box_id);
        self.state.next_box_id = self.state.next_box_id.saturating_add(1);
        let tab_id = TabId(self.state.next_tab_id);
        self.state.next_tab_id = self.state.next_tab_id.saturating_add(1);

        let tab = DesktopTab {
            id: tab_id,
            name: tab_name,
            source: TabSource::Manual,
            sort: TabSort::default(),
            view: ViewMode::default(),
            item_ids: Vec::new(),
        };
        self.state.boxes.push(DesktopBox {
            id: box_id,
            title: box_title,
            tabs: vec![tab],
            active_tab: tab_id,
            title_visibility: app.title_visibility,
            opacity: app.opacity,
            away_opacity: app.away_opacity,
            color_rgb: app.color_rgb,
            title_font_family: app.title_font_family,
            title_font_size_dip: app.title_font_size_dip,
            auto_rollup: app.auto_rollup,
        });
        self.state.default_layouts.insert(box_id, placement);
        Ok((box_id, tab_id))
    }

    /// Updates title bar visibility, opacities, color, and title font overrides on `box_id`.
    pub fn update_box_appearance(
        &mut self,
        box_id: BoxId,
        appearance: BoxAppearance,
    ) -> Result<(), CoreError> {
        let app = appearance.normalized()?;
        let dbox = self
            .state
            .boxes
            .iter_mut()
            .find(|b| b.id == box_id)
            .ok_or_else(|| CoreError::NotFound(format!("box {box_id:?}")))?;
        dbox.title_visibility = app.title_visibility;
        dbox.opacity = app.opacity;
        dbox.away_opacity = app.away_opacity;
        dbox.color_rgb = app.color_rgb;
        dbox.title_font_family = app.title_font_family;
        dbox.title_font_size_dip = app.title_font_size_dip;
        dbox.auto_rollup = app.auto_rollup;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_box_appearance_is_valid_and_matches_legacy_defaults() {
        let def = BoxAppearance::default();
        assert!(def.validate().is_ok());
        assert_eq!(def.title_visibility, TitleVisibility::Always);
        assert!((def.opacity - 0.82).abs() < 1e-6);
        assert!((def.away_opacity - 0.45).abs() < 1e-6);
        assert_eq!(def.color_rgb, None);
        assert_eq!(def.title_font_family, None);
        assert_eq!(def.title_font_size_dip, None);
    }

    #[test]
    fn validation_rejects_bad_color_font_and_opacity_allows_away_above_active() {
        let away_higher = BoxAppearance {
            opacity: 0.40,
            away_opacity: 0.85,
            color_rgb: Some(0x1E293B),
            title_font_family: Some("  Segoe UI ".to_owned()),
            title_font_size_dip: Some(18.0),
            ..BoxAppearance::default()
        };
        let norm = away_higher.normalized().expect("valid appearance");
        assert_eq!(norm.title_font_family.as_deref(), Some("Segoe UI"));

        let bad_rgb = BoxAppearance {
            color_rgb: Some(0x0100_0000),
            ..BoxAppearance::default()
        };
        assert!(matches!(
            bad_rgb.validate(),
            Err(CoreError::Validation {
                field: "box.color_rgb",
                ..
            })
        ));

        let bad_font = BoxAppearance {
            title_font_family: Some("   ".to_owned()),
            ..BoxAppearance::default()
        };
        assert!(matches!(
            bad_font.validate(),
            Err(CoreError::Validation {
                field: "box.title_font_family",
                ..
            })
        ));

        let bad_size = BoxAppearance {
            title_font_size_dip: Some(48.0),
            ..BoxAppearance::default()
        };
        assert!(matches!(
            bad_size.validate(),
            Err(CoreError::Validation {
                field: "box.title_font_size_dip",
                ..
            })
        ));
    }
}
