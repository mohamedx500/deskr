use std::cell::RefCell;

use deskr_core::StateJournal;
use deskr_platform::PlatformError;

use super::*;

struct SurfaceProbeAdapter {
    displayed: bool,
    overlay_healthy: bool,
    backdrop_valid: bool,
    dragging: bool,
    icons_visible: bool,
    fast_visible: bool,
    set_visible_calls: usize,
    live_state: Option<deskr_platform::DesktopIconState>,
    explorer_pid: Option<u32>,
}

impl LifecycleSurfaceAdapter for SurfaceProbeAdapter {
    fn detect_hierarchy(&self) -> Result<deskr_platform::DesktopHierarchyInfo, PlatformError> {
        Ok(deskr_platform::DesktopHierarchyInfo {
            topology: deskr_platform::DesktopTopology::Win11RaisedProgman,
            progman_hwnd: 1,
            defview_hwnd: Some(2),
            listview_hwnd: Some(3),
            workerw_hwnd: Some(4),
            desktop_root_hwnd: 1,
        })
    }
    fn enumerate_monitors(&self) -> Result<Vec<deskr_core::MonitorDescriptor>, PlatformError> {
        Ok(vec![])
    }
    fn set_desktop_icons_visible(&mut self, v: bool) -> Result<(), PlatformError> {
        self.set_visible_calls += 1;
        self.icons_visible = v;
        self.fast_visible = v;
        Ok(())
    }
    fn reattach_or_recreate_boxes(
        &mut self,
        _: isize,
        _: &deskr_core::WorkspaceState,
        _: &std::collections::BTreeMap<deskr_core::BoxId, deskr_core::BoxPlacement>,
        _: &[deskr_core::MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        Ok(())
    }
    fn apply_placements(
        &mut self,
        _: &std::collections::BTreeMap<deskr_core::BoxId, deskr_core::BoxPlacement>,
        _: &[deskr_core::MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        Ok(())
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
    fn has_displayed_box_surfaces(&self) -> bool {
        self.displayed
    }
    fn has_healthy_unboxed_overlay(&self) -> bool {
        self.overlay_healthy
    }
    fn has_valid_quick_hide_backdrop(&self) -> bool {
        self.backdrop_valid
    }
    fn is_box_drag_active(&self) -> bool {
        self.dragging
    }
    fn is_native_desktop_visible_fast(&self) -> bool {
        self.fast_visible
    }
    fn desktop_icon_state(&self) -> Result<deskr_platform::DesktopIconState, PlatformError> {
        self.live_state
            .clone()
            .ok_or(PlatformError::Unsupported("mock"))
    }
    fn current_explorer_pid(&self) -> Option<u32> {
        self.explorer_pid
    }
}

fn sample_probe_adapter(displayed: bool, overlay_healthy: bool) -> SurfaceProbeAdapter {
    SurfaceProbeAdapter {
        displayed,
        overlay_healthy,
        backdrop_valid: true,
        dragging: false,
        icons_visible: true,
        fast_visible: true,
        set_visible_calls: 0,
        live_state: None,
        explorer_pid: Some(777),
    }
}

fn create_box_with_item(
    ctx: &mut HostRuntimeContext,
    title: &str,
) -> (deskr_core::BoxId, deskr_core::TabId) {
    let (box_id, tab_id) = ctx
        .doc
        .create_box(title, "Main", deskr_core::BoxPlacement::default())
        .expect("create");
    let obs = deskr_core::ItemObservation {
        source: deskr_core::IconSourceKey::FileId {
            volume_serial: 1,
            file_id: 42,
        },
        path: r"C:\Users\Test\Desktop\note.txt".into(),
        display_name: "note.txt".into(),
        kind: deskr_core::ItemKind::File,
        metadata: deskr_core::ItemMetadata::default(),
    };
    ctx.doc.add_item(tab_id, obs, 1).expect("add_item");
    (box_id, tab_id)
}

fn setup_hide_ctx(unboxed_stay_visible: bool) -> HostRuntimeContext {
    let mut ctx = sample_host_ctx();
    ctx.safe_mode = false;
    ctx.desktop_icons_hidden = false;
    ctx.config.general.hide_desktop_icons = true;
    ctx.config.general.unboxed_icons_stay_visible = unboxed_stay_visible;
    ctx
}

fn reconcile(
    ctx: &mut HostRuntimeContext,
    adapter: &mut SurfaceProbeAdapter,
    jstore: &MockJournalStore<'_>,
    journal: &mut StateJournal,
) {
    crate::event_loop_sync::reconcile_desktop_icon_safety(ctx, adapter, jstore, journal);
}

fn make_jstore(jh: &mut MockHost) -> MockJournalStore<'_> {
    MockJournalStore {
        host: RefCell::new(jh),
        saved: RefCell::new(None),
        corrupt: false,
    }
}

#[test]
fn desktop_icons_never_hide_without_displayed_surfaces_and_restore_on_render_failure() {
    let mut ctx = setup_hide_ctx(true);
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = make_jstore(&mut jh);
    let mut journal = StateJournal::new(1, 1, 1);
    let mut adapter = sample_probe_adapter(true, true);

    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);

    let _ = create_box_with_item(&mut ctx, "Work");
    adapter.displayed = false;
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);

