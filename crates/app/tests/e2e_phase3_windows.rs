//! End-to-end Phase 3 test verifying empty-by-default Boxes, curated OSS assets, and all 4 Core Widgets over IPC.
#![cfg(windows)]
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use deskr_core::brand::mutex_name;
use deskr_core::{BoxPlacement, ThemeMode, WidgetKind};
use deskr_ipc::{ClientMode, IpcRequest, IpcResponse, PROTOCOL_VERSION, PomodoroIpcAction};
use deskr_platform::{
    SingleInstanceGuard, SingleInstanceLock, SingleInstanceOutcome, SystemMetadata,
};
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::ipc_client::WindowsIpcClient;
use deskr_platform_windows::security::WindowsSystemMetadata;
use deskr_platform_windows::single_instance::WindowsSingleInstanceLock;

static E2E3_SEQ: AtomicU64 = AtomicU64::new(1);

struct Phase3Sandbox {
    root: PathBuf,
    portable_exe: PathBuf,
    ics_path: PathBuf,
    child: Option<Child>,
}

impl Phase3Sandbox {
    fn stage() -> anyhow::Result<Self> {
        let seq = E2E3_SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("deskr_e2e_phase3_{}_{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let portable_dir = root.join("portable");
        let data_dir = portable_dir.join("data");
        fs::create_dir_all(&data_dir)?;
        let portable_exe = portable_dir.join("deskr.exe");
        fs::copy(Path::new(env!("CARGO_BIN_EXE_deskr")), &portable_exe)?;
        fs::write(portable_dir.join("portable.flag"), b"portable")?;
        fs::write(
            data_dir.join("config.toml"),
            "schema_version = 1\n[general]\nhide_desktop_icons = false\nfirst_run_completed = false\n",
        )?;
        let ics_path = root.join("agenda.ics");
        fs::write(
            &ics_path,
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nDTSTART:20261129T100000Z\r\nSUMMARY:Phase 3 Review\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        )?;
        Ok(Self {
            root,
            portable_exe,
            ics_path,
            child: None,
        })
    }
}

impl Drop for Phase3Sandbox {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn acquire_slot(sid: &str) -> anyhow::Result<Box<dyn SingleInstanceGuard>> {
    let slot_name = format!("Local\\deskr-test-host-slot-{sid}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match WindowsSingleInstanceLock.try_acquire(&slot_name)? {
            SingleInstanceOutcome::Acquired(guard) => return Ok(guard),
            SingleInstanceOutcome::AlreadyRunning => {
                anyhow::ensure!(Instant::now() < deadline, "host test slot timeout");
                let _ = wait_idle_pumping_messages(Duration::from_millis(50));
            }
        }
    }
}

fn connect_with_handshake() -> anyhow::Result<WindowsIpcClient> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(mut client) = WindowsIpcClient::connect_default(ClientMode::Center, 250)
            && matches!(
                client.request(IpcRequest::Hello {
                    client_version: PROTOCOL_VERSION,
                    min_supported_version: PROTOCOL_VERSION,
                    client_mode: ClientMode::Center,
                    pid: std::process::id(),
                }),
                Ok(IpcResponse::Welcome { .. })
            )
        {
            return Ok(client);
        }
        anyhow::ensure!(Instant::now() < deadline, "IPC handshake timeout");
        let _ = wait_idle_pumping_messages(Duration::from_millis(40));
    }
}

#[test]
fn compiled_binary_phase3_empty_boxes_oss_assets_and_four_core_widgets() -> anyhow::Result<()> {
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let _slot = acquire_slot(&sid)?;
    if matches!(
        WindowsSingleInstanceLock.try_acquire(&mutex_name(&sid))?,
        SingleInstanceOutcome::AlreadyRunning
    ) {
        bail!("conflicting deskr --host running");
    }

    let mut sb = Phase3Sandbox::stage()?;
    sb.child = Some(
        Command::new(&sb.portable_exe)
            .arg("--host")
            .env_remove("DESKR_DATA_DIR")
            .env("DESKR_TEST_HEADLESS_DESKTOP", "1")
            .spawn()
            .context("spawn portable --host")?,
    );
    let mut client = connect_with_handshake()?;

    verify_empty_boxes_and_desktop_safety(&mut client)?;
    verify_curated_oss_assets(&mut client)?;
    verify_four_core_widgets(&mut client, &sb.ics_path)?;

    assert_eq!(client.request(IpcRequest::Shutdown)?, IpcResponse::Ack);
    drop(client);
    if let Some(mut c) = sb.child.take() {
        let status = c.wait()?;
        assert!(status.success(), "--host exited with {status}");
    }
    Ok(())
}

