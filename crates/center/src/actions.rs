//! Control Center action dispatch against `--host` over IPC.

use deskr_core::{
    BoxPlacement, BoxViewKind, IconSize, RectDip, SortMode, TabSource, TitleVisibility,
};
use deskr_ipc::{IpcRequest, IpcResponse};

use crate::CenterError;
use crate::bridge::CenterPlatformBridge;
use crate::state::{CenterAction, CenterState};

pub(crate) fn apply_center_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    match action {
        CenterAction::SelectNav(tab) => {
            state.nav = tab;
            state.scroll_y = 0.0;
        }
        CenterAction::WizardSelectPreset(auto) => state.wizard.auto_organize = auto,
        CenterAction::WizardSelectLocale(loc) => state.wizard.locale = loc,
        CenterAction::WizardSelectTheme(tm) => state.wizard.theme_mode = tm,
        CenterAction::WizardBack => state.wizard.step = state.wizard.step.saturating_sub(1).max(1),
        CenterAction::WizardNext => state.wizard.step = (state.wizard.step + 1).min(3),
        CenterAction::WizardFinish => {
            let _ = bridge.send_ipc(IpcRequest::ApplyFirstRunPreset {
                auto_organize: state.wizard.auto_organize,
                theme_mode: state.wizard.theme_mode,
                locale: state.wizard.locale.clone(),
            })?;
            state.refresh_from_host(bridge)?;
        }
        other => apply_host_mutation(state, other, bridge)?,
    }
    Ok(())
}

fn apply_host_mutation(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    match action {
        CenterAction::SelectBox(id) => {
            if let Ok(IpcResponse::BoxDetails(d)) = bridge.send_ipc(IpcRequest::GetBoxDetails(id)) {
                state.selected_box = Some(d);
            }
        }
        CenterAction::CreateBox => {
            let idx = state.boxes.len() as f32;
            let cat = state.catalog();
            let _ = bridge.send_ipc(IpcRequest::CreateBox {
                title: format!("{} {}", cat.box_ui.new_box_title, state.boxes.len() + 1),
                placement: BoxPlacement {
                    rect_dip: RectDip::new(40.0 + idx * 24.0, 40.0 + idx * 24.0, 320.0, 240.0),
                    ..BoxPlacement::default()
                },
            })?;
            state.refresh_from_host(bridge)?;
        }
        CenterAction::ToggleBoxFrozen
        | CenterAction::CycleTitleVisibility
        | CenterAction::CycleBoxOpacity => {
            mutate_box_settings(state, action, bridge)?;
        }
        CenterAction::SelectTab(tab_id) => {
            if let Some(ref b) = state.selected_box {
                let _ = bridge.send_ipc(IpcRequest::SetActiveTab {
                    box_id: b.id,
                    tab_id,
                })?;
                state.refresh_from_host(bridge)?;
            }
        }
        CenterAction::AddTab
        | CenterAction::RemoveTab
        | CenterAction::CycleSortMode
        | CenterAction::CycleViewMode => {
            mutate_tab_settings(state, action, bridge)?;
        }
        CenterAction::CreateSnapshot => {
            let _ = bridge.send_ipc(IpcRequest::CreateSnapshot {
                name: format!("snap-{}", state.snapshots.len() + 1),
            })?;
            state.refresh_from_host(bridge)?;
        }
        CenterAction::RestoreSnapshot(id) => {
            let _ = bridge.send_ipc(IpcRequest::RestoreSnapshot { snapshot_id: id })?;
            state.refresh_from_host(bridge)?;
        }
        _ => apply_settings_action(state, action, bridge)?,
    }
    Ok(())
}

fn mutate_box_settings(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    let Some(ref b) = state.selected_box else {
        return Ok(());
    };
    let mut frozen = b.placement.as_ref().is_some_and(|p| p.frozen);
    let mut vis = b.title_visibility;
    let mut opacity = b.opacity;
    match action {
        CenterAction::ToggleBoxFrozen => frozen = !frozen,
        CenterAction::CycleTitleVisibility => {
            vis = match vis {
                TitleVisibility::Always => TitleVisibility::Mouseover,
                TitleVisibility::Mouseover => TitleVisibility::Never,
                TitleVisibility::Never => TitleVisibility::InTabMode,
                TitleVisibility::InTabMode => TitleVisibility::Always,
            };
        }
        CenterAction::CycleBoxOpacity => opacity = if opacity > 0.9 { 0.72 } else { 0.95 },
        _ => {}
    }
    let _ = bridge.send_ipc(IpcRequest::UpdateBoxSettings {
        box_id: b.id,
        title: b.title.clone(),
        frozen,
        title_visibility: vis,
        opacity,
        away_opacity: b.away_opacity,
    })?;
    state.refresh_from_host(bridge)
}

