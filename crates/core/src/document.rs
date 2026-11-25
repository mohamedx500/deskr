//! Encapsulated workspace mutations and automatic pre-destructive snapshotting.

use crate::error::CoreError;
use crate::items::{
    ItemAvailability, ItemObservation, ItemRef, find_matching_item_id, mark_missing,
    reconcile_observed_item,
};
use crate::layout::{BoxPlacement, MonitorTopologyKey};
use crate::model::{BoxId, ItemId, SnapshotId, TabId, TabSort, validate_non_empty_name};
use crate::snapshot::{
    DesktopBox, DestructiveAction, SnapshotKind, SnapshotRecord, TitleVisibility, WorkspaceState,
};
use crate::tabs::{DesktopTab, TabSource, ViewMode};

/// Owns [`WorkspaceState`] and [`SnapshotRecord`] history, enforcing auto-snapshots before destructive changes.
#[derive(Debug, Clone, PartialEq)]
pub struct DesktopDocument {
    pub(crate) state: WorkspaceState,
    pub(crate) snapshots: Vec<SnapshotRecord>,
    pub(crate) max_auto_snapshots: usize,
    pub(crate) next_snapshot_id: u64,
}

impl Default for DesktopDocument {
    fn default() -> Self {
        Self::new(20)
    }
}

impl DesktopDocument {
    /// Creates an empty document with an automatic snapshot retention cap.
    #[must_use]
    pub fn new(max_auto_snapshots: usize) -> Self {
        Self {
            state: WorkspaceState::default(),
            snapshots: Vec::new(),
            max_auto_snapshots: max_auto_snapshots.max(1),
            next_snapshot_id: 1,
        }
    }

    /// Reconstructs a validated [`DesktopDocument`] from persisted state and snapshot records.
    pub fn from_parts(
        state: WorkspaceState,
        snapshots: Vec<SnapshotRecord>,
        max_auto_snapshots: usize,
    ) -> Result<Self, CoreError> {
        state.validate_invariants()?;
        for snap in &snapshots {
            snap.state.validate_invariants()?;
        }
        let max_id = snapshots.iter().map(|s| s.id.0).max().unwrap_or(0);
        Ok(Self {
            state,
            snapshots,
            max_auto_snapshots: max_auto_snapshots.max(1),
            next_snapshot_id: max_id.saturating_add(1),
        })
    }

    /// Returns an immutable view of the active [`WorkspaceState`].
    #[must_use]
    pub fn state(&self) -> &WorkspaceState {
        &self.state
    }

    /// Returns all retained [`SnapshotRecord`] entries in chronological order.
    #[must_use]
    pub fn snapshots(&self) -> &[SnapshotRecord] {
        &self.snapshots
    }

    /// Creates a new box with one default manual tab and initial placement.
    pub fn create_box(
        &mut self,
        title: &str,
        default_tab_name: &str,
        placement: BoxPlacement,
    ) -> Result<(BoxId, TabId), CoreError> {
        let box_title = validate_non_empty_name(title)?;
        let tab_name = validate_non_empty_name(default_tab_name)?;
        if !placement.rect_dip.is_finite_non_neg() {
            return Err(CoreError::Layout("invalid initial box placement".into()));
        }
        let box_id = BoxId(self.state.next_box_id);
        self.state.next_box_id = self.state.next_box_id.saturating_add(1);
        let tab_id = TabId(self.state.next_tab_id);
        self.state.next_tab_id = self.state.next_tab_id.saturating_add(1);

        let tab = DesktopTab {
            id: tab_id,
            name: tab_name,
            source: TabSource::Manual,
            sort: TabSort::default(),
            view: ViewMode::default(),
            item_ids: Vec::new(),
        };
        self.state.boxes.push(DesktopBox {
            id: box_id,
            title: box_title,
            tabs: vec![tab],
            active_tab: tab_id,
            title_visibility: TitleVisibility::default(),
            opacity: 0.82,
            away_opacity: 0.45,
        });
        self.state.default_layouts.insert(box_id, placement);
        Ok((box_id, tab_id))
    }

