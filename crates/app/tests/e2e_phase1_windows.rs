//! End-to-end Phase 1 test driving compiled `deskr.exe` via `portable.flag`, IPC, portals, sorts, RTL, and guard exit.
#![cfg(windows)]
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use deskr_core::brand::mutex_name;
use deskr_core::{BoxId, SortMode, StateJournal, TabId, TabSort, TabSource, ThemeMode, ViewMode};
use deskr_features::i18n::LocaleCatalog;
use deskr_ipc::{BoxDetailsInfo, ClientMode, IpcRequest, IpcResponse, PROTOCOL_VERSION};
use deskr_platform::{
    SingleInstanceGuard, SingleInstanceLock, SingleInstanceOutcome, SystemMetadata,
};
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::icon_visibility::DesktopStateGuard;
use deskr_platform_windows::ipc_client::WindowsIpcClient;
use deskr_platform_windows::security::WindowsSystemMetadata;
use deskr_platform_windows::single_instance::WindowsSingleInstanceLock;
use deskr_ui_kit::LayoutDirection;

static E2E_SEQ: AtomicU64 = AtomicU64::new(1);

struct PortableE2eWorkspace {
    root: PathBuf,
    portable_dir: PathBuf,
    portable_exe: PathBuf,
    portal_pics: PathBuf,
}

impl PortableE2eWorkspace {
    fn new() -> anyhow::Result<Self> {
        let seq = E2E_SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("deskr_e2e_phase1_{}_{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let portable_dir = root.join("portable");
        let data_dir = portable_dir.join("data");
        let portal_pics = root.join("portal_pics");
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(&portal_pics)?;

        let src_exe = Path::new(env!("CARGO_BIN_EXE_deskr"));
        let portable_exe = portable_dir.join("deskr.exe");
        fs::copy(src_exe, &portable_exe)?;
        fs::write(portable_dir.join("portable.flag"), b"portable")?;
        fs::write(
            data_dir.join("config.toml"),
            "schema_version = 1\n[general]\nhide_desktop_icons = false\n",
        )?;
        fs::write(portal_pics.join("photo.png"), b"png-data")?;
        Ok(Self {
            root,
            portable_dir,
            portable_exe,
            portal_pics,
        })
    }

    fn data_dir(&self) -> PathBuf {
        self.portable_dir.join("data")
    }
}

impl Drop for PortableE2eWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct ChildDropGuard(Option<Child>);

impl Drop for ChildDropGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn acquire_test_host_slot(sid: &str) -> anyhow::Result<Box<dyn SingleInstanceGuard>> {
    let slot_name = format!("Local\\deskr-test-host-slot-{sid}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match WindowsSingleInstanceLock.try_acquire(&slot_name)? {
            SingleInstanceOutcome::Acquired(guard) => return Ok(guard),
            SingleInstanceOutcome::AlreadyRunning => {
                anyhow::ensure!(
                    Instant::now() < deadline,
                    "timed out waiting for peer deskr test host slot"
                );
                let _ = wait_idle_pumping_messages(Duration::from_millis(50));
            }
        }
    }
}

fn ensure_no_conflicting_host(sid: &str) -> anyhow::Result<()> {
    match WindowsSingleInstanceLock.try_acquire(&mutex_name(sid))? {
        SingleInstanceOutcome::Acquired(guard) => {
            drop(guard);
            Ok(())
        }
        SingleInstanceOutcome::AlreadyRunning => {
            bail!("conflicting deskr --host instance is already running for current SID")
        }
    }
}

fn connect_pipe_with_timeout(timeout_ms: u64) -> anyhow::Result<WindowsIpcClient> {
    let start = Instant::now();
    let mut client = loop {
        if let Ok(c) = WindowsIpcClient::connect_default(ClientMode::Center, 250) {
            break c;
        }
        anyhow::ensure!(
            start.elapsed().as_millis() < u128::from(timeout_ms),
            "timed out connecting to live deskr --host pipe"
        );
        let _ = wait_idle_pumping_messages(Duration::from_millis(25));
    };
    match client.request(IpcRequest::Hello {
        client_version: PROTOCOL_VERSION,
        min_supported_version: PROTOCOL_VERSION,
        client_mode: ClientMode::Center,
        pid: std::process::id(),
    })? {
        IpcResponse::Welcome { server_version, .. } => assert_eq!(server_version, PROTOCOL_VERSION),
        other => bail!("expected Welcome, got {other:?}"),
    }
    Ok(client)
}

