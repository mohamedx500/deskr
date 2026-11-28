//! DirectComposition batching regression tests using live WARP surfaces.

use std::sync::atomic::{AtomicU64, Ordering};

use deskr_ui_kit::{
    Color, DrawOp, FrameScene, LayoutDirection, NativeSurfaceHandle, Rect, RendererBackend,
    SurfaceConfig,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HBITMAP, HDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, PW_RENDERFULLCONTENT, RegisterClassW,
    UnregisterClassW, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_POPUP, WS_VISIBLE,
};
use windows::core::PCWSTR;

use crate::D2dRenderer;

static TEST_CLASS_SEQ: AtomicU64 = AtomicU64::new(1);

struct TestDcompWindow {
    hwnd: HWND,
    class_name: Vec<u16>,
    hinstance: HINSTANCE,
}

impl TestDcompWindow {
    fn create(width: i32, height: i32) -> Self {
        // SAFETY: `GetModuleHandleW(None)` returns the current executable module handle.
        let module = unsafe { GetModuleHandleW(None) };
        let Ok(hmodule) = module else {
            panic!("GetModuleHandleW failed");
        };
        let hinstance: HINSTANCE = hmodule.into();
        let seq = TEST_CLASS_SEQ.fetch_add(1, Ordering::Relaxed);
        let class_name: Vec<u16> = format!("DeskrD2dBatchTest_{}_{seq}", std::process::id())
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(def_wndproc),
            hInstance: hinstance,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        // SAFETY: `wc` points to a null-terminated class name and valid `DefWindowProcW`.
        let atom = unsafe { RegisterClassW(&wc) };
        assert_ne!(atom, 0, "RegisterClassW failed");
        // SAFETY: Creates a hidden-from-taskbar `WS_EX_NOREDIRECTIONBITMAP` test window.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(class_name.as_ptr()),
                WS_POPUP | WS_VISIBLE,
                -32_000,
                -32_000,
                width,
                height,
                None,
                None,
                Some(hinstance),
                None,
            )
        };
        let Ok(hwnd) = hwnd else {
            panic!("CreateWindowExW failed");
        };
        Self {
            hwnd,
            class_name,
            hinstance,
        }
    }

    fn raw_hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }
}

impl Drop for TestDcompWindow {
    fn drop(&mut self) {
        // SAFETY: `hwnd` and `class_name` belong exclusively to this test instance.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(PCWSTR(self.class_name.as_ptr()), Some(self.hinstance));
        }
    }
}

// SAFETY: Standard Win32 default window procedure forwarding.
unsafe extern "system" fn def_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Forwards all messages to `DefWindowProcW`.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

struct DibCapture {
    mem_dc: HDC,
    dib: HBITMAP,
    bits: *mut std::ffi::c_void,
}

impl Drop for DibCapture {
    fn drop(&mut self) {
        // SAFETY: Releases locally owned GDI DIB and memory DC once.
        unsafe {
            let _ = DeleteObject(self.dib.into());
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

fn capture_center_rgba(hwnd: HWND, width: i32, height: i32) -> (u8, u8, u8, u8) {
    // SAFETY: Creates a memory DC compatible with the screen.
    let mem_dc = unsafe { CreateCompatibleDC(None) };
    assert!(!mem_dc.is_invalid(), "CreateCompatibleDC failed");
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let dib = {
        // SAFETY: Allocates a top-down 32bpp DIB section sized `width * height`.
        unsafe { CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &raw mut bits, None, 0) }
    };
    let Ok(dib) = dib else {
        // SAFETY: Cleans up `mem_dc` if `CreateDIBSection` fails.
        unsafe {
            let _ = DeleteDC(mem_dc);
        };
        panic!("CreateDIBSection failed");
    };
    let guard = DibCapture { mem_dc, dib, bits };
    // SAFETY: Selects `dib` into `mem_dc`, renders `hwnd`, and restores the previous object.
    let ok = unsafe {
        let old = SelectObject(guard.mem_dc, guard.dib.into());
        let res = PrintWindow(hwnd, guard.mem_dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT));
        let _ = SelectObject(guard.mem_dc, old);
        res
    };
    assert!(ok.as_bool(), "PrintWindow failed");
    assert!(!guard.bits.is_null(), "DIB bits null");
    let idx = ((height / 2) as usize) * (width as usize) + ((width / 2) as usize);
    // SAFETY: `bits` contains `width * height` `u32` BGRA pixels.
    let px = unsafe { *guard.bits.cast::<u32>().add(idx) };
    (
        ((px >> 16) & 0xFF) as u8,
        ((px >> 8) & 0xFF) as u8,
        (px & 0xFF) as u8,
        ((px >> 24) & 0xFF) as u8,
    )
}

fn solid_scene(w: f32, h: f32, color: Color, dirty_rect: Option<Rect>) -> FrameScene {
    let mut scene = FrameScene::with_capacity(w, h, LayoutDirection::Ltr, 1);
    scene.dirty_rect = dirty_rect;
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, w, h),
        radius: 0.0,
        color,
    });
    scene
}