    adapter.displayed = true;
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);
    assert_eq!(journal.observed_explorer_pid, Some(777));

    adapter.displayed = false;
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
}

#[test]
fn unhealthy_unboxed_overlay_forces_visible_native_icons_fallback() {
    let mut ctx = setup_hide_ctx(true);
    let _ = create_box_with_item(&mut ctx, "Work");
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = make_jstore(&mut jh);
    let mut journal = StateJournal::new(1, 1, 1);
    let mut adapter = sample_probe_adapter(true, false);

    // Unhealthy unboxed overlay prevents hiding even when Boxes are displayed.
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);

    // Once overlay renders cleanly, hiding succeeds; if it fails later, native icons auto-restore.
    adapter.overlay_healthy = true;
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);

    adapter.overlay_healthy = false;
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
}

#[test]
fn restore_and_explorer_restart_never_overwrite_manual_user_hide_setting() {
    let mut ctx = setup_hide_ctx(false);
    let _ = create_box_with_item(&mut ctx, "Work");
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = make_jstore(&mut jh);
    let mut journal = StateJournal::new(1, 1, 1);
    journal.desktop_icons = Some(deskr_core::DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: deskr_core::IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    ctx.desktop_icons_hidden = true;

    let mut adapter = sample_probe_adapter(false, true);
    adapter.icons_visible = false;
    adapter.live_state = Some(deskr_platform::DesktopIconState {
        registry_hide_icons: Some(1),
        shell_hide_icons: true,
        defview_visible: false,
        listview_visible: false,
    });

    // User manually set Explorer HideIcons = 1 -> restore must NOT flip icons back on.
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && !ctx.desktop_icons_hidden);

    // Explorer restart (`TaskbarCreated`) also respects manual HideIcons = 1 without fighting Explorer.
    let mut lc = HostLifecycleState::default();
    let res = handle_lifecycle_event(
        &mut lc,
        deskr_platform::DesktopLifecycleEvent::TaskbarCreated,
        &mut adapter,
        ctx.doc.state(),
        &deskr_core::SnapConfig::default(),
        true,
        false,
    );
    assert!(res.is_ok());
    assert_eq!(lc.taskbar_recoveries, 1);
}