fn send_ack(client: &mut WindowsIpcClient, req: IpcRequest) -> anyhow::Result<()> {
    match client.request(req)? {
        IpcResponse::Ack => Ok(()),
        other => bail!("expected IpcResponse::Ack, got {other:?}"),
    }
}

fn verify_create_box_ipc(client: &mut WindowsIpcClient) -> anyhow::Result<()> {
    let created = match client.request(IpcRequest::CreateBox {
        title: "CustomBox".to_owned(),
        placement: deskr_core::BoxPlacement::default(),
    })? {
        IpcResponse::BoxCreated { box_id, .. } => box_id,
        other => bail!("expected BoxCreated, got {other:?}"),
    };
    match client.request(IpcRequest::ListBoxes)? {
        IpcResponse::Boxes(list) => assert!(list.iter().any(|b| b.id == created)),
        other => bail!("expected Boxes after CreateBox, got {other:?}"),
    }
    Ok(())
}

fn verify_portal_and_portals_step(
    client: &mut WindowsIpcClient,
    media_id: BoxId,
    ws: &PortableE2eWorkspace,
) -> anyhow::Result<TabId> {
    match client.request(IpcRequest::AddTab {
        box_id: media_id,
        name: "Notes".to_owned(),
        source: TabSource::Manual,
    })? {
        IpcResponse::TabCreated { .. } => {}
        other => bail!("expected TabCreated for manual tab, got {other:?}"),
    }
    let portal_src = TabSource::FolderPortal {
        root_path: ws.portal_pics.to_string_lossy().into_owned(),
        recursive: false,
        include_globs: Vec::new(),
        exclude_globs: Vec::new(),
    };
    let portal_tab = match client.request(IpcRequest::AddTab {
        box_id: media_id,
        name: "PortalPics".to_owned(),
        source: portal_src.clone(),
    })? {
        IpcResponse::TabCreated { tab_id } => tab_id,
        other => bail!("expected TabCreated for portal tab, got {other:?}"),
    };

    wait_for_portal_count(client, media_id, portal_tab, 1)?;
    fs::write(ws.portal_pics.join("second.png"), b"png-2")?;
    wait_for_portal_count(client, media_id, portal_tab, 2)?;

    let sorts = [
        SortMode::None,
        SortMode::Name,
        SortMode::Size,
        SortMode::ItemType,
        SortMode::DateCreated,
        SortMode::DateModified,
        SortMode::DateAdded,
        SortMode::UsageFrequency,
        SortMode::ReverseOrder,
    ];
    for mode in sorts {
        send_ack(
            client,
            IpcRequest::UpdateTabSettings {
                tab_id: portal_tab,
                sort: TabSort {
                    mode,
                    descending: false,
                },
                view: ViewMode::default(),
                source: portal_src.clone(),
            },
        )?;
    }
    Ok(portal_tab)
}

fn wait_for_portal_count(
    client: &mut WindowsIpcClient,
    media_id: BoxId,
    portal_tab: TabId,
    expected_min: usize,
) -> anyhow::Result<BoxDetailsInfo> {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        if let IpcResponse::BoxDetails(details) =
            client.request(IpcRequest::GetBoxDetails(media_id))?
            && let Some(tab) = details.tabs.iter().find(|t| t.id == portal_tab)
            && tab.item_count >= expected_min
        {
            return Ok(details);
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "timed out waiting for portal tab {portal_tab:?} item_count >= {expected_min}"
        );
        let _ = wait_idle_pumping_messages(Duration::from_millis(35));
    }
}

