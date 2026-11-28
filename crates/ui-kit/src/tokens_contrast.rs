//! Unified WCAG `>= 4.5:1` alpha-composited contrast solver for [`DesignTokens`].

use crate::tokens::{Color, DesignTokens};
use crate::tokens_resolve::contrast_ratio;

const MIN_TEXT_CONTRAST: f32 = 4.5;
const MIN_UI_CONTRAST: f32 = 3.0;

/// Alpha-composites `fg` over opaque `bg` using straight-alpha `SRC_OVER` in sRGB.
#[must_use]
pub fn blend_over(fg: Color, bg: Color) -> Color {
    let a = u16::from(fg.a);
    let inv = 255 - a;
    Color::rgb(
        ((u16::from(fg.r) * a + u16::from(bg.r) * inv) / 255) as u8,
        ((u16::from(fg.g) * a + u16::from(bg.g) * inv) / 255) as u8,
        ((u16::from(fg.b) * a + u16::from(bg.b) * inv) / 255) as u8,
    )
}

/// WCAG 2.1 contrast ratio of `fg` alpha-composited over opaque `bg`.
#[must_use]
pub fn rendered_contrast(fg: Color, bg: Color) -> f32 {
    contrast_ratio(blend_over(fg, bg), bg)
}

/// Enforces `>= 4.5:1` rendered contrast across all `(foreground, surface/overlay)` pairs
/// and `>= 3.0:1` UI contrast for `accent` over `surface_bg`.
pub fn resolve_contrast_safe_tokens(tokens: &mut DesignTokens) {
    let surf = Color::rgb(
        tokens.surface_bg.r,
        tokens.surface_bg.g,
        tokens.surface_bg.b,
    );
    let flipped = ensure_primary_contrast(tokens, surf);

    if contrast_ratio(tokens.accent, surf) < MIN_UI_CONTRAST {
        tokens.accent = tokens.text_primary;
        if !flipped {
            tokens.selected_bg = Color::rgba(
                tokens.accent.r,
                tokens.accent.g,
                tokens.accent.b,
                tokens.selected_bg.a,
            );
        }
    }
    if flipped {
        reset_polarity_tokens(tokens);
    }

    ensure_secondary_on_surface(tokens, surf);
    ensure_warning_on_surface(tokens, surf);
    ensure_overlays_contrast(tokens, surf);
}

fn is_dark_text(fg: Color) -> bool {
    contrast_ratio(fg, Color::rgb(255, 255, 255)) >= contrast_ratio(fg, Color::rgb(0, 0, 0))
}

fn ensure_primary_contrast(tokens: &mut DesignTokens, surf: Color) -> bool {
    if rendered_contrast(tokens.text_primary, surf) >= MIN_TEXT_CONTRAST {
        tokens.text_primary.a = 255;
        return false;
    }
    let dark_fg = Color::rgb(18, 20, 24);
    let light_fg = Color::rgb(248, 250, 252);
    let dark_choice = if contrast_ratio(dark_fg, surf) >= MIN_TEXT_CONTRAST {
        dark_fg
    } else {
        Color::rgb(0, 0, 0)
    };
    let light_choice = if contrast_ratio(light_fg, surf) >= MIN_TEXT_CONTRAST {
        light_fg
    } else {
        Color::rgb(255, 255, 255)
    };
    tokens.text_primary = if contrast_ratio(dark_choice, surf) >= contrast_ratio(light_choice, surf)
    {
        dark_choice
    } else {
        light_choice
    };
    true
}

fn reset_polarity_tokens(tokens: &mut DesignTokens) {
    let dark_text = is_dark_text(tokens.text_primary);
    let card_alpha = if tokens.high_contrast || !tokens.allow_transparency {
        255
    } else if dark_text {
        236
    } else {
        210
    };
    if dark_text {
        tokens.text_secondary = Color::rgba(52, 58, 68, 255);
        tokens.card_bg = Color::rgba(255, 255, 255, card_alpha);
        tokens.border_subtle = Color::rgba(18, 22, 28, 48);
        tokens.hover_bg = Color::rgba(18, 22, 28, 22);
        tokens.selected_bg = Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 56);
        tokens.scrollbar_track = Color::rgba(18, 22, 28, 16);
        tokens.scrollbar_thumb = Color::rgba(18, 22, 28, 92);
        tokens.warning_fg = Color::rgba(138, 60, 0, 255);
    } else {
        tokens.text_secondary = Color::rgba(206, 214, 226, 255);
        tokens.card_bg = Color::rgba(38, 42, 52, card_alpha);
        tokens.border_subtle = Color::rgba(255, 255, 255, 48);
        tokens.hover_bg = Color::rgba(255, 255, 255, 26);
        tokens.selected_bg = Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 72);
        tokens.scrollbar_track = Color::rgba(255, 255, 255, 16);
        tokens.scrollbar_thumb = Color::rgba(255, 255, 255, 96);
        tokens.warning_fg = Color::rgba(250, 196, 86, 255);
    }
}

fn ensure_secondary_on_surface(tokens: &mut DesignTokens, surf: Color) {
    if rendered_contrast(tokens.text_secondary, surf) >= MIN_TEXT_CONTRAST {
        return;
    }
    let opaque_sec = Color::rgb(
        tokens.text_secondary.r,
        tokens.text_secondary.g,
        tokens.text_secondary.b,
    );
    if contrast_ratio(opaque_sec, surf) >= MIN_TEXT_CONTRAST {
        tokens.text_secondary = opaque_sec;
        return;
    }
    let muted = if is_dark_text(tokens.text_primary) {
        Color::rgb(52, 58, 68)
    } else {
        Color::rgb(206, 214, 226)
    };
    tokens.text_secondary = if contrast_ratio(muted, surf) >= MIN_TEXT_CONTRAST {
        muted
    } else {
        tokens.text_primary
    };
}

