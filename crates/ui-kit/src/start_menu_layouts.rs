//! Theme palettes and layout geometry for [`super::start_menu_scene`] across all 9 active presets.

use deskr_core::StartMenuStylePreset;

use crate::tokens::{Color, DesignTokens};

/// Layout archetype for Deskr's pure-Rust Start Launcher surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartLayoutMode {
    /// Classic stacked Pinned grid + Recent section (with optional bottom search).
    Stacked { show_recent: bool, search_bottom: bool },
    /// Dual-column side-by-side split (`reversed` puts All Apps/Recent on left, Pinned on right).
    SideBySide { reversed: bool, minimal: bool },
    /// 3-zone productivity layout: Quick Folders rail + Pinned grid + Recent list.
    University,
}

/// Visual palette and layout descriptor for a Start Menu preset.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StartVisualSpec {
    pub(crate) width_dip: f32,
    pub(crate) height_dip: f32,
    pub(crate) radius: f32,
    pub(crate) bg: Color,
    pub(crate) card: Color,
    pub(crate) card_hover: Color,
    pub(crate) border: Color,
    pub(crate) accent: Color,
    pub(crate) text_primary: Color,
    pub(crate) text_muted: Color,
    pub(crate) search_bg: Color,
    pub(crate) layout: StartLayoutMode,
}

/// Returns recommended surface dimensions `(width_dip, height_dip)` for a Start Menu preset.
#[must_use]
pub const fn start_menu_dimensions_dip(preset: StartMenuStylePreset) -> (f32, f32) {
    match preset {
        StartMenuStylePreset::NoRecommended => (560.0, 440.0),
        StartMenuStylePreset::SideBySide
        | StartMenuStylePreset::SideBySideReversal
        | StartMenuStylePreset::SideBySideMinimal => (720.0, 520.0),
        StartMenuStylePreset::UniversityMenu => (760.0, 540.0),
        _ => (600.0, 540.0),
    }
}

pub(crate) fn resolve_start_visual(
    preset: StartMenuStylePreset,
    tokens: &DesignTokens,
) -> StartVisualSpec {
    let (w, h) = start_menu_dimensions_dip(preset);
    let base = StartVisualSpec {
        width_dip: w,
        height_dip: h,
        radius: 16.0,
        bg: Color::rgba(22, 26, 35, 236),
        card: Color::rgba(255, 255, 255, 18),
        card_hover: Color::rgba(255, 255, 255, 36),
        border: Color::rgba(255, 255, 255, 36),
        accent: tokens.accent,
        text_primary: Color::rgb(244, 247, 252),
        text_muted: Color::rgb(168, 178, 196),
        search_bg: Color::rgba(12, 15, 22, 200),
        layout: StartLayoutMode::Stacked { show_recent: true, search_bottom: false },
    };
    apply_preset_overrides(preset, base, tokens)
}

fn apply_preset_overrides(
    preset: StartMenuStylePreset,
    mut s: StartVisualSpec,
    tokens: &DesignTokens,
) -> StartVisualSpec {
    match preset {
        StartMenuStylePreset::Translucent => {
            s.bg = Color::rgba(18, 22, 30, 198);
            s.border = Color::rgba(255, 255, 255, 42);
            s.search_bg = Color::rgba(10, 14, 20, 150);
        }
        StartMenuStylePreset::NoRecommended => {
            s.radius = 14.0;
            s.layout = StartLayoutMode::Stacked { show_recent: false, search_bottom: false };
        }
        StartMenuStylePreset::DownAero => {
            s.radius = 12.0;
            s.bg = Color::rgba(22, 42, 66, 212);
            s.card = Color::rgba(200, 232, 255, 26);
            s.card_hover = Color::rgba(200, 232, 255, 52);
            s.border = Color::rgba(190, 228, 255, 118);
            s.accent = Color::rgb(96, 188, 255);
            s.search_bg = Color::rgba(12, 26, 44, 195);
            s.layout = StartLayoutMode::Stacked { show_recent: true, search_bottom: true };
        }
        StartMenuStylePreset::Everblush => {
            s.radius = 14.0;
            s.bg = Color::rgba(20, 27, 30, 246);
            s.card = Color::rgba(35, 42, 45, 235);
            s.card_hover = Color::rgba(103, 176, 232, 44);
            s.border = Color::rgba(140, 207, 126, 72);
            s.accent = Color::rgb(140, 207, 126);
            s.search_bg = Color::rgba(30, 38, 42, 240);
        }
        StartMenuStylePreset::Fluent2Inspired | StartMenuStylePreset::InitialSetting => {
            s.bg = Color::rgba(28, 32, 42, 240);
            s.border = Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 86);
        }
        StartMenuStylePreset::SideBySide => {
            s.layout = StartLayoutMode::SideBySide { reversed: false, minimal: false };
        }
        StartMenuStylePreset::SideBySideReversal => {
            s.layout = StartLayoutMode::SideBySide { reversed: true, minimal: false };
        }
        StartMenuStylePreset::SideBySideMinimal => {
            s.radius = 12.0;
            s.bg = Color::rgba(16, 19, 26, 226);
            s.card = Color::rgba(255, 255, 255, 10);
            s.border = Color::rgba(255, 255, 255, 20);
            s.layout = StartLayoutMode::SideBySide { reversed: false, minimal: true };
        }
        StartMenuStylePreset::UniversityMenu => {
            s.radius = 14.0;
            s.bg = Color::rgba(24, 26, 36, 242);
            s.card_hover = Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 48);
            s.layout = StartLayoutMode::University;
        }
    }
    s
}
