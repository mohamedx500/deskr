//! Windows M1.4 integration tests: `--center` IPC sync, isolated autostart restore, tray/hotkey/backdrop, OLE drop.
#![cfg(windows)]
#![forbid(unsafe_code)]
#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use deskr_core::{
    BoxId, Config, DesktopDocument, HotkeyAction, HotkeyChord, ItemId, MotionConfig, StateJournal,
    StoragePaths, TabId, ThemeMode,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_host::{FrameWaitHint, HostRuntimeContext, dispatch_pending_ipc};
use deskr_ipc::{ClientMode, IpcRequest, IpcResponse};
use deskr_platform::{
    AutostartManager, DragDropHost, DragModifiers, DragPayload, DropEffect, DropEffectMask,
    DropFeedback, DropTargetHandler, DropTargetHit, HotkeyHost, JsonCrashHistoryStore,
    SurfacePresentationMode, SystemMetadata, TrayHost, TrayMenuLabels, negotiate_drop_effect,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::autostart::WindowsAutostartManager;
use deskr_platform_windows::backdrop_window::DesktopBackdropWindow;
use deskr_platform_windows::desktop_window::{DesktopLayerWindow, DesktopWindowConfig};
use deskr_platform_windows::hotkeys::WindowsHotkeyHost;
use deskr_platform_windows::ipc_client::WindowsIpcClient;
use deskr_platform_windows::ipc_server::WindowsIpcServer;
use deskr_platform_windows::journal_store::WindowsJournalStore;
use deskr_platform_windows::ole_drag_drop::{
    OleStaGuard, WindowsDragDropHost, com_live_object_counts,
};
use deskr_platform_windows::security::WindowsSystemMetadata;
use deskr_platform_windows::tray_icon::WindowsTrayIcon;

static M14_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempScratch(PathBuf);

impl TempScratch {
    fn new(tag: &str) -> Self {
        let seq = M14_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("deskr_m14_{tag}_{}_{seq}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        Self(dir)
    }
}

impl Drop for TempScratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pipe_name(sid: &str, tag: &str) -> String {
    let seq = M14_SEQ.fetch_add(1, Ordering::Relaxed);
    format!(
        r"\\.\pipe\deskr-m14-{tag}-{sid}-{}-{seq}-v1",
        std::process::id()
    )
}

fn host_ctx_for_test(root: PathBuf, subkey: &str) -> HostRuntimeContext {
    HostRuntimeContext {
        host_pid: std::process::id(),
        safe_mode: false,
        safe_mode_reason: None,
        recent_crash_count: 0,
        paths: StoragePaths::from_root(root, true),
        config: Config::default(),
        motion: MotionConfig::default(),
        doc: DesktopDocument::new(8),
        store: None,
        persistence: DebouncedPersistence::default(),
        desktop_icons_hidden: false,
        boxes_visible: true,
        shutdown_requested: false,
        last_config_error: None,
        last_motion_error: None,
        last_store_notice: None,
        os_build: WindowsSystemMetadata.os_build_string(),
        log_level_handle: None,
        dump_file_count: 0,
        layout_dirty: false,
        rescan_requested: false,
        pending_events: Vec::new(),
        autostart_entry_name: "deskr".into(),
        autostart_command: Some("\"C:\\deskr.exe\" --host".into()),
        autostart_mgr: Some(Box::new(WindowsAutostartManager::with_subkey(subkey))),
        frame_wait_hint: FrameWaitHint::default(),
        wallpaper: deskr_host::HostWallpaperRuntime::default(),
        cursors: deskr_host::HostCursorRuntime::default(),
        themes: deskr_host::HostThemeRuntime::default(),
        widgets: deskr_host::HostWidgetRuntime::default(),
        catalog: deskr_host::HostCatalogRuntime::default(),
    }
}

fn spawn_test_ipc_server(
    scratch: &TempScratch,
    subkey: &str,
    pipe: &str,
    stop: &Arc<AtomicBool>,
) -> std::thread::JoinHandle<usize> {
    let mut server = WindowsIpcServer::start(pipe, None).expect("server");
    let root = scratch.0.clone();
    let subkey = subkey.to_owned();
    let stop_srv = Arc::clone(stop);
    std::thread::spawn(move || {
        let jstore = WindowsJournalStore::new(root.join("journal.json"));
        let cstore = JsonCrashHistoryStore::new(root.join("crashes.json"));
        let mut journal = StateJournal::new(1, std::process::id(), 100);
        let mut ctx = host_ctx_for_test(root, &subkey);
        let mut host = WindowsDesktopHost;
        let t0 = Instant::now();
        while !stop_srv.load(Ordering::Relaxed) {
            dispatch_pending_ipc(
                &mut ctx,
                &mut server,
                &mut host,
                &jstore,
                &mut journal,
                &cstore,
                t0.elapsed(),
                100,
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        server.stop();
        ctx.doc.state().boxes.len()
    })
}

#[test]
fn m1_4_center_ipc_wizard_and_autostart_restore_roundtrip() {
    let scratch = TempScratch::new("ipc");
    let subkey = format!(r"Software\deskr_test_m14_ipc_{}", std::process::id());
    let sid = WindowsSystemMetadata.current_user_sid().expect("sid");
    let pipe = pipe_name(&sid, "center");
    let stop = Arc::new(AtomicBool::new(false));
    let srv_thread = spawn_test_ipc_server(&scratch, &subkey, &pipe, &stop);

    let mut client = WindowsIpcClient::connect(&pipe, ClientMode::Center, 2000).expect("connect");
    let wizard = IpcRequest::ApplyFirstRunPreset {
        auto_organize: true,
        theme_mode: ThemeMode::Dark,
        locale: "ar".into(),
    };
    assert_eq!(client.request(wizard).expect("wizard"), IpcResponse::Ack);
    assert_eq!(
        client
            .request(IpcRequest::SetAutostart { enabled: true })
            .expect("auto"),
        IpcResponse::Ack
    );
    let reg = WindowsAutostartManager::with_subkey(&subkey);
    assert_eq!(
        reg.read_run_entry("deskr").expect("read reg"),
        Some("\"C:\\deskr.exe\" --host".to_owned())
    );
    assert_eq!(
        client
            .request(IpcRequest::RestoreDefaults)
            .expect("restore"),
        IpcResponse::Ack
    );
    assert_eq!(reg.read_run_entry("deskr").expect("cleared"), None);
    reg.cleanup_test_subkey();
    assert!(matches!(
        client
            .request(IpcRequest::GetDiagnosticReport)
            .expect("diag"),
        IpcResponse::DiagnosticReport { .. }
    ));
    drop(client);
    stop.store(true, Ordering::Relaxed);
    let box_count = srv_thread.join().expect("join");
    assert_eq!(box_count, 2);
}

struct ExecDropTestHandler {
    last_effect: DropEffect,
}

impl DropTargetHandler for ExecDropTestHandler {
    fn on_drag_enter(
        &mut self,
        _: isize,
        _: f32,
        _: f32,
        _: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let hit = DropTargetHit::ExecutableTile {
            box_id: BoxId(1),
            tab_id: TabId(1),
            item_id: ItemId(9),
            target_path: PathBuf::from(r"C:\Windows\notepad.exe"),
        };
        let eff = negotiate_drop_effect(allowed, modifiers, &hit);
        DropFeedback { effect: eff, hit }
    }
    fn on_drag_over(
        &mut self,
        _: isize,
        _: f32,
        _: f32,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let hit = DropTargetHit::ExecutableTile {
            box_id: BoxId(1),
            tab_id: TabId(1),
            item_id: ItemId(9),
            target_path: PathBuf::from(r"C:\Windows\notepad.exe"),
        };
        let eff = negotiate_drop_effect(allowed, modifiers, &hit);
        DropFeedback { effect: eff, hit }
    }
    fn on_drag_leave(&mut self, _: isize) {}
    fn on_drop(
        &mut self,
        _: isize,
        _: f32,
        _: f32,
        _: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let hit = DropTargetHit::ExecutableTile {
            box_id: BoxId(1),
            tab_id: TabId(1),
            item_id: ItemId(9),
            target_path: PathBuf::from(r"C:\Windows\notepad.exe"),
        };
        self.last_effect = negotiate_drop_effect(allowed, modifiers, &hit);
        DropFeedback {
            effect: self.last_effect,
            hit,
        }
    }
}

fn exercise_tray_and_hotkeys(tx: mpsc::Sender<deskr_platform::HostInputEvent>) {
    let mut tray =
        WindowsTrayIcon::create(tx.clone(), None, TrayMenuLabels::default()).expect("tray");
    tray.set_boxes_visible(false).expect("vis");
    tray.re_register().expect("reregister");

    let mut hk = WindowsHotkeyHost::create(tx, None).expect("hotkeys");
    let chord = HotkeyChord::parse("Ctrl+Alt+Shift+F12").expect("chord");
    hk.register_hotkeys(&[(HotkeyAction::ToggleBoxes, chord)])
        .expect("register");
    hk.unregister_all();
}

fn exercise_backdrop_and_ole_drop(tx: mpsc::Sender<deskr_platform::HostInputEvent>) {
    let win = DesktopLayerWindow::create(
        0,
        &DesktopWindowConfig {
            title: "deskr_m14_test_box".into(),
            x: -32_000,
            y: -32_000,
            width: 240,
            height: 180,
            presentation: SurfacePresentationMode::DirectComposition,
            corner_radius_px: 12,
        },
    )
    .expect("layer win");
    let area = deskr_core::RectI32::new(-32_000, -32_000, 640, 480);
    let bd = DesktopBackdropWindow::create(0, area, tx, None).expect("backdrop");
    let _bd_hwnd = bd.raw_hwnd();

    let mut dnd = WindowsDragDropHost::default();
    let hwnd = win.raw_hwnd();
    let handler = Box::new(ExecDropTestHandler {
        last_effect: DropEffect::None,
    });
    dnd.register_drop_target(hwnd, handler)
        .expect("register drop target");
    let mods = DragModifiers {
        shift: true,
        primary_button: true,
        ..DragModifiers::default()
    };
    let eff = dnd
        .probe_registered_drop_target_roundtrip(
            hwnd,
            &[PathBuf::from(r"C:\Windows\win.ini")],
            mods,
            DropEffectMask::ALL,
            (100, 100),
            false,
        )
        .expect("probe drop");
    assert_eq!(
        eff,
        DropEffect::Copy,
        "Shift+drop on ExecutableTile must force Copy"
    );
    dnd.revoke_drop_target(hwnd).expect("revoke");
    win.request_close();
    win.pump_messages_for(Duration::from_millis(20));
}

#[test]
fn m1_4_tray_hotkeys_backdrop_and_ole_exec_drop_zero_leaks() {
    let _ole = OleStaGuard::init().expect("OLE STA");
    let (tx, _rx) = mpsc::channel();
    {
        exercise_tray_and_hotkeys(tx.clone());
        exercise_backdrop_and_ole_drop(tx);
    }
    assert!(com_live_object_counts().all_zero(), "COM refcounts leaked");
}
