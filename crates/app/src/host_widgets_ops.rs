//! Helper routines for single-process desktop widget placement, focus rects, and Notes input (`M3`).
#![cfg(windows)]

use std::path::Path;
use std::time::Duration;

use deskr_core::{
    BoxId, Config, LocalWallTime, MAX_NOTE_BODY_BYTES, MonitorDescriptor, RectI32, WidgetId,
    WidgetInstance, WidgetsConfig, dip_to_px, placement_to_screen_px, world_clock_hm_from_unix,
};
use deskr_features::widget_host::{PomodoroControlOp, WidgetHost, import_ics_into_widget};
use deskr_platform::{OsVisualPreferences, SurfacePresentationMode, VirtualKey, WallpaperManager};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_platform_windows::shell_dialogs::pick_open_file_dialog;
use deskr_platform_windows::wallpaper_manager::WindowsWallpaperManager;
use deskr_ui_kit::{
    DesignTokens, LayoutDirection, OsVisualSnapshot, WidgetHitAction, WidgetHitRegion,
};

pub(crate) fn resolve_widget_tokens(
    config: &Config,
    visual_prefs: &OsVisualPreferences,
    os_build: &str,
    dir: LayoutDirection,
) -> DesignTokens {
    let snap = OsVisualSnapshot {
        high_contrast: visual_prefs.high_contrast,
        dark_mode: visual_prefs.dark_mode,
        transparency_enabled: visual_prefs.transparency_enabled,
        accent_rgb: visual_prefs.accent_rgb,
        hc_bg_rgb: visual_prefs.hc_bg_rgb,
        hc_text_rgb: visual_prefs.hc_text_rgb,
        hc_highlight_rgb: visual_prefs.hc_highlight_rgb,
        text_scale_factor: visual_prefs.text_scale_factor,
    };
    DesignTokens::resolve(
        &config.appearance,
        &snap,
        os_build,
        dir == LayoutDirection::Rtl,
    )
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct WidgetDragState {
    pub(crate) widget_id: WidgetId,
    pub(crate) grab_x_dip: f32,
    pub(crate) grab_y_dip: f32,
}

pub(crate) fn apply_drag_move(
    drag: &mut Option<WidgetDragState>,
    wid: WidgetId,
    x_dip: f32,
    y_dip: f32,
    config: &mut Config,
    manager: &WindowsDesktopManager,
    monitors: &[MonitorDescriptor],
) -> bool {
    let Some(active) = *drag else {
        return false;
    };
    if active.widget_id != wid {
        return false;
    }
    let Some(inst) = config
        .widgets
        .instances
        .iter_mut()
        .find(|w| w.id == wid && !w.pinned)
    else {
        *drag = None;
        return false;
    };
    let dx = x_dip - active.grab_x_dip;
    let dy = y_dip - active.grab_y_dip;
    if dx.abs() < 0.5 && dy.abs() < 0.5 {
        return false;
    }
    inst.placement.rect_dip.x = (inst.placement.rect_dip.x + dx).max(0.0);
    inst.placement.rect_dip.y = (inst.placement.rect_dip.y + dy).max(0.0);
    reposition_single_widget(manager, inst, monitors);
    true
}

pub(crate) fn on_note_char(
    wid: WidgetId,
    ch: char,
    config: &mut Config,
    widget_host: &WidgetHost,
) -> bool {
    if widget_host.focused_note() != Some(wid) || ch.is_control() {
        return false;
    }
    let Some(inst) = config.widgets.instances.iter_mut().find(|w| w.id == wid) else {
        return false;
    };
    if inst.notes.body.len() + ch.len_utf8() > MAX_NOTE_BODY_BYTES {
        return false;
    }
    inst.notes.body.push(ch);
    true
}

pub(crate) fn on_note_key(
    wid: WidgetId,
    key: VirtualKey,
    config: &mut Config,
    widget_host: &mut WidgetHost,
) -> bool {
    if widget_host.focused_note() != Some(wid) {
        return false;
    }
    match key {
        VirtualKey::Backspace => {
            if let Some(inst) = config.widgets.instances.iter_mut().find(|w| w.id == wid) {
                let _ = inst.notes.body.pop();
                return true;
            }
            false
        }
        VirtualKey::Enter => {
            if let Some(inst) = config.widgets.instances.iter_mut().find(|w| w.id == wid)
                && inst.notes.body.len() < MAX_NOTE_BODY_BYTES
            {
                inst.notes.body.push('\n');
                return true;
            }
            false
        }
        VirtualKey::Escape => {
            widget_host.set_focused_note(None);
            true
        }
        _ => false,
    }
}

pub(crate) fn build_widget_specs(
    cfg: &WidgetsConfig,
    monitors: &[MonitorDescriptor],
) -> Vec<(BoxId, DesktopWindowConfig)> {
    let Some(fallback) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
        return Vec::new();
    };
    let headless = crate::host_adapter::is_headless_test_desktop();
    cfg.instances
        .iter()
        .filter(|w| w.enabled)
        .map(|w| {
            let mon = monitors
                .iter()
                .find(|m| m.stable_id == w.placement.monitor_id)
                .unwrap_or(fallback);
            let (mut x, mut y, width, height) = placement_to_screen_px(&w.placement, mon);
            if headless {
                x = -32_000;
                y = -32_000;
            }
            (
                BoxId(w.id.0),
                DesktopWindowConfig {
                    title: format!("deskr_widget_{}", w.id.0),
                    x,
                    y,
                    width,
                    height,
                    presentation: SurfacePresentationMode::DirectComposition,
                    corner_radius_px: 12,
                },
            )
        })
        .collect()
}

