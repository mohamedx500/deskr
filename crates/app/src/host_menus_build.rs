//! Pure menu-entry builders and command IDs for desktop box and backdrop context menus.
#![cfg(windows)]

use deskr_core::{BoxPlacement, BoxViewKind, DesktopTab, IconSize, SortMode, ViewMode};
use deskr_features::i18n::{BoxMenuStrings, LocaleCatalog};
use deskr_platform_windows::context_menu::{DESKR_MENU_ID_MIN, DeskrMenuEntry};
use deskr_platform_windows::shell_context_menu::{
    DesktopContextMenuLabels, WindowsShellContextMenu, resolve_deskr_icon_spec,
};

pub(crate) const CMD_CREATE_BOX: u16 = DESKR_MENU_ID_MIN;
pub(crate) const CMD_VIEW_GRID: u16 = DESKR_MENU_ID_MIN + 1;
pub(crate) const CMD_VIEW_LIST: u16 = DESKR_MENU_ID_MIN + 2;
pub(crate) const CMD_SORT_NONE: u16 = DESKR_MENU_ID_MIN + 3;
pub(crate) const CMD_SORT_NAME: u16 = DESKR_MENU_ID_MIN + 4;
pub(crate) const CMD_SORT_SIZE: u16 = DESKR_MENU_ID_MIN + 5;
pub(crate) const CMD_SORT_TYPE: u16 = DESKR_MENU_ID_MIN + 6;
pub(crate) const CMD_SORT_DATE_MOD: u16 = DESKR_MENU_ID_MIN + 7;
pub(crate) const CMD_REFRESH_ICONS: u16 = DESKR_MENU_ID_MIN + 8;
pub(crate) const CMD_RENAME: u16 = DESKR_MENU_ID_MIN + 9;
pub(crate) const CMD_FREEZE: u16 = DESKR_MENU_ID_MIN + 10;
pub(crate) const CMD_ROLLUP: u16 = DESKR_MENU_ID_MIN + 11;
pub(crate) const CMD_MAXIMIZE: u16 = DESKR_MENU_ID_MIN + 12;
pub(crate) const CMD_SETTINGS: u16 = DESKR_MENU_ID_MIN + 13;
pub(crate) const CMD_REMOVE: u16 = DESKR_MENU_ID_MIN + 14;
pub(crate) const CMD_ICON_SMALL: u16 = DESKR_MENU_ID_MIN + 17;
pub(crate) const CMD_ICON_MEDIUM: u16 = DESKR_MENU_ID_MIN + 18;
pub(crate) const CMD_ICON_LARGE: u16 = DESKR_MENU_ID_MIN + 19;
pub(crate) const CMD_SHOW_NAMES: u16 = DESKR_MENU_ID_MIN + 20;
pub(crate) const CMD_SORT_DATE_CREATED: u16 = DESKR_MENU_ID_MIN + 21;
pub(crate) const CMD_SORT_DATE_ADDED: u16 = DESKR_MENU_ID_MIN + 22;
pub(crate) const CMD_SORT_USAGE: u16 = DESKR_MENU_ID_MIN + 23;
pub(crate) const CMD_SORT_REVERSE: u16 = DESKR_MENU_ID_MIN + 24;
pub(crate) const CMD_RULES: u16 = DESKR_MENU_ID_MIN + 25;
pub(crate) const CMD_RETURN_TO_DESKTOP: u16 = DESKR_MENU_ID_MIN + 26;
pub(crate) const CMD_AUTO_ROLLUP: u16 = DESKR_MENU_ID_MIN + 27;

#[cfg(test)]
pub(crate) fn build_box_menu_entries_for(
    m: &BoxMenuStrings,
    pl: Option<&BoxPlacement>,
    tab: Option<&DesktopTab>,
) -> Vec<DeskrMenuEntry> {
    build_box_menu_entries_with_item(m, pl, tab, false, false)
}

