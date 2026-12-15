//! Native desktop icon hide/restore safety reconciliation, overlay latching, and opaque-cover handoff.

use deskr_core::{IconHideMechanism, StateJournal, should_restore_desktop_icons};
use deskr_platform::JournalStore;

use crate::ipc_dispatch::HostRuntimeContext;
use crate::lifecycle_handlers::LifecycleSurfaceAdapter;

/// Keeps `UnboxedDesktopOverlay` latched once activated while at least one Deskr Box remains open,
/// eliminating needless `1 <-> 0` `SHELLDLL_DefView` hide/show thrashing when boxes become empty.
///
/// Crucially, `0 -> 1` empty-box creation still leaves `desktop_icons_hidden == false`, preserving
/// the zero-unsolicited-desktop-mutation invariant.
#[must_use]
pub(crate) fn should_keep_overlay_latched(ctx: &HostRuntimeContext) -> bool {
    ctx.desktop_icons_hidden && !ctx.doc.state().boxes.is_empty()
}

/// Ensures native desktop icons are hidden ONLY after replacement Box & unboxed overlay surfaces
/// are live and rendered, stays latched while boxes remain open, and restores cleanly behind an
/// opaque wallpaper-backed cover when all boxes are deleted or rendering fails.
pub(crate) fn reconcile_desktop_icon_safety(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    let overlay_ok =
        !ctx.config.general.unboxed_icons_stay_visible || adapter.has_healthy_unboxed_overlay();
    let surfaces_ready = if ctx.boxes_visible {
        adapter.has_displayed_box_surfaces() && overlay_ok
    } else {
        adapter.has_valid_quick_hide_backdrop()
    };
    let has_boxed_desktop = adapter.has_boxed_desktop_items(ctx.doc.state());
    let want_overlay = has_boxed_desktop || should_keep_overlay_latched(ctx);
    let allow_hide =
        !ctx.safe_mode && ctx.config.general.hide_desktop_icons && want_overlay && surfaces_ready;

    if allow_hide {
        if !ctx.desktop_icons_hidden {
            try_hide_native_icons_write_ahead(ctx, adapter, journal_store, journal);
        } else if adapter.is_native_desktop_visible_fast()
            && let Ok(live) = adapter.desktop_icon_state()
            && live.listview_visible
            && live.registry_hide_icons.unwrap_or(0) == 0
            && !live.shell_hide_icons
        {
            adapter.prepare_native_desktop_hide();
            let _ = adapter.set_desktop_icons_visible(false);
            adapter.on_native_desktop_hidden();
        }
    } else if ctx.desktop_icons_hidden {
        restore_native_icons_if_unmodified(ctx, adapter, journal_store, journal);
    }
}

/// Restores native desktop icons behind the opaque wallpaper cover before shutting down host surfaces,
/// committing any queued returned/repositioned icon coordinates while `SHELLDLL_DefView` is visible.
pub fn restore_native_icons_for_shutdown(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    if ctx.desktop_icons_hidden {
        restore_native_icons_if_unmodified(ctx, adapter, journal_store, journal);
    }
}

fn try_hide_native_icons_write_ahead(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    let orig_vis = journal
        .desktop_icons
        .as_ref()
        .is_none_or(|d| d.original_defview_visible);
    if !orig_vis {
        return;
    }
    if let Ok(live) = adapter.desktop_icon_state()
        && (live.registry_hide_icons.unwrap_or(0) != 0 || live.shell_hide_icons)
    {
        return;
    }
    let _lock = journal_store.acquire_lock();
    let now_secs = current_epoch_secs();
    journal.observed_explorer_pid = adapter.current_explorer_pid();
    if let Some(ref mut d) = journal.desktop_icons {
        d.modified_by_deskr = true;
        d.mechanism = IconHideMechanism::WindowVisibility;
    }
    journal.bump_generation(now_secs);
    let _ = journal_store.save(journal);

    adapter.prepare_native_desktop_hide();
    let hidden = adapter.set_desktop_icons_visible(false).is_ok();
    adapter.on_native_desktop_hidden();

    if hidden {
        ctx.desktop_icons_hidden = true;
    } else {
        if let Some(ref mut d) = journal.desktop_icons {
            d.modified_by_deskr = false;
            d.mechanism = IconHideMechanism::None;
        }
        journal.bump_generation(now_secs);
        let _ = journal_store.save(journal);
    }
}

fn restore_native_icons_if_unmodified(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    let _lock = journal_store.acquire_lock();
    let allow_restore = match (journal.desktop_icons.as_ref(), adapter.desktop_icon_state()) {
        (Some(snap), Ok(live)) => {
            should_restore_desktop_icons(snap, live.registry_hide_icons, live.shell_hide_icons)
        }
        (Some(snap), Err(_)) => snap.original_defview_visible,
        (None, _) => true,
    };
    if allow_restore {
        adapter.prepare_native_desktop_restore();
        let _ = adapter.set_desktop_icons_visible(true);
        adapter.commit_native_desktop_positions_visible();
    }
    adapter.on_native_desktop_restored();
    if let Some(ref mut d) = journal.desktop_icons {
        d.modified_by_deskr = false;
        d.mechanism = IconHideMechanism::None;
    }
    journal.bump_generation(current_epoch_secs());
    let _ = journal_store.save(journal);
    ctx.desktop_icons_hidden = false;
}

fn current_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_secs().max(1))
}
