//! Workspace state normalization, invariant verification, and snapshot records.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::appearance::BoxAppearance;
use crate::error::CoreError;
use crate::items::ItemRef;
use crate::layout::{BoxPlacement, MonitorTopologyKey};
use crate::model::{BoxId, ItemId, SnapshotId, TabId};
use crate::tabs::{DesktopTab, TabSource};

/// Current schema version for serialized [`WorkspaceState`].
pub const WORKSPACE_SCHEMA_VERSION: u32 = 1;

/// Box title bar visibility modes (`prompt.md` §5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TitleVisibility {
    /// Always render the title bar.
    #[default]
    Always,
    /// Show title bar only when pointer hovers over the box.
    Mouseover,
    /// Never show the title bar.
    Never,
    /// Show tabs as the title strip.
    InTabMode,
}

/// Logical desktop container holding ordered tabs and appearance metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesktopBox {
    /// Unique box identifier.
    pub id: BoxId,
    /// User-visible box title.
    pub title: String,
    /// Tabs belonging to this box (`>= 1`).
    pub tabs: Vec<DesktopTab>,
    /// Currently selected tab inside [`Self::tabs`].
    pub active_tab: TabId,
    /// Title visibility preference.
    pub title_visibility: TitleVisibility,
    /// Active box surface opacity (`0.05..=1.0`).
    pub opacity: f32,
    /// Cursor-away faded opacity (`0.05..=1.0`).
    pub away_opacity: f32,
    /// Optional per-box surface tint color (`0xRRGGBB`), overriding theme surface color.
    #[serde(default)]
    pub color_rgb: Option<u32>,
    /// Optional per-box title font family override.
    #[serde(default)]
    pub title_font_family: Option<String>,
    /// Optional per-box title font size override in DIPs (`8.0..=32.0`).
    #[serde(default)]
    pub title_font_size_dip: Option<f32>,
    /// Auto-roll up to title bar when cursor leaves and expand smoothly on hover.
    #[serde(default)]
    pub auto_rollup: bool,
}

impl DesktopBox {
    /// Returns this box's [`BoxAppearance`] projection.
    #[must_use]
    pub fn appearance(&self) -> BoxAppearance {
        BoxAppearance {
            title_visibility: self.title_visibility,
            opacity: self.opacity,
            away_opacity: self.away_opacity,
            color_rgb: self.color_rgb,
            title_font_family: self.title_font_family.clone(),
            title_font_size_dip: self.title_font_size_dip,
            auto_rollup: self.auto_rollup,
        }
    }
}

/// Normalized, deterministic workspace state used for persistence and snapshots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceState {
    /// Schema version (`WORKSPACE_SCHEMA_VERSION`).
    pub schema_version: u32,
    /// Next monotonic [`BoxId`] counter.
    pub next_box_id: u64,
    /// Next monotonic [`TabId`] counter.
    pub next_tab_id: u64,
    /// Next monotonic [`ItemId`] counter.
    pub next_item_id: u64,
    /// Ordered list of desktop boxes.
    pub boxes: Vec<DesktopBox>,
    /// Normalized item arena keyed by [`ItemId`].
    pub items: BTreeMap<ItemId, ItemRef>,
    /// Per-monitor-topology placements keyed canonically.
    #[serde(with = "topology_layouts_serde")]
    pub topology_layouts: BTreeMap<MonitorTopologyKey, BTreeMap<BoxId, BoxPlacement>>,
    /// Fallback placements when a topology has not been seen before.
    pub default_layouts: BTreeMap<BoxId, BoxPlacement>,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self {
            schema_version: WORKSPACE_SCHEMA_VERSION,
            next_box_id: 1,
            next_tab_id: 1,
            next_item_id: 1,
            boxes: Vec::new(),
            items: BTreeMap::new(),
            topology_layouts: BTreeMap::new(),
            default_layouts: BTreeMap::new(),
        }
    }
}

impl WorkspaceState {
    /// Verifies structural, referential, uniqueness, and counter invariants.
    pub fn validate_invariants(&self) -> Result<(), CoreError> {
        if self.schema_version != WORKSPACE_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "workspace",
                found: self.schema_version,
                expected: WORKSPACE_SCHEMA_VERSION,
            });
        }
        let (box_ids, referenced_items) = self.validate_boxes_and_tabs()?;
        self.validate_items_arena(&referenced_items)?;
        self.validate_placements(&box_ids)
    }

    fn validate_boxes_and_tabs(&self) -> Result<(BTreeSet<BoxId>, BTreeSet<ItemId>), CoreError> {
        let mut box_ids = BTreeSet::new();
        let mut tab_ids = BTreeSet::new();
        let mut manual_items = BTreeSet::new();
        let mut referenced = BTreeSet::new();

        for dbox in &self.boxes {
            if dbox.id.0 >= self.next_box_id || !box_ids.insert(dbox.id) {
                return Err(validation_err("boxes", "duplicate or out-of-range BoxId"));
            }
            dbox.appearance().validate()?;
            if dbox.tabs.is_empty() {
                return Err(validation_err("tabs", "desktop box must own >= 1 tab"));
            }
            validate_tab_set(
                dbox,
                self.next_tab_id,
                &mut tab_ids,
                &mut manual_items,
                &mut referenced,
            )?;
        }
        Ok((box_ids, referenced))
    }

    fn validate_items_arena(&self, referenced: &BTreeSet<ItemId>) -> Result<(), CoreError> {
        for (&id, item) in &self.items {
            if id != item.id || id.0 >= self.next_item_id {
                return Err(validation_err("items", "mismatched or out-of-range ItemId"));
            }
            if !referenced.contains(&id) {
                return Err(validation_err(
                    "items",
                    "orphaned ItemRef not referenced by any tab",
                ));
            }
        }
        for id in referenced {
            if !self.items.contains_key(id) {
                return Err(validation_err(
                    "tab.item_ids",
                    "tab references missing ItemId",
                ));
            }
        }
        Ok(())
    }

    fn validate_placements(&self, box_ids: &BTreeSet<BoxId>) -> Result<(), CoreError> {
        for (box_id, placement) in &self.default_layouts {
            if !box_ids.contains(box_id) || !placement.rect_dip.is_finite_non_neg() {
                return Err(validation_err("default_layouts", "invalid box placement"));
            }
        }
        for layout_map in self.topology_layouts.values() {
            for (box_id, placement) in layout_map {
                if !box_ids.contains(box_id) || !placement.rect_dip.is_finite_non_neg() {
                    return Err(validation_err("topology_layouts", "invalid box placement"));
                }
            }
        }
        Ok(())
    }

    /// Removes unreferenced [`ItemRef`] entries from [`Self::items`].
    pub fn prune_unreferenced_items(&mut self) {
        let referenced: BTreeSet<ItemId> = self
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .flat_map(|t| t.item_ids.iter().copied())
            .collect();
        self.items.retain(|id, _| referenced.contains(id));
    }
}

