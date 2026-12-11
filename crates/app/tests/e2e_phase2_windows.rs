//! End-to-end Phase 2 test driving compiled `deskr.exe` via `portable.flag`, box appearance, wallpapers, `--worker` SVG cursors, and `.deskrtheme` apply/export/import/revert.
#![cfg(windows)]
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use deskr_core::brand::mutex_name;
use deskr_core::{BoxPlacement, ThemeMode, TitleVisibility};
use deskr_ipc::{ClientMode, IpcRequest, IpcResponse, PROTOCOL_VERSION};
use deskr_platform::{
    SingleInstanceGuard, SingleInstanceLock, SingleInstanceOutcome, SystemMetadata,
};
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::ipc_client::WindowsIpcClient;
use deskr_platform_windows::security::WindowsSystemMetadata;
use deskr_platform_windows::single_instance::WindowsSingleInstanceLock;

static E2E2_SEQ: AtomicU64 = AtomicU64::new(1);

struct Phase2Sandbox {
    root: PathBuf,
    portable_exe: PathBuf,
    pics_dir: PathBuf,
    child: Option<Child>,
}

impl Phase2Sandbox {
    fn stage() -> anyhow::Result<Self> {
        let seq = E2E2_SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("deskr_e2e_phase2_{}_{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let portable_dir = root.join("portable");
        let data_dir = portable_dir.join("data");
        let pics_dir = root.join("pics");
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(&pics_dir)?;
        let portable_exe = portable_dir.join("deskr.exe");
        fs::copy(Path::new(env!("CARGO_BIN_EXE_deskr")), &portable_exe)?;
        fs::write(portable_dir.join("portable.flag"), b"portable")?;
        fs::write(
            data_dir.join("config.toml"),
            "schema_version = 1\n[general]\nhide_desktop_icons = false\nfirst_run_completed = true\n",
        )?;
        fs::write(pics_dir.join("wall1.png"), b"png-1")?;
        fs::write(pics_dir.join("wall2.jpg"), b"jpg-2")?;
        Ok(Self {
            root,
            portable_exe,
            pics_dir,
            child: None,
        })
    }
}

impl Drop for Phase2Sandbox {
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
fn compiled_binary_phase2_end_to_end_appearance_wallpapers_cursors_and_themes() -> anyhow::Result<()>
{
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let _slot = acquire_slot(&sid)?;
    if matches!(
        WindowsSingleInstanceLock.try_acquire(&mutex_name(&sid))?,
        SingleInstanceOutcome::AlreadyRunning
    ) {
        bail!("conflicting deskr --host running");
    }

    let mut sb = Phase2Sandbox::stage()?;
    sb.child = Some(
        Command::new(&sb.portable_exe)
            .arg("--host")
            .env_remove("DESKR_DATA_DIR")
            .env("DESKR_TEST_HEADLESS_DESKTOP", "1")
            .spawn()
            .context("spawn portable --host")?,
    );
    let mut client = connect_with_handshake()?;

    exercise_appearance_and_wallpapers(&mut client, &sb.pics_dir)?;
    exercise_themes_and_cursors(&mut client, &sb.root)?;

    assert_eq!(client.request(IpcRequest::Shutdown)?, IpcResponse::Ack);
    drop(client);
    if let Some(mut c) = sb.child.take() {
        let status = c.wait()?;
        assert!(status.success(), "--host exited with {status}");
    }
    Ok(())
}

fn exercise_appearance_and_wallpapers(
    client: &mut WindowsIpcClient,
    pics_dir: &Path,
) -> anyhow::Result<()> {
    let IpcResponse::BoxCreated { box_id, .. } = client.request(IpcRequest::CreateBox {
        title: "Studio".into(),
        placement: BoxPlacement::default(),
    })?
    else {
        bail!("expected BoxCreated");
    };
    assert_eq!(
        client.request(IpcRequest::UpdateBoxSettings {
            box_id,
            title: "Studio".into(),
            frozen: false,
            title_visibility: TitleVisibility::Mouseover,
            opacity: 0.90,
            away_opacity: 0.40,
            color_rgb: Some(0x1E293B),
            title_font_family: Some("Segoe UI".into()),
            title_font_size_dip: Some(15.0),
            auto_rollup: false,
        })?,
        IpcResponse::Ack
    );
    let IpcResponse::BoxDetails(det) = client.request(IpcRequest::GetBoxDetails(box_id))? else {
        bail!("expected BoxDetails");
    };
    assert_eq!(det.color_rgb, Some(0x1E293B));
    assert_eq!(det.title_visibility, TitleVisibility::Mouseover);

    let IpcResponse::WallpaperStatus(ws) = client.request(IpcRequest::ImportWallpaperPaths {
        paths: vec![pics_dir.to_string_lossy().into_owned()],
    })?
    else {
        bail!("expected WallpaperStatus");
    };
    assert_eq!(ws.candidate_count, 2);
    Ok(())
}

fn exercise_themes_and_cursors(client: &mut WindowsIpcClient, root: &Path) -> anyhow::Result<()> {
    let IpcResponse::ThemeStatus(ts) = client.request(IpcRequest::ApplyTheme {
        theme_id: "slate_dark".into(),
    })?
    else {
        bail!("expected ThemeStatus");
    };
    assert_eq!(ts.active_theme_id.as_deref(), Some("slate_dark"));
    assert!(ts.can_revert);

    // Wait briefly for host loop step to run --worker SVG cursor rasterizer
    let _ = wait_idle_pumping_messages(Duration::from_millis(120));
    let IpcResponse::CursorStatus(cs) = client.request(IpcRequest::GetCursorStatus)? else {
        bail!("expected CursorStatus");
    };
    assert!(cs.enabled);

    let out_theme = root.join("exported.deskrtheme");
    let IpcResponse::ThemeExported { path } = client.request(IpcRequest::ExportThemeBundle {
        out_path: out_theme.to_string_lossy().into_owned(),
    })?
    else {
        bail!("expected ThemeExported");
    };
    assert!(Path::new(&path).is_file());

    let IpcResponse::ThemeStatus(reverted) = client.request(IpcRequest::RevertTheme)? else {
        bail!("expected reverted ThemeStatus");
    };
    assert!(!reverted.can_revert);
    let IpcResponse::Config(cfg) = client.request(IpcRequest::GetConfig)? else {
        bail!("expected Config");
    };
    assert_eq!(cfg.appearance.theme_mode, ThemeMode::System);
    Ok(())
}
