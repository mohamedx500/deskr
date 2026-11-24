//! Spike S3 OLE Drag-and-Drop (`Explorer <-> deskr`) interop & COM safety verification.

use std::path::PathBuf;

use deskr_core::{BoxId, ItemId, TabId};
use deskr_platform::{
    DesktopHost, DragDropHost, DragModifiers, DragOutOutcome, DragPayload, DropEffect,
    DropEffectMask, DropFeedback, DropTargetHandler, DropTargetHit, SurfacePresentationMode,
    negotiate_drop_effect,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_window::{
    DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
};
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::ole_drag_drop::{
    OleStaGuard, WindowsDragDropHost, com_live_object_counts, probe_shell_folder_drop_target,
    probe_window_nchittest, run_self_canceling_do_drag_drop,
};
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    Color, DrawOp, FrameScene, LayoutDirection, NativeSurfaceHandle, Rect, RendererBackend,
    SurfaceConfig,
};

use crate::fixture::create_s3_corpus;
use crate::metrics::run_idle_measurement;

struct SpikeDropHandler {
    exe_path: PathBuf,
    last_paths: Vec<PathBuf>,
    leave_count: u32,
    drop_count: u32,
}

impl SpikeDropHandler {
    fn resolve_hit(&self, x_dip: f32, y_dip: f32) -> DropTargetHit {
        if !(0.0..=320.0).contains(&x_dip) || !(0.0..=220.0).contains(&y_dip) {
            return DropTargetHit::None;
        }
        if x_dip < 100.0 && y_dip < 100.0 {
            DropTargetHit::ExecutableTile {
                box_id: BoxId(1),
                tab_id: TabId(1),
                item_id: ItemId(1),
                target_path: self.exe_path.clone(),
            }
        } else {
            DropTargetHit::BoxInsertion {
                box_id: BoxId(1),
                tab_id: TabId(1),
                insert_index: None,
                preferred_effect: DropEffect::Move,
                is_virtual_box: false,
            }
        }
    }
}

impl DropTargetHandler for SpikeDropHandler {
    fn on_drag_enter(
        &mut self,
        _hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        payload: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let DragPayload::Files(paths) = payload;
        self.last_paths = paths.clone();
        let hit = self.resolve_hit(x_dip, y_dip);
        let effect = negotiate_drop_effect(allowed, modifiers, &hit);
        DropFeedback { effect, hit }
    }

    fn on_drag_over(
        &mut self,
        _hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let hit = self.resolve_hit(x_dip, y_dip);
        let effect = negotiate_drop_effect(allowed, modifiers, &hit);
        DropFeedback { effect, hit }
    }

    fn on_drag_leave(&mut self, _hwnd: isize) {
        self.leave_count = self.leave_count.saturating_add(1);
    }

    fn on_drop(
        &mut self,
        _hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        payload: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let DragPayload::Files(paths) = payload;
        self.last_paths = paths.clone();
        self.drop_count = self.drop_count.saturating_add(1);
        let hit = self.resolve_hit(x_dip, y_dip);
        let effect = negotiate_drop_effect(allowed, modifiers, &hit);
        DropFeedback { effect, hit }
    }
}

