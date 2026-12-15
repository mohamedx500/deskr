//! OLE drag-and-drop bridge for box windows (`Manual` refs, `FolderPortal`, `ExecutableTile`, reorder)
//! and desktop drop targets (`UnboxedDesktopOverlay` / `DesktopBackdropWindow`).
#![cfg(windows)]

#[path = "host_dnd_desktop.rs"]
pub(crate) mod desktop;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use deskr_core::{BoxId, ItemId, TabId};
use deskr_platform::{
    DragDropHost, DragModifiers, DragPayload, DropEffect, DropEffectMask, DropFeedback,
    DropTargetHandler, DropTargetHit, negotiate_drop_effect,
};
use deskr_platform_windows::ole_drag_drop::{FileDragResult, WindowsDragDropHost};
use deskr_ui_kit::{BoxHitMap, BoxHitTarget};

use crate::host_unboxed_drag::DraggedUnboxedItem;
use desktop::DesktopDropHandler;

#[derive(Debug, Clone)]
pub(crate) struct BoxDropSnapshot {
    pub(crate) box_id: BoxId,
    pub(crate) active_tab: TabId,
    pub(crate) is_virtual_box: bool,
    pub(crate) tab_is_virtual: BTreeMap<TabId, bool>,
    pub(crate) hit_map: BoxHitMap,
    pub(crate) item_paths: BTreeMap<ItemId, PathBuf>,
}

#[derive(Debug, Clone)]
pub(crate) enum ActiveInternalDrag {
    BoxItems {
        source_box: BoxId,
        source_tab: TabId,
        source_is_manual: bool,
        item_ids: Vec<ItemId>,
        paths: Vec<PathBuf>,
    },
    UnboxedItems {
        items: Vec<DraggedUnboxedItem>,
        paths: Vec<PathBuf>,
    },
}