pub(crate) fn build_box_menu_entries_with_item(
    m: &BoxMenuStrings,
    pl: Option<&BoxPlacement>,
    tab: Option<&DesktopTab>,
    include_return_to_desktop: bool,
    auto_rollup: bool,
) -> Vec<DeskrMenuEntry> {
    let frozen = pl.is_some_and(|p| p.frozen);
    let rolled = pl.is_some_and(|p| p.rolled_up);
    let maxed = pl.is_some_and(|p| p.maximized);
    let view = tab.map(|t| t.view).unwrap_or_default();
    let sort_mode = tab.map_or(SortMode::None, |t| t.sort.mode);
    let mut entries = Vec::with_capacity(14);
    if include_return_to_desktop {
        entries.push(DeskrMenuEntry::item(
            CMD_RETURN_TO_DESKTOP,
            &m.return_to_desktop,
            false,
            true,
        ));
        entries.push(DeskrMenuEntry::separator());
    }
    entries.extend([
        DeskrMenuEntry::item(CMD_CREATE_BOX, &m.create_box, false, true),
        build_view_submenu(m, view),
        build_sort_submenu(m, sort_mode),
        DeskrMenuEntry::item(CMD_REFRESH_ICONS, &m.refresh_icons, false, true),
        DeskrMenuEntry::item(
            CMD_ROLLUP,
            if rolled { &m.roll_down } else { &m.roll_up },
            rolled,
            true,
        ),
        DeskrMenuEntry::item(CMD_AUTO_ROLLUP, &m.auto_rollup, auto_rollup, true),
        DeskrMenuEntry::item(
            CMD_MAXIMIZE,
            if maxed { &m.restore } else { &m.maximize },
            maxed,
            !frozen,
        ),
        DeskrMenuEntry::item(
            CMD_FREEZE,
            if frozen { &m.unfreeze } else { &m.freeze },
            frozen,
            true,
        ),
        DeskrMenuEntry::item(CMD_RENAME, &m.rename, false, true),
        DeskrMenuEntry::item(CMD_RULES, &m.rules, false, true),
        DeskrMenuEntry::item(CMD_SETTINGS, &m.settings, false, true),
        DeskrMenuEntry::separator(),
        DeskrMenuEntry::item(CMD_REMOVE, &m.remove, false, true),
    ]);
    entries
}

fn build_view_submenu(m: &BoxMenuStrings, view: ViewMode) -> DeskrMenuEntry {
    DeskrMenuEntry {
        id: 0,
        label: m.view.clone(),
        checked: false,
        enabled: true,
        is_separator: false,
        submenu: vec![
            DeskrMenuEntry::item(
                CMD_VIEW_GRID,
                &m.view_grid,
                view.kind == BoxViewKind::Grid,
                true,
            ),
            DeskrMenuEntry::item(
                CMD_VIEW_LIST,
                &m.view_list,
                view.kind == BoxViewKind::List,
                true,
            ),
            DeskrMenuEntry::separator(),
            DeskrMenuEntry::item(
                CMD_ICON_SMALL,
                &m.icon_small,
                view.icon_size == IconSize::Small,
                true,
            ),
            DeskrMenuEntry::item(
                CMD_ICON_MEDIUM,
                &m.icon_medium,
                view.icon_size == IconSize::Medium,
                true,
            ),
            DeskrMenuEntry::item(
                CMD_ICON_LARGE,
                &m.icon_large,
                view.icon_size == IconSize::Large,
                true,
            ),
            DeskrMenuEntry::separator(),
            DeskrMenuEntry::item(CMD_SHOW_NAMES, &m.show_names, view.show_names, true),
        ],
    }
}

