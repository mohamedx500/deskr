use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deskr_core::{
    CrashHistory, SortMode, StateJournal, TabSort, TabSource, ThemeMode, TitleVisibility, ViewMode,
};
use deskr_ipc::{IpcRequest, IpcResponse};
use deskr_platform::PlatformError;

#[path = "tests_m1_4_mocks.rs"]
mod mocks;

use crate::event_loop::{FrameWaitHint, next_wait_timeout_ms};
use crate::ipc_dispatch::{HostRuntimeContext, handle_ipc_request};
use crate::lifecycle_handlers::HostLifecycleState;
use mocks::{DummyHost, MemCrashes, MemJournal, ctx_with_autostart};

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
    let upd = dispatch_req(
        &mut ctx,
        IpcRequest::UpdateBoxSettings {
            box_id,
            title: "Media Updated".into(),
            frozen: true,
            title_visibility: TitleVisibility::Mouseover,
            opacity: 0.9,
            away_opacity: 0.4,
            color_rgb: Some(0x1E293B),
            title_font_family: Some("Cascadia Code".into()),
            title_font_size_dip: Some(16.0),
            auto_rollup: true,
        },
    );
    assert_eq!(upd, IpcResponse::Ack);
    let IpcResponse::BoxDetails(d) = dispatch_req(&mut ctx, IpcRequest::GetBoxDetails(box_id))
    else {
        panic!("expected BoxDetails");
    };
    assert_eq!(d.color_rgb, Some(0x1E293B));
    assert_eq!(d.title_font_family.as_deref(), Some("Cascadia Code"));
    assert_eq!(d.title_font_size_dip, Some(16.0));
    assert!(d.auto_rollup);
    let tab_upd = IpcRequest::UpdateTabSettings {
        tab_id,
        sort: TabSort {
            mode: SortMode::Name,
            descending: false,
        },
        view: ViewMode::default(),
        source: TabSource::Manual,
    };
    assert_eq!(dispatch_req(&mut ctx, tab_upd), IpcResponse::Ack);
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
