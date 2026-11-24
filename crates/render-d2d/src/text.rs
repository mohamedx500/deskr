//! DirectWrite text shaping, RTL/BiDi layout, format caching, and metrics measurement.

use std::collections::HashMap;

use deskr_ui_kit::{LayoutDirection, TextAlign, TextMetrics, TextRequest, UiError};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::core::PCWSTR;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FormatKey {
    family: String,
    locale: String,
    weight: u16,
    size_bits: u32,
    rtl: bool,
    align: u8,
    single_line: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LayoutKey {
    text: String,
    family: String,
    locale: String,
    weight: u16,
    size_bits: u32,
    max_w_bits: u32,
    max_h_bits: u32,
    rtl: bool,
    align: u8,
    single_line: bool,
}

const MAX_CACHED_LAYOUTS: usize = 512;

/// Small per-renderer cache of `IDWriteTextFormat` and `IDWriteTextLayout` instances.
#[derive(Default)]
pub(crate) struct TextFormatCache {
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    layouts: HashMap<LayoutKey, IDWriteTextLayout>,
}

impl TextFormatCache {
    pub(crate) fn clear(&mut self) {
        self.formats.clear();
        self.layouts.clear();
    }

    pub(crate) fn get_or_create(
        &mut self,
        dwrite: &IDWriteFactory,
        req: &TextRequest,
    ) -> Result<IDWriteTextFormat, UiError> {
        let dir = req.style.direction.resolve(&req.text);
        let rtl = dir == LayoutDirection::Rtl;
        let align_tag = match req.style.align {
            TextAlign::Leading => 0,
            TextAlign::Center => 1,
            TextAlign::Trailing => 2,
        };
        let key = FormatKey {
            family: req.style.font_family.clone(),
            locale: req.style.locale.clone(),
            weight: req.style.weight.numeric(),
            size_bits: req.style.font_size.max(1.0).to_bits(),
            rtl,
            align: align_tag,
            single_line: req.single_line,
        };
        if let Some(existing) = self.formats.get(&key) {
            return Ok(existing.clone());
        }
        let fmt = create_text_format(dwrite, req, rtl)?;
        self.formats.insert(key, fmt.clone());
        Ok(fmt)
    }
}

fn create_text_format(
    dwrite: &IDWriteFactory,
    req: &TextRequest,
    rtl: bool,
) -> Result<IDWriteTextFormat, UiError> {
    let family_w = utf16_z(&req.style.font_family);
    let locale_w = utf16_z(&req.style.locale);
    let weight = DWRITE_FONT_WEIGHT(i32::from(req.style.weight.numeric()));
    // SAFETY: `family_w` and `locale_w` are null-terminated UTF-16 strings.
    let fmt = unsafe {
        dwrite.CreateTextFormat(
            PCWSTR(family_w.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            req.style.font_size.max(1.0),
            PCWSTR(locale_w.as_ptr()),
        )
    }
    .map_err(|e| UiError::Backend(format!("CreateTextFormat: {e}")))?;

    let reading_dir = if rtl {
        DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
    } else {
        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
    };
    let text_align = match req.style.align {
        TextAlign::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
        TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
        TextAlign::Trailing => DWRITE_TEXT_ALIGNMENT_TRAILING,
    };
    let wrapping = if req.single_line {
        DWRITE_WORD_WRAPPING_NO_WRAP
    } else {
        DWRITE_WORD_WRAPPING_WRAP
    };
    // SAFETY: `fmt` is a valid `IDWriteTextFormat` constructed above.
    unsafe {
        fmt.SetReadingDirection(reading_dir)
            .map_err(|e| UiError::Backend(format!("SetReadingDirection: {e}")))?;
        fmt.SetTextAlignment(text_align)
            .map_err(|e| UiError::Backend(format!("SetTextAlignment: {e}")))?;
        fmt.SetWordWrapping(wrapping)
            .map_err(|e| UiError::Backend(format!("SetWordWrapping: {e}")))?;
    }
    Ok(fmt)
}

/// Builds or reuses a cached shaped `IDWriteTextLayout` with explicit RTL/LTR direction and locale.
pub(crate) fn build_text_layout(
    dwrite: &IDWriteFactory,
    cache: &mut TextFormatCache,
    req: &TextRequest,
) -> Result<IDWriteTextLayout, UiError> {
    let dir = req.style.direction.resolve(&req.text);
    let rtl = dir == LayoutDirection::Rtl;
    let align_tag = match req.style.align {
        TextAlign::Leading => 0,
        TextAlign::Center => 1,
        TextAlign::Trailing => 2,
    };
    let max_w = req.bounds.width.max(1.0);
    let max_h = req.bounds.height.max(1.0);
    let key = LayoutKey {
        text: req.text.clone(),
        family: req.style.font_family.clone(),
        locale: req.style.locale.clone(),
        weight: req.style.weight.numeric(),
        size_bits: req.style.font_size.max(1.0).to_bits(),
        max_w_bits: max_w.to_bits(),
        max_h_bits: max_h.to_bits(),
        rtl,
        align: align_tag,
        single_line: req.single_line,
    };
    if let Some(existing) = cache.layouts.get(&key) {
        return Ok(existing.clone());
    }
    let layout = create_text_layout_uncached(dwrite, cache, req, rtl, max_w, max_h)?;
    if cache.layouts.len() >= MAX_CACHED_LAYOUTS {
        cache.layouts.clear();
    }
    cache.layouts.insert(key, layout.clone());
    Ok(layout)
}

fn create_text_layout_uncached(
    dwrite: &IDWriteFactory,
    cache: &mut TextFormatCache,
    req: &TextRequest,
    rtl: bool,
    max_w: f32,
    max_h: f32,
) -> Result<IDWriteTextLayout, UiError> {
    let fmt = cache.get_or_create(dwrite, req)?;
    let text_w: Vec<u16> = req.text.encode_utf16().collect();
    // SAFETY: `text_w` is a valid UTF-16 slice and `fmt` is a live `IDWriteTextFormat`.
    let layout = unsafe { dwrite.CreateTextLayout(&text_w, &fmt, max_w, max_h) }
        .map_err(|e| UiError::Backend(format!("CreateTextLayout: {e}")))?;

    let reading_dir = if rtl {
        DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
    } else {
        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
    };
    // SAFETY: `layout` is valid; setting reading direction and locale over UTF-16 range.
    unsafe {
        layout
            .SetReadingDirection(reading_dir)
            .map_err(|e| UiError::Backend(format!("layout SetReadingDirection: {e}")))?;
    }
    if let Ok(len) = u32::try_from(text_w.len())
        && len > 0
    {
        let locale_w = utf16_z(&req.style.locale);
        let range = DWRITE_TEXT_RANGE {
            startPosition: 0,
            length: len,
        };
        // SAFETY: `locale_w` is null-terminated UTF-16 and `range` fits `text_w`.
        unsafe {
            layout
                .SetLocaleName(PCWSTR(locale_w.as_ptr()), range)
                .map_err(|e| UiError::Backend(format!("SetLocaleName: {e}")))?;
        }
    }
    Ok(layout)
}

/// Measures `req` via `IDWriteTextLayout::GetMetrics`.
pub(crate) fn measure_text_layout(
    dwrite: &IDWriteFactory,
    cache: &mut TextFormatCache,
    req: &TextRequest,
) -> Result<TextMetrics, UiError> {
    let layout = build_text_layout(dwrite, cache, req)?;
    let mut metrics = DWRITE_TEXT_METRICS::default();
    // SAFETY: `metrics` is a valid writable `DWRITE_TEXT_METRICS` struct.
    unsafe { layout.GetMetrics(&raw mut metrics) }
        .map_err(|e| UiError::Backend(format!("GetMetrics: {e}")))?;
    Ok(TextMetrics {
        width: metrics.widthIncludingTrailingWhitespace.max(metrics.width),
        height: metrics.height,
        line_count: metrics.lineCount,
    })
}

fn utf16_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