fn mutate_tab_settings(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    let Some(ref b) = state.selected_box else {
        return Ok(());
    };
    let active_id = b.active_tab;
    match action {
        CenterAction::AddTab => {
            let cat = state.catalog();
            let _ = bridge.send_ipc(IpcRequest::AddTab {
                box_id: b.id,
                name: format!("{} {}", cat.box_ui.untitled_tab, b.tabs.len() + 1),
                source: TabSource::Manual,
            })?;
        }
        CenterAction::RemoveTab => {
            let _ = bridge.send_ipc(IpcRequest::RemoveTab {
                box_id: b.id,
                tab_id: active_id,
            })?;
        }
        CenterAction::CycleSortMode | CenterAction::CycleViewMode => {
            if let Some(tab) = b.tabs.iter().find(|t| t.id == active_id) {
                let mut sort = tab.sort;
                let mut view = tab.view;
                if matches!(action, CenterAction::CycleSortMode) {
                    sort.mode = next_sort_mode(sort.mode);
                } else if view.kind == BoxViewKind::Grid {
                    view.kind = BoxViewKind::List;
                } else {
                    view.kind = BoxViewKind::Grid;
                    view.icon_size = match view.icon_size {
                        IconSize::Small => IconSize::Medium,
                        IconSize::Medium => IconSize::Large,
                        IconSize::Large | IconSize::Custom(_) => IconSize::Small,
                    };
                }
                let _ = bridge.send_ipc(IpcRequest::UpdateTabSettings {
                    tab_id: active_id,
                    sort,
                    view,
                    source: tab.source.clone(),
                })?;
            }
        }
        _ => {}
    }
    state.refresh_from_host(bridge)
}

fn apply_settings_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    match action {
        CenterAction::SetLocale(loc) => {
            state.config.general.locale = loc;
            let _ = bridge.send_ipc(IpcRequest::UpdateConfig(Box::new(state.config.clone())))?;
        }
        CenterAction::SetThemeMode(tm) => {
            state.config.appearance.theme_mode = tm;
            let _ = bridge.send_ipc(IpcRequest::UpdateConfig(Box::new(state.config.clone())))?;
        }
        CenterAction::ToggleAutostart => {
            let next = !state.config.general.autostart;
            let _ = bridge.send_ipc(IpcRequest::SetAutostart { enabled: next })?;
        }
        CenterAction::ToggleHideIcons => {
            let next_hidden = !state.config.general.hide_desktop_icons;
            state.config.general.hide_desktop_icons = next_hidden;
            let _ = bridge.send_ipc(IpcRequest::SetDesktopIconsVisible {
                visible: !next_hidden,
            })?;
            let _ = bridge.send_ipc(IpcRequest::UpdateConfig(Box::new(state.config.clone())))?;
        }
        CenterAction::ToggleUnboxedIcons => {
            state.config.general.unboxed_icons_stay_visible =
                !state.config.general.unboxed_icons_stay_visible;
            let _ = bridge.send_ipc(IpcRequest::UpdateConfig(Box::new(state.config.clone())))?;
        }
        CenterAction::ToggleCursorFade => {
            state.config.boxes.cursor_away_fade_enabled =
                !state.config.boxes.cursor_away_fade_enabled;
            let _ = bridge.send_ipc(IpcRequest::UpdateConfig(Box::new(state.config.clone())))?;
        }
        CenterAction::ToggleDoubleClick => {
            state.config.boxes.double_click_desktop_toggles =
                !state.config.boxes.double_click_desktop_toggles;
            let _ = bridge.send_ipc(IpcRequest::UpdateConfig(Box::new(state.config.clone())))?;
        }
        CenterAction::ClearSafeMode => {
            let _ = bridge.send_ipc(IpcRequest::ClearSafeMode)?;
        }
        CenterAction::RestoreDefaults => {
            let _ = bridge.send_ipc(IpcRequest::RestoreDefaults)?;
        }
        CenterAction::CopyDiagnostics => {
            if let Ok(IpcResponse::DiagnosticReport { text }) =
                bridge.send_ipc(IpcRequest::GetDiagnosticReport)
            {
                bridge.copy_to_clipboard(&text)?;
                state.status_banner = Some(state.catalog().center.copied_diagnostics);
            }
            return Ok(());
        }
        _ => {}
    }
    state.refresh_from_host(bridge)
}

const fn next_sort_mode(cur: SortMode) -> SortMode {
    match cur {
        SortMode::None => SortMode::Name,
        SortMode::Name => SortMode::Size,
        SortMode::Size => SortMode::ItemType,
        SortMode::ItemType => SortMode::DateCreated,
        SortMode::DateCreated => SortMode::DateModified,
        SortMode::DateModified => SortMode::DateAdded,
        SortMode::DateAdded => SortMode::UsageFrequency,
        SortMode::UsageFrequency => SortMode::ReverseOrder,
        SortMode::ReverseOrder => SortMode::None,
    }
}