#[derive(Debug, Clone)]
pub(crate) enum PendingDndOp {
    HoverTab {
        box_id: BoxId,
        tab_id: TabId,
    },
    DropOnBox {
        box_id: BoxId,
        hit: DropTargetHit,
        paths: Vec<PathBuf>,
        effect: DropEffect,
        internal: Option<ActiveInternalDrag>,
    },
    DropOnDesktop {
        drop_screen_px: (i32, i32),
        paths: Vec<PathBuf>,
        effect: DropEffect,
        internal: Option<ActiveInternalDrag>,
    },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct OutboundDragOutcome {
    pub(crate) result: FileDragResult,
    pub(crate) consumed_by_deskr_target: bool,
}

#[derive(Default)]
pub(crate) struct DndSharedState {
    pub(crate) boxes: BTreeMap<BoxId, BoxDropSnapshot>,
    pub(crate) active_hover_box: Option<BoxId>,
    pub(crate) active_hover_tile: Option<ItemId>,
    pub(crate) tab_hover_since: Option<(BoxId, TabId, Instant)>,
    pub(crate) internal_drag: Option<ActiveInternalDrag>,
    pub(crate) consumed_by_deskr_target: bool,
    pub(crate) pending_ops: VecDeque<PendingDndOp>,
}

#[derive(Default)]
pub(crate) struct HostDndCoordinator {
    pub(crate) ole_host: WindowsDragDropHost,
    pub(crate) shared: Rc<RefCell<DndSharedState>>,
    registered_hwnds: BTreeMap<BoxId, isize>,
    registered_desktop_hwnds: BTreeSet<isize>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl HostDndCoordinator {
    pub(crate) fn set_wakeup(&mut self, wakeup: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.wakeup = wakeup;
    }

    pub(crate) fn sync_box_targets(&mut self, hwnds: &[(BoxId, isize)]) {
        let desired: BTreeMap<BoxId, isize> = hwnds.iter().copied().collect();
        let stale: Vec<BoxId> = self
            .registered_hwnds
            .keys()
            .copied()
            .filter(|id| desired.get(id) != self.registered_hwnds.get(id))
            .collect();
        for id in stale {
            if let Some(hwnd) = self.registered_hwnds.remove(&id) {
                let _ = self.ole_host.revoke_drop_target(hwnd);
            }
        }
        for &(box_id, hwnd) in hwnds {
            if !self.registered_hwnds.contains_key(&box_id) {
                let handler = Box::new(BoxDropHandler {
                    box_id,
                    shared: Rc::clone(&self.shared),
                    wakeup: self.wakeup.clone(),
                });
                if self.ole_host.register_drop_target(hwnd, handler).is_ok() {
                    self.registered_hwnds.insert(box_id, hwnd);
                }
            }
        }
    }

    /// Registers or revokes OLE `IDropTarget` on Deskr's desktop surfaces (`UnboxedOverlay` / `Backdrop`).
    pub(crate) fn sync_desktop_targets(&mut self, hwnds: &[isize]) {
        let desired: BTreeSet<isize> = hwnds.iter().copied().filter(|&h| h != 0).collect();
        let stale: Vec<isize> = self
            .registered_desktop_hwnds
            .difference(&desired)
            .copied()
            .collect();
        for hwnd in stale {
            self.registered_desktop_hwnds.remove(&hwnd);
            let _ = self.ole_host.revoke_drop_target(hwnd);
        }
        for hwnd in desired {
            if !self.registered_desktop_hwnds.contains(&hwnd) {
                let handler = Box::new(DesktopDropHandler {
                    shared: Rc::clone(&self.shared),
                    wakeup: self.wakeup.clone(),
                });
                if self.ole_host.register_drop_target(hwnd, handler).is_ok() {
                    self.registered_desktop_hwnds.insert(hwnd);
                }
            }
        }
    }

    pub(crate) fn update_snapshot(&self, snap: BoxDropSnapshot) {
        self.shared.borrow_mut().boxes.insert(snap.box_id, snap);
    }

    /// Runs a synchronous native Windows Shell OLE `DoDragDrop` session for internal Box or Desktop items.
    pub(crate) fn start_outbound_drag_detailed(
        &mut self,
        internal: ActiveInternalDrag,
    ) -> Option<OutboundDragOutcome> {
        let paths = match &internal {
            ActiveInternalDrag::BoxItems { paths, .. }
            | ActiveInternalDrag::UnboxedItems { paths, .. } => paths.clone(),
        };
        if paths.is_empty() {
            return None;
        }
        {
            let mut st = self.shared.borrow_mut();
            st.consumed_by_deskr_target = false;
            st.internal_drag = Some(internal);
        }
        let res = self
            .ole_host
            .start_file_drag_detailed(&paths, DropEffectMask::ALL)
            .ok();
        let consumed = {
            let mut st = self.shared.borrow_mut();
            st.internal_drag = None;
            st.active_hover_box = None;
            st.active_hover_tile = None;
            st.tab_hover_since = None;
            st.consumed_by_deskr_target
        };
        res.map(|result| OutboundDragOutcome {
            result,
            consumed_by_deskr_target: consumed,
        })
    }

    pub(crate) fn take_pending_ops(&self) -> Vec<PendingDndOp> {
        self.shared.borrow_mut().pending_ops.drain(..).collect()
    }
}

struct BoxDropHandler {
    box_id: BoxId,
    shared: Rc<RefCell<DndSharedState>>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl BoxDropHandler {
    fn wake(&self) {
        if let Some(ref cb) = self.wakeup {
            cb();
        }
    }
}

impl DropTargetHandler for BoxDropHandler {
    fn on_drag_enter(
        &mut self,
        _hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        _payload: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let fb = evaluate_hover(
            &mut self.shared.borrow_mut(),
            self.box_id,
            x_dip,
            y_dip,
            modifiers,
            allowed,
        );
        self.wake();
        fb
    }

    fn on_drag_over(
        &mut self,
        _hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let mut st = self.shared.borrow_mut();
        let prev = st.active_hover_box;
        let fb = evaluate_hover(&mut st, self.box_id, x_dip, y_dip, modifiers, allowed);
        if prev != st.active_hover_box || !st.pending_ops.is_empty() {
            drop(st);
            self.wake();
        }
        fb
    }

