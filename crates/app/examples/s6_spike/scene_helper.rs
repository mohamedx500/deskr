//! Shared 3-box / Arabic RTL scene builder, D2D surface helpers, and isolated `%TEMP%` corpus.

use std::path::{Path, PathBuf};

use deskr_platform::SurfacePresentationMode;
use deskr_platform_windows::desktop_surface::capture_window_pixel_rgba;
use deskr_platform_windows::desktop_window::{DesktopLayerWindow, DesktopWindowConfig};
use deskr_platform_windows::icon_extract::create_shell_shortcut;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BitmapId, Color, DesignTokens, DrawOp, FontWeight, FrameScene, LayoutDirection,
    NativeSurfaceHandle, Rect, RendererBackend, SurfaceConfig, TextAlign, TextDirection,
    TextRequest, TextStyle, mirror_rect,
};

pub(crate) const BOX_W: f32 = 420.0;
pub(crate) const BOX_H: f32 = 320.0;
pub(crate) const TILES_PER_BOX: usize = 20;

pub(crate) struct S6Corpus {
    pub(crate) root: PathBuf,
    pub(crate) items: Vec<PathBuf>,
}

impl Drop for S6Corpus {
    fn drop(&mut self) {
        for _ in 0..10 {
            if !self.root.exists() || std::fs::remove_dir_all(&self.root).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn count_leftover_temp_dirs() -> usize {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("deskr_s6_spike_"))
        })
        .count()
}

