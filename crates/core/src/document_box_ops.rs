//! Box, tab, and item editing operations for Phase 1 interactions and Control Center.

use crate::document::DesktopDocument;
use crate::error::CoreError;
use crate::items::normalize_path_key;
use crate::layout::{BoxPlacement, MonitorTopologyKey, RectDip};
use crate::model::{
    BoxId, IconSourceKey, ItemId, SortMode, TabId, TabSort, validate_non_empty_name,
};
use crate::snapshot::{DestructiveAction, TitleVisibility};
use crate::tabs::{TabSource, ViewMode};

impl DesktopDocument {
    /// Switches the active tab inside `box_id`.
    pub fn set_active_tab(&mut self, box_id: BoxId, tab_id: TabId) -> Result<(), CoreError> {
        let dbox = self.find_box_mut(box_id)?;
        if !dbox.tabs.iter().any(|t| t.id == tab_id) {
            return Err(CoreError::NotFound(format!("tab {tab_id:?}")));
        }
        dbox.active_tab = tab_id;
        Ok(())
    }

    /// Renames `box_id` to a trimmed non-empty title.
    pub fn rename_box(&mut self, box_id: BoxId, new_title: &str) -> Result<(), CoreError> {
        let clean = validate_non_empty_name(new_title)?;
        let dbox = self.find_box_mut(box_id)?;
        dbox.title = clean;
        Ok(())
    }

    /// Updates title bar visibility and active/cursor-away opacities on `box_id`.
    pub fn update_box_appearance(
        &mut self,
        box_id: BoxId,
        title_visibility: TitleVisibility,
        opacity: f32,
        away_opacity: f32,
    ) -> Result<(), CoreError> {
        if !opacity.is_finite()
            || !(0.05..=1.0).contains(&opacity)
            || !away_opacity.is_finite()
            || !(0.05..=1.0).contains(&away_opacity)
        {
            return Err(CoreError::Validation {
                field: "box.opacity",
                reason: "opacity and away_opacity must be within 0.05..=1.0".to_owned(),
            });
        }
        let dbox = self.find_box_mut(box_id)?;
        dbox.title_visibility = title_visibility;
        dbox.opacity = opacity;
        dbox.away_opacity = away_opacity;
        Ok(())
    }

    /// Toggles or sets `rolled_up` on the box placement for `topology` (or default layout).
    pub fn set_box_rolled_up(
        &mut self,
        topology: Option<&MonitorTopologyKey>,
        box_id: BoxId,
        rolled_up: bool,
    ) -> Result<(), CoreError> {
        let pl = self.placement_mut(topology, box_id)?;
        pl.rolled_up = rolled_up;
        Ok(())
    }

    /// Sets `frozen` on the box placement for `topology` (or default layout).
    pub fn set_box_frozen(
        &mut self,
        topology: Option<&MonitorTopologyKey>,
        box_id: BoxId,
        frozen: bool,
    ) -> Result<(), CoreError> {
        let pl = self.placement_mut(topology, box_id)?;
        pl.frozen = frozen;
        Ok(())
    }

    /// Toggles maximize/restore on `box_id`, honoring `frozen` and saving `restore_rect_dip`.
    pub fn toggle_box_maximized(
        &mut self,
        topology: Option<&MonitorTopologyKey>,
        box_id: BoxId,
        work_area_dip: RectDip,
    ) -> Result<bool, CoreError> {
        let pl = self.placement_mut(topology, box_id)?;
        if pl.frozen {
            return Err(CoreError::BoxFrozen(box_id));
        }
        if pl.maximized {
            if let Some(restore) = pl.restore_rect_dip.take() {
                pl.rect_dip = restore;
            }
            pl.maximized = false;
        } else {
            pl.restore_rect_dip = Some(pl.rect_dip);
            pl.rect_dip = RectDip {
                x: work_area_dip.x + 8.0,
                y: work_area_dip.y + 8.0,
                width: (work_area_dip.width - 16.0).max(160.0),
                height: (work_area_dip.height - 16.0).max(120.0),
            };
            pl.maximized = true;
            pl.rolled_up = false;
        }
        Ok(pl.maximized)
    }

    /// Updates view mode settings (`Grid`/`List`, icon size, show names) on `tab_id`.
    pub fn set_tab_view(&mut self, tab_id: TabId, view: ViewMode) -> Result<(), CoreError> {
        view.icon_size.validate()?;
        let tab = self.find_tab_mut_err(tab_id)?;
        tab.view = view;
        Ok(())
    }