fn ensure_warning_on_surface(tokens: &mut DesignTokens, surf: Color) {
    if tokens.high_contrast {
        if is_dark_text(tokens.text_primary)
            || rendered_contrast(tokens.warning_fg, surf) < MIN_TEXT_CONTRAST
        {
            tokens.warning_fg = tokens.text_primary;
        }
        return;
    }
    if rendered_contrast(tokens.warning_fg, surf) >= MIN_TEXT_CONTRAST {
        return;
    }
    let polarity_warn = if is_dark_text(tokens.text_primary) {
        Color::rgb(138, 60, 0)
    } else {
        Color::rgb(250, 196, 86)
    };
    tokens.warning_fg = if rendered_contrast(polarity_warn, surf) >= MIN_TEXT_CONTRAST {
        polarity_warn
    } else {
        tokens.text_primary
    };
}

fn all_fg_pass_with(
    overlay: Color,
    surf: Color,
    primary: Color,
    secondary: Color,
    warning: Color,
) -> bool {
    let eff = blend_over(overlay, surf);
    rendered_contrast(primary, eff) >= MIN_TEXT_CONTRAST
        && rendered_contrast(secondary, eff) >= MIN_TEXT_CONTRAST
        && rendered_contrast(warning, eff) >= MIN_TEXT_CONTRAST
}

fn all_fg_pass(overlay: Color, surf: Color, tokens: &DesignTokens) -> bool {
    all_fg_pass_with(
        overlay,
        surf,
        tokens.text_primary,
        tokens.text_secondary,
        tokens.warning_fg,
    )
}

fn try_harden_secondary(
    tokens: &mut DesignTokens,
    candidate: Color,
    surf: Color,
    accepted: &[Color],
) -> bool {
    if tokens.text_secondary.a == 255 {
        return false;
    }
    let hardened = Color::rgb(
        tokens.text_secondary.r,
        tokens.text_secondary.g,
        tokens.text_secondary.b,
    );
    let ok = all_fg_pass_with(
        candidate,
        surf,
        tokens.text_primary,
        hardened,
        tokens.warning_fg,
    ) && rendered_contrast(hardened, surf) >= MIN_TEXT_CONTRAST
        && accepted
            .iter()
            .all(|&ov| rendered_contrast(hardened, blend_over(ov, surf)) >= MIN_TEXT_CONTRAST);
    if ok {
        tokens.text_secondary = hardened;
    }
    ok
}

fn ensure_overlays_contrast(tokens: &mut DesignTokens, surf: Color) {
    let dark_text = is_dark_text(tokens.text_primary);
    let (reinforce_hover, reinforce_selected) = if tokens.high_contrast {
        if dark_text {
            (Color::rgb(224, 224, 224), Color::rgb(208, 208, 208))
        } else {
            (Color::rgb(32, 32, 32), Color::rgb(48, 48, 48))
        }
    } else if dark_text {
        (
            Color::rgba(255, 255, 255, 28),
            Color::rgba(255, 255, 255, 48),
        )
    } else {
        (Color::rgba(0, 0, 0, 28), Color::rgba(0, 0, 0, 48))
    };
    let reinforce_card = if dark_text {
        Color::rgb(255, 255, 255)
    } else {
        Color::rgb(24, 26, 32)
    };

    resolve_hover_bg(tokens, surf, reinforce_hover);
    resolve_selected_bg(tokens, surf, reinforce_selected);
    resolve_card_bg(tokens, surf, reinforce_card);
}

fn half_alpha(c: Color) -> Color {
    Color::rgba(c.r, c.g, c.b, c.a.div_ceil(2))
}

fn resolve_hover_bg(tokens: &mut DesignTokens, surf: Color, reinforce: Color) {
    let passes = |ov: Color, t: &DesignTokens| {
        all_fg_pass(ov, surf, t) && all_fg_pass(half_alpha(ov), surf, t)
    };
    if passes(tokens.hover_bg, tokens) {
        return;
    }
    if try_harden_secondary(tokens, tokens.hover_bg, surf, &[]) && passes(tokens.hover_bg, tokens) {
        return;
    }
    tokens.hover_bg = if passes(reinforce, tokens) {
        reinforce
    } else {
        Color::TRANSPARENT
    };
}

fn resolve_selected_bg(tokens: &mut DesignTokens, surf: Color, reinforce: Color) {
    let accepted = [tokens.hover_bg, half_alpha(tokens.hover_bg)];
    if all_fg_pass(tokens.selected_bg, surf, tokens)
        || try_harden_secondary(tokens, tokens.selected_bg, surf, &accepted)
    {
        return;
    }
    for a in [72u8, 56, 40, 28] {
        if a < tokens.selected_bg.a {
            let cand = Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, a);
            if all_fg_pass(cand, surf, tokens) {
                tokens.selected_bg = cand;
                return;
            }
        }
    }
    tokens.selected_bg = if all_fg_pass(reinforce, surf, tokens) {
        reinforce
    } else if all_fg_pass(tokens.hover_bg, surf, tokens) {
        tokens.hover_bg
    } else {
        Color::TRANSPARENT
    };
}

fn resolve_card_bg(tokens: &mut DesignTokens, surf: Color, reinforce: Color) {
    let accepted = [
        tokens.hover_bg,
        half_alpha(tokens.hover_bg),
        tokens.selected_bg,
    ];
    if all_fg_pass(tokens.card_bg, surf, tokens)
        || try_harden_secondary(tokens, tokens.card_bg, surf, &accepted)
    {
        return;
    }
    tokens.card_bg = if all_fg_pass(reinforce, surf, tokens) {
        reinforce
    } else {
        Color::TRANSPARENT
    };
}
