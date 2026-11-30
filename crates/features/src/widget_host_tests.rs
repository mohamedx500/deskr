use std::fs;
use std::time::Duration;

use deskr_core::{LocalWallTime, PomodoroPhase, WidgetKind, WidgetsConfig};

use super::*;

#[test]
fn disabled_widget_host_has_zero_providers_and_minute_aligned_clock_deadline() {
    let mut host = WidgetHost::new();
    let mut cfg = WidgetsConfig::default();
    let wt = LocalWallTime {
        hour: 10,
        minute: 15,
        second: 42,
    };
    assert!(!host.sync_and_tick(&mut cfg, false, false, Duration::from_secs(0), wt));
    assert_eq!(host.state(), FeatureState::Disabled);
    assert_eq!(host.provider_ref_counts(), ProviderRefCounts::default());
    assert_eq!(host.next_deadline_ms(wt), None);

    cfg.ensure_default_four("MON-1");
    assert!(host.sync_and_tick(&mut cfg, false, false, Duration::from_secs(1), wt));
    assert_eq!(host.state(), FeatureState::Enabled);
    assert_eq!(host.provider_ref_counts().wall_clock_minute, 2);
    assert_eq!(host.provider_ref_counts().wall_clock_second, 0);
    // 60 - 42 = 18s -> 18_000 ms (minute-boundary wakeup, zero 1 Hz polling!)
    assert_eq!(host.next_deadline_ms(wt), Some(18_000));

    // Suspended while locked -> None deadline
    assert!(!host.sync_and_tick(&mut cfg, false, true, Duration::from_secs(2), wt));
    assert_eq!(host.next_deadline_ms(wt), None);
}

#[test]
fn pomodoro_transitions_and_ics_file_import_work_cleanly() {
    let mut host = WidgetHost::new();
    let mut cfg = WidgetsConfig::default();
    let pomo_id = cfg.add_widget(WidgetKind::Pomodoro, "MON-1");
    let cal_id = cfg.add_widget(WidgetKind::DateCalendar, "MON-1");
    cfg.instances[0].pomodoro.focus_mins = 1;
    cfg.instances[0].pomodoro.remaining_secs = 5;

    let wt = LocalWallTime {
        hour: 9,
        minute: 0,
        second: 0,
    };
    let _ = host.sync_and_tick(&mut cfg, false, false, Duration::from_secs(0), wt);
    assert!(host.control_pomodoro(
        &mut cfg,
        pomo_id,
        PomodoroControlOp::ToggleRun,
        Duration::from_secs(10)
    ));
    assert_eq!(host.next_deadline_ms(wt), Some(1_000));

    assert!(host.sync_and_tick(&mut cfg, false, false, Duration::from_secs(13), wt));
    assert_eq!(cfg.instances[0].pomodoro.remaining_secs, 2);

    assert!(host.sync_and_tick(&mut cfg, false, false, Duration::from_secs(16), wt));
    assert_eq!(cfg.instances[0].pomodoro.phase, PomodoroPhase::ShortBreak);
    assert_eq!(cfg.instances[0].pomodoro.completed_sessions, 1);
    assert!(!host.is_pomodoro_running(pomo_id));

    let dir = std::env::temp_dir().join(format!("deskr_ics_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let ics_path = dir.join("agenda.ics");
    fs::write(
        &ics_path,
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Demo Milestone\r\nDTSTART:20261205T110000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    )
    .expect("write ics");
    let n = import_ics_into_widget(&mut cfg, cal_id, &ics_path).expect("import ics");
    assert_eq!(n, 1);
    assert_eq!(
        cfg.instances[1].calendar.agenda_events[0].summary,
        "Demo Milestone"
    );
    let _ = fs::remove_dir_all(&dir);
}
