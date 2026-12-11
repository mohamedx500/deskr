//! OLE drag-and-drop bridge for box windows (`Manual` refs, `FolderPortal`, `ExecutableTile`, reorder).
#![cfg(windows)]

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use deskr_core::{BoxId, DesktopDocument, ItemId, TabId};
use deskr_platform::{
    DragDropHost, DragModifiers, DragOutOutcome, DragPayload, DropEffect, DropEffectMask,
    DropFeedback, DropTargetHandler, DropTargetHit, negotiate_drop_effect,
};
use deskr_platform_windows::ole_drag_drop::WindowsDragDropHost;
use deskr_ui_kit::{BoxHitMap, BoxHitTarget};

use crate::host_dnd_ops::apply_drop_op;

#[derive(Debug, Clone)]
pub(crate) struct BoxDropSnapshot {
    pub(crate) box_id: BoxId,
    pub(crate) active_tab: TabId,
    pub(crate) is_virtual_box: bool,
    pub(crate) hit_map: BoxHitMap,
    pub(crate) item_paths: BTreeMap<ItemId, PathBuf>,
}

#[derive(Debug, Clone)]
pub(crate) struct ActiveInternalDrag {
    pub(crate) source_tab: TabId,
    pub(crate) item_ids: Vec<ItemId>,
}

#[derive(Debug, Clone)]
pub(crate) enum PendingDndOp {
    HoverTab {
        box_id: BoxId,
        tab_id: TabId,
    },
    Drop {
        box_id: BoxId,
        hit: DropTargetHit,
        paths: Vec<PathBuf>,
        effect: DropEffect,
    },
}

#[derive(Default)]
pub(crate) struct DndSharedState {
    pub(crate) boxes: BTreeMap<BoxId, BoxDropSnapshot>,
    pub(crate) active_hover_box: Option<BoxId>,
    pub(crate) active_hover_tile: Option<ItemId>,
    pub(crate) tab_hover_since: Option<(BoxId, TabId, Instant)>,
    pub(crate) internal_drag: Option<ActiveInternalDrag>,
    pub(crate) pending_ops: VecDeque<PendingDndOp>,
}

pub(crate) struct HostDndCoordinator {
    pub(crate) ole_host: WindowsDragDropHost,
    pub(crate) shared: Rc<RefCell<DndSharedState>>,
    registered_hwnds: BTreeMap<BoxId, isize>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for HostDndCoordinator {
    fn default() -> Self {
        Self {
            ole_host: WindowsDragDropHost::default(),
            shared: Rc::new(RefCell::new(DndSharedState::default())),
            registered_hwnds: BTreeMap::new(),
            wakeup: None,
        }
    }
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

    pub(crate) fn update_snapshot(&self, snap: BoxDropSnapshot) {
        self.shared.borrow_mut().boxes.insert(snap.box_id, snap);
    }

    pub(crate) fn start_outbound_drag(
        &mut self,
        _source_box: BoxId,
        source_tab: TabId,
        item_ids: Vec<ItemId>,
        paths: Vec<PathBuf>,
    ) -> Option<DragOutOutcome> {
        if paths.is_empty() {
            return None;
        }
        self.shared.borrow_mut().internal_drag = Some(ActiveInternalDrag {
            source_tab,
            item_ids,
        });
        let res = self
            .ole_host
            .start_file_drag(&paths, DropEffectMask::ALL)
            .ok();
        self.shared.borrow_mut().internal_drag = None;
        res
    }

    pub(crate) fn drain_and_apply(
        &self,
        doc: &mut DesktopDocument,
        now_epoch_secs: u64,
    ) -> (bool, bool) {
        let ops: Vec<PendingDndOp> = self.shared.borrow_mut().pending_ops.drain(..).collect();
        let mut doc_changed = false;
        let mut tab_switched = false;
        for op in ops {
            match op {
                PendingDndOp::HoverTab { box_id, tab_id } => {
                    if doc.set_active_tab(box_id, tab_id).is_ok() {
                        doc_changed = true;
                        tab_switched = true;
                    }
                }
                PendingDndOp::Drop {
                    box_id,
                    hit,
                    paths,
                    effect,
                } => {
                    let internal = self.shared.borrow_mut().internal_drag.take();
                    if apply_drop_op(
                        doc,
                        box_id,
                        hit,
                        &paths,
                        effect,
                        internal.as_ref(),
                        now_epoch_secs,
                    ) {
                        doc_changed = true;
                    }
                }
            }
        }
        (doc_changed, tab_switched)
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
            st.pending_ops.push_back(PendingDndOp::Drop {
                box_id: self.box_id,
                hit: fb.hit.clone(),
                paths: paths.clone(),
                effect: fb.effect,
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
    match snap.hit_map.hit_test(x_dip, y_dip) {
        BoxHitTarget::TabPill(tab_id) if tab_id != snap.active_tab => {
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
            DropFeedback::default()
        }
        BoxHitTarget::ItemTile {
            item_id,
            slot_idx,
            is_executable,
        } => {
            st.tab_hover_since = None;
            if is_executable && let Some(path) = snap.item_paths.get(&item_id) {
                st.active_hover_tile = Some(item_id);
                let hit = DropTargetHit::ExecutableTile {
                    box_id,
                    tab_id: snap.active_tab,
                    item_id,
                    target_path: path.clone(),
                };
                let effect = negotiate_drop_effect(allowed, modifiers, &hit);
                return DropFeedback { effect, hit };
            }
            let hit = box_insertion_hit(&snap, Some(slot_idx));
            let effect = negotiate_drop_effect(allowed, modifiers, &hit);
            DropFeedback { effect, hit }
        }
        _ => {
            st.tab_hover_since = None;
            let hit = box_insertion_hit(&snap, None);
            let effect = negotiate_drop_effect(allowed, modifiers, &hit);
            DropFeedback { effect, hit }
        }
    }
}

fn box_insertion_hit(snap: &BoxDropSnapshot, insert_index: Option<usize>) -> DropTargetHit {
    DropTargetHit::BoxInsertion {
        box_id: snap.box_id,
        tab_id: snap.active_tab,
        insert_index,
        preferred_effect: if snap.is_virtual_box {
            DropEffect::Copy
        } else {
            DropEffect::Move
        },
        is_virtual_box: snap.is_virtual_box,
    }
}
