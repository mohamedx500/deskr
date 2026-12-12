use super::*;

fn assert_parses_guard_modes() {
    assert_eq!(
        parse_args(["--guard".into(), "--pid".into(), "42".into()]).ok(),
        Some(Command::Guard {
            pid: Some(42),
            session_id: None,
            journal: None,
            clean_event: None,
            crash_history: None
        })
    );
    assert_eq!(
        parse_args([
            "--guard".into(),
            "--pid".into(),
            "42".into(),
            "--session".into(),
            "77".into(),
            "--journal".into(),
            "j.json".into(),
            "--clean-event".into(),
            "Local\\ev".into()
        ])
        .ok(),
        Some(Command::Guard {
            pid: Some(42),
            session_id: Some(77),
            journal: Some("j.json".into()),
            clean_event: Some("Local\\ev".into()),
            crash_history: None
        })
    );
}

#[test]
fn parses_all_four_modes_and_restore_defaults() {
    assert_eq!(
        parse_args(["--host".into()]).ok(),
        Some(Command::Host { dry_run: false })
    );
    assert_eq!(
        parse_args(["--host".into(), "--dry-run".into()]).ok(),
        Some(Command::Host { dry_run: true })
    );
    assert_eq!(
        parse_args(["--center".into()]).ok(),
        Some(Command::Center {
            tab: None,
            box_id: None
        })
    );
    assert_parses_guard_modes();
    assert_eq!(
        parse_args(["--worker".into(), "--job".into(), "preblur".into()]).ok(),
        Some(Command::Worker {
            job: Some("preblur".into())
        })
    );
    assert_eq!(
        parse_args(["--shutdown".into()]).ok(),
        Some(Command::Shutdown)
    );
    assert_eq!(
        parse_args(["--restore-defaults".into()]).ok(),
        Some(Command::RestoreDefaults { journal: None })
    );
}

#[test]
fn help_text_includes_central_product_name() {
    let text = help_text();
    assert!(text.contains(PRODUCT_NAME));
    assert!(text.contains("--host"));
    assert!(text.contains("--restore-defaults"));
}