fn validate_tab_set(
    dbox: &DesktopBox,
    next_tab_id: u64,
    tab_ids: &mut BTreeSet<TabId>,
    manual_items: &mut BTreeSet<ItemId>,
    referenced: &mut BTreeSet<ItemId>,
) -> Result<(), CoreError> {
    let mut found_active = false;
    for tab in &dbox.tabs {
        if tab.id.0 >= next_tab_id || !tab_ids.insert(tab.id) {
            return Err(validation_err("tabs", "duplicate or out-of-range TabId"));
        }
        if tab.id == dbox.active_tab {
            found_active = true;
        }
        let mut per_tab = BTreeSet::new();
        for &item_id in &tab.item_ids {
            if !per_tab.insert(item_id) {
                return Err(validation_err(
                    "tab.item_ids",
                    "duplicate ItemId inside tab",
                ));
            }
            if matches!(tab.source, TabSource::Manual) && !manual_items.insert(item_id) {
                return Err(validation_err(
                    "tab.item_ids",
                    "ItemId duplicated across manual tabs",
                ));
            }
            referenced.insert(item_id);
        }
    }
    if !found_active {
        return Err(validation_err(
            "active_tab",
            "box active_tab does not match any owned tab",
        ));
    }
    Ok(())
}

fn validation_err(field: &'static str, msg: &str) -> CoreError {
    CoreError::Validation {
        field,
        reason: msg.to_owned(),
    }
}

/// Destructive workspace operation triggering an automatic pre-change snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DestructiveAction {
    /// Deleting an entire box and its tabs.
    DeleteBox,
    /// Bulk-cleaning missing items.
    BulkCleanup,
    /// Resetting rule-based tabs back to manual.
    ResetRules,
    /// Resetting stored box layouts.
    ResetLayout,
    /// Restoring an earlier snapshot.
    RestoreSnapshot,
}

/// Distinguishes user-named snapshots from automatic safety snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SnapshotKind {
    /// Explicitly created and named by the user.
    Named {
        /// Snapshot label.
        name: String,
    },
    /// Automatically captured prior to a destructive mutation.
    AutoBeforeDestructive {
        /// Destructive operation that triggered the capture.
        reason: DestructiveAction,
    },
}

/// Complete point-in-time snapshot of [`WorkspaceState`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotRecord {
    /// Monotonic snapshot identifier.
    pub id: SnapshotId,
    /// Creation time in Unix epoch seconds.
    pub created_epoch_secs: u64,
    /// Named vs automatic pre-destructive kind.
    pub kind: SnapshotKind,
    /// Captured valid [`WorkspaceState`].
    pub state: WorkspaceState,
}

/// Target scope for missing-item cleanup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CleanupScope {
    /// Remove all missing items across all boxes and tabs.
    AllMissing,
    /// Remove missing items only within a specific box.
    Box(BoxId),
    /// Remove missing items only within a specific tab.
    Tab(TabId),
}

pub use crate::document::DesktopDocument;

mod topology_layouts_serde {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::layout::{BoxPlacement, MonitorTopologyKey};
    use crate::model::BoxId;

    pub fn serialize<S>(
        map: &BTreeMap<MonitorTopologyKey, BTreeMap<BoxId, BoxPlacement>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let entries: Vec<(&MonitorTopologyKey, &BTreeMap<BoxId, BoxPlacement>)> =
            map.iter().collect();
        entries.serialize(serializer)
    }

    pub fn deserialize<'de, D>(
        deserializer: D,
    ) -> Result<BTreeMap<MonitorTopologyKey, BTreeMap<BoxId, BoxPlacement>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let entries: Vec<(MonitorTopologyKey, BTreeMap<BoxId, BoxPlacement>)> =
            Vec::deserialize(deserializer)?;
        let mut out = BTreeMap::new();
        for (key, boxes) in entries {
            let canonical = MonitorTopologyKey::from_monitors(key.monitors());
            out.entry(canonical)
                .or_insert_with(BTreeMap::new)
                .extend(boxes);
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