    fn on_drag_leave(&mut self, _hwnd: isize) {
        let mut st = self.shared.borrow_mut();
        if st.active_hover_box == Some(self.box_id) {
            st.active_hover_box = None;
        }
        st.active_hover_tile = None;
        st.tab_hover_since = None;
        drop(st);
        self.wake();
    }

    fn on_drop(
        &mut self,
        _hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        payload: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback {
        let mut st = self.shared.borrow_mut();
        let fb = evaluate_hover(&mut st, self.box_id, x_dip, y_dip, modifiers, allowed);
        st.active_hover_box = None;
        st.active_hover_tile = None;
        st.tab_hover_since = None;
        let DragPayload::Files(paths) = payload;
        if fb.effect != DropEffect::None {
            let internal = st.internal_drag.take();
            st.consumed_by_deskr_target = true;
            st.pending_ops.push_back(PendingDndOp::DropOnBox {
                box_id: self.box_id,
                hit: fb.hit.clone(),
                paths: paths.clone(),
                effect: fb.effect,
                internal,
            });
        }
        drop(st);
        self.wake();
        fb
    }
}

fn evaluate_hover(
    st: &mut DndSharedState,
    box_id: BoxId,
    x_dip: f32,
    y_dip: f32,
    modifiers: DragModifiers,
    allowed: DropEffectMask,
) -> DropFeedback {
    let Some(snap) = st.boxes.get(&box_id).cloned() else {
        return DropFeedback::default();
    };
    st.active_hover_box = Some(box_id);
    st.active_hover_tile = None;
    let hit = match snap.hit_map.hit_test(x_dip, y_dip) {
        BoxHitTarget::TabPill(tab_id) => {
            if tab_id != snap.active_tab {
                track_tab_hover_switch(st, box_id, tab_id);
            }
            let is_virt = snap
                .tab_is_virtual
                .get(&tab_id)
                .copied()
                .unwrap_or(snap.is_virtual_box);
            box_insertion_hit_for_tab(box_id, tab_id, is_virt, None)
        }
        BoxHitTarget::ItemTile {
            item_id,
            slot_idx,
            is_executable,
        } => {
            st.tab_hover_since = None;
            if is_executable && let Some(path) = snap.item_paths.get(&item_id) {
                st.active_hover_tile = Some(item_id);
                DropTargetHit::ExecutableTile {
                    box_id,
                    tab_id: snap.active_tab,
                    item_id,
                    target_path: path.clone(),
                }
            } else {
                box_insertion_hit_for_tab(
                    box_id,
                    snap.active_tab,
                    snap.is_virtual_box,
                    Some(slot_idx),
                )
            }
        }
        _ => {
            st.tab_hover_since = None;
            box_insertion_hit_for_tab(box_id, snap.active_tab, snap.is_virtual_box, None)
        }
    };
    let effect = negotiate_drop_effect(allowed, modifiers, &hit);
    DropFeedback { effect, hit }
}

fn track_tab_hover_switch(st: &mut DndSharedState, box_id: BoxId, tab_id: TabId) {
    let switch = match st.tab_hover_since {
        Some((b, t, since)) if b == box_id && t == tab_id => {
            since.elapsed() >= Duration::from_millis(350)
        }
        _ => {
            st.tab_hover_since = Some((box_id, tab_id, Instant::now()));
            false
        }
    };
    if switch {
        st.pending_ops
            .push_back(PendingDndOp::HoverTab { box_id, tab_id });
        st.tab_hover_since = None;
    }
}

fn box_insertion_hit_for_tab(
    box_id: BoxId,
    tab_id: TabId,
    is_virtual_box: bool,
    insert_index: Option<usize>,
) -> DropTargetHit {
    DropTargetHit::BoxInsertion {
        box_id,
        tab_id,
        insert_index,
        preferred_effect: if is_virtual_box {
            DropEffect::Copy
        } else {
            DropEffect::Move
        },
        is_virtual_box,
    }
}