pub(crate) fn reposition_existing_widgets(
    manager: &WindowsDesktopManager,
    cfg: &WidgetsConfig,
    monitors: &[MonitorDescriptor],
) {
    for inst in cfg.instances.iter().filter(|w| w.enabled) {
        reposition_single_widget(manager, inst, monitors);
    }
}

pub(crate) fn reposition_single_widget(
    manager: &WindowsDesktopManager,
    inst: &WidgetInstance,
    monitors: &[MonitorDescriptor],
) {
    let Some(fallback) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
        return;
    };
    let mon = monitors
        .iter()
        .find(|m| m.stable_id == inst.placement.monitor_id)
        .unwrap_or(fallback);
    let (mut x, mut y, w, h) = placement_to_screen_px(&inst.placement, mon);
    if crate::host_adapter::is_headless_test_desktop() {
        x = -32_000;
        y = -32_000;
    }
    let _ = manager.reposition_px(BoxId(inst.id.0), x, y, w, h);
}

pub(crate) fn sync_widget_focus_rects(
    manager: &WindowsDesktopManager,
    wid: WidgetId,
    hits: &[WidgetHitRegion],
) {
    let Some(win) = manager.get(BoxId(wid.0)) else {
        return;
    };
    let dpi = win.current_dpi().max(96);
    let rects: Vec<RectI32> = hits
        .iter()
        .filter(|h| h.action == WidgetHitAction::FocusNotes)
        .map(|h| RectI32 {
            x: dip_to_px(h.rect.x, dpi),
            y: dip_to_px(h.rect.y, dpi),
            width: dip_to_px(h.rect.width, dpi),
            height: dip_to_px(h.rect.height, dpi),
        })
        .collect();
    win.set_interactive_focus_rects_px(rects);
}

pub(crate) fn current_local_wall_time(now_epoch_secs: u64) -> LocalWallTime {
    if crate::host_adapter::is_headless_test_desktop() {
        world_clock_hm_from_unix(now_epoch_secs, 0)
    } else {
        WindowsWallpaperManager.local_wall_time()
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_widget_hit_action(
    action: WidgetHitAction,
    wid: WidgetId,
    x_dip: f32,
    y_dip: f32,
    owner_hwnd: isize,
    drag: &mut Option<WidgetDragState>,
    dirty: &mut bool,
    config: &mut Config,
    widget_host: &mut WidgetHost,
    now_mono: Duration,
) -> bool {
    match action {
        WidgetHitAction::DragHeader => {
            *drag = Some(WidgetDragState {
                widget_id: wid,
                grab_x_dip: x_dip,
                grab_y_dip: y_dip,
            });
            false
        }
        WidgetHitAction::TogglePin => {
            if let Some(w) = config.widgets.instances.iter_mut().find(|w| w.id == wid) {
                w.pinned = !w.pinned;
                return true;
            }
            false
        }
        WidgetHitAction::PomodoroToggleRun => widget_host.control_pomodoro(
            &mut config.widgets,
            wid,
            PomodoroControlOp::ToggleRun,
            now_mono,
        ),
        WidgetHitAction::PomodoroReset => widget_host.control_pomodoro(
            &mut config.widgets,
            wid,
            PomodoroControlOp::Reset,
            now_mono,
        ),
        WidgetHitAction::PomodoroSkip => widget_host.control_pomodoro(
            &mut config.widgets,
            wid,
            PomodoroControlOp::SkipPhase,
            now_mono,
        ),
        WidgetHitAction::ImportIcs => {
            if let Some(p) = pick_open_file_dialog(owner_hwnd, "Import .ics", "iCalendar", "*.ics")
            {
                return import_ics_into_widget(&mut config.widgets, wid, Path::new(&p)).is_ok();
            }
            false
        }
        WidgetHitAction::FocusNotes => {
            widget_host.set_focused_note(Some(wid));
            *dirty = true;
            false
        }
    }
}
