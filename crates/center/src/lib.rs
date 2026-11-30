#![forbid(unsafe_code)]
//! On-demand `--center` Control Center UI entrypoint for `deskr` (exits cleanly on close).

mod actions;
mod actions_cursors;
mod actions_themes;
mod actions_wallpaper;
mod actions_widgets;
pub mod bridge;
pub mod scene;
pub mod state;
mod state_actions;
mod state_sync;
mod ui_cards;
mod ui_glyphs;
mod views_boxes;
mod views_boxes_appearance;
mod views_cursors;
mod views_cursors_opts;
mod views_search;
mod views_settings;
mod views_themes;
mod views_themes_opts;
mod views_wallpapers;
mod views_wallpapers_opts;
mod views_widgets;
mod views_widgets_active;
mod views_wizard;

use deskr_anim::SpringParams;
use deskr_core::ThemeTokens;
use deskr_core::brand::PRODUCT_NAME;
use deskr_features::FeatureError;
use deskr_ipc::{IpcError, PROTOCOL_VERSION};
use deskr_platform::PlatformError;
use deskr_ui_kit::{FrameScene, LayoutDirection, Point, SurfaceConfig, UiError};
use thiserror::Error;

pub use bridge::{CenterEvent, CenterPlatformBridge};
pub use scene::{CenterHitEntry, build_center_scene};
pub use state::{CenterAction, CenterNavTab, CenterState, WizardState};

/// Optional initial navigation target passed via `--center` CLI flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CenterLaunchTarget {
    /// Initial left-rail tab (`Boxes` or `Settings`).
    pub nav: Option<CenterNavTab>,
    /// Initial box to select in the `Boxes` tab.
    pub box_id: Option<deskr_core::BoxId>,
}

