//! Inbox observation routing and canonical `Pictures` + `Videos` media demo presets.

use crate::document::DesktopDocument;
use crate::error::CoreError;
use crate::items::{ItemObservation, find_matching_item_id, reconcile_observed_item};
use crate::layout::BoxPlacement;
use crate::model::{BoxId, ItemId, SortMode, TabId, TabSort, validate_non_empty_name};
use crate::rules::{RuleEvalContext, evaluate_tab_rules, validate_tab_source};
use crate::sort::sort_item_ids_in_place;
use crate::tabs::{BoxViewKind, IconSize, ItemCategory, RuleExpr, TabSource, ViewMode};

/// Destination selected when routing a desktop observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteDestination {
    /// Routed into one or more matching [`TabSource::RuleBased`] tabs.
    RuleTabs(Vec<TabId>),
    /// Routed into the fallback inbox box's [`TabSource::Manual`] tab.
    InboxTab {
        /// Inbox box ID.
        box_id: BoxId,
        /// Inbox manual tab ID.
        tab_id: TabId,
        /// `true` if the inbox box had to be created on demand.
        created_inbox: bool,
    },
    /// Item already belongs to a [`TabSource::Manual`] tab and stayed there.
    ExistingManualTab(TabId),
}

/// Result returned by [`DesktopDocument::route_desktop_observation`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteOutcome {
    /// Domain ID of the reconciled or newly inserted item.
    pub item_id: ItemId,
    /// Destination chosen by rule matching or inbox fallback.
    pub destination: RouteDestination,
    /// `true` if a new [`ItemRef`](crate::items::ItemRef) was created in `WorkspaceState.items`.
    pub is_new_item: bool,
    /// `true` if routing added an item, transitioned `Missing -> Available`, updated fields/metadata, or changed tab membership/order.
    pub changed: bool,
}

/// Identifiers created by [`DesktopDocument::init_canonical_media_demo`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanonicalMediaDemoIds {
    /// Created `"Media"` box identifier.
    pub box_id: BoxId,
    /// `"Pictures"` tab identifier.
    pub pictures_tab: TabId,
    /// `"Videos"` tab identifier.
    pub videos_tab: TabId,
}

impl DesktopDocument {
    /// Routes an observed desktop item into matching rule tabs, or falls back to `inbox_box_name`.
    pub fn route_desktop_observation(
        &mut self,
        observation: ItemObservation,
        inbox_box_name: &str,
        default_inbox_placement: BoxPlacement,
        ctx: RuleEvalContext,
    ) -> Result<RouteOutcome, CoreError> {
        let inbox_name = validate_non_empty_name(inbox_box_name)?;
        if !default_inbox_placement.rect_dip.is_finite_non_neg() {
            return Err(CoreError::Layout("invalid default inbox placement".into()));
        }

        if let Some(existing_id) =
            find_matching_item_id(&self.state.items, &observation.source, &observation.path)
        {
            return self.route_existing_item(
                existing_id,
                observation,
                &inbox_name,
                default_inbox_placement,
                ctx,
            );
        }

        let item_id = self.insert_new_item_for_routing(observation, ctx.now_epoch_secs);
        let (matched_tabs, _) = self.sync_item_in_rule_tabs(item_id, true, ctx);
        if !matched_tabs.is_empty() {
            return Ok(RouteOutcome {
                item_id,
                destination: RouteDestination::RuleTabs(matched_tabs),
                is_new_item: true,
                changed: true,
            });
        }

        let (box_id, tab_id, created_inbox) =
            self.ensure_inbox_manual_tab(&inbox_name, default_inbox_placement)?;
        let order = self.next_manual_order(tab_id);
        self.push_item_to_tab(tab_id, item_id);
        if let Some(item) = self.state.items.get_mut(&item_id) {
            item.manual_order = order;
        }
        self.sort_tab_if_needed(tab_id);
        Ok(RouteOutcome {
            item_id,
            destination: RouteDestination::InboxTab {
                box_id,
                tab_id,
                created_inbox,
            },
            is_new_item: true,
            changed: true,
        })
    }

    /// Initializes the canonical `"Media"` box with `"Pictures"` and `"Videos"` rule tabs (`prompt.md` §5.1).
    pub fn init_canonical_media_demo(
        &mut self,
        placement: BoxPlacement,
    ) -> Result<CanonicalMediaDemoIds, CoreError> {
        let (box_id, pictures_tab) = self.create_box("Media", "Pictures", placement)?;
        let videos_tab = self.add_tab(
            box_id,
            "Videos",
            TabSource::RuleBased {
                rules: vec![RuleExpr::Category(ItemCategory::Video)],
                match_all: true,
            },
        )?;
        self.configure_media_tab(
            pictures_tab,
            Some(TabSource::RuleBased {
                rules: vec![RuleExpr::Category(ItemCategory::Image)],
                match_all: true,
            }),
        );
        self.configure_media_tab(videos_tab, None);
        Ok(CanonicalMediaDemoIds {
            box_id,
            pictures_tab,
            videos_tab,
        })
    }

    /// Initializes the canonical `"Media"` box backed by live `FolderPortal`s on `pictures_root` and `videos_root`.
    pub fn build_canonical_media_portal_demo(
        &mut self,
        pictures_root: &str,
        videos_root: &str,
        placement: BoxPlacement,
    ) -> Result<CanonicalMediaDemoIds, CoreError> {
        let pic_source = TabSource::FolderPortal {
            root_path: pictures_root.trim().to_owned(),
            recursive: false,
            include_globs: Vec::new(),
            exclude_globs: Vec::new(),
        };
        let vid_source = TabSource::FolderPortal {
            root_path: videos_root.trim().to_owned(),
            recursive: false,
            include_globs: Vec::new(),
            exclude_globs: Vec::new(),
        };
        validate_tab_source(&pic_source)?;
        validate_tab_source(&vid_source)?;

        let (box_id, pictures_tab) = self.create_box("Media", "Pictures", placement)?;
        let videos_tab = self.add_tab(box_id, "Videos", vid_source)?;
        self.configure_media_tab(pictures_tab, Some(pic_source));
        self.configure_media_tab(videos_tab, None);
        Ok(CanonicalMediaDemoIds {
            box_id,
            pictures_tab,
            videos_tab,
        })
    }

