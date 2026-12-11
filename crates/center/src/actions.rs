//! Control Center action dispatch against `--host` over IPC.

use deskr_core::{
    BoxPlacement, BoxViewKind, IconSize, RectDip, SortMode, TabSource, TitleVisibility,
};
use deskr_ipc::{IpcError, IpcRequest, IpcResponse};

use crate::CenterError;
use crate::bridge::CenterPlatformBridge;
use crate::state::{CenterAction, CenterState};

pub(crate) fn send_checked(
    bridge: &mut dyn CenterPlatformBridge,
    req: IpcRequest,
) -> Result<IpcResponse, CenterError> {
    match bridge.send_ipc(req)? {
        IpcResponse::Error { code, message } => Err(CenterError::Ipc(IpcError::Io(
            std::io::Error::other(format!("{code:?}: {message}")),
        ))),
        other => Ok(other),
    }
}

pub(crate) fn apply_center_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    match action {
        CenterAction::SelectNav(tab) => {
            state.nav = tab;
            state.scroll_y = 0.0;
            state.search_query.clear();
            state.search_focused = false;
        }
        CenterAction::FocusSearch => {
            state.search_focused = true;
        }
        CenterAction::ClearSearch => {
            state.search_query.clear();
            state.search_focused = false;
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
            create_center_box(state, bridge)?;
        }
        CenterAction::ToggleBoxFrozen
        | CenterAction::CycleTitleVisibility
        | CenterAction::CycleBoxOpacity
        | CenterAction::CycleAwayOpacity
        | CenterAction::SetBoxColor(_)
        | CenterAction::CycleTitleFontFamily
        | CenterAction::StepTitleFontSize(_) => {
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

fn create_center_box(
    state: &mut CenterState,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    let idx = state.boxes.len() as f32;
    let cat = state.catalog();
    let resp = send_checked(
        bridge,
        IpcRequest::CreateBox {
            title: format!("{} {}", cat.box_ui.new_box_title, state.boxes.len() + 1),
            placement: BoxPlacement {
                rect_dip: RectDip::new(40.0 + idx * 24.0, 40.0 + idx * 24.0, 320.0, 240.0),
                ..BoxPlacement::default()
            },
        },
    )?;
    state.status_banner = None;
    state.refresh_from_host(bridge)?;
    if let IpcResponse::BoxCreated { box_id, .. } = resp
        && let Ok(IpcResponse::BoxDetails(details)) =
            bridge.send_ipc(IpcRequest::GetBoxDetails(box_id))
    {
        state.selected_box = Some(details);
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
    let mut away_opacity = b.away_opacity;
    let mut color_rgb = b.color_rgb;
    let mut font_family = b.title_font_family.clone();
    let mut font_size = b.title_font_size_dip;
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
        CenterAction::CycleBoxOpacity => {
            opacity = next_opacity_step(opacity, &[0.45, 0.72, 0.85, 0.95])
        }
        CenterAction::CycleAwayOpacity => {
            away_opacity = next_opacity_step(away_opacity, &[0.25, 0.45, 0.65, 0.85]);
        }
        CenterAction::SetBoxColor(rgb) => color_rgb = rgb,
        CenterAction::CycleTitleFontFamily => {
            font_family = next_font_family(font_family.as_deref())
        }
        CenterAction::StepTitleFontSize(delta) => {
            let cur = font_size.unwrap_or(state.config.appearance.title_font_size_dip);
            font_size = Some((cur + f32::from(delta)).clamp(8.0, 32.0));
        }
        _ => {}
    }
    let _ = bridge.send_ipc(IpcRequest::UpdateBoxSettings {
        box_id: b.id,
        title: b.title.clone(),
        frozen,
        title_visibility: vis,
        opacity,
        away_opacity,
        color_rgb,
        title_font_family: font_family,
        title_font_size_dip: font_size,
        auto_rollup: b.auto_rollup,
    })?;
    state.refresh_from_host(bridge)
}

fn next_opacity_step(cur: f32, steps: &[f32]) -> f32 {
    steps
        .iter()
        .copied()
        .find(|&s| s > cur + 0.02)
        .unwrap_or(steps[0])
}

fn next_font_family(cur: Option<&str>) -> Option<String> {
    match cur {
        None => Some("Segoe UI Variable".to_owned()),
        Some("Segoe UI Variable") => Some("Segoe UI".to_owned()),
        Some("Segoe UI") => Some("Cascadia Code".to_owned()),
        Some("Cascadia Code") => Some("Tahoma".to_owned()),
        Some(_) => None,
    }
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
    if apply_config_toggle_action(state, &action, bridge)? {
        return state.refresh_from_host(bridge);
    }
    match action {
        CenterAction::ToggleAutostart => {
            let next = !state.config.general.autostart;
            let _ = bridge.send_ipc(IpcRequest::SetAutostart { enabled: next })?;
        }
        CenterAction::ClearSafeMode => {
            let _ = bridge.send_ipc(IpcRequest::ClearSafeMode)?;
        }
        CenterAction::RestoreDefaults => {
            let _ = bridge.send_ipc(IpcRequest::RestoreDefaults)?;
        }
        CenterAction::CopyDiagnostics => {
            copy_center_diagnostics(state, bridge)?;
            return Ok(());
        }
        CenterAction::CheckForUpdates => {
            crate::views_settings::run_opt_in_update_check(state, bridge)?;
            return Ok(());
        }
        other => {
            if crate::actions_wallpaper::apply_wallpaper_action(state, other.clone(), bridge)? {
                return Ok(());
            }
            if crate::actions_cursors::apply_cursor_action(state, other.clone(), bridge)? {
                return Ok(());
            }
            if crate::actions_themes::apply_theme_action(state, other.clone(), bridge)? {
                return Ok(());
            }
            if crate::actions_widgets::apply_widget_action(state, other, bridge)? {
                return Ok(());
            }
        }
    }
    state.refresh_from_host(bridge)
}

fn apply_config_toggle_action(
    state: &mut CenterState,
    action: &CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    match action {
        CenterAction::SetLocale(loc) => state.config.general.locale = loc.clone(),
        CenterAction::SetThemeMode(tm) => state.config.appearance.theme_mode = *tm,
        CenterAction::ToggleHideIcons => {
            let next_hidden = !state.config.general.hide_desktop_icons;
            state.config.general.hide_desktop_icons = next_hidden;
            let _ = bridge.send_ipc(IpcRequest::SetDesktopIconsVisible {
                visible: !next_hidden,
            })?;
        }
        CenterAction::ToggleUnboxedIcons => {
            state.config.general.unboxed_icons_stay_visible =
                !state.config.general.unboxed_icons_stay_visible;
        }
        CenterAction::ToggleCursorFade => {
            state.config.boxes.cursor_away_fade_enabled =
                !state.config.boxes.cursor_away_fade_enabled;
        }
        CenterAction::ToggleFrostedGlass => {
            state.config.appearance.frosted_glass_enabled =
                !state.config.appearance.frosted_glass_enabled;
        }
        CenterAction::ToggleDoubleClick => {
            state.config.boxes.double_click_desktop_toggles =
                !state.config.boxes.double_click_desktop_toggles;
        }
        CenterAction::ToggleCheckUpdatesOptIn => {
            state.config.general.check_for_updates = !state.config.general.check_for_updates;
        }
        _ => return Ok(false),
    }
    let _ = bridge.send_ipc(IpcRequest::UpdateConfig(Box::new(state.config.clone())))?;
    Ok(true)
}

fn copy_center_diagnostics(
    state: &mut CenterState,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    if let Ok(IpcResponse::DiagnosticReport { text }) =
        bridge.send_ipc(IpcRequest::GetDiagnosticReport)
    {
        bridge.copy_to_clipboard(&text)?;
        state.status_banner = Some(state.catalog().center.copied_diagnostics);
    }
    Ok(())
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

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