#[test]
fn zero_dirty_render_frame_preserves_pending_deferred_commit() {
    let mut renderer = match D2dRenderer::new_warp() {
        Ok(r) => r,
        Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
    };
    let w1 = TestDcompWindow::create(64, 64);
    let w2 = TestDcompWindow::create(64, 64);
    let cfg = SurfaceConfig {
        width: 64,
        height: 64,
        dpi: 96.0,
        premultiplied_alpha: true,
    };
    let s1 = renderer
        .create_surface(NativeSurfaceHandle(w1.raw_hwnd()), cfg)
        .unwrap_or_else(|e| panic!("create s1: {e}"));
    let s2 = renderer
        .create_surface(NativeSurfaceHandle(w2.raw_hwnd()), cfg)
        .unwrap_or_else(|e| panic!("create s2: {e}"));

    let green = solid_scene(64.0, 64.0, Color::rgba(0, 255, 0, 255), None);
    let red = solid_scene(64.0, 64.0, Color::rgba(255, 0, 0, 255), None);
    let zero_dirty = solid_scene(
        64.0,
        64.0,
        Color::rgba(0, 0, 255, 255),
        Some(Rect::new(0.0, 0.0, 0.0, 0.0)),
    );

    assert!(renderer.render_frame(s1, &green).is_ok());
    assert_eq!(capture_center_rgba(w1.hwnd, 64, 64), (0, 255, 0, 255));

    let deferred_stats = renderer
        .render_frame_deferred(s1, &red)
        .unwrap_or_else(|e| panic!("render_frame_deferred: {e}"));
    assert!(deferred_stats.dirty_area_px > 0);
    assert!(renderer.pending_commit);

    let empty_stats = renderer
        .render_frame(s2, &zero_dirty)
        .unwrap_or_else(|e| panic!("render_frame zero_dirty: {e}"));
    assert_eq!(empty_stats.dirty_area_px, 0);
    assert!(
        renderer.pending_commit,
        "zero-dirty render_frame must not drop prior pending_commit"
    );

    assert!(renderer.commit_batch().is_ok());
    assert!(!renderer.pending_commit);
    assert_eq!(capture_center_rgba(w1.hwnd, 64, 64), (255, 0, 0, 255));
}

#[test]
fn nonzero_render_frame_commits_prior_deferred_and_clears_pending() {
    let mut renderer = match D2dRenderer::new_warp() {
        Ok(r) => r,
        Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
    };
    let w1 = TestDcompWindow::create(64, 64);
    let w2 = TestDcompWindow::create(64, 64);
    let cfg = SurfaceConfig {
        width: 64,
        height: 64,
        dpi: 96.0,
        premultiplied_alpha: true,
    };
    let s1 = renderer
        .create_surface(NativeSurfaceHandle(w1.raw_hwnd()), cfg)
        .unwrap_or_else(|e| panic!("create s1: {e}"));
    let s2 = renderer
        .create_surface(NativeSurfaceHandle(w2.raw_hwnd()), cfg)
        .unwrap_or_else(|e| panic!("create s2: {e}"));

    let red = solid_scene(64.0, 64.0, Color::rgba(255, 0, 0, 255), None);
    let blue = solid_scene(64.0, 64.0, Color::rgba(0, 0, 255, 255), None);

    assert!(renderer.render_frame_deferred(s1, &red).is_ok());
    assert!(renderer.pending_commit);
    let stats = renderer
        .render_frame(s2, &blue)
        .unwrap_or_else(|e| panic!("render_frame s2: {e}"));
    assert!(stats.dirty_area_px > 0);
    assert!(!renderer.pending_commit);
    assert_eq!(capture_center_rgba(w1.hwnd, 64, 64), (255, 0, 0, 255));
    assert_eq!(capture_center_rgba(w2.hwnd, 64, 64), (0, 0, 255, 255));
}