    /// Updates sort mode on `tab_id` and immediately re-sorts its items if needed.
    pub fn set_tab_sort(&mut self, tab_id: TabId, sort: TabSort) -> Result<(), CoreError> {
        {
            let tab = self.find_tab_mut_err(tab_id)?;
            tab.sort = sort;
        }
        self.sort_tab_if_needed(tab_id);
        Ok(())
    }

    /// Updates the tab source (validating rule depth/syntax) on `tab_id`.
    pub fn set_tab_source(&mut self, tab_id: TabId, source: TabSource) -> Result<(), CoreError> {
        crate::rules::validate_tab_source(&source)?;
        let tab = self.find_tab_mut_err(tab_id)?;
        tab.source = source;
        Ok(())
    }

    /// Removes `tab_id` from `box_id`, refusing to remove the box's final remaining tab.
    pub fn remove_tab(
        &mut self,
        box_id: BoxId,
        tab_id: TabId,
        now_epoch_secs: u64,
    ) -> Result<(), CoreError> {
        let can_remove = {
            let dbox = self.find_box_mut(box_id)?;
            if dbox.tabs.len() <= 1 {
                return Err(CoreError::Validation {
                    field: "tabs",
                    reason: "cannot remove the last remaining tab from a box".to_owned(),
                });
            }
            dbox.tabs.iter().any(|t| t.id == tab_id)
        };
        if !can_remove {
            return Err(CoreError::NotFound(format!("tab {tab_id:?}")));
        }
        self.push_auto_snapshot(DestructiveAction::ResetRules, now_epoch_secs);
        let dbox = self.find_box_mut(box_id)?;
        dbox.tabs.retain(|t| t.id != tab_id);
        if dbox.active_tab == tab_id
            && let Some(first) = dbox.tabs.first()
        {
            dbox.active_tab = first.id;
        }
        self.state.prune_unreferenced_items();
        Ok(())
    }

    /// Reorders `moved_ids` inside a `Manual` + `SortMode::None` tab without losing or duplicating items.
    pub fn reorder_tab_items(
        &mut self,
        tab_id: TabId,
        moved_ids: &[ItemId],
        target_index: usize,
    ) -> Result<(), CoreError> {
        let tab = self.find_tab_mut_err(tab_id)?;
        if !matches!(tab.source, TabSource::Manual) || tab.sort.mode != SortMode::None {
            return Err(CoreError::Validation {
                field: "tab.sort",
                reason: "drag reorder requires a Manual tab with SortMode::None".to_owned(),
            });
        }
        let mut moving: Vec<ItemId> = Vec::with_capacity(moved_ids.len());
        for &id in &tab.item_ids {
            if moved_ids.contains(&id) {
                moving.push(id);
            }
        }
        if moving.is_empty() {
            return Ok(());
        }
        let mut remaining: Vec<ItemId> = tab
            .item_ids
            .iter()
            .copied()
            .filter(|id| !moving.contains(id))
            .collect();
        let insert_at = target_index.min(remaining.len());
        remaining.splice(insert_at..insert_at, moving);
        tab.item_ids = remaining.clone();
        for (idx, id) in remaining.into_iter().enumerate() {
            if let Some(item) = self.state.items.get_mut(&id) {
                item.manual_order = idx as u32;
            }
        }
        Ok(())
    }

    /// Updates an item's path and display name after an inline rename on disk.
    pub fn rename_item_in_doc(
        &mut self,
        item_id: ItemId,
        new_path: String,
        new_display_name: String,
    ) -> Result<(), CoreError> {
        let clean = validate_non_empty_name(&new_display_name)?;
        let item = self
            .state
            .items
            .get_mut(&item_id)
            .ok_or_else(|| CoreError::NotFound(format!("item {item_id:?}")))?;
        item.path = new_path.clone();
        item.display_name = clean;
        if let IconSourceKey::Path(path_key) = &mut item.source {
            *path_key = normalize_path_key(&new_path);
        }
        Ok(())
    }

