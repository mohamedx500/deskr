//! Unit and handoff-script verification tests for [`crate::update_install`].
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::update_install::{UpdateInstallPlan, render_update_script, safe_artifact_filename};

fn stage_zip_update_fixture(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let install_dir = root.join("install");
    let download_dir = root.join("download");
    let payload_dir = root.join("payload").join("deskr-1.1.0-portable");
    fs::create_dir_all(install_dir.join("data")).expect("install data");
    fs::create_dir_all(&download_dir).expect("download dir");
    fs::create_dir_all(payload_dir.join("locales")).expect("payload locales");

    fs::write(install_dir.join("deskr.exe"), b"old-engine").expect("old exe");
    fs::write(install_dir.join("portable.flag"), b"portable\n").expect("flag");
    fs::write(
        install_dir.join("data").join("config.toml"),
        b"user_boxes = 42\n",
    )
    .expect("cfg");

    fs::write(payload_dir.join("deskr.exe"), b"new-engine-v1.1.0").expect("new exe");
    fs::write(payload_dir.join("deskr_shell_menu.dll"), b"new-dll").expect("new dll");
    fs::write(
        payload_dir.join("locales").join("en.toml"),
        b"title = \"Deskr\"\n",
    )
    .expect("en");
    let zip_path = download_dir.join("deskr-1.1.0-portable.zip");
    let st = Command::new("tar.exe")
        .args(["-a", "-cf"])
        .arg(&zip_path)
        .arg("deskr-1.1.0-portable")
        .current_dir(root.join("payload"))
        .status()
        .expect("tar zip");
    assert!(st.success());
    (install_dir, download_dir, zip_path)
}

fn execute_rendered_update_script(root: &Path, plan: &UpdateInstallPlan) {
    let script_path = root.join("run-update.ps1");
    fs::write(&script_path, render_update_script(plan).expect("render")).expect("write");
    let run = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .output()
        .expect("run updater");
    assert!(
        run.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn safe_filename_and_zip_swap_preserve_user_data_and_clean_temp_dir() {
    assert_eq!(
        safe_artifact_filename(
            "https://github.com/a/b/releases/download/v1.2.0/deskr-1.2.0-windows-x64-portable.zip",
            "1.2.0"
        ),
        "deskr-1.2.0-windows-x64-portable.zip"
    );
    assert_eq!(
        safe_artifact_filename(
            "https://github.com/a/b/releases/download/v1.2.0/bad.bat",
            "1.2.0"
        ),
        "deskr-1.2.0-update.zip"
    );

    let root = std::env::temp_dir().join(format!("deskr_upd_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (install_dir, download_dir, zip_path) = stage_zip_update_fixture(&root);
    let plan = UpdateInstallPlan {
        version: "1.1.0".to_owned(),
        artifact_path: zip_path,
        install_dir: install_dir.clone(),
        is_portable: true,
        relaunch_center: false,
        wait_for_pid: None,
        cleanup_dir: Some(download_dir.clone()),
        skip_relaunch: true,
    };
    execute_rendered_update_script(&root, &plan);
    assert_eq!(
        fs::read(install_dir.join("deskr.exe")).expect("new exe"),
        b"new-engine-v1.1.0"
    );
    assert_eq!(
        fs::read(install_dir.join("deskr_shell_menu.dll")).expect("new dll"),
        b"new-dll"
    );
    assert_eq!(
        fs::read(install_dir.join("data").join("config.toml")).expect("preserved data"),
        b"user_boxes = 42\n"
    );
    assert!(install_dir.join("portable.flag").is_file());
    assert!(
        !download_dir.exists(),
        "temp download dir must be cleaned up"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn exe_update_script_uses_nsis_silent_upgrade_flags_without_legacy_slash_q() {
    let plan = UpdateInstallPlan {
        version: "1.0.2".to_owned(),
        artifact_path: PathBuf::from(
            r"C:\Temp\deskr-update-1.0.2\deskr-1.0.2-windows-x64-setup.exe",
        ),
        install_dir: PathBuf::from(r"C:\Users\tester\AppData\Local\Programs\Deskr"),
        is_portable: false,
        relaunch_center: true,
        wait_for_pid: Some(4242),
        cleanup_dir: Some(PathBuf::from(r"C:\Temp\deskr-update-1.0.2")),
        skip_relaunch: false,
    };
    let script = render_update_script(&plan).expect("render exe script");
    assert!(script.contains("$waitPid = 4242"));
    assert!(script.contains("$env:DESKR_UPGRADE = '1'"));
    assert!(script.contains("\"/S /D=$cleanDir\""));
    assert!(!script.contains("'/Q'"));
}
