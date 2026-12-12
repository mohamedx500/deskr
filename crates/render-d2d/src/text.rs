//! DirectWrite text shaping, RTL/BiDi layout, format caching, and metrics measurement.

use std::collections::HashMap;

use deskr_ui_kit::{LayoutDirection, TextAlign, TextMetrics, TextRequest, UiError};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_EMERGENCY_BREAK, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory,
    IDWriteTextFormat, IDWriteTextLayout,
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

const MAX_CACHED_FORMATS: usize = 128;
const MAX_CACHED_LAYOUTS: usize = 512;

/// Validates text request metrics before caching or DirectWrite layout creation.
pub(crate) fn validate_text_request(req: &TextRequest) -> Result<(), UiError> {
    if !req.style.font_size.is_finite() || req.style.font_size <= 0.0 {
        return Err(UiError::InvalidMetric(
            "font_size must be finite and positive",
        ));
    }
    if !req.bounds.x.is_finite()
        || !req.bounds.y.is_finite()
        || !req.bounds.width.is_finite()
        || !req.bounds.height.is_finite()
    {
        return Err(UiError::InvalidMetric("text bounds must be finite"));
    }
    Ok(())
}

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
        validate_text_request(req)?;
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
            size_bits: req.style.font_size.to_bits(),
            rtl,
            align: align_tag,
            single_line: req.single_line,
        };
        if let Some(existing) = self.formats.get(&key) {
            return Ok(existing.clone());
        }
        let fmt = create_text_format(dwrite, req, rtl)?;
        if self.formats.len() >= MAX_CACHED_FORMATS {
            self.formats.clear();
        }
        self.formats.insert(key, fmt.clone());
        Ok(fmt)
    }

    #[cfg(test)]
    pub(crate) fn cached_counts(&self) -> (usize, usize) {
        (self.formats.len(), self.layouts.len())
    }
}

fn create_text_format(
    dwrite: &IDWriteFactory,
    req: &TextRequest,
    rtl: bool,
) -> Result<IDWriteTextFormat, UiError> {
    let locale_w = utf16_z(&req.style.locale);
    let weight = DWRITE_FONT_WEIGHT(i32::from(req.style.weight.numeric()));
    let primary = create_raw_text_format(
        dwrite,
        &req.style.font_family,
        weight,
        req.style.font_size,
        &locale_w,
    );
    let fmt = match primary {
        Ok(f) => f,
        Err(_) if !req.style.font_family.eq_ignore_ascii_case("Segoe UI") => {
            // Graceful Windows 10 fallback when Win11-only `"Segoe UI Variable"` is absent.
            create_raw_text_format(dwrite, "Segoe UI", weight, req.style.font_size, &locale_w)
                .map_err(|e| UiError::Backend(format!("CreateTextFormat(Segoe UI): {e}")))?
        }
        Err(e) => return Err(UiError::Backend(format!("CreateTextFormat: {e}"))),
    };
    configure_text_format(dwrite, &fmt, req, rtl)?;
    Ok(fmt)
}

fn create_raw_text_format(
    dwrite: &IDWriteFactory,
    family: &str,
    weight: DWRITE_FONT_WEIGHT,
    font_size: f32,
    locale_w: &[u16],
) -> windows::core::Result<IDWriteTextFormat> {
    let family_w = utf16_z(family);
    // SAFETY: `family_w` and `locale_w` are null-terminated UTF-16 strings; `font_size` is finite > 0.
    unsafe {
        dwrite.CreateTextFormat(
            PCWSTR(family_w.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            font_size,
            PCWSTR(locale_w.as_ptr()),
        )
    }
}

fn configure_text_format(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    req: &TextRequest,
    rtl: bool,
) -> Result<(), UiError> {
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
        DWRITE_WORD_WRAPPING_EMERGENCY_BREAK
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
    let trimming = DWRITE_TRIMMING {
        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        delimiter: 0,
        delimiterCount: 0,
    };
    // SAFETY: `fmt` is a live `IDWriteTextFormat` from `dwrite`.
    let sign = unsafe { dwrite.CreateEllipsisTrimmingSign(fmt) }
        .map_err(|e| UiError::Backend(format!("CreateEllipsisTrimmingSign: {e}")))?;
    // SAFETY: `trimming` and `sign` are valid for `fmt`.
    unsafe { fmt.SetTrimming(&trimming, &sign) }
        .map_err(|e| UiError::Backend(format!("SetTrimming: {e}")))?;
    Ok(())
}

/// Builds or reuses a cached shaped `IDWriteTextLayout` with explicit RTL/LTR direction and locale.
pub(crate) fn build_text_layout(
    dwrite: &IDWriteFactory,
    cache: &mut TextFormatCache,
    req: &TextRequest,
) -> Result<IDWriteTextLayout, UiError> {
    validate_text_request(req)?;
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
        size_bits: req.style.font_size.to_bits(),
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