    /// Appends a new tab to `box_id`.
    pub fn add_tab(
        &mut self,
        box_id: BoxId,
        name: &str,
        source: TabSource,
    ) -> Result<TabId, CoreError> {
        let tab_name = validate_non_empty_name(name)?;
        let dbox = self
            .state
            .boxes
            .iter_mut()
            .find(|b| b.id == box_id)
            .ok_or_else(|| CoreError::NotFound(format!("box {box_id:?}")))?;
        let tab_id = TabId(self.state.next_tab_id);
        self.state.next_tab_id = self.state.next_tab_id.saturating_add(1);
        dbox.tabs.push(DesktopTab {
            id: tab_id,
            name: tab_name,
            source,
            sort: TabSort::default(),
            view: ViewMode::default(),
            item_ids: Vec::new(),
        });
        Ok(tab_id)
    }

    /// Inserts a newly observed item into `tab_id` (or reconciles if already tracked).
    pub fn add_item(
        &mut self,
        tab_id: TabId,
        observation: ItemObservation,
        now_epoch_secs: u64,
    ) -> Result<ItemId, CoreError> {
        let Some(target_is_manual) = self.tab_is_manual(tab_id) else {
            return Err(CoreError::NotFound(format!("tab {tab_id:?}")));
        };
        if let Some(existing_id) =
            find_matching_item_id(&self.state.items, &observation.source, &observation.path)
        {
            if target_is_manual && self.item_in_other_manual_tab(tab_id, existing_id) {
                return Err(CoreError::Validation {
                    field: "tab.item_ids",
                    reason: "ItemId cannot belong to multiple manual tabs".to_owned(),
                });
            }
            reconcile_observed_item(&mut self.state.items, observation);
            self.push_item_to_tab(tab_id, existing_id);
            self.sort_tab_if_needed(tab_id);
            return Ok(existing_id);
        }
        let item_id = ItemId(self.state.next_item_id);
        self.state.next_item_id = self.state.next_item_id.saturating_add(1);
        let mut metadata = observation.metadata;
        if metadata.added_epoch_secs == 0 {
            metadata.added_epoch_secs = now_epoch_secs;
        }
        let manual_order = self.next_manual_order(tab_id);
        self.state.items.insert(
            item_id,
            ItemRef {
                id: item_id,
                source: observation.source,
                path: observation.path,
                display_name: observation.display_name,
                kind: observation.kind,
                availability: ItemAvailability::Available,
                metadata,
                manual_order,
            },
        );
        self.push_item_to_tab(tab_id, item_id);
        self.sort_tab_if_needed(tab_id);
        Ok(item_id)
    }

    /// Moves an item reference from `from_tab` to `to_tab`, preserving its [`ItemId`].
    pub fn move_item(
        &mut self,
        item_id: ItemId,
        from_tab: TabId,
        to_tab: TabId,
    ) -> Result<(), CoreError> {
        let Some(target_is_manual) = self.tab_is_manual(to_tab) else {
            return Err(CoreError::NotFound("source or target tab".into()));
        };
        if !self.has_tab(from_tab) {
            return Err(CoreError::NotFound("source or target tab".into()));
        }
        if from_tab == to_tab {
            return Ok(());
        }
        if target_is_manual
            && self
                .state
                .boxes
                .iter()
                .flat_map(|b| b.tabs.iter())
                .any(|t| {
                    t.id != from_tab
                        && t.id != to_tab
                        && matches!(t.source, TabSource::Manual)
                        && t.item_ids.contains(&item_id)
                })
        {
            return Err(CoreError::Validation {
                field: "tab.item_ids",
                reason: "ItemId cannot belong to multiple manual tabs".to_owned(),
            });
        }
        let removed = self.remove_item_from_tab(from_tab, item_id);
        if !removed {
            return Err(CoreError::NotFound(format!(
                "item {item_id:?} in {from_tab:?}"
            )));
        }
        self.push_item_to_tab(to_tab, item_id);
        Ok(())
    }

    /// Reconciles an observed filesystem item by `FileId` or normalized path fallback.
    pub fn reconcile_item(&mut self, observation: ItemObservation) -> Option<ItemId> {
        reconcile_observed_item(&mut self.state.items, observation)
    }

