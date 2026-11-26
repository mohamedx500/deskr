use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use deskr_core::{
    Config, CrashHistory, DesktopDocument, JournalRecovery, MotionConfig, SortMode, StateJournal,
    StoragePaths, TabSort, TabSource, ThemeMode, TitleVisibility, ViewMode,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_ipc::{IpcRequest, IpcResponse};
use deskr_platform::{
    AutostartManager, CrashHistoryStore, DesktopHost, JournalStore, PlatformError,
};

use crate::event_loop::{FrameWaitHint, next_wait_timeout_ms};
use crate::ipc_dispatch::{HostRuntimeContext, handle_ipc_request};
use crate::lifecycle_handlers::HostLifecycleState;

struct MemAutostart(Arc<Mutex<BTreeMap<String, String>>>);

impl AutostartManager for MemAutostart {
    fn read_run_entry(&self, name: &str) -> Result<Option<String>, PlatformError> {
        Ok(self.0.lock().ok().and_then(|m| m.get(name).cloned()))
    }

    fn write_run_entry(&self, name: &str, command: Option<&str>) -> Result<(), PlatformError> {
        if let Ok(mut m) = self.0.lock() {
            match command {
                Some(cmd) => {
                    m.insert(name.to_owned(), cmd.to_owned());
                }
                None => {
                    m.remove(name);
                }
            }
        }
        Ok(())
    }
}

struct DummyHost;
impl DesktopHost for DummyHost {
    fn backend_name(&self) -> &'static str {
        "dummy"
    }
    fn register_box_surface(&mut self, _box_id: deskr_core::BoxId) -> Result<(), PlatformError> {
        Ok(())
    }
    fn set_desktop_icons_visible(&mut self, _visible: bool) -> Result<(), PlatformError> {
        Ok(())
    }
}

struct MemJournal(RefCell<Option<StateJournal>>);
impl JournalStore for MemJournal {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, journal: &StateJournal) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = Some(journal.clone());
        Ok(())
    }
    fn mark_clean(&self) -> Result<(), PlatformError> {
        Ok(())
    }
    fn restore_defaults(&self) -> Result<(), PlatformError> {
        Ok(())
    }
    fn load_recoverable(&self) -> Result<JournalRecovery, PlatformError> {
        Ok(match self.0.borrow().clone() {
            Some(j) => JournalRecovery::Loaded(j),
            None => JournalRecovery::Missing,
        })
    }
}

struct MemCrashes(RefCell<CrashHistory>);
impl CrashHistoryStore for MemCrashes {
    fn load_recoverable(&self) -> Result<CrashHistory, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, history: &CrashHistory) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = history.clone();
        Ok(())
    }
}

fn ctx_with_autostart(map: Arc<Mutex<BTreeMap<String, String>>>) -> HostRuntimeContext {
    HostRuntimeContext {
        host_pid: 100,
        safe_mode: false,
        safe_mode_reason: None,
        recent_crash_count: 0,
        paths: StoragePaths::from_root(PathBuf::from("."), false),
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
        os_build: "Windows 11 26300".into(),
        log_level_handle: None,
        dump_file_count: 0,
        layout_dirty: false,
        rescan_requested: false,
        pending_events: Vec::new(),
        autostart_entry_name: "deskr".into(),
        autostart_command: Some("\"C:\\deskr.exe\" --host".into()),
        autostart_mgr: Some(Box::new(MemAutostart(map))),
        frame_wait_hint: FrameWaitHint::default(),
    }
}

#[test]
fn wait_timeout_tracks_animation_deadline_and_zero_idle() {
    let reg = Arc::new(Mutex::new(BTreeMap::new()));
    let mut ctx = ctx_with_autostart(reg);
    let lc = HostLifecycleState::default();

    assert_eq!(next_wait_timeout_ms(&ctx, &lc), None);

    ctx.frame_wait_hint = FrameWaitHint {
        anim_active: true,
        next_deadline_ms: Some(500),
        refresh_hz: 144,
    };
    assert_eq!(next_wait_timeout_ms(&ctx, &lc), Some(6));

    ctx.frame_wait_hint.anim_active = false;
    assert_eq!(next_wait_timeout_ms(&ctx, &lc), Some(500));

    ctx.frame_wait_hint.next_deadline_ms = None;
    assert_eq!(next_wait_timeout_ms(&ctx, &lc), None);
}