pub(crate) fn create_s6_corpus() -> Result<S6Corpus, String> {
    let root = std::env::temp_dir().join(format!("deskr_s6_spike_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).map_err(|e| format!("create s6 temp root: {e}"))?;

    let mut items = Vec::with_capacity(60);
    items.push(PathBuf::from(r"C:\Windows\System32\notepad.exe"));
    items.push(PathBuf::from(r"C:\Windows\System32\cmd.exe"));

    let lnk = root.join("notepad_shortcut.lnk");
    create_shell_shortcut(Path::new(r"C:\Windows\System32\notepad.exe"), &lnk)
        .map_err(|e| e.to_string())?;
    items.push(lnk);

    let url = root.join("deskr_home.url");
    std::fs::write(&url, "[InternetShortcut]\r\nURL=https://example.org/\r\n")
        .map_err(|e| e.to_string())?;
    items.push(url);

    let unicode_file = root.join("مرحبا.txt");
    std::fs::write(&unicode_file, "deskr s6 unicode path").map_err(|e| e.to_string())?;
    items.push(unicode_file);

    let folder = root.join("portal_folder");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    items.push(folder);

    populate_remaining_items(&root, &mut items)?;
    Ok(S6Corpus { root, items })
}

fn populate_remaining_items(root: &Path, items: &mut Vec<PathBuf>) -> Result<(), String> {
    let bmp_bytes = build_32x32_bmp_bytes();
    for idx in 0..54usize {
        let path = match idx % 4 {
            0 => {
                let p = root.join(format!("doc_{idx:02}.txt"));
                std::fs::write(&p, format!("text fixture {idx}")).map_err(|e| e.to_string())?;
                p
            }
            1 => {
                let p = root.join(format!("cfg_{idx:02}.json"));
                std::fs::write(&p, format!("{{\"tile\":{idx}}}")).map_err(|e| e.to_string())?;
                p
            }
            2 => {
                let p = root.join(format!("pic_{idx:02}.bmp"));
                std::fs::write(&p, &bmp_bytes).map_err(|e| e.to_string())?;
                p
            }
            _ => {
                let p = root.join(format!("folder_{idx:02}"));
                std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
                p
            }
        };
        items.push(path);
    }
    Ok(())
}

fn build_32x32_bmp_bytes() -> Vec<u8> {
    let w = 32u32;
    let h = 32u32;
    let px_bytes = w * h * 4;
    let mut out = Vec::with_capacity(54 + px_bytes as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + px_bytes).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&px_bytes.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    for y in 0..h {
        for x in 0..w {
            out.extend_from_slice(&[(x * 8) as u8, (y * 8) as u8, 200, 255]);
        }
    }
    out
}

pub(crate) fn create_three_boxes(root_hwnd: isize) -> Result<Vec<DesktopLayerWindow>, String> {
    let mut out = Vec::with_capacity(3);
    for (idx, x) in [100i32, 540, 980].into_iter().enumerate() {
        out.push(create_box_window(
            root_hwnd,
            x,
            120,
            &format!("deskr_s6_box_{idx}"),
        )?);
    }
    Ok(out)
}

pub(crate) fn create_box_window(
    root_hwnd: isize,
    x: i32,
    y: i32,
    title: &str,
) -> Result<DesktopLayerWindow, String> {
    let cfg = DesktopWindowConfig {
        title: title.to_owned(),
        x,
        y,
        width: BOX_W as i32,
        height: BOX_H as i32,
        presentation: SurfacePresentationMode::DirectComposition,
        corner_radius_px: 12,
    };
    DesktopLayerWindow::create(root_hwnd, &cfg).map_err(|e| e.to_string())
}

pub(crate) fn init_d2d_surfaces(
    windows: &[DesktopLayerWindow],
) -> Result<(D2dRenderer, Vec<u64>), String> {
    let mut renderer = D2dRenderer::new().map_err(|e| e.to_string())?;
    let mut ids = Vec::with_capacity(windows.len());
    for win in windows {
        let id = renderer
            .create_surface(
                NativeSurfaceHandle(win.raw_hwnd()),
                SurfaceConfig {
                    width: BOX_W as u32,
                    height: BOX_H as u32,
                    dpi: win.current_dpi().max(96) as f32,
                    premultiplied_alpha: true,
                },
            )
            .map_err(|e| e.to_string())?;
        ids.push(id);
    }
    Ok((renderer, ids))
}

pub(crate) fn tile_rect(local_idx: usize, anim_y: f32) -> Rect {
    let col = (local_idx % 5) as f32;
    let row = (local_idx / 5) as f32;
    Rect::new(16.0 + col * 78.0, 78.0 + row * 58.0 + anim_y, 48.0, 48.0)
}

pub(crate) fn build_box_scene(
    scene: &mut FrameScene,
    box_idx: usize,
    tiles: &[Option<BitmapId>],
    anim_y: f32,
    pulse: f32,
) {
    let rtl = box_idx > 0;
    let accent = Color::rgb(0x00, 0x78, 0xD4);
    let tokens = DesignTokens::dark(accent, rtl);
    let dir = if rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    };
    scene.clear_preserving_capacity(BOX_W, BOX_H, dir);
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, BOX_W, BOX_H),
        radius: tokens.radii.lg,
        color: tokens.surface_bg,
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: Rect::new(0.5, 0.5, BOX_W - 1.0, BOX_H - 1.0),
        radius: tokens.radii.lg,
        stroke_width: 1.0,
        color: tokens.border_subtle,
    });
    push_header(scene, &tokens, dir, box_idx);
    push_tabs(scene, &tokens, dir);
    push_tiles(scene, tiles, anim_y, pulse, dir);
}

fn push_header(
    scene: &mut FrameScene,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    box_idx: usize,
) {
    let title = match box_idx {
        0 => "deskr 2026 - Smart Boxes",
        1 => "مرحبا deskr 2026 - الصناديق الذكية",
        _ => "Workspace - ١٢:٣٠",
    };
    let badge = if tokens.rtl { "١٢:٣٠" } else { "12:30" };
    let locale = if tokens.rtl { "ar" } else { "en-US" };
    let text_dir = TextDirection::from_layout(dir);
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: title.to_owned(),
            bounds: mirror_rect(BOX_W, Rect::new(16.0, 12.0, 290.0, 24.0), dir),
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 14.0,
                weight: FontWeight::SemiBold,
                color: tokens.text_primary,
                align: TextAlign::Leading,
                direction: text_dir,
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: badge.to_owned(),
            bounds: mirror_rect(BOX_W, Rect::new(320.0, 12.0, 84.0, 24.0), dir),
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 13.0,
                weight: FontWeight::Regular,
                color: tokens.text_secondary,
                align: TextAlign::Trailing,
                direction: text_dir,
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
}

