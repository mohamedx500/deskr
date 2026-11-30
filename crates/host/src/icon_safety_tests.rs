use std::cell::RefCell;

use deskr_core::StateJournal;
use deskr_platform::PlatformError;

use super::*;

struct SurfaceProbeAdapter {
    displayed: bool,
    icons_visible: bool,
}

impl LifecycleSurfaceAdapter for SurfaceProbeAdapter {
    fn detect_hierarchy(&self) -> Result<deskr_platform::DesktopHierarchyInfo, PlatformError> {
        Err(PlatformError::Unsupported("mock"))
    }
    fn enumerate_monitors(&self) -> Result<Vec<deskr_core::MonitorDescriptor>, PlatformError> {
        Ok(vec![])
    }
    fn set_desktop_icons_visible(&mut self, v: bool) -> Result<(), PlatformError> {
        self.icons_visible = v;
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
}

#[test]
fn desktop_icons_never_hide_without_displayed_surfaces_and_restore_on_render_failure() {
    let mut ctx = sample_host_ctx();
    ctx.safe_mode = false;
    ctx.config.general.hide_desktop_icons = true;
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = MockJournalStore {
        host: RefCell::new(&mut jh),
        saved: RefCell::new(None),
        corrupt: false,
    };
    let mut journal = StateJournal::new(1, 1, 1);
    let mut adapter = SurfaceProbeAdapter {
        displayed: true,
        icons_visible: true,
    };

    crate::event_loop_sync::reconcile_desktop_icon_safety(
        &mut ctx,
        &mut adapter,
        &jstore,
        &mut journal,
    );
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);

    let _ = ctx
        .doc
        .create_box("Work", "Main", deskr_core::BoxPlacement::default());
    adapter.displayed = false;
    crate::event_loop_sync::reconcile_desktop_icon_safety(
        &mut ctx,
        &mut adapter,
        &jstore,
        &mut journal,
    );
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);

    adapter.displayed = true;
    crate::event_loop_sync::reconcile_desktop_icon_safety(
        &mut ctx,
        &mut adapter,
        &jstore,
        &mut journal,
    );
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);

    adapter.displayed = false;
    crate::event_loop_sync::reconcile_desktop_icon_safety(
        &mut ctx,
        &mut adapter,
        &jstore,
        &mut journal,
    );
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
}
