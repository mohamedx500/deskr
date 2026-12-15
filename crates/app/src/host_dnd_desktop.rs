//! OLE `IDropTarget` handler and drop execution for `UnboxedDesktopOverlay` and `DesktopBackdropWindow`.
#![cfg(windows)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use deskr_core::{
    BoxId, DesktopDocument, MonitorDescriptor, RectI32, ShellItemIdentity, normalize_path_key,
};
use deskr_features::unboxed_grid::DesktopGridSpec;
use deskr_platform::{
    DesktopFolders, DragModifiers, DragPayload, DropEffect, DropEffectMask, DropFeedback,
    DropTargetHandler, DropTargetHit, ShellFileOps,
};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::shell_desktop_view::{
    cursor_screen_pos_px, position_native_desktop_items, read_native_desktop_items,
    read_native_desktop_metrics,
};
use deskr_platform_windows::shell_ops::WindowsShellOps;

use crate::host_dnd::{ActiveInternalDrag, DndSharedState, PendingDndOp};
use crate::host_item_drag::item_ref_to_shell_identity;
use crate::host_render::HostRenderState;
use crate::host_unboxed::HostUnboxedState;

pub(crate) struct DesktopDropHandler {
    pub(crate) shared: Rc<RefCell<DndSharedState>>,
    pub(crate) wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl DesktopDropHandler {
    fn wake(&self) {
        if let Some(ref cb) = self.wakeup {
            cb();
        }
    }

    fn effect_for(&self, modifiers: DragModifiers, allowed: DropEffectMask) -> DropEffect {
        let internal = self.shared.borrow().internal_drag.is_some();
        if internal {
            if allowed.allows(DropEffect::Move) {
                return DropEffect::Move;
            }
            if allowed.allows(DropEffect::Copy) {
                return DropEffect::Copy;
            }
            return DropEffect::None;
        }
        if modifiers.ctrl && allowed.allows(DropEffect::Copy) {
            DropEffect::Copy
        } else if modifiers.shift && allowed.allows(DropEffect::Move) {
            DropEffect::Move
        } else if modifiers.alt && allowed.allows(DropEffect::Link) {
            DropEffect::Link
        } else if allowed.allows(DropEffect::Move) {
            DropEffect::Move
        } else if allowed.allows(DropEffect::Copy) {
            DropEffect::Copy
        } else if allowed.allows(DropEffect::Link) {
            DropEffect::Link
        } else {
            DropEffect::None
        }
    }
}

impl DropTargetHandler for DesktopDropHandler {
    fn on_drag_enter(
        &mut self,
        _hwnd: isize,
        _x_dip: f32,
        _y_dip: f32,
        _payload: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        DropFeedback {
            effect: self.effect_for(modifiers, allowed),
            hit: DropTargetHit::None,
        }
    }

    fn on_drag_over(
        &mut self,
        _hwnd: isize,
        _x_dip: f32,
        _y_dip: f32,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        DropFeedback {
            effect: self.effect_for(modifiers, allowed),
            hit: DropTargetHit::None,
        }
    }

    fn on_drag_leave(&mut self, _hwnd: isize) {}

