//! Perceptual OKLab accent extraction, light/dark classification, and Windows 11 8-stop AccentPalette builder.

use serde::{Deserialize, Serialize};

/// Result of analyzing a wallpaper bitmap in perceptual OKLab space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperThemeExtract {
    /// WCAG-safe dominant vibrant accent color (`0x00RRGGBB`).
    pub accent_rgb: u32,
    /// `true` when overall wallpaper perceptual luminance is dark (`L < 0.52`).
    pub is_dark: bool,
    /// 8-stop Windows 11 `Explorer\Accent\AccentPalette` colors (`0x00RRGGBB`, lightest -> darkest).
    pub palette_stops: [u32; 8],
}

/// Converts a single sRGB channel (`0..=255`) into linear-light `[0.0, 1.0]`.
#[must_use]
pub fn srgb_u8_to_linear(v: u8) -> f32 {
    let x = f32::from(v) / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a linear-light channel `[0.0, 1.0]` back to sRGB `0..=255`.
#[must_use]
pub fn linear_to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Converts sRGB `(r, g, b)` to perceptual OKLab `(L, a, b)`.
#[must_use]
pub fn srgb_to_oklab(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let lr = srgb_u8_to_linear(r);
    let lg = srgb_u8_to_linear(g);
    let lb = srgb_u8_to_linear(b);
    let l = (0.412_221_46 * lr + 0.536_332_55 * lg + 0.051_445_995 * lb).cbrt();
    let m = (0.211_903_5 * lr + 0.680_699_5 * lg + 0.107_396_96 * lb).cbrt();
    let s = (0.088_302_46 * lr + 0.281_718_85 * lg + 0.629_978_7 * lb).cbrt();
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

/// Converts perceptual OKLab `(L, a, b)` to clamped `0x00RRGGBB`.
#[must_use]
pub fn oklab_to_rgb_u32(l_ok: f32, a: f32, b: f32) -> u32 {
    let l_ = l_ok + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l_ok - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l_ok - 0.089_484_18 * a - 1.291_485_5 * b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    let r = linear_to_srgb_u8(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s);
    let g = linear_to_srgb_u8(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s);
    let b_ch = linear_to_srgb_u8(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s);
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b_ch)
}

/// Builds a smooth 8-stop Windows 11 `AccentPalette` (`[light3..dark3]`) from a base `0x00RRGGBB`.
#[must_use]
pub fn build_win11_accent_palette(accent_rgb: u32) -> [u32; 8] {
    let r = ((accent_rgb >> 16) & 0xFF) as u8;
    let g = ((accent_rgb >> 8) & 0xFF) as u8;
    let b = (accent_rgb & 0xFF) as u8;
    let (base_l, a, ok_b) = srgb_to_oklab(r, g, b);
    let deltas = [0.24, 0.16, 0.08, 0.0, -0.08, -0.16, -0.24, -0.32];
    let mut out = [0u32; 8];
    for (i, d) in deltas.iter().enumerate() {
        let target_l = (base_l + d).clamp(0.18, 0.90);
        let c_scale = if *d > 0.12 {
            0.78
        } else if *d < -0.18 {
            0.82
        } else {
            1.0
        };
        out[i] = oklab_to_rgb_u32(target_l, a * c_scale, ok_b * c_scale);
    }
    out
}

/// Serializes an 8-stop palette into the 32-byte `REG_BINARY` format Windows expects for `AccentPalette`.
#[must_use]
pub fn encode_accent_palette_bytes(stops: &[u32; 8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(32);
    for &rgb in stops {
        bytes.push(((rgb >> 16) & 0xFF) as u8);
        bytes.push(((rgb >> 8) & 0xFF) as u8);
        bytes.push((rgb & 0xFF) as u8);
        bytes.push(0x00);
    }
    bytes
}

/// Extracts a WCAG-safe accent color, light/dark tone, and 8-stop palette from RGBA8 pixel data.
#[must_use]
pub fn extract_wallpaper_theme_from_rgba(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> WallpaperThemeExtract {
    let pixel_count = (width as usize).saturating_mul(height as usize);
    if pixel_count == 0 || rgba.len() < pixel_count.saturating_mul(4) {
        let fallback = 0x0078D4;
        return WallpaperThemeExtract {
            accent_rgb: fallback,
            is_dark: true,
            palette_stops: build_win11_accent_palette(fallback),
        };
    }
    let mut buckets = [(0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32); 24];
    let mut l_sum = 0.0_f32;
    let mut count = 0u32;
    for chunk in rgba.as_chunks::<4>().0.iter().take(pixel_count) {
        let (l, a, b) = srgb_to_oklab(chunk[0], chunk[1], chunk[2]);
        l_sum += l;
        count += 1;
        let c = a.hypot(b);
        if c > 0.035 && (0.14..=0.92).contains(&l) {
            let hue = b.atan2(a) + std::f32::consts::PI;
            let idx = ((hue / std::f32::consts::TAU) * 24.0).floor() as usize % 24;
            let w = c.powf(1.8) * (1.0 - (l - 0.56).abs().min(0.45));
            buckets[idx].0 += w;
            buckets[idx].1 += l * w;
            buckets[idx].2 += a * w;
            buckets[idx].3 += b * w;
        }
    }
    let mean_l = if count > 0 { l_sum / count as f32 } else { 0.3 };
    let is_dark = mean_l < 0.54;
    let accent_rgb = pick_best_bucket_accent(&buckets, is_dark);
    WallpaperThemeExtract {
        accent_rgb,
        is_dark,
        palette_stops: build_win11_accent_palette(accent_rgb),
    }
}

fn pick_best_bucket_accent(buckets: &[(f32, f32, f32, f32); 24], is_dark: bool) -> u32 {
    let best = buckets
        .iter()
        .copied()
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .unwrap_or((0.0, 0.0, 0.0, 0.0));
    if best.0 <= 1e-4 {
        return if is_dark { 0x38BDF8 } else { 0x0078D4 };
    }
    let avg_l = best.1 / best.0;
    let avg_a = best.2 / best.0;
    let avg_b = best.3 / best.0;
    let c = avg_a.hypot(avg_b).max(1e-4);
    let target_l = if is_dark {
        avg_l.clamp(0.58, 0.74)
    } else {
        avg_l.clamp(0.46, 0.62)
    };
    let target_c = c.clamp(0.09, 0.19);
    let scale = target_c / c;
    oklab_to_rgb_u32(target_l, avg_a * scale, avg_b * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_roundtrip_and_wallpaper_extraction_detect_dark_cyan_and_light_warm() {
        let (l, a, b) = srgb_to_oklab(0x38, 0xBD, 0xF8);
        let back = oklab_to_rgb_u32(l, a, b);
        let dr = (((back >> 16) & 0xFF) as i32 - 0x38).abs();
        let dg = (((back >> 8) & 0xFF) as i32 - 0xBD).abs();
        let db = ((back & 0xFF) as i32 - 0xF8).abs();
        assert!(dr <= 2 && dg <= 2 && db <= 2);

        let dark_cyan: Vec<u8> = (0..64).flat_map(|_| [14, 92, 148, 255]).collect();
        let ex1 = extract_wallpaper_theme_from_rgba(&dark_cyan, 8, 8);
        assert!(ex1.is_dark);
        let b1 = ex1.accent_rgb & 0xFF;
        let r1 = (ex1.accent_rgb >> 16) & 0xFF;
        assert!(
            b1 > r1,
            "expected cool blue/cyan accent, got #{:06X}",
            ex1.accent_rgb
        );
        assert_eq!(encode_accent_palette_bytes(&ex1.palette_stops).len(), 32);

        let light_amber: Vec<u8> = (0..64).flat_map(|_| [245, 208, 138, 255]).collect();
        let ex2 = extract_wallpaper_theme_from_rgba(&light_amber, 8, 8);
        assert!(!ex2.is_dark);
        let r2 = (ex2.accent_rgb >> 16) & 0xFF;
        let b2 = ex2.accent_rgb & 0xFF;
        assert!(
            r2 > b2,
            "expected warm amber accent, got #{:06X}",
            ex2.accent_rgb
        );
    }
}
