//! WARP offscreen golden pixel/readback tests (Light, Dark, HC, English LTR, Arabic RTL, multi-DPI).
#![allow(clippy::expect_used)]

use std::mem::ManuallyDrop;

use deskr_core::{BoxId, BoxViewKind, IconSize, ItemId, TabId, TitleVisibility, ViewMode};
use deskr_ui_kit::{
    BitmapPixelFormat, BitmapUpload, BoxBackdropView, BoxItemView, BoxSceneInput, BoxTabPillView,
    Color, DesignTokens, DrawOp, FrameScene, LayoutDirection, Rect, RendererBackend,
    build_box_scene,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_MAP_OPTIONS_READ,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Bitmap1,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::Matrix3x2;

use crate::D2dRenderer;

fn render_and_readback_bgra(scene: &FrameScene, dpi: f32) -> (u32, u32, Vec<u8>) {
    let mut renderer = D2dRenderer::new_warp().expect("WARP renderer");
    render_with_renderer_bgra(&mut renderer, scene, dpi)
}

fn render_with_renderer_bgra(
    renderer: &mut D2dRenderer,
    scene: &FrameScene,
    dpi: f32,
) -> (u32, u32, Vec<u8>) {
    let dev = renderer.device.as_ref().expect("device");
    let scale = dpi / 96.0;
    let w = (scene.width * scale).round().max(1.0) as u32;
    let h = (scene.height * scale).round().max(1.0) as u32;
    let target_props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        colorContext: ManuallyDrop::new(None),
    };
    let size = D2D_SIZE_U {
        width: w,
        height: h,
    };
    // SAFETY: Creates offscreen WARP device context.
    let dc = unsafe {
        dev._d2d_device
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
    }
    .expect("CreateDeviceContext");
    let target: ID2D1Bitmap1 =
        // SAFETY: Creates offscreen render target bitmap.
        unsafe { dc.CreateBitmap(size, None, 0, &target_props) }.expect("CreateBitmap target");
    // SAFETY: Binds `target`, clears to transparent, draws `scene.ops`, and ends draw.
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(dpi, dpi);
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
    }
    crate::draw::render_ops(
        &dc,
        &dev.dwrite_factory,
        &mut renderer.fmt_cache,
        &renderer.bitmaps,
        dpi,
        &scene.ops,
        Matrix3x2::identity(),
    )
    .expect("render_ops");
    // SAFETY: Ends draw session opened above.
    unsafe { dc.EndDraw(None, None) }.expect("EndDraw");
    let out = readback_bitmap_bgra(&dc, &target, size, target_props.pixelFormat, dpi);
    (w, h, out)
}

fn readback_bitmap_bgra(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    target: &ID2D1Bitmap1,
    size: D2D_SIZE_U,
    pixel_format: D2D1_PIXEL_FORMAT,
    dpi: f32,
) -> Vec<u8> {
    let read_props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: pixel_format,
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        colorContext: ManuallyDrop::new(None),
    };
    let staging: ID2D1Bitmap1 =
        // SAFETY: Creates staging bitmap and copies GPU target to CPU-readable memory.
        unsafe { dc.CreateBitmap(size, None, 0, &read_props) }.expect("CreateBitmap staging");
    // SAFETY: Copies from `target` to `staging`.
    unsafe { staging.CopyFromBitmap(None, target, None) }.expect("CopyFromBitmap");
    // SAFETY: Maps `staging` pixels for readback and unmaps immediately after copying.
    let mapped = unsafe { staging.Map(D2D1_MAP_OPTIONS_READ) }.expect("Map");
    let w = size.width;
    let h = size.height;
    let mut out = vec![0u8; (w * h * 4) as usize];
    for row in 0..h {
        let src_off = (row * mapped.pitch) as usize;
        let dst_off = (row * w * 4) as usize;
        let src_row =
            // SAFETY: `mapped.bits` is valid for `h * mapped.pitch` bytes while mapped.
            unsafe { std::slice::from_raw_parts(mapped.bits.add(src_off), (w * 4) as usize) };
        out[dst_off..dst_off + (w * 4) as usize].copy_from_slice(src_row);
    }
    // SAFETY: Pairs with `staging.Map`.
    unsafe { staging.Unmap() }.expect("Unmap");
    out
}