fn build_sort_submenu(m: &BoxMenuStrings, current: SortMode) -> DeskrMenuEntry {
    let modes = [
        (CMD_SORT_NONE, m.sort_none.as_str(), SortMode::None),
        (CMD_SORT_NAME, m.sort_name.as_str(), SortMode::Name),
        (CMD_SORT_SIZE, m.sort_size.as_str(), SortMode::Size),
        (CMD_SORT_TYPE, m.sort_type.as_str(), SortMode::ItemType),
        (
            CMD_SORT_DATE_CREATED,
            m.sort_date_created.as_str(),
            SortMode::DateCreated,
        ),
        (
            CMD_SORT_DATE_MOD,
            m.sort_date_modified.as_str(),
            SortMode::DateModified,
        ),
        (
            CMD_SORT_DATE_ADDED,
            m.sort_date_added.as_str(),
            SortMode::DateAdded,
        ),
        (
            CMD_SORT_USAGE,
            m.sort_usage.as_str(),
            SortMode::UsageFrequency,
        ),
        (
            CMD_SORT_REVERSE,
            m.sort_reverse.as_str(),
            SortMode::ReverseOrder,
        ),
    ];
    let submenu = modes
        .into_iter()
        .map(|(id, lbl, mode)| DeskrMenuEntry::item(id, lbl, current == mode, true))
        .collect();
    DeskrMenuEntry {
        id: 0,
        label: m.sort_by.clone(),
        checked: false,
        enabled: true,
        is_separator: false,
        submenu,
    }
}

pub(crate) const fn sort_mode_for_cmd(cmd: u16) -> Option<SortMode> {
    match cmd {
        CMD_SORT_NONE => Some(SortMode::None),
        CMD_SORT_NAME => Some(SortMode::Name),
        CMD_SORT_SIZE => Some(SortMode::Size),
        CMD_SORT_TYPE => Some(SortMode::ItemType),
        CMD_SORT_DATE_CREATED => Some(SortMode::DateCreated),
        CMD_SORT_DATE_MOD => Some(SortMode::DateModified),
        CMD_SORT_DATE_ADDED => Some(SortMode::DateAdded),
        CMD_SORT_USAGE => Some(SortMode::UsageFrequency),
        CMD_SORT_REVERSE => Some(SortMode::ReverseOrder),
        _ => None,
    }
}

pub(crate) fn build_desktop_context_menu_labels(
    catalog: &LocaleCatalog,
    boxes_visible: bool,
) -> DesktopContextMenuLabels {
    let toggle_boxes = if boxes_visible {
        catalog.box_menu.hide_all_boxes.clone()
    } else {
        catalog.box_menu.show_all_boxes.clone()
    };
    DesktopContextMenuLabels {
        root: "Deskr".to_owned(),
        create_box: catalog.box_menu.create_box.clone(),
        toggle_boxes,
        settings: catalog.box_menu.settings.clone(),
        restore_defaults: catalog.tray.restore_defaults.clone(),
    }
}