pub fn run_ole_mode() -> Result<(), String> {
    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let _ole = OleStaGuard::init().map_err(|e| e.to_string())?;
    let corpus = create_s3_corpus()?;
    let hierarchy = WindowsDesktopHost
        .detect_desktop_hierarchy()
        .map_err(|e| e.to_string())?;

    let cfg = DesktopWindowConfig {
        title: "deskr_s3_ole_box".into(),
        x: 160,
        y: 160,
        width: 320,
        height: 220,
        presentation: SurfacePresentationMode::DirectComposition,
        corner_radius_px: 12,
    };
    let win =
        DesktopLayerWindow::create(hierarchy.desktop_root_hwnd, &cfg).map_err(|e| e.to_string())?;
    let renderer = init_surface(win.raw_hwnd())?;

    let nchittest_ok = verify_nchittest(win.raw_hwnd());
    let mut dnd_host = WindowsDragDropHost::default();
    let handler = Box::new(SpikeDropHandler {
        exe_path: PathBuf::from(r"C:\Windows\System32\notepad.exe"),
        last_paths: Vec::new(),
        leave_count: 0,
        drop_count: 0,
    });
    dnd_host
        .register_drop_target(win.raw_hwnd(), handler)
        .map_err(|e| e.to_string())?;

    let payloads = vec![corpus.items[6].clone(), corpus.unicode_file.clone()];
    let (roundtrip_ok, exe_tile_safe, leave_ok) =
        verify_explorer_to_deskr(&dnd_host, win.raw_hwnd(), &payloads)?;
    let (shell_ok, cancel_ok) = verify_deskr_to_explorer(&corpus)?;

    // Test WM_CLOSE revoking OLE drop target before Rust drop.
    win.request_close();
    pump_pending_messages();
    drop(dnd_host);
    drop(renderer);
    drop(win);
    drop(corpus);
    pump_pending_messages();
    let _ = wait_idle_pumping_messages(std::time::Duration::from_millis(1500));

    let (idle_cpu_pct, wakeups, _, _, _) = run_idle_measurement()?;
    let com_zero = com_live_object_counts().all_zero();
    println!(
        "S3_OLE_RESULT nchittest_ok={nchittest_ok} roundtrip_ok={roundtrip_ok} exe_tile_safe={exe_tile_safe} leave_ok={leave_ok} shell_ok={shell_ok} cancel_ok={cancel_ok} com_zero={com_zero} idle_cpu_pct={idle_cpu_pct:.3} wakeups={wakeups}"
    );
    Ok(())
}

fn init_surface(hwnd: isize) -> Result<D2dRenderer, String> {
    let mut renderer = D2dRenderer::new().map_err(|e| e.to_string())?;
    let sid = renderer
        .create_surface(
            NativeSurfaceHandle(hwnd),
            SurfaceConfig {
                width: 320,
                height: 220,
                dpi: 96.0,
                premultiplied_alpha: true,
            },
        )
        .map_err(|e| e.to_string())?;
    let mut scene = FrameScene::with_capacity(320.0, 220.0, LayoutDirection::Ltr, 1);
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, 320.0, 220.0),
        radius: 12.0,
        color: Color::rgba(24, 28, 34, 220),
    });
    renderer
        .render_frame(sid, &scene)
        .map_err(|e| e.to_string())?;
    Ok(renderer)
}

fn verify_nchittest(hwnd: isize) -> bool {
    let (inside, htclient, httransparent) = probe_window_nchittest(hwnd, 160 + 160, 160 + 110);
    let (corner, _, _) = probe_window_nchittest(hwnd, 160 + 1, 160 + 1);
    inside == htclient && corner == httransparent
}

fn verify_explorer_to_deskr(
    host: &WindowsDragDropHost,
    hwnd: isize,
    payloads: &[PathBuf],
) -> Result<(bool, bool, bool), String> {
    let box_pt = (160 + 200, 160 + 150);
    let probe = |ctrl, shift, alt, pt, leave| {
        let mods = DragModifiers {
            ctrl,
            shift,
            alt,
            ..Default::default()
        };
        host.probe_registered_drop_target_roundtrip(
            hwnd,
            payloads,
            mods,
            DropEffectMask::ALL,
            pt,
            leave,
        )
        .map_err(|e| e.to_string())
    };
    let copy_eff = probe(true, false, false, box_pt, false)?;
    let move_eff = probe(false, true, false, box_pt, false)?;
    let link_eff = probe(false, false, true, box_pt, false)?;
    let leave_eff = probe(false, false, false, box_pt, true)?;
    let exe_eff = probe(false, true, false, (160 + 40, 160 + 40), false)?;
    Ok((
        copy_eff == DropEffect::Copy
            && move_eff == DropEffect::Move
            && link_eff == DropEffect::Link,
        exe_eff == DropEffect::Copy,
        leave_eff == DropEffect::None,
    ))
}

fn verify_deskr_to_explorer(corpus: &crate::fixture::S3Corpus) -> Result<(bool, bool), String> {
    let paths = vec![corpus.unicode_file.clone(), corpus.items[6].clone()];
    let shell_eff =
        probe_shell_folder_drop_target(&corpus.drop_folder, &paths).map_err(|e| e.to_string())?;
    let drag_out =
        run_self_canceling_do_drag_drop(&paths, DropEffectMask::ALL).map_err(|e| e.to_string())?;
    Ok((
        shell_eff == DropEffect::Copy,
        drag_out == DragOutOutcome::Cancelled,
    ))
}