#[test]
fn dual_crash_self_heal_is_idempotent_across_repeated_replays() {
    let mut jh = MockHost {
        defview_visible: false,
    };
    let mut dirty = StateJournal::new(55, 4242, 1_700_000_000);
    dirty.desktop_icons = Some(deskr_core::DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: deskr_core::IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    let jstore = MockJournalStore {
        host: RefCell::new(&mut jh),
        saved: RefCell::new(Some(dirty)),
        corrupt: false,
    };
    let crashes = MockCrashStore(RefCell::new(deskr_core::CrashHistory::new()));

    // First startup after dual crash (--host + --guard both killed) heals cleanly.
    let r1 = startup_self_heal_with_crashes(&jstore, &crashes, 1_700_000_100, 300, 3);
    assert!(matches!(r1, Ok(ref rep) if rep.healed && rep.recent_crash_count == 1));
    assert!(jstore.host.borrow().defview_visible);

    // Second replay on the now-clean journal is a strict idempotent no-op.
    let r2 = startup_self_heal_with_crashes(&jstore, &crashes, 1_700_000_110, 300, 3);
    assert!(matches!(r2, Ok(ref rep) if !rep.healed && rep.recent_crash_count == 1));
}

#[test]
fn explorer_refresh_reshowing_defview_is_rehidden_and_deleting_last_box_restores() {
    let mut ctx = setup_hide_ctx(true);
    let (box_id, _) = create_box_with_item(&mut ctx, "Desk");
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = make_jstore(&mut jh);
    let mut journal = StateJournal::new(1, 1, 1);
    let mut adapter = sample_probe_adapter(true, true);

    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);

    // Simulate Explorer F5/Refresh unexpectedly flipping SHELLDLL_DefView visible again.
    adapter.icons_visible = true;
    adapter.fast_visible = true;
    adapter.live_state = Some(deskr_platform::DesktopIconState {
        registry_hide_icons: Some(0),
        shell_hide_icons: false,
        defview_visible: true,
        listview_visible: true,
    });
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);

    // Deleting the last remaining box immediately restores native Windows desktop icons.
    ctx.doc.delete_box(box_id, 100).expect("delete");
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
}

#[test]
fn quick_hide_keeps_native_icons_hidden_while_backdrop_valid_and_restores_if_backdrop_fails() {
    let mut ctx = setup_hide_ctx(true);
    let _ = create_box_with_item(&mut ctx, "Desk");
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = make_jstore(&mut jh);
    let mut journal = StateJournal::new(1, 1, 1);
    let mut adapter = sample_probe_adapter(true, true);

    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);

    // Quick-Hide (double-click empty desktop): boxes + overlay hide, backdrop stays alive -> icons stay hidden.
    ctx.boxes_visible = false;
    adapter.displayed = false;
    adapter.overlay_healthy = false;
    adapter.backdrop_valid = true;
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);

    // Second double-click restores boxes + overlay cleanly without ever exposing boxed native icons.
    ctx.boxes_visible = true;
    adapter.displayed = true;
    adapter.overlay_healthy = true;
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);

    // Safety fallback: if quick-hide backdrop fails/disappears while hidden, native icons restore immediately.
    ctx.boxes_visible = false;
    adapter.displayed = false;
    adapter.overlay_healthy = false;
    adapter.backdrop_valid = false;
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
}

#[test]
fn empty_box_create_and_delete_emits_zero_desktop_icon_mutations() {
    let mut ctx = setup_hide_ctx(true);
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = make_jstore(&mut jh);
    let mut journal = StateJournal::new(1, 1, 1);
    let mut adapter = sample_probe_adapter(true, true);

    // 0 -> 1 empty box: native desktop icons stay untouched (ZERO set_desktop_icons_visible calls).
    let (box_id, _) = ctx
        .doc
        .create_box("Empty", "Main", deskr_core::BoxPlacement::default())
        .expect("create empty");
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
    assert_eq!(adapter.set_visible_calls, 0);

    // 1 -> 0 empty box deletion: still zero mutations to native desktop icons.
    ctx.doc.delete_box(box_id, 100).expect("delete empty");
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
    assert_eq!(adapter.set_visible_calls, 0);
}
