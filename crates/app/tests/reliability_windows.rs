//! Integration tests for single-instance mutex and SID-ACL named-pipe IPC.
#![cfg(windows)]
#![forbid(unsafe_code)]

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use deskr_core::brand::mutex_name;
use deskr_core::{
    BoxPlacement, Config, DesktopDocument, MotionConfig, RectDip, StateJournal, StoragePaths,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_host::{HostRuntimeContext, dispatch_pending_ipc};
use deskr_ipc::{
    ClientMode, IpcEnvelope, IpcErrorCode, IpcEvent, IpcPayload, IpcRequest, IpcResponse,
    MAX_FRAME_BYTES, PROTOCOL_VERSION, decode_wire_frame, encode_wire_frame, read_frame,
};
use deskr_platform::{
    DesktopHost, DesktopIconState, IpcClient, IpcServer, JsonCrashHistoryStore, PlatformError,
    SingleInstanceLock, SingleInstanceOutcome, SystemMetadata,
};
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::ipc_client::WindowsIpcClient;
use deskr_platform_windows::ipc_server::WindowsIpcServer;
use deskr_platform_windows::journal_store::WindowsJournalStore;
use deskr_platform_windows::security::WindowsSystemMetadata;
use deskr_platform_windows::single_instance::WindowsSingleInstanceLock;

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> anyhow::Result<Self> {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "deskr_rel_test_{label}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct DummyHost;

impl DesktopHost for DummyHost {
    fn backend_name(&self) -> &'static str {
        "test-dummy"
    }

    fn register_box_surface(&mut self, _box_id: deskr_core::BoxId) -> Result<(), PlatformError> {
        Ok(())
    }

    fn desktop_icon_state(&self) -> Result<DesktopIconState, PlatformError> {
        Ok(DesktopIconState {
            registry_hide_icons: Some(0),
            shell_hide_icons: false,
            defview_visible: true,
            listview_visible: true,
        })
    }

    fn set_desktop_icons_visible(&mut self, _visible: bool) -> Result<(), PlatformError> {
        Ok(())
    }
}

fn test_pipe_name(sid: &str, tag: &str) -> String {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    format!(
        r"\\.\pipe\deskr-test-{tag}-{sid}-{}-{seq}-v1",
        std::process::id()
    )
}

fn make_ctx(dir: &TempDirGuard, safe_mode: bool, crashes: u32) -> HostRuntimeContext {
    HostRuntimeContext {
        host_pid: std::process::id(),
        safe_mode,
        safe_mode_reason: safe_mode.then(|| "3 crashes in 300s".to_owned()),
        recent_crash_count: crashes,
        paths: StoragePaths::from_root(dir.0.clone(), true),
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
        autostart_command: None,
        autostart_mgr: None,
        frame_wait_hint: deskr_host::FrameWaitHint::default(),
        wallpaper: deskr_host::HostWallpaperRuntime::default(),
        cursors: deskr_host::HostCursorRuntime::default(),
        themes: deskr_host::HostThemeRuntime::default(),
        widgets: deskr_host::HostWidgetRuntime::default(),
        catalog: deskr_host::HostCatalogRuntime::default(),
    }
}

fn pump_ipc_until_done(
    server: &mut WindowsIpcServer,
    ctx: &mut HostRuntimeContext,
    jstore: &WindowsJournalStore,
    journal: &mut StateJournal,
    cstore: &JsonCrashHistoryStore,
    stop: &Arc<AtomicBool>,
) {
    let mut dummy = DummyHost;
    while !stop.load(Ordering::SeqCst) {
        dispatch_pending_ipc(
            ctx,
            server,
            &mut dummy,
            jstore,
            journal,
            cstore,
            Duration::from_secs(1),
            1_700_000_000,
        );
        let _ = wait_idle_pumping_messages(Duration::from_millis(5));
    }
}

#[test]
fn single_instance_mutex_blocks_duplicate_and_releases_on_drop() -> anyhow::Result<()> {
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!("{}-t{seq}", mutex_name(&sid));
    let first = WindowsSingleInstanceLock.try_acquire(&name)?;
    assert!(matches!(first, SingleInstanceOutcome::Acquired(_)));
    let second = WindowsSingleInstanceLock.try_acquire(&name)?;
    assert!(matches!(second, SingleInstanceOutcome::AlreadyRunning));
    drop(first);
    let third = WindowsSingleInstanceLock.try_acquire(&name)?;
    assert!(matches!(third, SingleInstanceOutcome::Acquired(_)));
    Ok(())
}

#[test]
fn sid_acl_named_pipe_roundtrip_dacl_events_and_malformed_rejection() -> anyhow::Result<()> {
    let dir = TempDirGuard::new("ipc")?;
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let pipe = test_pipe_name(&sid, "rt");
    let mut server = WindowsIpcServer::start(&pipe, None)?;
    let dacl = server.dacl_sddl()?;
    assert_dacl_grants_exclusively_to_user(&dacl, &sid);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);
    let pipe_c = pipe.clone();
    let mut ctx = make_ctx(&dir, true, 3);

    struct StopOnDrop(Arc<AtomicBool>);
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    let client_handle = std::thread::spawn(move || {
        let _guard = StopOnDrop(stop_srv);
        exercise_ipc_client_roundtrip(&pipe_c)
    });
    let jstore = WindowsJournalStore::new(dir.0.join("journal.json"));
    let cstore = JsonCrashHistoryStore::new(dir.0.join("crash_history.json"));
    let mut journal = StateJournal::new(1, std::process::id(), 1_700_000_000);
    pump_ipc_until_done(&mut server, &mut ctx, &jstore, &mut journal, &cstore, &stop);
    let client_res = client_handle
        .join()
        .map_err(|_| anyhow::anyhow!("client thread panicked"))?;
    client_res?;

    verify_pipe_rejects_bad_version_and_oversized(&pipe)
}