    fn route_existing_item(
        &mut self,
        existing_id: ItemId,
        obs: ItemObservation,
        inbox_name: &str,
        default_inbox_placement: BoxPlacement,
        ctx: RuleEvalContext,
    ) -> Result<RouteOutcome, CoreError> {
        let before_item = self.state.items.get(&existing_id).cloned();
        reconcile_observed_item(&mut self.state.items, obs);
        let item_changed = self.state.items.get(&existing_id) != before_item.as_ref();
        let (matched_rules, rules_changed) =
            self.sync_item_in_rule_tabs(existing_id, item_changed, ctx);
        if let Some(manual_tid) = self.find_manual_tab_for_item(existing_id) {
            let sorted = item_changed && self.sort_tab_if_needed(manual_tid);
            return Ok(RouteOutcome {
                item_id: existing_id,
                destination: RouteDestination::ExistingManualTab(manual_tid),
                is_new_item: false,
                changed: item_changed || rules_changed || sorted,
            });
        }
        if !matched_rules.is_empty() {
            return Ok(RouteOutcome {
                item_id: existing_id,
                destination: RouteDestination::RuleTabs(matched_rules),
                is_new_item: false,
                changed: item_changed || rules_changed,
            });
        }
        let (box_id, tab_id, created_inbox) =
            self.ensure_inbox_manual_tab(inbox_name, default_inbox_placement)?;
        let pushed = self.push_item_to_tab(tab_id, existing_id);
        let sorted = self.sort_tab_if_needed(tab_id);
        Ok(RouteOutcome {
            item_id: existing_id,
            destination: RouteDestination::InboxTab {
                box_id,
                tab_id,
                created_inbox,
            },
            is_new_item: false,
            changed: item_changed || rules_changed || created_inbox || pushed || sorted,
        })
    }

    fn sync_item_in_rule_tabs(
        &mut self,
        item_id: ItemId,
        item_changed: bool,
        ctx: RuleEvalContext,
    ) -> (Vec<TabId>, bool) {
        let mut matched = Vec::new();
        let mut tabs_changed = false;
        let Some(item) = self.state.items.get(&item_id) else {
            return (matched, false);
        };
        for dbox in &mut self.state.boxes {
            for tab in &mut dbox.tabs {
                let TabSource::RuleBased { rules, match_all } = &tab.source else {
                    continue;
                };
                if evaluate_tab_rules(rules, *match_all, item, ctx) {
                    let added = !tab.item_ids.contains(&item_id);
                    if added {
                        tab.item_ids.push(item_id);
                        tabs_changed = true;
                    }
                    if (added || item_changed)
                        && tab.sort.mode != SortMode::None
                        && tab.sort.mode != SortMode::ReverseOrder
                    {
                        let before_ids = tab.item_ids.clone();
                        sort_item_ids_in_place(&mut tab.item_ids, &self.state.items, tab.sort);
                        if tab.item_ids != before_ids {
                            tabs_changed = true;
                        }
                    }
                    matched.push(tab.id);
                } else {
                    let before_len = tab.item_ids.len();
                    tab.item_ids.retain(|&id| id != item_id);
                    if tab.item_ids.len() != before_len {
                        tabs_changed = true;
                    }
                }
            }
        }
        (matched, tabs_changed)
    }

    fn ensure_inbox_manual_tab(
        &mut self,
        inbox_name: &str,
        default_placement: BoxPlacement,
    ) -> Result<(BoxId, TabId, bool), CoreError> {
        let found_box = self
            .state
            .boxes
            .iter()
            .find(|b| b.title.trim() == inbox_name)
            .or_else(|| {
                self.state
                    .boxes
                    .iter()
                    .find(|b| b.title.trim().eq_ignore_ascii_case(inbox_name))
            })
            .map(|b| b.id);

        if let Some(box_id) = found_box {
            let existing_manual = self
                .state
                .boxes
                .iter()
                .find(|b| b.id == box_id)
                .and_then(|b| {
                    b.tabs
                        .iter()
                        .find(|t| matches!(t.source, TabSource::Manual))
                })
                .map(|t| t.id);
            let tab_id = match existing_manual {
                Some(tid) => tid,
                None => self.add_tab(box_id, "Inbox", TabSource::Manual)?,
            };
            return Ok((box_id, tab_id, false));
        }

        let (box_id, tab_id) = self.create_box(inbox_name, "Inbox", default_placement)?;
        Ok((box_id, tab_id, true))
    }

    fn find_manual_tab_for_item(&self, item_id: ItemId) -> Option<TabId> {
        self.state
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .find(|t| matches!(t.source, TabSource::Manual) && t.item_ids.contains(&item_id))
            .map(|t| t.id)
    }

    fn configure_media_tab(&mut self, tab_id: TabId, source_override: Option<TabSource>) {
        if let Some(tab) = self.find_tab_mut(tab_id) {
            if let Some(src) = source_override {
                tab.source = src;
            }
            tab.sort = TabSort {
                mode: SortMode::Name,
                descending: false,
            };
            tab.view = ViewMode {
                kind: BoxViewKind::Grid,
                icon_size: IconSize::Large,
                show_names: true,
            };
        }
    }
}