#[test]
fn journaled_autostart_and_restore_defaults_work() {
    let reg = Arc::new(Mutex::new(BTreeMap::from([(
        "deskr".to_owned(),
        "\"C:\\old\\deskr.exe\" --host".to_owned(),
    )])));
    let mut ctx = ctx_with_autostart(reg.clone());
    let mut host = DummyHost;
    let mut journal = StateJournal::new(1, 100, 10);
    let jstore = MemJournal(RefCell::new(Some(journal.clone())));
    let cstore = MemCrashes(RefCell::new(CrashHistory::new()));
    let now = Duration::from_secs(1);

    let r = handle_ipc_request(
        &mut ctx,
        IpcRequest::SetAutostart { enabled: true },
        &mut host,
        &jstore,
        &mut journal,
        &cstore,
        now,
        10,
    );
    assert_eq!(r, IpcResponse::Ack);
    assert_eq!(
        reg.lock().expect("lock").get("deskr").map(String::as_str),
        Some("\"C:\\deskr.exe\" --host")
    );
    assert_eq!(
        journal
            .autostart
            .as_ref()
            .and_then(|a| a.original_run_value.as_deref()),
        Some("\"C:\\old\\deskr.exe\" --host")
    );

    let rest = handle_ipc_request(
        &mut ctx,
        IpcRequest::RestoreDefaults,
        &mut host,
        &jstore,
        &mut journal,
        &cstore,
        now,
        10,
    );
    assert_eq!(rest, IpcResponse::Ack);
    assert_eq!(
        reg.lock().expect("lock").get("deskr").map(String::as_str),
        Some("\"C:\\old\\deskr.exe\" --host")
    );
}

fn dispatch_req(ctx: &mut HostRuntimeContext, req: IpcRequest) -> IpcResponse {
    let mut host = DummyHost;
    let mut journal = StateJournal::new(1, 100, 10);
    let jstore = MemJournal(RefCell::new(Some(journal.clone())));
    let cstore = MemCrashes(RefCell::new(CrashHistory::new()));
    handle_ipc_request(
        ctx,
        req,
        &mut host,
        &jstore,
        &mut journal,
        &cstore,
        Duration::from_secs(1),
        10,
    )
}

#[test]
fn first_run_preset_and_box_tab_ipc_work() {
    let reg = Arc::new(Mutex::new(BTreeMap::new()));
    let mut ctx = ctx_with_autostart(reg);

    let preset = dispatch_req(
        &mut ctx,
        IpcRequest::ApplyFirstRunPreset {
            auto_organize: true,
            theme_mode: ThemeMode::Dark,
            locale: "ar".into(),
        },
    );
    assert_eq!(preset, IpcResponse::Ack);
    assert!(ctx.config.general.first_run_completed);
    assert_eq!(ctx.config.general.locale, "ar");
    assert_eq!(ctx.doc.state().boxes.len(), 2);

    let box_id = ctx.doc.state().boxes[0].id;
    let tab_id = ctx.doc.state().boxes[0].tabs[0].id;
    assert!(matches!(
        dispatch_req(&mut ctx, IpcRequest::GetBoxDetails(box_id)),
        IpcResponse::BoxDetails(_)
    ));
    let upd = dispatch_req(
        &mut ctx,
        IpcRequest::UpdateBoxSettings {
            box_id,
            title: "Media Updated".into(),
            frozen: true,
            title_visibility: TitleVisibility::Mouseover,
            opacity: 0.9,
            away_opacity: 0.4,
        },
    );
    assert_eq!(upd, IpcResponse::Ack);
    let upd_tab = dispatch_req(
        &mut ctx,
        IpcRequest::UpdateTabSettings {
            tab_id,
            sort: TabSort {
                mode: SortMode::Name,
                descending: false,
            },
            view: ViewMode::default(),
            source: TabSource::Manual,
        },
    );
    assert_eq!(upd_tab, IpcResponse::Ack);
}

#[derive(Default)]
struct SpyAdapter {
    apply_calls: usize,
    sync_only_calls: usize,
    synced_placements: BTreeMap<deskr_core::BoxId, deskr_core::BoxPlacement>,
}