    /// Marks `item_id` as missing while keeping it visible for restoration or manual cleanup.
    pub fn mark_item_missing(
        &mut self,
        item_id: ItemId,
        now_epoch_secs: u64,
    ) -> Result<(), CoreError> {
        mark_missing(&mut self.state.items, item_id, now_epoch_secs)
    }

    /// Updates a box's placement for an optional monitor topology (or default layout).
    pub fn set_box_placement(
        &mut self,
        topology: Option<&MonitorTopologyKey>,
        box_id: BoxId,
        placement: BoxPlacement,
    ) -> Result<(), CoreError> {
        if !self.state.boxes.iter().any(|b| b.id == box_id) {
            return Err(CoreError::NotFound(format!("box {box_id:?}")));
        }
        if !placement.rect_dip.is_finite_non_neg() {
            return Err(CoreError::Layout("non-finite box placement".into()));
        }
        match topology {
            Some(key) => {
                self.state
                    .topology_layouts
                    .entry(key.clone())
                    .or_default()
                    .insert(box_id, placement);
            }
            None => {
                self.state.default_layouts.insert(box_id, placement);
            }
        }
        Ok(())
    }

    pub(crate) fn push_auto_snapshot(
        &mut self,
        reason: DestructiveAction,
        now_epoch_secs: u64,
    ) -> SnapshotId {
        let id = self.push_snapshot(
            SnapshotKind::AutoBeforeDestructive { reason },
            now_epoch_secs,
        );
        while self
            .snapshots
            .iter()
            .filter(|s| matches!(s.kind, SnapshotKind::AutoBeforeDestructive { .. }))
            .count()
            > self.max_auto_snapshots
        {
            let Some(pos) = self
                .snapshots
                .iter()
                .position(|s| matches!(s.kind, SnapshotKind::AutoBeforeDestructive { .. }))
            else {
                break;
            };
            self.snapshots.remove(pos);
        }
        id
    }

    pub(crate) fn push_snapshot(&mut self, kind: SnapshotKind, now_epoch_secs: u64) -> SnapshotId {
        let id = SnapshotId(self.next_snapshot_id);
        self.next_snapshot_id = self.next_snapshot_id.saturating_add(1);
        self.snapshots.push(SnapshotRecord {
            id,
            created_epoch_secs: now_epoch_secs,
            kind,
            state: self.state.clone(),
        });
        id
    }

    pub(crate) fn has_tab(&self, tab_id: TabId) -> bool {
        self.state
            .boxes
            .iter()
            .any(|b| b.tabs.iter().any(|t| t.id == tab_id))
    }

    pub(crate) fn tab_is_manual(&self, tab_id: TabId) -> Option<bool> {
        self.state
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .find(|t| t.id == tab_id)
            .map(|t| matches!(t.source, TabSource::Manual))
    }

    fn item_in_other_manual_tab(&self, tab_id: TabId, item_id: ItemId) -> bool {
        self.state
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .any(|t| {
                t.id != tab_id
                    && matches!(t.source, TabSource::Manual)
                    && t.item_ids.contains(&item_id)
            })
    }

    pub(crate) fn next_manual_order(&self, tab_id: TabId) -> u32 {
        self.state
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .find(|t| t.id == tab_id)
            .and_then(|t| {
                t.item_ids
                    .iter()
                    .filter_map(|id| self.state.items.get(id).map(|it| it.manual_order))
                    .max()
            })
            .map_or(0, |m| m.saturating_add(1))
    }

    pub(crate) fn push_item_to_tab(&mut self, tab_id: TabId, item_id: ItemId) -> bool {
        if let Some(tab) = self
            .state
            .boxes
            .iter_mut()
            .flat_map(|b| b.tabs.iter_mut())
            .find(|t| t.id == tab_id)
            && !tab.item_ids.contains(&item_id)
        {
            tab.item_ids.push(item_id);
            return true;
        }
        false
    }

    pub(crate) fn remove_item_from_tab(&mut self, tab_id: TabId, item_id: ItemId) -> bool {
        let Some(tab) = self
            .state
            .boxes
            .iter_mut()
            .flat_map(|b| b.tabs.iter_mut())
            .find(|t| t.id == tab_id)
        else {
            return false;
        };
        let before = tab.item_ids.len();
        tab.item_ids.retain(|&id| id != item_id);
        tab.item_ids.len() < before
    }
}
