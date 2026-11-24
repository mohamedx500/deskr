use super::*;

static OLE_TEST_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn shell_folder_drop_target_accepts_deskr_data_object() {
    let _guard = OLE_TEST_MUTEX.lock();
    let _ole = match OleStaGuard::init() {
        Ok(g) => g,
        Err(e) => panic!("OleStaGuard::init failed: {e}"),
    };
    let dir = std::env::temp_dir().join(format!("deskr_ole_sh_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let file = dir.join("مرحبا.txt");
    assert!(std::fs::write(&file, "hello").is_ok());

    let eff = probe_shell_folder_drop_target(&dir, std::slice::from_ref(&file));
    assert_eq!(eff, Ok(DropEffect::Copy));
    crate::desktop_window_state::pump_pending_messages();
    let counts = com_live_object_counts();
    assert!(counts.all_zero(), "non-zero COM counts: {counts:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn self_canceling_do_drag_drop_exits_with_zero_com_refs() {
    let _guard = OLE_TEST_MUTEX.lock();
    let _ole = match OleStaGuard::init() {
        Ok(g) => g,
        Err(e) => panic!("OleStaGuard::init failed: {e}"),
    };
    let dir = std::env::temp_dir().join(format!("deskr_ole_dd_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let file = dir.join("drag.txt");
    assert!(std::fs::write(&file, "hello").is_ok());

    let out = run_self_canceling_do_drag_drop(std::slice::from_ref(&file), DropEffectMask::ALL);
    assert_eq!(out, Ok(DragOutOutcome::Cancelled));
    let counts = com_live_object_counts();
    assert!(counts.all_zero(), "non-zero COM counts: {counts:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
