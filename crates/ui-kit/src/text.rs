//! Text layout request types, RTL/BiDi direction helpers, and measurement traits.

use crate::geometry::Rect;
use crate::tokens::Color;
use crate::{LayoutDirection, UiError};

/// Paragraph reading direction for text layout and shaping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDirection {
    /// Resolve direction automatically from script content.
    #[default]
    Auto,
    /// Force left-to-right reading direction.
    Ltr,
    /// Force right-to-left reading direction (e.g. Arabic).
    Rtl,
}

impl TextDirection {
    /// Maps container [`LayoutDirection`] to an explicit [`TextDirection`].
    #[must_use]
    pub const fn from_layout(direction: LayoutDirection) -> Self {
        match direction {
            LayoutDirection::Ltr => Self::Ltr,
            LayoutDirection::Rtl => Self::Rtl,
        }
    }

    /// Resolves `Auto` against `text` script characters.
    #[must_use]
    pub fn resolve(self, text: &str) -> LayoutDirection {
        match self {
            Self::Ltr => LayoutDirection::Ltr,
            Self::Rtl => LayoutDirection::Rtl,
            Self::Auto => {
                if contains_rtl_script(text) {
                    LayoutDirection::Rtl
                } else {
                    LayoutDirection::Ltr
                }
            }
        }
    }
}

/// Logical horizontal paragraph alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    /// Aligned to reading start (left in LTR, right in RTL).
    #[default]
    Leading,
    /// Horizontally centered within layout bounds.
    Center,
    /// Aligned to reading end (right in LTR, left in RTL).
    Trailing,
}

/// Typographic font weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontWeight {
    /// Weight 400.
    #[default]
    Regular,
    /// Weight 500.
    Medium,
    /// Weight 600.
    SemiBold,
    /// Weight 700.
    Bold,
}

impl FontWeight {
    /// Returns the numeric OpenType weight value (`400..=700`).
    #[must_use]
    pub const fn numeric(self) -> u16 {
        match self {
            Self::Regular => 400,
            Self::Medium => 500,
            Self::SemiBold => 600,
            Self::Bold => 700,
        }
    }
}

/// Styling properties for a shaped text run.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    /// Font family name (e.g. `"Segoe UI Variable"`).
    pub font_family: String,
    /// Font size in DIPs.
    pub font_size: f32,
    /// Font weight.
    pub weight: FontWeight,
    /// Foreground color.
    pub color: Color,
    /// Logical text alignment.
    pub align: TextAlign,
    /// Reading direction (`Auto`, `Ltr`, or `Rtl`).
    pub direction: TextDirection,
    /// BCP-47 locale tag (`"en-US"`, `"ar"`, etc.).
    pub locale: String,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_family: "Segoe UI Variable".to_owned(),
            font_size: 13.0,
            weight: FontWeight::Regular,
            color: Color::rgb(246, 248, 252),
            align: TextAlign::Leading,
            direction: TextDirection::Auto,
            locale: "en-US".to_owned(),
        }
    }
}

/// Shaped text draw or measurement request.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRequest {
    /// UTF-8 text content (may mix English and Arabic BiDi runs).
    pub text: String,
    /// Layout box bounds in DIPs.
    pub bounds: Rect,
    /// Typography and direction settings.
    pub style: TextStyle,
    /// Whether wrapping is disabled with ellipsis/clipping.
    pub single_line: bool,
}

/// Measured bounding metrics returned by a [`TextMeasurer`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextMetrics {
    /// Laid-out text width in DIPs.
    pub width: f32,
    /// Laid-out text height in DIPs.
    pub height: f32,
    /// Line count produced by wrapping.
    pub line_count: u32,
}

/// Backend-agnostic text measurement contract.
pub trait TextMeasurer {
    /// Measures `req` at the target `dpi` (e.g. `96.0`, `144.0`).
    fn measure_text(&mut self, req: &TextRequest, dpi: f32) -> Result<TextMetrics, UiError>;
}

/// Returns `true` if `text` contains Arabic, Hebrew, or Syriac/Thaana RTL codepoints.
#[must_use]
pub fn contains_rtl_script(text: &str) -> bool {
    text.chars().any(|ch| {
        let cp = ch as u32;
        (0x0590..=0x08FF).contains(&cp)
            || (0xFB50..=0xFDFF).contains(&cp)
            || (0xFE70..=0xFEFF).contains(&cp)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_arabic_and_bidi_mixed_text_as_rtl() {
        assert!(!contains_rtl_script("deskr 2026 Smart Boxes"));
        assert!(contains_rtl_script("مرحبا deskr 2026 - الصناديق الذكية"));
        assert!(contains_rtl_script("١٢:٣٠"));
        assert_eq!(
            TextDirection::Auto.resolve("مرحبا deskr 2026 - الصناديق الذكية"),
            LayoutDirection::Rtl
        );
        assert_eq!(
            TextDirection::from_layout(LayoutDirection::Rtl).resolve("English"),
            LayoutDirection::Rtl
        );
    }

    #[test]
    fn font_weight_maps_to_opentype_values() {
        assert_eq!(FontWeight::Regular.numeric(), 400);
        assert_eq!(FontWeight::SemiBold.numeric(), 600);
        assert_eq!(FontWeight::Bold.numeric(), 700);
    }
}