pub(crate) fn create_shell_context_menu(
    disabled: bool,
    catalog: &LocaleCatalog,
    boxes_visible: bool,
) -> Option<WindowsShellContextMenu> {
    if disabled {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let icon = resolve_deskr_icon_spec(&exe);
    let labels = build_desktop_context_menu_labels(catalog, boxes_visible);
    let mut menu = WindowsShellContextMenu::new();
    let _ = menu.sync(&exe, &icon, &labels);
    Some(menu)
}

pub(crate) fn refresh_shell_context_menu(
    menu: &mut WindowsShellContextMenu,
    catalog: &LocaleCatalog,
    boxes_visible: bool,
) {
    if let Ok(exe) = std::env::current_exe() {
        let icon = resolve_deskr_icon_spec(&exe);
        let labels = build_desktop_context_menu_labels(catalog, boxes_visible);
        let _ = menu.update_if_registered(&exe, &icon, &labels);
    }
}

pub(crate) fn run_desktop_action_ipc(action: crate::cli::DesktopAction) -> anyhow::Result<()> {
    let req = match action {
        crate::cli::DesktopAction::CreateBox => deskr_ipc::IpcRequest::QuickCreateBox,
        crate::cli::DesktopAction::ToggleBoxes => deskr_ipc::IpcRequest::ToggleBoxesVisible,
    };
    if let Ok(mut client) = deskr_platform_windows::ipc_client::WindowsIpcClient::connect_default(
        deskr_ipc::ClientMode::Cli,
        800,
    ) {
        let _ = client.request(req);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use deskr_core::{TabId, TabSort, TabSource};
    use deskr_features::i18n::LocaleCatalog;

    use super::*;

    fn sample_menu_tab() -> DesktopTab {
        DesktopTab {
            id: TabId(1),
            name: "Main".into(),
            source: TabSource::Manual,
            sort: TabSort {
                mode: SortMode::UsageFrequency,
                descending: false,
            },
            view: ViewMode {
                kind: BoxViewKind::List,
                icon_size: IconSize::Large,
                show_names: false,
            },
            item_ids: Vec::new(),
        }
    }

    #[test]
    fn box_menu_includes_all_nine_sorts_and_rules() {
        let cat = LocaleCatalog::for_locale("en");
        let pl = BoxPlacement::default();
        let tab = sample_menu_tab();
        let entries = build_box_menu_entries_for(&cat.box_menu, Some(&pl), Some(&tab));

        let rules_pos = entries
            .iter()
            .position(|e| e.id == CMD_RULES)
            .expect("rules");
        let settings_pos = entries
            .iter()
            .position(|e| e.id == CMD_SETTINGS)
            .expect("settings");
        assert!(entries[rules_pos].enabled && rules_pos < settings_pos);

        let sort_sub = entries
            .iter()
            .find(|e| e.label == cat.box_menu.sort_by)
            .expect("sort submenu");
        assert_eq!(sort_sub.submenu.len(), 9);
        assert!(
            sort_sub
                .submenu
                .iter()
                .find(|s| s.id == CMD_SORT_USAGE)
                .is_some_and(|s| s.checked)
        );
    }

    #[test]
    fn box_menu_view_submenu_reflects_checkmarks() {
        let cat = LocaleCatalog::for_locale("en");
        let pl = BoxPlacement::default();
        let tab = sample_menu_tab();
        let entries = build_box_menu_entries_for(&cat.box_menu, Some(&pl), Some(&tab));

        let view_sub = entries
            .iter()
            .find(|e| e.label == cat.box_menu.view)
            .expect("view submenu");
        assert!(
            view_sub
                .submenu
                .iter()
                .find(|v| v.id == CMD_VIEW_LIST)
                .is_some_and(|v| v.checked)
        );
        assert!(
            view_sub
                .submenu
                .iter()
                .find(|v| v.id == CMD_ICON_LARGE)
                .is_some_and(|v| v.checked)
        );
        assert!(
            view_sub
                .submenu
                .iter()
                .find(|v| v.id == CMD_SHOW_NAMES)
                .is_some_and(|v| !v.checked)
        );
    }

    #[test]
    fn return_to_desktop_menu_entry_appears_for_manual_item_clicks() {
        let pl = BoxPlacement::default();
        let tab = sample_menu_tab();
        for locale in ["en", "ar"] {
            let cat = LocaleCatalog::for_locale(locale);
            let with_item =
                build_box_menu_entries_with_item(&cat.box_menu, Some(&pl), Some(&tab), true, true);
            assert_eq!(with_item[0].id, CMD_RETURN_TO_DESKTOP);
            assert_eq!(with_item[0].label, cat.box_menu.return_to_desktop);
            assert!(with_item[1].is_separator);
            assert!(
                with_item
                    .iter()
                    .find(|e| e.id == CMD_AUTO_ROLLUP)
                    .is_some_and(|e| e.checked && e.label == cat.box_menu.auto_rollup)
            );

            let without_item = build_box_menu_entries_for(&cat.box_menu, Some(&pl), Some(&tab));
            assert!(!without_item.iter().any(|e| e.id == CMD_RETURN_TO_DESKTOP));
        }
    }
}