impl crate::lifecycle_handlers::LifecycleSurfaceAdapter for SpyAdapter {
    fn detect_hierarchy(&self) -> Result<deskr_platform::DesktopHierarchyInfo, PlatformError> {
        Ok(deskr_platform::DesktopHierarchyInfo {
            topology: deskr_platform::DesktopTopology::ClassicProgman,
            desktop_root_hwnd: 1,
            progman_hwnd: 1,
            defview_hwnd: None,
            listview_hwnd: None,
            workerw_hwnd: None,
        })
    }
    fn enumerate_monitors(&self) -> Result<Vec<deskr_core::MonitorDescriptor>, PlatformError> {
        Ok(Vec::new())
    }
    fn set_desktop_icons_visible(&mut self, _: bool) -> Result<(), PlatformError> {
        Ok(())
    }
    fn reattach_or_recreate_boxes(
        &mut self,
        _: isize,
        _: &deskr_core::WorkspaceState,
        _: &BTreeMap<deskr_core::BoxId, deskr_core::BoxPlacement>,
        _: &[deskr_core::MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        Ok(())
    }
    fn apply_placements(
        &mut self,
        _: &BTreeMap<deskr_core::BoxId, deskr_core::BoxPlacement>,
        _: &[deskr_core::MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        self.apply_calls += 1;
        Ok(())
    }
    fn sync_placements_only(
        &mut self,
        placements: &BTreeMap<deskr_core::BoxId, deskr_core::BoxPlacement>,
        _: &[deskr_core::MonitorDescriptor],
    ) {
        self.sync_only_calls += 1;
        self.synced_placements = placements.clone();
    }
    fn resize_box_dpi(
        &mut self,
        _: isize,
        _: u32,
        _: deskr_core::RectI32,
    ) -> Result<(), PlatformError> {
        Ok(())
    }
    fn verify_z_order(&mut self, _: isize) -> Result<(), PlatformError> {
        Ok(())
    }
    fn set_efficiency_mode(&self, _: bool) -> Result<(), PlatformError> {
        Ok(())
    }
}

struct SpyDriver;
impl crate::event_loop::HostLoopDriver for SpyDriver {
    fn pump_messages(&mut self) {}
    fn drain_lifecycle_events(&mut self) -> Vec<deskr_platform::DesktopLifecycleEvent> {
        Vec::new()
    }
    fn wait_for_events(&mut self, _: Option<u32>) -> Result<(), crate::HostError> {
        Ok(())
    }
}

struct EmptyIpc;
impl deskr_platform::IpcServer for EmptyIpc {
    fn drain_frames(&mut self) -> Vec<deskr_platform::PendingIpcFrame> {
        Vec::new()
    }
    fn broadcast_event_frame(&mut self, _: Vec<u8>) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[test]
fn step_host_once_with_layout_dirty_calls_sync_placements_only_without_apply() {
    let reg = Arc::new(Mutex::new(BTreeMap::new()));
    let mut ctx = ctx_with_autostart(reg);
    let (box_id, _) = ctx
        .doc
        .create_box("RollupBox", "Main", deskr_core::BoxPlacement::default())
        .expect("box");
    ctx.doc.set_box_rolled_up(None, box_id, true).expect("roll");
    ctx.layout_dirty = true;

    let mut lc = HostLifecycleState::default();
    let mut driver = SpyDriver;
    let mut adapter = SpyAdapter::default();
    let mut ipc = EmptyIpc;
    let mut host = DummyHost;
    let mut journal = StateJournal::new(1, 100, 10);
    let jstore = MemJournal(RefCell::new(Some(journal.clone())));
    let cstore = MemCrashes(RefCell::new(CrashHistory::new()));

    crate::event_loop::step_host_once(
        &mut ctx,
        &mut lc,
        &mut driver,
        &mut adapter,
        &mut ipc,
        &mut host,
        &jstore,
        &mut journal,
        &cstore,
        None,
        &deskr_core::SnapConfig::default(),
        std::time::Instant::now(),
        10,
    )
    .expect("step");

    assert!(!ctx.layout_dirty);
    assert_eq!(adapter.apply_calls, 0);
    assert_eq!(adapter.sync_only_calls, 1);
    assert!(adapter.synced_placements[&box_id].rolled_up);
}