fn push_tabs(scene: &mut FrameScene, tokens: &DesignTokens, dir: LayoutDirection) {
    for tab in 0..2 {
        let tab_rect = mirror_rect(
            BOX_W,
            Rect::new(16.0 + (tab as f32) * 96.0, 42.0, 88.0, 24.0),
            dir,
        );
        let fill = if tab == 0 {
            tokens.accent
        } else {
            tokens.card_bg
        };
        scene.push(DrawOp::FillRoundedRect {
            rect: tab_rect,
            radius: tokens.radii.sm,
            color: fill,
        });
    }
}

fn push_tiles(
    scene: &mut FrameScene,
    tiles: &[Option<BitmapId>],
    anim_y: f32,
    pulse: f32,
    dir: LayoutDirection,
) {
    let card_bg = Color::rgba(42, 46, 54, 210);
    for (idx, maybe_bmp) in tiles.iter().take(TILES_PER_BOX).enumerate() {
        let dest = mirror_rect(BOX_W, tile_rect(idx, anim_y), dir);
        scene.push(DrawOp::FillRoundedRect {
            rect: Rect::new(dest.x - 4.0, dest.y - 4.0, 56.0, 56.0),
            radius: 8.0,
            color: card_bg,
        });
        if let Some(bitmap) = maybe_bmp {
            let opacity = if idx == 0 { pulse } else { 1.0 };
            scene.push(DrawOp::DrawBitmap {
                bitmap: *bitmap,
                dest,
                opacity,
            });
        }
    }
}

pub(crate) fn verify_box_tiles_drawn(
    hwnd: isize,
    box_idx: usize,
    anim_y: f32,
) -> Result<bool, String> {
    let dir = if box_idx > 0 {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    };
    let surface_px = capture_window_pixel_rgba(hwnd, 210, 314).map_err(|e| e.to_string())?;
    if surface_px.3 == 0 {
        return Err("empty-box surface background pixel at (210, 314) has zero alpha".to_owned());
    }
    let dest0 = mirror_rect(BOX_W, tile_rect(0, anim_y), dir);
    let card_x = (dest0.x.round() as i32 - 2).clamp(0, BOX_W as i32 - 1);
    let card_y = (dest0.y.round() as i32 + 24).clamp(0, BOX_H as i32 - 1);
    let card_px = capture_window_pixel_rgba(hwnd, card_x, card_y).map_err(|e| e.to_string())?;
    if card_px.3 == 0 {
        return Err("tile card background pixel has zero alpha".to_owned());
    }
    let surface_rgb = (surface_px.0, surface_px.1, surface_px.2);
    let card_rgb = (card_px.0, card_px.1, card_px.2);
    for tile_idx in [0usize, 5, 19] {
        let dest = mirror_rect(BOX_W, tile_rect(tile_idx, anim_y), dir);
        if !tile_interior_differs(hwnd, dest, surface_rgb, card_rgb)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn tile_interior_differs(
    hwnd: isize,
    dest: Rect,
    surface_rgb: (u8, u8, u8),
    card_rgb: (u8, u8, u8),
) -> Result<bool, String> {
    let x0 = dest.x.round() as i32;
    let y0 = dest.y.round() as i32;
    for dy in [8, 16, 24, 32, 40] {
        for dx in [8, 16, 24, 32, 40] {
            let px =
                capture_window_pixel_rgba(hwnd, x0 + dx, y0 + dy).map_err(|e| e.to_string())?;
            let rgb = (px.0, px.1, px.2);
            if px.3 > 0 && rgb != surface_rgb && rgb != card_rgb {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
