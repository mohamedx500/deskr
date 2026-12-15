//! Keyboard navigation, inline rename, instant filter input, and interaction tests.

use std::collections::BTreeMap;

use deskr_core::{BoxId, InstantFilter, ItemId, ItemRef, TabId};
use deskr_platform::{KeyModifiers, VirtualKey};

use crate::box_interaction::{BoxInteractionAction, BoxInteractionState, InlineRenameState};

/// Inline tab-pill rename editor state (triggered by `+` quick-add or tab double-click).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabRenameState {
    /// Tab currently being renamed.
    pub tab_id: TabId,
    /// Editable UTF-8 tab label buffer.
    pub buffer: String,
    /// When `true`, the first typed character or backspace replaces the default label cleanly.
    pub select_all: bool,
}

impl BoxInteractionState {
    /// Starts inline tab rename for `tab_id` initialized with `current_name`.
    pub fn begin_tab_rename(&mut self, tab_id: TabId, current_name: &str, select_all: bool) {
        self.filter_focused = false;
        self.rename = None;
        self.tab_rename = Some(TabRenameState {
            tab_id,
            buffer: current_name.to_owned(),
            select_all,
        });
    }

    /// Finishes any active inline tab rename, returning `(tab_id, trimmed_name)` if non-empty.
    pub fn finish_tab_rename(&mut self) -> Option<(TabId, String)> {
        let ren = self.tab_rename.take()?;
        let clean = ren.buffer.trim().to_owned();
        (!clean.is_empty()).then_some((ren.tab_id, clean))
    }

    /// Handles RTL-aware keyboard navigation, `F2` rename, `Ctrl+F` filter, `Delete`, and `Escape`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_key_down(
        &mut self,
        box_id: BoxId,
        key: VirtualKey,
        mods: KeyModifiers,
        ordered_items: &[ItemId],
        items_arena: &BTreeMap<ItemId, ItemRef>,
        cols: usize,
        rtl: bool,
    ) -> BoxInteractionAction {
        if key == VirtualKey::FilterShortcut {
            self.focus_filter();
            return BoxInteractionAction::Redraw;
        }
        if self.tab_rename.is_some() {
            return handle_tab_rename_key(key, &mut self.tab_rename);
        }
        if self.rename.is_some() {
            return handle_rename_key(key, &mut self.rename);
        }
        if self.filter_focused {
            return handle_filter_key(key, &mut self.filter, &mut self.filter_focused);
        }
        match key {
            VirtualKey::Escape => self.handle_escape_key(),
            VirtualKey::F2 => {
                if let Some(id) = self
                    .focused
                    .or_else(|| self.selected.iter().next().copied())
                    && let Some(item) = items_arena.get(&id)
                {
                    self.begin_rename(id, &item.display_name);
                    return BoxInteractionAction::Redraw;
                }
                BoxInteractionAction::None
            }
            VirtualKey::Enter => launch_selected_or_focused(&self.selected, self.focused),
            VirtualKey::Delete if !self.selected.is_empty() => BoxInteractionAction::DeleteItems {
                box_id,
                items: self.selected.iter().copied().collect(),
            },
            VirtualKey::Left
            | VirtualKey::Right
            | VirtualKey::Up
            | VirtualKey::Down
            | VirtualKey::Home
            | VirtualKey::End => {
                self.navigate_grid(key, mods, ordered_items, cols.max(1), rtl);
                BoxInteractionAction::Redraw
            }
            VirtualKey::Other(vk)
                if mods.ctrl && !mods.alt && (vk == u16::from(b'A') || vk == u16::from(b'a')) =>
            {
                self.select_all_items(ordered_items)
            }
            _ => BoxInteractionAction::None,
        }
    }

    fn select_all_items(&mut self, ordered_items: &[ItemId]) -> BoxInteractionAction {
        self.selected = ordered_items.iter().copied().collect();
        if self.anchor.is_none() {
            self.anchor = ordered_items.first().copied();
        }
        if self.focused.is_none() {
            self.focused = ordered_items.first().copied();
        }
        BoxInteractionAction::Redraw
    }

    fn handle_escape_key(&mut self) -> BoxInteractionAction {
        if !self.filter.query().is_empty() {
            self.filter.set_query("");
            BoxInteractionAction::Redraw
        } else if !self.selected.is_empty() {
            self.selected.clear();
            self.focused = None;
            BoxInteractionAction::Redraw
        } else {
            BoxInteractionAction::None
        }
    }

    /// Appends typed Unicode characters to inline tab/item rename or instant filter.
    pub fn on_char(&mut self, ch: char) -> BoxInteractionAction {
        if ch.is_control() {
            return BoxInteractionAction::None;
        }
        if let Some(ref mut ren) = self.tab_rename {
            if ren.select_all {
                ren.buffer.clear();
                ren.select_all = false;
            }
            if ren.buffer.chars().count() < 40 {
                ren.buffer.push(ch);
            }
            return BoxInteractionAction::Redraw;
        }
        if let Some(ref mut ren) = self.rename {
            ren.buffer.push(ch);
            return BoxInteractionAction::Redraw;
        }
        if self.filter_focused {
            let mut q = self.filter.query().to_owned();
            q.push(ch);
            self.filter.set_query(&q);
            return BoxInteractionAction::Redraw;
        }
        BoxInteractionAction::None
    }

    pub(crate) fn apply_item_click_selection(
        &mut self,
        item_id: ItemId,
        mods: KeyModifiers,
        ordered: &[ItemId],
    ) {
        if mods.shift
            && let Some(anchor) = self.anchor
            && let (Some(a), Some(b)) = (
                ordered.iter().position(|&id| id == anchor),
                ordered.iter().position(|&id| id == item_id),
            )
        {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            if !mods.ctrl {
                self.selected.clear();
            }
            for &id in &ordered[lo..=hi] {
                self.selected.insert(id);
            }
            self.focused = Some(item_id);
            return;
        }
        if mods.ctrl {
            if !self.selected.remove(&item_id) {
                self.selected.insert(item_id);
            }
            self.anchor = Some(item_id);
            self.focused = Some(item_id);
            return;
        }
        self.selected.clear();
        self.selected.insert(item_id);
        self.anchor = Some(item_id);
        self.focused = Some(item_id);
    }

    fn navigate_grid(
        &mut self,
        key: VirtualKey,
        mods: KeyModifiers,
        ordered: &[ItemId],
        cols: usize,
        rtl: bool,
    ) {
        if ordered.is_empty() {
            return;
        }
        let cur = self
            .focused
            .and_then(|id| ordered.iter().position(|&x| x == id))
            .unwrap_or(0);
        let next = match key {
            VirtualKey::Left => {
                if rtl {
                    (cur + 1).min(ordered.len() - 1)
                } else {
                    cur.saturating_sub(1)
                }
            }
            VirtualKey::Right => {
                if rtl {
                    cur.saturating_sub(1)
                } else {
                    (cur + 1).min(ordered.len() - 1)
                }
            }
            VirtualKey::Up => cur.saturating_sub(cols),
            VirtualKey::Down => (cur + cols).min(ordered.len() - 1),
            VirtualKey::Home => 0,
            VirtualKey::End => ordered.len() - 1,
            _ => cur,
        };
        let target = ordered[next];
        self.focused = Some(target);
        if !mods.shift {
            self.selected.clear();
            self.selected.insert(target);
            self.anchor = Some(target);
        } else {
            self.selected.insert(target);
        }
    }
}