fn verify_empty_boxes_and_desktop_safety(client: &mut WindowsIpcClient) -> anyhow::Result<()> {
    assert_eq!(
        client.request(IpcRequest::ApplyFirstRunPreset {
            auto_organize: true,
            theme_mode: ThemeMode::Dark,
            locale: "en".into(),
        })?,
        IpcResponse::Ack
    );
    let IpcResponse::Boxes(boxes) = client.request(IpcRequest::ListBoxes)? else {
        bail!("expected Boxes");
    };
    if let Some(inbox) = boxes.iter().find(|b| b.title == "Inbox") {
        assert_eq!(
            inbox.item_count, 0,
            "Inbox must never auto-dump Desktop icons by default"
        );
    }

    let IpcResponse::BoxCreated { box_id, .. } = client.request(IpcRequest::CreateBox {
        title: "Workspace".into(),
        placement: BoxPlacement::default(),
    })?
    else {
        bail!("expected BoxCreated");
    };
    let IpcResponse::BoxDetails(det) = client.request(IpcRequest::GetBoxDetails(box_id))? else {
        bail!("expected BoxDetails");
    };
    assert_eq!(det.tabs.iter().map(|t| t.item_count).sum::<usize>(), 0);
    Ok(())
}

fn verify_curated_oss_assets(client: &mut WindowsIpcClient) -> anyhow::Result<()> {
    let IpcResponse::CursorStatus(cs) = client.request(IpcRequest::GetCursorStatus)? else {
        bail!("expected CursorStatus");
    };
    assert!(
        cs.available_packs.len() >= 6,
        "expected >= 6 real cursor packs, got {:?}",
        cs.available_packs
    );
    assert!(
        cs.available_packs
            .iter()
            .any(|p| p == "bibata_modern_classic")
    );
    assert!(cs.available_packs.iter().any(|p| p == "aero_modern_dark"));
    assert!(cs.available_packs.iter().all(|p| p != "deskr_vector"));

    let IpcResponse::ThemeStatus(ts) = client.request(IpcRequest::GetThemeStatus)? else {
        bail!("expected ThemeStatus");
    };
    assert!(ts.available_themes.len() >= 9);
    assert!(
        ts.available_themes
            .iter()
            .any(|(id, _)| id == "abyfjorden_night")
    );

    let IpcResponse::ThemeStatus(applied) = client.request(IpcRequest::ApplyTheme {
        theme_id: "abyfjorden_night".into(),
    })?
    else {
        bail!("expected ThemeStatus after ApplyTheme");
    };
    assert_eq!(applied.active_theme_id.as_deref(), Some("abyfjorden_night"));
    let _ = wait_idle_pumping_messages(Duration::from_millis(80));
    let _ = client.request(IpcRequest::RestoreDefaultCursors)?;
    let _ = client.request(IpcRequest::RevertTheme)?;
    Ok(())
}

fn verify_four_core_widgets(client: &mut WindowsIpcClient, ics_path: &Path) -> anyhow::Result<()> {
    for kind in [
        WidgetKind::Clock,
        WidgetKind::DateCalendar,
        WidgetKind::Notes,
        WidgetKind::Pomodoro,
    ] {
        let resp = client.request(IpcRequest::AddWidget { kind })?;
        assert!(matches!(resp, IpcResponse::WidgetStatus(_)));
    }
    let IpcResponse::WidgetStatus(ws) = client.request(IpcRequest::GetWidgetStatus)? else {
        bail!("expected WidgetStatus");
    };
    assert!(ws.enabled);
    assert_eq!(ws.active_count, 4);

    let IpcResponse::Config(cfg) = client.request(IpcRequest::GetConfig)? else {
        bail!("expected Config");
    };
    let cal_id = cfg
        .widgets
        .instances
        .iter()
        .find(|w| w.kind == WidgetKind::DateCalendar)
        .map(|w| w.id)
        .context("missing DateCalendar instance")?;
    let pomo_id = cfg
        .widgets
        .instances
        .iter()
        .find(|w| w.kind == WidgetKind::Pomodoro)
        .map(|w| w.id)
        .context("missing Pomodoro instance")?;

    verify_ics_and_pomodoro(client, cal_id, pomo_id, ics_path)
}

fn verify_ics_and_pomodoro(
    client: &mut WindowsIpcClient,
    cal_id: deskr_core::WidgetId,
    pomo_id: deskr_core::WidgetId,
    ics_path: &Path,
) -> anyhow::Result<()> {
    let IpcResponse::WidgetStatus(_) = client.request(IpcRequest::ImportCalendarIcs {
        widget_id: cal_id,
        path: ics_path.to_string_lossy().into_owned(),
    })?
    else {
        bail!("expected WidgetStatus on ImportCalendarIcs");
    };
    let IpcResponse::Config(cfg_after) = client.request(IpcRequest::GetConfig)? else {
        bail!("expected Config after ICS");
    };
    let cal = cfg_after
        .widgets
        .instances
        .iter()
        .find(|w| w.id == cal_id)
        .context("calendar")?;
    assert_eq!(cal.calendar.agenda_events.len(), 1);
    assert_eq!(cal.calendar.agenda_events[0].summary, "Phase 3 Review");

    let IpcResponse::WidgetStatus(running) = client.request(IpcRequest::PomodoroControl {
        widget_id: pomo_id,
        action: PomodoroIpcAction::ToggleRun,
    })?
    else {
        bail!("expected WidgetStatus on ToggleRun");
    };
    assert!(running.running_pomodoros.contains(&pomo_id));

    let IpcResponse::WidgetStatus(reset) = client.request(IpcRequest::PomodoroControl {
        widget_id: pomo_id,
        action: PomodoroIpcAction::Reset,
    })?
    else {
        bail!("expected WidgetStatus on Reset");
    };
    assert!(!reset.running_pomodoros.contains(&pomo_id));
    Ok(())
}
