use std::cell::RefCell;
use std::collections::BTreeMap;

use deskr_core::{
    BoxId, BoxPlacement, DesktopDocument, MonitorDescriptor, RectDip, RectI32, SnapConfig,
    WorkspaceState,
};
use deskr_platform::{
    DesktopHierarchyInfo, DesktopLifecycleEvent, DesktopTopology, PlatformError, SettingChangeKind,
};

use super::*;

struct MockSurfaceAdapter {
    hierarchy: DesktopHierarchyInfo,
    monitors: Vec<MonitorDescriptor>,
    recreated: u32,
    applied: u32,
    dpi_resizes: u32,
    z_verifies: u32,
    icons_hidden: bool,
    efficiency: bool,
    fail_defview_count: RefCell<u32>,
}

impl LifecycleSurfaceAdapter for MockSurfaceAdapter {
    fn detect_hierarchy(&self) -> Result<DesktopHierarchyInfo, PlatformError> {
        let mut h = self.hierarchy.clone();
        let mut rem = self.fail_defview_count.borrow_mut();
        if *rem > 0 {
            *rem -= 1;
            h.defview_hwnd = None;
        }
        Ok(h)
    }

    fn enumerate_monitors(&self) -> Result<Vec<MonitorDescriptor>, PlatformError> {
        Ok(self.monitors.clone())
    }

    fn set_desktop_icons_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
        self.icons_hidden = !visible;
        Ok(())
    }

    fn reattach_or_recreate_boxes(
        &mut self,
        _desktop_root_hwnd: isize,
        _workspace: &WorkspaceState,
        _placements: &BTreeMap<BoxId, BoxPlacement>,
        _monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        self.recreated += 1;
        Ok(())
    }

    fn apply_placements(
        &mut self,
        _placements: &BTreeMap<BoxId, BoxPlacement>,
        _monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        self.applied += 1;
        Ok(())
    }

    fn resize_box_dpi(
        &mut self,
        _hwnd: isize,
        _dpi: u32,
        _rect_px: RectI32,
    ) -> Result<(), PlatformError> {
        self.dpi_resizes += 1;
        Ok(())
    }

    fn verify_z_order(&mut self, _progman_hwnd: isize) -> Result<(), PlatformError> {
        self.z_verifies += 1;
        Ok(())
    }

    fn set_efficiency_mode(&self, _enabled: bool) -> Result<(), PlatformError> {
        let _ = self.efficiency;
        Ok(())
    }
}

fn sample_doc() -> DesktopDocument {
    let mut doc = DesktopDocument::new(8);
    if let Ok((_, tab_id)) = doc.create_box(
        "Main",
        "All",
        BoxPlacement {
            monitor_id: "MON1".into(),
            rect_dip: RectDip::new(20.0, 20.0, 300.0, 200.0),
            ..BoxPlacement::default()
        },
    ) {
        let _ = doc.add_item(
            tab_id,
            deskr_core::ItemObservation {
                source: deskr_core::IconSourceKey::FileId {
                    volume_serial: 1,
                    file_id: 99,
                },
                path: r"C:\Users\Test\Desktop\boxed.txt".into(),
                display_name: "boxed.txt".into(),
                kind: deskr_core::ItemKind::File,
                metadata: deskr_core::ItemMetadata::default(),
            },
            1,
        );
    }
    doc
}

