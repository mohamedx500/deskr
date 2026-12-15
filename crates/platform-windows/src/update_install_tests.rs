//! Unit and detached handoff verification tests for [`crate::update_install`] & cache checks.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use deskr_core::sha256::Sha256Hasher;

use crate::update_install::{
    UpdateInstallPlan, launch_update_handoff, render_update_script, safe_artifact_filename,
};
use crate::update_winhttp::verify_existing_file_sha256;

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

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if pred() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    pred()
}

fn hex_sha256(bytes: &[u8]) -> String {
    let mut h = Sha256Hasher::new();
    h.update(bytes);
    let mut out = String::with_capacity(64);
    for b in h.finalize() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[test]
fn detached_handoff_runs_real_powershell_swaps_files_logs_and_cleans_temp() {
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
    let log_path = root.join("logs").join("updater.log");
    let plan = UpdateInstallPlan {
        version: "1.1.0".to_owned(),
        artifact_path: zip_path,
        install_dir: install_dir.clone(),
        is_portable: true,
        relaunch_center: false,
        wait_for_pid: None,
        cleanup_dir: Some(download_dir.clone()),
        log_path: Some(log_path.clone()),
        skip_relaunch: true,
    };
    let script = launch_update_handoff(&plan).expect("spawn detached handoff");
    let done = wait_until(Duration::from_secs(20), || {
        !script.exists()
            && fs::read(install_dir.join("deskr.exe")).ok().as_deref() == Some(b"new-engine-v1.1.0")
    });
    assert!(done, "detached powershell handoff did not complete");
    assert_eq!(
        fs::read(install_dir.join("deskr_shell_menu.dll")).expect("new dll"),
        b"new-dll"
    );
    assert_eq!(
        fs::read(install_dir.join("data").join("config.toml")).expect("preserved data"),
        b"user_boxes = 42\n"
    );
    assert!(install_dir.join("portable.flag").is_file());
    assert!(!download_dir.exists(), "temp download dir must be cleaned");
    let log = fs::read_to_string(&log_path).expect("updater.log");
    assert!(
        log.contains("Deskr updater finished successfully"),
        "log={log}"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn exe_script_enforces_unquoted_nsis_slash_d_with_spaces_and_upgrade_env() {
    let plan = UpdateInstallPlan {
        version: "1.0.3".to_owned(),
        artifact_path: PathBuf::from(
            r"C:\Temp\deskr-update-1.0.3\deskr-1.0.3-windows-x64-setup.exe",
        ),
        install_dir: PathBuf::from(r"C:\Users\John Doe\AppData\Local\Programs\Deskr"),
        is_portable: false,
        relaunch_center: true,
        wait_for_pid: Some(4242),
        cleanup_dir: Some(PathBuf::from(r"C:\Temp\deskr-update-1.0.3")),
        log_path: Some(PathBuf::from(
            r"C:\Users\John Doe\AppData\Local\deskr\logs\updater.log",
        )),
        skip_relaunch: false,
    };
    let script = render_update_script(&plan).expect("render exe script");
    assert!(script.contains("$waitPid = 4242"));
    assert!(script.contains("$psi.EnvironmentVariables['DESKR_UPGRADE'] = '1'"));
    assert!(script.contains("$nsisArgs = \"/S /D=$cleanDir\""));
    assert!(!script.contains("'/Q'"));
}

#[test]
fn failed_exe_upgrade_preserves_verified_cache_and_logs_error() {
    let root = std::env::temp_dir().join(format!("deskr_upd_fail_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let stage = root.join("deskr-update-1.0.3");
    let install_dir = root.join("install");
    fs::create_dir_all(&stage).expect("stage");
    fs::create_dir_all(&install_dir).expect("install");
    let bad_exe = stage.join("deskr-1.0.3-windows-x64-setup.exe");
    fs::write(&bad_exe, b"not-a-valid-pe").expect("bad exe");
    let log_path = root.join("updater.log");
    let fail_plan = UpdateInstallPlan {
        version: "1.0.3".to_owned(),
        artifact_path: bad_exe.clone(),
        install_dir,
        is_portable: false,
        relaunch_center: false,
        wait_for_pid: None,
        cleanup_dir: Some(stage),
        log_path: Some(log_path.clone()),
        skip_relaunch: true,
    };
    let script_path = root.join("fail-run.ps1");
    fs::write(
        &script_path,
        render_update_script(&fail_plan).expect("render"),
    )
    .expect("write");
    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .output()
        .expect("run");
    assert!(!out.status.success(), "invalid installer must fail");
    assert!(
        bad_exe.is_file(),
        "verified installer must be preserved on failure"
    );
    let log = fs::read_to_string(&log_path).expect("log");
    assert!(
        log.contains("ERROR:") && log.contains("Preserving verified staging directory"),
        "log={log}"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn verify_existing_file_sha256_accepts_valid_cache_and_rejects_tampered_or_missing() {
    let root = std::env::temp_dir().join(format!("deskr_sha_cache_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("mkdir");
    let file = root.join("setup.exe");
    let payload = b"deskr-verified-installer-payload-v1.0.3";
    let expected = hex_sha256(payload);

    assert_eq!(
        verify_existing_file_sha256(&file, &expected, 1024).expect("missing"),
        None
    );
    fs::write(&file, payload).expect("write");
    assert_eq!(
        verify_existing_file_sha256(&file, &expected, 1024).expect("valid"),
        Some(payload.len() as u64)
    );
    assert_eq!(
        verify_existing_file_sha256(&file, &expected, 8).expect("oversized"),
        None
    );
    fs::write(&file, b"tampered-bytes").expect("tamper");
    assert_eq!(
        verify_existing_file_sha256(&file, &expected, 1024).expect("tampered"),
        None
    );
    let _ = fs::remove_dir_all(&root);
}