    fn on_drop(
        &mut self,
        _hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        payload: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let effect = self.effect_for(modifiers, allowed);
        let drop_screen_px =
            cursor_screen_pos_px().unwrap_or((x_dip.round() as i32, y_dip.round() as i32));
        let DragPayload::Files(paths) = payload;
        if effect != DropEffect::None {
            let mut st = self.shared.borrow_mut();
            let internal = st.internal_drag.take();
            st.consumed_by_deskr_target = true;
            st.pending_ops.push_back(PendingDndOp::DropOnDesktop {
                drop_screen_px,
                paths: paths.clone(),
                effect,
                internal,
            });
            drop(st);
            self.wake();
        }
        DropFeedback {
            effect,
            hit: DropTargetHit::None,
        }
    }
}

/// Outcome of applying a [`PendingDndOp::DropOnDesktop`] operation.
#[derive(Debug, Default)]
pub(crate) struct DesktopDropOutcome {
    pub(crate) doc_changed: bool,
    pub(crate) positions_changed: bool,
    pub(crate) source_box: Option<BoxId>,
    pub(crate) native_targets: Vec<(ShellItemIdentity, (i32, i32))>,
}

/// Applies a drop onto Deskr's desktop surface (Box drag-out, unboxed icon reposition, or Explorer drop).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_desktop_drop_op(
    doc: &mut DesktopDocument,
    render: &mut HostRenderState,
    unboxed: &mut HostUnboxedState,
    manager: &WindowsDesktopManager,
    monitors: &[MonitorDescriptor],
    desktop_folders: Option<&DesktopFolders>,
    drop_screen_px: (i32, i32),
    paths: &[PathBuf],
    effect: DropEffect,
    internal: Option<ActiveInternalDrag>,
) -> DesktopDropOutcome {
    match internal {
        Some(ActiveInternalDrag::BoxItems {
            source_box,
            source_tab,
            source_is_manual: true,
            item_ids,
            ..
        }) => apply_box_to_desktop_drop(
            doc,
            render,
            unboxed,
            monitors,
            source_box,
            source_tab,
            &item_ids,
            drop_screen_px,
        ),
        Some(ActiveInternalDrag::UnboxedItems { items, .. }) => {
            apply_unboxed_reposition_drop(unboxed, manager, monitors, &items, drop_screen_px)
        }
        Some(ActiveInternalDrag::BoxItems {
            source_is_manual: false,
            paths: item_paths,
            ..
        }) => apply_external_files_to_desktop(
            &item_paths,
            effect,
            desktop_folders,
            unboxed,
            monitors,
            drop_screen_px,
        ),
        None => apply_external_files_to_desktop(
            paths,
            effect,
            desktop_folders,
            unboxed,
            monitors,
            drop_screen_px,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_box_to_desktop_drop(
    doc: &mut DesktopDocument,
    render: &mut HostRenderState,
    unboxed: &mut HostUnboxedState,
    monitors: &[MonitorDescriptor],
    source_box: BoxId,
    source_tab: deskr_core::TabId,
    item_ids: &[deskr_core::ItemId],
    drop_screen_px: (i32, i32),
) -> DesktopDropOutcome {
    let mut identities = Vec::with_capacity(item_ids.len());
    let mut removed_any = false;
    for &id in item_ids {
        let ident = doc.state().items.get(&id).map(item_ref_to_shell_identity);
        if matches!(doc.remove_item_from_manual_tab(source_tab, id), Ok(true)) {
            removed_any = true;
            if let Some(sh) = ident {
                identities.push(sh);
            }
        }
    }
    if !removed_any {
        return DesktopDropOutcome::default();
    }
    let inter = render.interactions.entry(source_box).or_default();
    for &id in item_ids {
        inter.selected.remove(&id);
    }
    let (wa, dpi) = overlay_fallback_work_area(unboxed, monitors);
    let native_targets =
        unboxed.place_returned_items_with_coords(&identities, Some(drop_screen_px), wa, dpi);
    DesktopDropOutcome {
        doc_changed: true,
        positions_changed: true,
        source_box: Some(source_box),
        native_targets,
    }
}

fn apply_unboxed_reposition_drop(
    unboxed: &mut HostUnboxedState,
    manager: &WindowsDesktopManager,
    monitors: &[MonitorDescriptor],
    items: &[crate::host_unboxed_drag::DraggedUnboxedItem],
    drop_screen_px: (i32, i32),
) -> DesktopDropOutcome {
    let targets = unboxed.reposition_dragged_items_at(items, drop_screen_px, manager);
    if !targets.is_empty() && !crate::host_adapter::is_headless_test_desktop() {
        let _ = position_native_desktop_items(&targets, monitors);
    }
    DesktopDropOutcome {
        doc_changed: false,
        positions_changed: !targets.is_empty(),
        source_box: None,
        native_targets: targets,
    }
}

fn apply_external_files_to_desktop(
    paths: &[PathBuf],
    effect: DropEffect,
    desktop_folders: Option<&DesktopFolders>,
    unboxed: &mut HostUnboxedState,
    monitors: &[MonitorDescriptor],
    drop_screen_px: (i32, i32),
) -> DesktopDropOutcome {
    let Some(folders) = desktop_folders else {
        return DesktopDropOutcome::default();
    };
    let user_norm = normalize_dir(&folders.user_desktop);
    let to_transfer: Vec<PathBuf> = paths
        .iter()
        .filter(|p| {
            let norm = normalize_path_key(&p.to_string_lossy());
            !norm.starts_with(&user_norm)
        })
        .cloned()
        .collect();
    if to_transfer.is_empty() {
        return DesktopDropOutcome::default();
    }
    let ok = match effect {
        DropEffect::Copy => WindowsShellOps
            .copy_items(&to_transfer, &folders.user_desktop)
            .is_ok(),
        DropEffect::Move => WindowsShellOps
            .move_items(&to_transfer, &folders.user_desktop)
            .is_ok(),
        DropEffect::Link => WindowsShellOps
            .create_links(&to_transfer, &folders.user_desktop)
            .is_ok(),
        DropEffect::None => false,
    };
    if !ok {
        return DesktopDropOutcome::default();
    }
    let idents: Vec<ShellItemIdentity> = to_transfer
        .iter()
        .filter_map(|src| src.file_name().map(|n| folders.user_desktop.join(n)))
        .map(|dst| {
            let is_dir = dst.is_dir();
            deskr_platform_windows::shell_desktop_view::build_filesystem_or_shortcut_identity(
                &dst, is_dir,
            )
        })
        .collect();
    let (wa, dpi) = overlay_fallback_work_area(unboxed, monitors);
    let _ = unboxed.place_returned_items_with_coords(&idents, Some(drop_screen_px), wa, dpi);
    DesktopDropOutcome {
        doc_changed: false,
        positions_changed: !idents.is_empty(),
        source_box: None,
        native_targets: Vec::new(),
    }
}

/// Computes non-overlapping native desktop positions for explicitly returned items using live
/// read-only `IFolderView` occupancy so existing unmanaged icons are NEVER collided with or moved.
pub(crate) fn compute_native_drop_positions(
    identities: &[ShellItemIdentity],
    drop_screen_px: (i32, i32),
    monitors: &[MonitorDescriptor],
) -> Vec<(ShellItemIdentity, (i32, i32))> {
    let Some(primary) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
        return Vec::new();
    };
    let (live, metrics) = if crate::host_adapter::is_headless_test_desktop() {
        (Vec::new(), None)
    } else {
        (
            read_native_desktop_items(monitors).unwrap_or_default(),
            Some(read_native_desktop_metrics(primary.dpi)),
        )
    };
    let samples: Vec<(i32, i32)> = live.iter().filter_map(|s| s.original_pos_px).collect();
    let grid = match metrics {
        Some(m) => DesktopGridSpec::from_native_metrics(
            primary.work_area_px,
            primary.dpi,
            m.icon_size_px,
            m.spacing_px,
            &samples,
        ),
        None => DesktopGridSpec::from_native_positions(primary.work_area_px, primary.dpi, &samples),
    };
    let returning_paths: std::collections::BTreeSet<String> = identities
        .iter()
        .map(|i| normalize_path_key(i.resolvable_name()))
        .collect();
    let mut occupied = std::collections::BTreeSet::new();
    for item in &live {
        let norm = normalize_path_key(item.identity.resolvable_name());
        if returning_paths.contains(&norm) {
            continue;
        }
        if let Some((sx, sy)) = item.original_pos_px
            && let Some(cell) = grid.captured_pos_to_cell(sx, sy)
        {
            occupied.insert(cell);
        }
    }
    let slots = deskr_features::unboxed_grid::allocate_non_overlapping_drop_cells(
        identities.len(),
        drop_screen_px,
        &mut occupied,
        &grid,
    );
    identities
        .iter()
        .cloned()
        .zip(slots.into_iter().map(|(_, pos)| pos))
        .collect()
}

fn overlay_fallback_work_area(
    unboxed: &HostUnboxedState,
    monitors: &[MonitorDescriptor],
) -> (RectI32, u32) {
    let (wa, dpi) = unboxed.work_area_and_dpi();
    if wa.width > 0 && wa.height > 0 {
        return (wa, dpi.max(96));
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .map_or((RectI32::new(0, 0, 1920, 1032), 96), |m| {
            (m.work_area_px, m.dpi.max(96))
        })
}

fn normalize_dir(dir: &std::path::Path) -> String {
    let mut s = normalize_path_key(&dir.to_string_lossy());
    if !s.is_empty() && !s.ends_with('/') {
        s.push('/');
    }
    s
}