fn exercise_ipc_client_roundtrip(pipe: &str) -> anyhow::Result<()> {
    let mut client = WindowsIpcClient::connect(pipe, ClientMode::Center, 2000)?;
    assert_eq!(client.request(IpcRequest::Ping)?, IpcResponse::Pong);
    let IpcResponse::HostStatus(st) = client.request(IpcRequest::GetHostStatus)? else {
        anyhow::bail!("expected HostStatus");
    };
    assert!(st.safe_mode && st.recent_crash_count == 3);
    let IpcResponse::DiagnosticReport { text } = client.request(IpcRequest::GetDiagnosticReport)?
    else {
        anyhow::bail!("expected DiagnosticReport");
    };
    if let Ok(user) = std::env::var("USERNAME")
        && !user.is_empty()
    {
        assert!(!text.contains(&user), "PII username leaked: {text}");
    }
    assert_eq!(client.request(IpcRequest::ClearSafeMode)?, IpcResponse::Ack);
    let boxed = client.request(IpcRequest::CreateBox {
        title: "Tools".into(),
        placement: BoxPlacement {
            monitor_id: "M1".into(),
            rect_dip: RectDip {
                x: 10.0,
                y: 10.0,
                width: 240.0,
                height: 180.0,
            },
            z_order: 0,
            frozen: false,
            rolled_up: false,
            visible: true,
            ..BoxPlacement::default()
        },
    })?;
    assert!(matches!(boxed, IpcResponse::BoxCreated { .. }));
    let _ = wait_idle_pumping_messages(Duration::from_millis(20));
    assert!(matches!(
        client.request(IpcRequest::ListBoxes)?,
        IpcResponse::Boxes(ref b) if b.len() == 1
    ));
    assert!(client.try_recv_event_frame()?.is_some());
    Ok(())
}

fn verify_pipe_rejects_bad_version_and_oversized(pipe: &str) -> anyhow::Result<()> {
    let mut raw = OpenOptions::new().read(true).write(true).open(pipe)?;
    let bad_ver = br#"{"version":99,"request_id":1,"payload":{"Request":"Ping"}}"#;
    let mut frame = (bad_ver.len() as u32).to_le_bytes().to_vec();
    frame.extend_from_slice(bad_ver);
    raw.write_all(&frame)?;
    let env = read_frame(&mut raw)?;
    assert!(matches!(
        env.payload,
        IpcPayload::Response(IpcResponse::Error {
            code: IpcErrorCode::VersionMismatch,
            ..
        })
    ));

    let mut raw2 = OpenOptions::new().read(true).write(true).open(pipe)?;
    let len_buf = (MAX_FRAME_BYTES + 1).to_le_bytes();
    raw2.write_all(&len_buf)?;
    let mut resp_hdr = [0u8; 4];
    raw2.read_exact(&mut resp_hdr)?;
    let resp_len = u32::from_le_bytes(resp_hdr) as usize;
    let mut resp_body = vec![0u8; resp_len];
    raw2.read_exact(&mut resp_body)?;
    let mut full = resp_hdr.to_vec();
    full.extend_from_slice(&resp_body);
    let decoded = decode_wire_frame(&full)?;
    assert_eq!(decoded.version, PROTOCOL_VERSION);
    assert!(matches!(
        decoded.payload,
        IpcPayload::Response(IpcResponse::Error {
            code: IpcErrorCode::Validation,
            ..
        })
    ));
    let _ = encode_wire_frame(&IpcEnvelope::request(1, IpcRequest::Ping))?;
    Ok(())
}