    /// Removes `item_id` reference from manual `tab_id` and prunes orphaned arena entries.
    pub fn remove_item_from_manual_tab(
        &mut self,
        tab_id: TabId,
        item_id: ItemId,
    ) -> Result<bool, CoreError> {
        if self.tab_is_manual(tab_id) != Some(true) {
            return Err(CoreError::Validation {
                field: "tab.source",
                reason: "item removal requires a Manual tab".to_owned(),
            });
        }
        let removed = self.remove_item_from_tab(tab_id, item_id);
        if removed {
            self.state.prune_unreferenced_items();
        }
        Ok(removed)
    }

    /// Increments `usage_count` when a user launches `item_id`.
    pub fn record_item_launch(&mut self, item_id: ItemId) {
        if let Some(item) = self.state.items.get_mut(&item_id) {
            item.metadata.usage_count = item.metadata.usage_count.saturating_add(1);
        }
    }

    fn find_box_mut(
        &mut self,
        box_id: BoxId,
    ) -> Result<&mut crate::snapshot::DesktopBox, CoreError> {
        self.state
            .boxes
            .iter_mut()
            .find(|b| b.id == box_id)
            .ok_or_else(|| CoreError::NotFound(format!("box {box_id:?}")))
    }

    fn find_tab_mut_err(
        &mut self,
        tab_id: TabId,
    ) -> Result<&mut crate::tabs::DesktopTab, CoreError> {
        self.find_tab_mut(tab_id)
            .ok_or_else(|| CoreError::NotFound(format!("tab {tab_id:?}")))
    }

    fn placement_mut(
        &mut self,
        topology: Option<&MonitorTopologyKey>,
        box_id: BoxId,
    ) -> Result<&mut BoxPlacement, CoreError> {
        if !self.state.boxes.iter().any(|b| b.id == box_id) {
            return Err(CoreError::NotFound(format!("box {box_id:?}")));
        }
        if let Some(key) = topology {
            if !self
                .state
                .topology_layouts
                .get(key)
                .is_some_and(|m| m.contains_key(&box_id))
                && let Some(base) = self.state.default_layouts.get(&box_id).cloned()
            {
                self.state
                    .topology_layouts
                    .entry(key.clone())
                    .or_default()
                    .insert(box_id, base);
            }
            if let Some(pl) = self
                .state
                .topology_layouts
                .get_mut(key)
                .and_then(|m| m.get_mut(&box_id))
            {
                return Ok(pl);
            }
        }
        self.state
            .default_layouts
            .get_mut(&box_id)
            .ok_or_else(|| CoreError::NotFound(format!("placement for {box_id:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{ItemAvailability, ItemKind, ItemMetadata, ItemObservation};

    fn obs(name: &str) -> ItemObservation {
        ItemObservation {
            source: IconSourceKey::Path(format!("c:/desk/{name}")),
            path: format!("C:\\desk\\{name}"),
            display_name: name.to_owned(),
            kind: ItemKind::File,
            metadata: ItemMetadata {
                size_bytes: 10,
                item_type: "txt".into(),
                created_epoch_secs: 1,
                modified_epoch_secs: 1,
                added_epoch_secs: 1,
                usage_count: 0,
            },
        }
    }

    #[test]
    fn maximize_restore_and_reorder_preserve_invariants() {
        let mut doc = DesktopDocument::new(5);
        let (box_id, tab_id) = doc
            .create_box("Box", "Main", BoxPlacement::default())
            .expect("create");
        let a = doc.add_item(tab_id, obs("a.txt"), 1).expect("a");
        let b = doc.add_item(tab_id, obs("b.txt"), 1).expect("b");
        let c = doc.add_item(tab_id, obs("c.txt"), 1).expect("c");

        let work = RectDip {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        };
        assert!(doc.toggle_box_maximized(None, box_id, work).expect("max"));
        assert!(doc.state().default_layouts[&box_id].maximized);
        assert!(!doc.toggle_box_maximized(None, box_id, work).expect("rest"));
        assert_eq!(doc.state().default_layouts[&box_id].rect_dip.width, 320.0);

        doc.reorder_tab_items(tab_id, &[c], 0).expect("reorder");
        assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![c, a, b]);
        assert!(doc.state().validate_invariants().is_ok());

        doc.rename_item_in_doc(a, "C:\\desk\\a2.txt".into(), "a2.txt".into())
            .expect("rename");
        assert_eq!(doc.state().items[&a].display_name, "a2.txt");
        assert_eq!(
            doc.state().items[&a].availability,
            ItemAvailability::Available
        );
    }
}