fn launch_selected_or_focused(
    selected: &std::collections::BTreeSet<ItemId>,
    focused: Option<ItemId>,
) -> BoxInteractionAction {
    let items: Vec<ItemId> = if !selected.is_empty() {
        selected.iter().copied().collect()
    } else if let Some(f) = focused {
        vec![f]
    } else {
        Vec::new()
    };
    if items.is_empty() {
        BoxInteractionAction::None
    } else {
        BoxInteractionAction::LaunchItems(items)
    }
}

fn handle_tab_rename_key(
    key: VirtualKey,
    slot: &mut Option<TabRenameState>,
) -> BoxInteractionAction {
    let Some(ren) = slot.as_mut() else {
        return BoxInteractionAction::None;
    };
    match key {
        VirtualKey::Enter => {
            let tab_id = ren.tab_id;
            let new_name = ren.buffer.trim().to_owned();
            *slot = None;
            if new_name.is_empty() {
                BoxInteractionAction::Redraw
            } else {
                BoxInteractionAction::CommitTabRename { tab_id, new_name }
            }
        }
        VirtualKey::Escape => {
            *slot = None;
            BoxInteractionAction::Redraw
        }
        VirtualKey::Backspace => {
            if ren.select_all {
                ren.buffer.clear();
                ren.select_all = false;
            } else {
                ren.buffer.pop();
            }
            BoxInteractionAction::Redraw
        }
        _ => BoxInteractionAction::None,
    }
}

fn handle_rename_key(
    key: VirtualKey,
    slot: &mut Option<InlineRenameState>,
) -> BoxInteractionAction {
    let Some(ren) = slot.as_mut() else {
        return BoxInteractionAction::None;
    };
    match key {
        VirtualKey::Enter => {
            let item_id = ren.item_id;
            let new_name = ren.buffer.trim().to_owned();
            *slot = None;
            if new_name.is_empty() {
                BoxInteractionAction::Redraw
            } else {
                BoxInteractionAction::CommitRename { item_id, new_name }
            }
        }
        VirtualKey::Escape => {
            *slot = None;
            BoxInteractionAction::Redraw
        }
        VirtualKey::Backspace => {
            ren.buffer.pop();
            BoxInteractionAction::Redraw
        }
        _ => BoxInteractionAction::None,
    }
}

fn handle_filter_key(
    key: VirtualKey,
    filter: &mut InstantFilter,
    focused: &mut bool,
) -> BoxInteractionAction {
    match key {
        VirtualKey::Escape => {
            filter.set_query("");
            *focused = false;
            BoxInteractionAction::Redraw
        }
        VirtualKey::Enter => {
            *focused = false;
            BoxInteractionAction::Redraw
        }
        VirtualKey::Backspace => {
            let mut q = filter.query().to_owned();
            q.pop();
            filter.set_query(&q);
            BoxInteractionAction::Redraw
        }
        _ => BoxInteractionAction::None,
    }
}

#[cfg(test)]
#[path = "box_interaction_keys_tests.rs"]
mod tests;