#[test]
fn ipc_server_survives_client_disconnect_during_pending_body_and_outbound_broadcast()
-> anyhow::Result<()> {
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let pipe = test_pipe_name(&sid, "ovcancel");
    let mut server = WindowsIpcServer::start(&pipe, None)?;

    // Handshake a Center client, put it into ReadingBody (send 4-byte length without body),
    // disconnect abruptly, and broadcast an event forcing flush_outbound -> reset_and_rearm.
    let mut raw = OpenOptions::new().read(true).write(true).open(&pipe)?;
    let hello = encode_wire_frame(&IpcEnvelope::request(
        1,
        IpcRequest::Hello {
            client_version: PROTOCOL_VERSION,
            min_supported_version: PROTOCOL_VERSION,
            client_mode: ClientMode::Center,
            pid: std::process::id(),
        },
    ))?;
    raw.write_all(&hello)?;
    let _ = wait_idle_pumping_messages(Duration::from_millis(20));
    let frames = server.drain_frames();
    assert!(!frames.is_empty());
    let ack = encode_wire_frame(&IpcEnvelope::response(1, IpcResponse::Ack))?;
    for f in frames {
        let _ = f.respond(ack.clone());
    }
    let _ = read_frame(&mut raw)?;

    raw.write_all(&512u32.to_le_bytes())?;
    raw.flush()?;
    drop(raw);
    let ev = encode_wire_frame(&IpcEnvelope::event(IpcEvent::SafeModeEntered {
        crash_count: 1,
    }))?;
    server.broadcast_event_frame(ev)?;
    let _ = wait_idle_pumping_messages(Duration::from_millis(25));
    server.stop();
    Ok(())
}

fn assert_dacl_grants_exclusively_to_user(dacl: &str, sid: &str) {
    let body = dacl
        .strip_prefix("D:")
        .unwrap_or_else(|| panic!("expected SDDL DACL prefix 'D:': {dacl}"));
    let ace_start = body
        .find('(')
        .unwrap_or_else(|| panic!("expected ACE in DACL: {dacl}"));
    let ace = body[ace_start..]
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or_else(|| panic!("expected single ACE in DACL: {dacl}"));
    assert!(
        !ace.contains('(') && !ace.contains(')'),
        "expected exactly one ACE in DACL: {dacl}"
    );
    let fields: Vec<&str> = ace.split(';').collect();
    assert_eq!(fields.len(), 6, "malformed SDDL ACE in DACL: {dacl}");
    assert_eq!(fields[0], "A", "expected Allow ACE in DACL: {dacl}");
    assert!(
        fields[2] == "FA" || fields[2] == "GA",
        "expected FA/GA access mask in DACL: {dacl}"
    );
    let trustee = fields[5];
    let is_local_admin_alias = sid.ends_with("-500") && trustee == "LA";
    assert!(
        trustee == sid || is_local_admin_alias,
        "expected DACL trustee '{sid}' (or 'LA' for RID -500), got '{trustee}' in '{dacl}'"
    );
}

#[test]
fn dacl_checker_accepts_la_alias_only_for_rid_500() {
    assert_dacl_grants_exclusively_to_user(
        "D:(A;;FA;;;S-1-5-21-1-2-3-1001)",
        "S-1-5-21-1-2-3-1001",
    );
    assert_dacl_grants_exclusively_to_user("D:(A;;FA;;;LA)", "S-1-5-21-1-2-3-500");
    assert_dacl_grants_exclusively_to_user("D:P(A;;FA;;;LA)", "S-1-5-21-1-2-3-500");
}