fn sample_doc_and_adapter() -> (DesktopDocument, MockSurfaceAdapter) {
    let doc = sample_doc();
    let adapter = MockSurfaceAdapter {
        hierarchy: DesktopHierarchyInfo {
            topology: DesktopTopology::Win11RaisedProgman,
            desktop_root_hwnd: 100,
            progman_hwnd: 100,
            defview_hwnd: Some(101),
            listview_hwnd: Some(102),
            workerw_hwnd: Some(103),
        },
        monitors: vec![MonitorDescriptor {
            stable_id: "MON1".into(),
            bounds_px: RectI32 {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            work_area_px: RectI32 {
                x: 0,
                y: 0,
                width: 1920,
                height: 1032,
            },
            dpi: 96,
            is_primary: true,
        }],
        recreated: 0,
        applied: 0,
        dpi_resizes: 0,
        z_verifies: 0,
        icons_hidden: false,
        efficiency: false,
        fail_defview_count: RefCell::new(0),
    };
    (doc, adapter)
}

#[test]
fn lifecycle_handlers_cover_taskbar_and_display_changes() {
    let (doc, mut adapter) = sample_doc_and_adapter();
    let mut state = HostLifecycleState::default();
    let snap = SnapConfig::default();
    state
        .initialize(&adapter, doc.state(), &snap)
        .expect("init");

    let send = |st: &mut HostLifecycleState, ad: &mut MockSurfaceAdapter, ev| {
        handle_lifecycle_event(st, ev, ad, doc.state(), &snap, true, false)
    };
    send(
        &mut state,
        &mut adapter,
        DesktopLifecycleEvent::TaskbarCreated,
    )
    .expect("taskbar");
    assert_eq!(adapter.recreated, 1);
    assert!(adapter.icons_hidden);

    send(
        &mut state,
        &mut adapter,
        DesktopLifecycleEvent::DisplayChanged,
    )
    .expect("display");
    send(
        &mut state,
        &mut adapter,
        DesktopLifecycleEvent::SettingChanged(SettingChangeKind::WorkArea),
    )
    .expect("setting");
    assert_eq!(adapter.applied, 2);
}

#[test]
fn lifecycle_handlers_cover_power_uac_and_session_ending() {
    let (doc, mut adapter) = sample_doc_and_adapter();
    let mut state = HostLifecycleState::default();
    let snap = SnapConfig::default();
    state
        .initialize(&adapter, doc.state(), &snap)
        .expect("init");
    let send = |st: &mut HostLifecycleState, ad: &mut MockSurfaceAdapter, ev| {
        handle_lifecycle_event(st, ev, ad, doc.state(), &snap, true, false)
    };

    send(
        &mut state,
        &mut adapter,
        DesktopLifecycleEvent::PowerSuspend,
    )
    .expect("suspend");
    assert!(state.suspended && state.flush_requested);
    send(&mut state, &mut adapter, DesktopLifecycleEvent::PowerResume).expect("resume");
    assert!(!state.suspended && state.rescan_requested);

    send(
        &mut state,
        &mut adapter,
        DesktopLifecycleEvent::DesktopSwitched {
            is_default_desktop: false,
        },
    )
    .expect("uac enter");
    assert!(state.in_secure_desktop);

    let before_z = adapter.z_verifies;
    send(
        &mut state,
        &mut adapter,
        DesktopLifecycleEvent::DesktopSwitched {
            is_default_desktop: true,
        },
    )
    .expect("uac exit");
    assert!(!state.in_secure_desktop);
    assert_eq!(adapter.z_verifies, before_z + 1);

    send(
        &mut state,
        &mut adapter,
        DesktopLifecycleEvent::SessionEnding,
    )
    .expect("session ending");
    assert!(state.shutdown_requested);
}

#[test]
fn taskbar_created_retries_when_defview_not_ready_yet() {
    let (doc, mut adapter) = sample_doc_and_adapter();
    *adapter.fail_defview_count.borrow_mut() = 1;
    let mut state = HostLifecycleState::default();
    let snap = SnapConfig::default();

    handle_lifecycle_event(
        &mut state,
        DesktopLifecycleEvent::TaskbarCreated,
        &mut adapter,
        doc.state(),
        &snap,
        true,
        false,
    )
    .expect("transient missing defview must not error");
    assert!(state.taskbar_retry_deadline_mono_ms.is_some());
    assert!(!adapter.icons_hidden);

    state.taskbar_retry_deadline_mono_ms = Some(5000);
    crate::lifecycle_handlers::poll_taskbar_settle(
        &mut state,
        &mut adapter,
        doc.state(),
        &snap,
        true,
        false,
        100,
    );
    assert!(state.taskbar_retry_deadline_mono_ms.is_none());
    assert!(adapter.icons_hidden);
}
