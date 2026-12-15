use deskr_core::StateJournal;

use super::icon_safety_tests::{
    create_box_with_item, make_jstore, reconcile, sample_probe_adapter, setup_hide_ctx,
};
use super::{HostLifecycleState, MockHost};

#[test]
fn last_item_drag_out_stays_latched_and_deleting_last_box_restores_behind_cover() {
    let mut ctx = setup_hide_ctx(true);
    let (box_id, tab_id) = create_box_with_item(&mut ctx, "Desk");
    let item_id = ctx.doc.state().boxes[0].tabs[0].item_ids[0];
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = make_jstore(&mut jh);
    let mut journal = StateJournal::new(1, 1, 1);
    let mut adapter = sample_probe_adapter(true, true);

    // 0 -> 1 first boxed item hides DefView strictly behind the opaque wallpaper cover.
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);
    assert_eq!(
        adapter.events,
        vec!["prepare_hide_cover", "hide_defview", "clear_hide_cover"]
    );
    adapter.events.clear();

    // Drag last item out (1 -> 0) while box remains open: stay latched with ZERO DefView thrashing.
    ctx.doc
        .remove_item_from_manual_tab(tab_id, item_id)
        .expect("remove last item");
    ctx.layout_dirty = true;
    let mut lc = HostLifecycleState::default();
    crate::event_loop_sync::flush_and_sync_state(
        &mut ctx,
        &mut lc,
        &mut adapter,
        None,
        &deskr_core::SnapConfig::default(),
        std::time::Duration::from_secs(1),
        100,
    );
    assert_eq!(adapter.last_synced_unboxed_enabled, Some(true));
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);
    assert!(adapter.events.is_empty());

    // Delete last remaining box: strictly cover -> show DefView -> commit positions visible -> dismiss.
    ctx.doc.delete_box(box_id, 100).expect("delete last box");
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
    assert_eq!(
        adapter.events,
        vec![
            "prepare_restore_cover",
            "show_defview",
            "commit_positions_visible",
            "dismiss_overlay_after_restore"
        ]
    );
}

#[test]
fn clean_shutdown_while_latched_restores_behind_opaque_cover() {
    let mut ctx = setup_hide_ctx(true);
    let (_box_id, tab_id) = create_box_with_item(&mut ctx, "Desk");
    let item_id = ctx.doc.state().boxes[0].tabs[0].item_ids[0];
    let mut jh = MockHost {
        defview_visible: true,
    };
    let jstore = make_jstore(&mut jh);
    let mut journal = StateJournal::new(1, 1, 1);
    let mut adapter = sample_probe_adapter(true, true);

    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    ctx.doc
        .remove_item_from_manual_tab(tab_id, item_id)
        .expect("remove last item");
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(!adapter.icons_visible && ctx.desktop_icons_hidden);
    adapter.events.clear();

    crate::restore_native_icons_for_shutdown(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
    assert_eq!(
        adapter.events,
        vec![
            "prepare_restore_cover",
            "show_defview",
            "commit_positions_visible",
            "dismiss_overlay_after_restore"
        ]
    );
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
    assert!(adapter.events.is_empty());

    // 1 -> 0 empty box deletion: still zero mutations to native desktop icons.
    ctx.doc.delete_box(box_id, 100).expect("delete empty");
    reconcile(&mut ctx, &mut adapter, &jstore, &mut journal);
    assert!(adapter.icons_visible && !ctx.desktop_icons_hidden);
    assert_eq!(adapter.set_visible_calls, 0);
    assert!(adapter.events.is_empty());
}