fn verify_rtl_and_snapshots(client: &mut WindowsIpcClient) -> anyhow::Result<()> {
    let mut cfg = match client.request(IpcRequest::GetConfig)? {
        IpcResponse::Config(c) => *c,
        other => bail!("expected Config, got {other:?}"),
    };
    cfg.general.locale = "ar".to_owned();
    send_ack(client, IpcRequest::UpdateConfig(Box::new(cfg)))?;
    match client.request(IpcRequest::GetHostStatus)? {
        IpcResponse::HostStatus(st) => assert_eq!(st.locale, "ar"),
        other => bail!("expected HostStatus, got {other:?}"),
    }
    assert_eq!(
        LocaleCatalog::for_locale("ar").direction(),
        LayoutDirection::Rtl
    );

    let snap_id = match client.request(IpcRequest::CreateSnapshot {
        name: "e2e-snap".to_owned(),
    })? {
        IpcResponse::SnapshotCreated { snapshot_id } => snapshot_id,
        other => bail!("expected SnapshotCreated, got {other:?}"),
    };
    match client.request(IpcRequest::ListSnapshots)? {
        IpcResponse::Snapshots(list) => {
            assert!(list.iter().any(|s| s.id == snap_id));
        }
        other => bail!("expected Snapshots, got {other:?}"),
    }
    send_ack(
        client,
        IpcRequest::RestoreSnapshot {
            snapshot_id: snap_id,
        },
    )?;
    Ok(())
}

#[test]
fn compiled_binary_phase1_end_to_end_portable_ipc_portals_sorts_rtl_and_guard() -> anyhow::Result<()>
{
    let _desk = ensure_default_desktop_on_current_thread()?;
    let _desk_guard = DesktopStateGuard::capture()?;
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let _slot = acquire_test_host_slot(&sid)?;
    ensure_no_conflicting_host(&sid)?;

    let ws = PortableE2eWorkspace::new()?;
    let mut host_guard = ChildDropGuard(Some(
        Command::new(&ws.portable_exe)
            .arg("--host")
            .env_remove("DESKR_DATA_DIR")
            .env("DESKR_TEST_HEADLESS_DESKTOP", "1")
            .spawn()?,
    ));
    let mut client = connect_pipe_with_timeout(4000)?;

    send_ack(
        &mut client,
        IpcRequest::ApplyFirstRunPreset {
            auto_organize: true,
            theme_mode: ThemeMode::Dark,
            locale: "en".to_owned(),
        },
    )?;
    let boxes = match client.request(IpcRequest::ListBoxes)? {
        IpcResponse::Boxes(b) => b,
        other => bail!("expected Boxes, got {other:?}"),
    };
    let media_id = boxes
        .iter()
        .find(|b| b.title == "Media")
        .context("missing Media box after ApplyFirstRunPreset")?
        .id;
    assert!(boxes.iter().any(|b| b.title == "Inbox"));
    verify_create_box_ipc(&mut client)?;
    let _portal_tab = verify_portal_and_portals_step(&mut client, media_id, &ws)?;
    verify_rtl_and_snapshots(&mut client)?;

    let restore_out = Command::new(&ws.portable_exe)
        .arg("--restore-defaults")
        .env_remove("DESKR_DATA_DIR")
        .output()?;
    assert!(restore_out.status.success());

    send_ack(&mut client, IpcRequest::Shutdown)?;
    drop(client);
    let exit = host_guard.0.take().context("missing host child")?.wait()?;
    assert!(exit.success());
    verify_portable_data_and_journal(&ws.data_dir())
}

fn verify_portable_data_and_journal(data: &Path) -> anyhow::Result<()> {
    assert!(data.join("deskr.redb").is_file());
    assert!(data.join("config.toml").is_file());
    assert!(data.join("journal.json").is_file());
    assert!(data.join("logs").is_dir());
    let journal = StateJournal::load(&data.join("journal.json"))?.context("missing journal")?;
    assert!(journal.clean_exit);
    assert!(!data.join("crash_history.json").exists());
    Ok(())
}
