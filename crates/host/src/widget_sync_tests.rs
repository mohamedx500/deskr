use std::fs;
use std::path::Path;
use std::time::Duration;

use deskr_core::{Config, DesktopDocument, MotionConfig, StoragePaths, WidgetKind};
use deskr_features::persistence::DebouncedPersistence;
use deskr_ipc::{IpcRequest, IpcResponse, PomodoroIpcAction};

use super::*;
use crate::cursor_sync::HostCursorRuntime;
use crate::event_loop::FrameWaitHint;
use crate::theme_sync::HostThemeRuntime;
use crate::wallpaper_sync::HostWallpaperRuntime;

fn make_widget_ctx(dir: &Path) -> HostRuntimeContext {
    HostRuntimeContext {
        host_pid: 11,
        safe_mode: false,
        safe_mode_reason: None,
        recent_crash_count: 0,
        paths: StoragePaths::from_root(dir.to_path_buf(), true),
        config: Config::default(),
        motion: MotionConfig::default(),
        doc: DesktopDocument::new(4),
        store: None,
        persistence: DebouncedPersistence::default(),
        desktop_icons_hidden: false,
        boxes_visible: true,
        shutdown_requested: false,
        last_config_error: None,
        last_motion_error: None,
        last_store_notice: None,
        os_build: "Win11".into(),
        log_level_handle: None,
        dump_file_count: 0,
        layout_dirty: false,
        rescan_requested: false,
        pending_events: Vec::new(),
        autostart_entry_name: "deskr".into(),
        autostart_command: None,
        autostart_mgr: None,
        frame_wait_hint: FrameWaitHint::default(),
        wallpaper: HostWallpaperRuntime::default(),
        cursors: HostCursorRuntime::default(),
        themes: HostThemeRuntime::default(),
        widgets: HostWidgetRuntime::default(),
        catalog: crate::catalog_sync::HostCatalogRuntime::default(),
    }
}

#[test]
fn host_widget_ipc_pomodoro_add_toggle_and_remove() {
    let dir = std::env::temp_dir().join(format!("deskr_host_pomo_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let mut ctx = make_widget_ctx(&dir);

    assert!(matches!(
        try_handle_widget_ipc(
            &mut ctx,
            &IpcRequest::AddWidget {
                kind: WidgetKind::Pomodoro
            },
            Duration::from_secs(1)
        ),
        Some(IpcResponse::WidgetStatus(st)) if st.enabled && st.active_count == 1
    ));
    let pomo_id = ctx.config.widgets.instances[0].id;
    assert!(matches!(
        try_handle_widget_ipc(
            &mut ctx,
            &IpcRequest::PomodoroControl {
                widget_id: pomo_id,
                action: PomodoroIpcAction::ToggleRun,
            },
            Duration::from_secs(2)
        ),
        Some(IpcResponse::WidgetStatus(st)) if st.running_pomodoros == vec![pomo_id]
    ));
    let _ = try_handle_widget_ipc(
        &mut ctx,
        &IpcRequest::RemoveWidget { widget_id: pomo_id },
        Duration::from_secs(3),
    );
    assert!(!ctx.config.widgets.enabled);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn host_widget_ipc_calendar_ics_import_roundtrip() {
    let dir = std::env::temp_dir().join(format!("deskr_host_ics_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let mut ctx = make_widget_ctx(&dir);

    let _ = try_handle_widget_ipc(
        &mut ctx,
        &IpcRequest::AddWidget {
            kind: WidgetKind::DateCalendar,
        },
        Duration::from_secs(1),
    );
    let cal_id = ctx.config.widgets.instances[0].id;
    let ics = dir.join("events.ics");
    fs::write(
        &ics,
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Ship M3\r\nDTSTART:20261201T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    )
    .expect("ics");
    assert!(matches!(
        try_handle_widget_ipc(
            &mut ctx,
            &IpcRequest::ImportCalendarIcs {
                widget_id: cal_id,
                path: ics.to_string_lossy().into_owned(),
            },
            Duration::from_secs(2)
        ),
        Some(IpcResponse::WidgetStatus(st)) if st.active_count == 1
    ));
    assert_eq!(
        ctx.config.widgets.instances[0].calendar.agenda_events.len(),
        1
    );
    let _ = fs::remove_dir_all(&dir);
}