/// Errors raised by Control Center initialization, rendering, or IPC sync.
#[derive(Debug, Error)]
pub enum CenterError {
    /// Feature metadata failure.
    #[error("feature failure: {0}")]
    Feature(#[from] FeatureError),
    /// Platform UI or IPC failure.
    #[error("platform failure: {0}")]
    Platform(#[from] PlatformError),
    /// IPC protocol failure.
    #[error("ipc failure: {0}")]
    Ipc(#[from] IpcError),
    /// Scene/renderer failure.
    #[error("ui failure: {0}")]
    Ui(#[from] UiError),
}

/// Runs the `--center` mode metadata check (used by `--dry-run` and non-UI checks).
pub fn run(dry_run: bool) -> Result<(), CenterError> {
    let tokens = ThemeTokens::default();
    let dir = LayoutDirection::from_theme(&tokens);
    let _spring = SpringParams::default();
    tracing::info!(
        product = PRODUCT_NAME,
        ipc_version = PROTOCOL_VERSION,
        direction = ?dir,
        dry_run,
        "initialized control center mode"
    );
    Ok(())
}

/// Runs the event-driven `--center` Control Center UI until the user closes the window.
pub fn run_with_bridge(bridge: &mut dyn CenterPlatformBridge) -> Result<(), CenterError> {
    run_with_bridge_target(bridge, CenterLaunchTarget::default())
}

/// Runs the event-driven `--center` Control Center UI starting at `target`.
pub fn run_with_bridge_target(
    bridge: &mut dyn CenterPlatformBridge,
    target: CenterLaunchTarget,
) -> Result<(), CenterError> {
    let mut state = CenterState::new(bridge.read_visual_prefs(), bridge.os_build().to_owned());
    let _ = state.refresh_from_host(bridge);
    apply_launch_target(&mut state, target, bridge);
    let title = state.catalog().center.window_title;
    let (handle, mut w_px, mut h_px, mut dpi) = bridge.create_window(&title, 960, 660)?;
    let sid = bridge.renderer_mut().create_surface(
        handle,
        SurfaceConfig {
            width: w_px.max(1),
            height: h_px.max(1),
            dpi: dpi.max(96) as f32,
            premultiplied_alpha: false,
        },
    )?;

    let mut scene = FrameScene::default();
    let mut hits = render_center_frame(&mut state, w_px, h_px, dpi, sid, &mut scene, bridge)?;
    loop {
        bridge.wait_for_messages(u32::MAX);
        let events = bridge.drain_events();
        if events.is_empty() {
            continue;
        }
        let (dirty, closed) = process_center_events(
            &events, &mut state, &hits, &mut w_px, &mut h_px, &mut dpi, sid, bridge,
        )?;
        if closed {
            break;
        }
        if dirty {
            hits = render_center_frame(&mut state, w_px, h_px, dpi, sid, &mut scene, bridge)?;
        }
    }
    let _ = bridge.renderer_mut().destroy_surface(sid);
    Ok(())
}

fn apply_launch_target(
    state: &mut CenterState,
    target: CenterLaunchTarget,
    bridge: &mut dyn CenterPlatformBridge,
) {
    if let Some(nav) = target.nav {
        state.nav = nav;
    }
    if let Some(bid) = target.box_id
        && state.boxes.iter().any(|b| b.id == bid)
        && let Ok(deskr_ipc::IpcResponse::BoxDetails(details)) =
            bridge.send_ipc(deskr_ipc::IpcRequest::GetBoxDetails(bid))
    {
        state.selected_box = Some(details);
    }
}

#[allow(clippy::too_many_arguments)]
fn process_center_events(
    events: &[CenterEvent],
    state: &mut CenterState,
    hits: &[CenterHitEntry],
    w_px: &mut u32,
    h_px: &mut u32,
    dpi: &mut u32,
    sid: u64,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(bool, bool), CenterError> {
    let mut dirty = false;
    let mut closed = false;
    for ev in events {
        if let CenterEvent::Resized {
            width_px,
            height_px,
            dpi: d,
        } = ev
        {
            *w_px = (*width_px).max(1);
            *h_px = (*height_px).max(1);
            *dpi = (*d).max(96);
            bridge
                .renderer_mut()
                .resize_surface(sid, *w_px, *h_px, *dpi as f32)?;
            dirty = true;
            continue;
        }
        let (d, c) = apply_non_resize_event(ev, state, hits, *h_px, *dpi, bridge);
        dirty |= d;
        closed |= c;
    }
    Ok((dirty, closed))
}

fn apply_non_resize_event(
    ev: &CenterEvent,
    state: &mut CenterState,
    hits: &[CenterHitEntry],
    h_px: u32,
    dpi: u32,
    bridge: &mut dyn CenterPlatformBridge,
) -> (bool, bool) {
    match ev {
        CenterEvent::PointerMoved { x_dip, y_dip } => {
            let next = hits
                .iter()
                .position(|h| h.rect.contains(Point::new(*x_dip, *y_dip)));
            let changed = next != state.hovered_idx;
            state.hovered_idx = next;
            (changed, false)
        }
        CenterEvent::Clicked { x_dip, y_dip } => {
            if let Some(entry) = hits
                .iter()
                .find(|h| h.rect.contains(Point::new(*x_dip, *y_dip)))
            {
                run_center_action_safe(state, entry.action.clone(), bridge);
                return (true, false);
            }
            (false, false)
        }
        CenterEvent::Wheel { delta_y } => {
            let max_sc = compute_max_scroll(hits, state.scroll_y, h_px, dpi);
            state.scroll_y = (state.scroll_y - *delta_y).clamp(0.0, max_sc);
            (true, false)
        }
        CenterEvent::FilesDropped(paths) => {
            handle_files_dropped(state, paths.clone(), bridge);
            (true, false)
        }
        CenterEvent::CharInput(ch) => (handle_center_char(state, *ch), false),
        CenterEvent::KeyDown { vk, shift } => handle_center_key(state, hits, *vk, *shift, bridge),
        CenterEvent::Closed => (false, true),
        CenterEvent::Resized { .. } => (false, false),
    }
}

fn handle_center_char(state: &mut CenterState, ch: char) -> bool {
    if !state.config.general.first_run_completed || ch.is_control() {
        return false;
    }
    if !state.search_focused && ch == '/' {
        state.search_focused = true;
        return true;
    }
    if state.search_focused && state.search_query.len() + ch.len_utf8() <= 96 {
        state.search_query.push(ch);
        state.scroll_y = 0.0;
        return true;
    }
    false
}

fn handle_center_key(
    state: &mut CenterState,
    hits: &[CenterHitEntry],
    vk: u16,
    shift: bool,
    bridge: &mut dyn CenterPlatformBridge,
) -> (bool, bool) {
    match vk {
        0x08 if state.search_focused => {
            let _ = state.search_query.pop();
            (true, false)
        }
        0x1B => {
            if !state.search_query.is_empty() || state.search_focused {
                state.search_query.clear();
                state.search_focused = false;
                (true, false)
            } else if state.focused_idx.take().is_some() {
                (true, false)
            } else {
                (false, false)
            }
        }
        0x09 | 0x28 | 0x26 if !hits.is_empty() => {
            let len = hits.len();
            let backwards = (vk == 0x09 && shift) || vk == 0x26;
            let next = match state.focused_idx {
                Some(cur) if backwards => (cur + len - 1) % len,
                Some(cur) => (cur + 1) % len,
                None if backwards => len - 1,
                None => 0,
            };
            state.focused_idx = Some(next);
            state.search_focused = matches!(hits[next].action, CenterAction::FocusSearch);
            (true, false)
        }
        0x0D | 0x20 if !(vk == 0x20 && state.search_focused) => {
            if let Some(idx) = state.focused_idx
                && let Some(entry) = hits.get(idx)
            {
                run_center_action_safe(state, entry.action.clone(), bridge);
                return (true, false);
            }
            (false, false)
        }
        _ => (false, false),
    }
}

fn run_center_action_safe(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) {
    if let Err(err) = actions::apply_center_action(state, action, bridge) {
        state.status_banner = Some(err.to_string());
    }
}

fn handle_files_dropped(
    state: &mut CenterState,
    paths: Vec<std::path::PathBuf>,
    bridge: &mut dyn CenterPlatformBridge,
) {
    if let Some(theme_file) = paths.iter().find(|p| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(deskr_core::DESKRTHEME_EXTENSION))
    }) {
        let req = deskr_ipc::IpcRequest::ImportThemeBundle {
            path: theme_file.to_string_lossy().into_owned(),
        };
        if let Err(err) = actions::send_checked(bridge, req) {
            state.status_banner = Some(err.to_string());
        } else {
            let _ = state.refresh_from_host(bridge);
        }
        return;
    }
    run_center_action_safe(state, CenterAction::DropWallpaperFiles(paths), bridge);
}

pub(crate) fn compute_max_scroll(
    hits: &[CenterHitEntry],
    scroll_y: f32,
    h_px: u32,
    dpi: u32,
) -> f32 {
    let h_dip = h_px.max(1) as f32 * (96.0 / dpi.max(96) as f32);
    let max_bottom = hits
        .iter()
        .filter(|h| !matches!(h.action, CenterAction::SelectNav(_)))
        .map(|h| h.rect.bottom() + scroll_y)
        .fold(0.0_f32, f32::max);
    (max_bottom - (h_dip - 24.0)).max(0.0)
}

fn render_center_frame(
    state: &mut CenterState,
    w_px: u32,
    h_px: u32,
    dpi: u32,
    sid: u64,
    scene: &mut FrameScene,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<Vec<CenterHitEntry>, CenterError> {
    crate::state_sync::warm_active_tab_thumbnails(state, bridge);
    let scale = 96.0 / dpi.max(96) as f32;
    let hits = build_center_scene(state, w_px as f32 * scale, h_px as f32 * scale, scene);
    bridge.renderer_mut().render_frame(sid, scene)?;
    Ok(hits)
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