fn pixel_at(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

fn sample_items(dir: LayoutDirection) -> [BoxItemView<'static>; 2] {
    [
        BoxItemView {
            id: ItemId(1),
            label: if dir == LayoutDirection::Rtl {
                "ملف"
            } else {
                "Alpha"
            },
            icon: None,
            is_missing: false,
            is_selected: true,
            is_focused: true,
            hover_alpha: 0.0,
            is_renaming: false,
            is_executable: false,
            is_drop_target: false,
        },
        BoxItemView {
            id: ItemId(2),
            label: "Beta",
            icon: None,
            is_missing: true,
            is_selected: false,
            is_focused: false,
            hover_alpha: 0.0,
            is_renaming: false,
            is_executable: true,
            is_drop_target: false,
        },
    ]
}

fn sample_tabs(dir: LayoutDirection) -> [BoxTabPillView<'static>; 2] {
    let (a, b) = if dir == LayoutDirection::Rtl {
        ("الوسائط", "الصور")
    } else {
        ("Media", "Pictures")
    };
    [
        BoxTabPillView {
            id: TabId(1),
            label: a,
        },
        BoxTabPillView {
            id: TabId(2),
            label: b,
        },
    ]
}

fn build_sample_box_scene(
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    title: &str,
) -> FrameScene {
    let tabs = sample_tabs(dir);
    let items = sample_items(dir);
    let view = ViewMode {
        kind: BoxViewKind::Grid,
        icon_size: IconSize::Medium,
        show_names: true,
    };
    let input = BoxSceneInput {
        box_id: BoxId(1),
        title,
        width: 340.0,
        height: 240.0,
        animated_height: 240.0,
        surface_opacity: 0.9,
        rolled_up: false,
        frozen: false,
        title_visibility: TitleVisibility::Always,
        pointer_inside: true,
        box_color_rgb: None,
        title_font_family: None,
        title_font_size_dip: None,
        backdrop: None,
        tabs: &tabs,
        active_tab: TabId(1),
        tab_switch_progress: 1.0,
        tab_renaming: false,
        items: &items,
        view: &view,
        scroll_offset_dip: 0.0,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter...",
        empty_hint: "Drop files here",
        rubber_band: None,
        drag_over_box: false,
    };
    let mut scene = FrameScene::default();
    let _hit = build_box_scene(&input, tokens, dir, locale, &mut scene);
    scene
}

#[test]
fn golden_warp_renders_themes_rtl_and_multi_dpi() {
    let accent = Color::rgb(0x00, 0x78, 0xD4);
    let dark = DesignTokens::dark(accent, false);
    let light = DesignTokens::light(accent, false);
    let hc = DesignTokens::high_contrast(accent, false);
    let rtl_dark = DesignTokens::dark(accent, true);

    let s_dark = build_sample_box_scene(&dark, LayoutDirection::Ltr, "en-US", "Media Box");
    let s_light = build_sample_box_scene(&light, LayoutDirection::Ltr, "en-US", "Media Box");
    let s_hc = build_sample_box_scene(&hc, LayoutDirection::Ltr, "en-US", "Media Box");
    let s_rtl = build_sample_box_scene(
        &rtl_dark,
        LayoutDirection::Rtl,
        "ar",
        "مرحبا deskr 2026 - الصناديق",
    );

    let (w96, h96, px_dark) = render_and_readback_bgra(&s_dark, 96.0);
    let (_, _, px_light) = render_and_readback_bgra(&s_light, 96.0);
    let (_, _, px_hc) = render_and_readback_bgra(&s_hc, 96.0);
    let (_, _, px_rtl) = render_and_readback_bgra(&s_rtl, 96.0);
    let (w144, h144, px_144) = render_and_readback_bgra(&s_dark, 144.0);
    let (w192, h192, px_192) = render_and_readback_bgra(&s_dark, 192.0);

    assert_eq!((w96, h96), (340, 240));
    assert_eq!((w144, h144), (510, 360));
    assert_eq!((w192, h192), (680, 480));

    // Rounded corner outside mask must stay transparent.
    assert_eq!(pixel_at(&px_dark, w96, 0, 0)[3], 0);
    // Center interior must be non-transparent and differ across themes + LTR/RTL.
    assert!(pixel_at(&px_dark, w96, 170, 120)[3] > 0);
    assert!(pixel_at(&px_144, w144, 255, 180)[3] > 0);
    assert!(pixel_at(&px_192, w192, 340, 240)[3] > 0);
    assert_ne!(px_dark, px_light);
    assert_ne!(px_dark, px_hc);
    assert_ne!(px_dark, px_rtl);
    // High contrast center pixel background is pure black opaque.
    assert_eq!(pixel_at(&px_hc, w96, 170, 220), [0, 0, 0, 255]);
}

#[test]
fn golden_warp_fill_rounded_bitmap_preserves_transparent_corners_and_src_crop() {
    let mut renderer = D2dRenderer::new_warp().expect("WARP renderer");
    // 64x64 two-tone bitmap: top half pure blue [255, 0, 0, 255], bottom half pure red [0, 0, 255, 255].
    let mut pixels = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for _x in 0..64 {
            if y < 32 {
                pixels.extend_from_slice(&[255, 0, 0, 255]);
            } else {
                pixels.extend_from_slice(&[0, 0, 255, 255]);
            }
        }
    }
    let bmp_id = renderer
        .upload_bitmap(BitmapUpload {
            width: 64,
            height: 64,
            stride: 64 * 4,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &pixels,
        })
        .expect("upload bitmap");

    let mut scene = FrameScene::with_capacity(320.0, 120.0, LayoutDirection::Ltr, 2);
    scene.push(DrawOp::FillRoundedBitmap {
        bitmap: bmp_id,
        src: Some(Rect::new(0.0, 0.0, 64.0, 32.0)),
        dest: Rect::new(0.0, 0.0, 320.0, 120.0),
        radius: 12.0,
        opacity: 1.0,
    });
    let (w, _h, out) = render_with_renderer_bgra(&mut renderer, &scene, 144.0);

    // Corner outside rounded mask stays alpha == 0.
    assert_eq!(pixel_at(&out, w, 0, 0)[3], 0);
    // Bottom-half of rendered box still samples top blue half of bitmap because src=(0,0,64,32).
    assert_eq!(pixel_at(&out, w, 240, 160), [255, 0, 0, 255]);

    // Also ensure BoxBackdropView compiles cleanly in scene construction.
    let _backdrop_hint = BoxBackdropView {
        bitmap: bmp_id,
        src: None,
    };
}

#[test]
fn golden_warp_fill_rounded_bitmap_nonzero_dest_and_partial_opacity() {
    let mut renderer = D2dRenderer::new_warp().expect("WARP renderer");
    // 64x64 two-tone bitmap: top half blue [255,0,0,255], bottom half green [0,255,0,255].
    let mut pixels = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for _x in 0..64 {
            if y < 32 {
                pixels.extend_from_slice(&[255, 0, 0, 255]);
            } else {
                pixels.extend_from_slice(&[0, 255, 0, 255]);
            }
        }
    }
    let bmp_id = renderer
        .upload_bitmap(BitmapUpload {
            width: 64,
            height: 64,
            stride: 64 * 4,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &pixels,
        })
        .expect("upload bitmap");

    let mut scene = FrameScene::with_capacity(240.0, 160.0, LayoutDirection::Ltr, 1);
    scene.push(DrawOp::FillRoundedBitmap {
        bitmap: bmp_id,
        src: Some(Rect::new(0.0, 32.0, 64.0, 32.0)),
        dest: Rect::new(40.0, 20.0, 160.0, 80.0),
        radius: 12.0,
        opacity: 0.5,
    });
    let (w, _h, out) = render_with_renderer_bgra(&mut renderer, &scene, 96.0);

    // Pixels outside `dest` and at `dest` rounded corner remain fully transparent.
    assert_eq!(pixel_at(&out, w, 10, 10)[3], 0);
    assert_eq!(pixel_at(&out, w, 40, 20)[3], 0);
    // Center of `dest` (120, 60) samples bottom green half at ~50% premultiplied opacity.
    let mid = pixel_at(&out, w, 120, 60);
    assert_eq!(mid[0], 0);
    assert!((125..=130).contains(&mid[1]), "green={}", mid[1]);
    assert_eq!(mid[2], 0);
    assert!((125..=130).contains(&mid[3]), "alpha={}", mid[3]);
}
