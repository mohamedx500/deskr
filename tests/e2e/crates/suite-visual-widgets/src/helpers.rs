//! Shared sandbox staging, OS registry snapshot, `--worker` job builders, and `--guard` helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use deskr_e2e_harness::{CliOutput, HarnessError, ProbeRunner, TestContext};
use serde_json::json;

/// Standard timeout for short-lived CLI and `--worker` invocations.
pub(crate) const CLI_TIMEOUT: Duration = Duration::from_secs(10);

/// Isolated portable `deskr.exe` staging inside `SandboxEnv`.
pub(crate) struct SandboxSession {
    pub(crate) exe: PathBuf,
    pub(crate) journal: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) env: Vec<(String, Option<String>)>,
}

impl SandboxSession {
    /// Stages `deskr.exe`, creates `portable.flag`, and prepares isolated sandbox environment.
    pub(crate) fn stage_portable(ctx: &TestContext<'_>) -> Result<Self, HarnessError> {
        let exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
        ctx.sandbox.enable_portable_flag()?;
        let journal = ctx.sandbox.portable_journal_path();
        let data_dir = ctx.sandbox.bin_dir().join("data");
        fs::create_dir_all(&data_dir)
            .map_err(|e| HarnessError::Sandbox(format!("failed to create data dir: {e}")))?;
        let env = ctx.sandbox.child_env_pairs(Some(&journal));
        Ok(Self {
            exe,
            journal,
            data_dir,
            env,
        })
    }

    /// Writes bytes atomically to `<sandbox>/bin/data/<rel>`.
    pub(crate) fn write_data(&self, rel: &str, bytes: &[u8]) -> Result<PathBuf, HarnessError> {
        let dest = self.data_dir.join(rel);
        ProbeRunner::write_bytes_atomic(&dest, bytes)?;
        Ok(dest)
    }

    /// Copies a fixture into `<sandbox>/bin/data/<dest_rel>`.
    pub(crate) fn stage_fixture(
        &self,
        ctx: &TestContext<'_>,
        fixture_rel: &str,
        dest_rel: &str,
    ) -> Result<PathBuf, HarnessError> {
        let bytes = ctx.fixtures.read_bytes(fixture_rel)?;
        self.write_data(dest_rel, &bytes)
    }

    /// Executes staged `deskr.exe` synchronously with sandbox environment isolation.
    pub(crate) fn run_cli(&self, args: &[&str]) -> Result<CliOutput, HarnessError> {
        ProbeRunner::run_cli(&self.exe, args, &self.env, None, CLI_TIMEOUT)
    }

    /// Spawns staged `deskr.exe` asynchronously with sandbox environment isolation.
    pub(crate) fn spawn(&self, args: &[&str]) -> Result<Child, HarnessError> {
        ProbeRunner::spawn_child(&self.exe, args, &self.env)
    }
}

/// Captured baseline of per-user Windows registry keys touched by `F11`–`F13`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OsRegistrySnapshot {
    pub(crate) desktop: String,
    pub(crate) cursors: String,
    pub(crate) explorer_advanced: String,
}

impl OsRegistrySnapshot {
    /// Captures read-only snapshots of Desktop, Cursors, and Explorer\Advanced HKCU keys.
    pub(crate) fn capture() -> Result<Self, HarnessError> {
        Ok(Self {
            desktop: query_reg_key(r"HKCU\Control Panel\Desktop")?,
            cursors: query_reg_key(r"HKCU\Control Panel\Cursors")?,
            explorer_advanced: query_reg_key(
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            )?,
        })
    }
}

fn query_reg_key(key: &str) -> Result<String, HarnessError> {
    let out = Command::new("reg")
        .args(["query", key])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| HarnessError::Probe(format!("reg query '{key}' failed: {e}")))?;
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(format!("code={code}\n{stdout}"))
}

/// Builds a `PreblurJobSpec` JSON payload for `--worker --job preblur:<manifest>`.
pub(crate) fn build_preblur_manifest_json(wallpaper_path: &Path, out_png_path: &Path) -> String {
    json!({
        "wallpaper_path": wallpaper_path,
        "out_png_path": out_png_path,
        "monitor_bounds_px": { "x": 0, "y": 0, "width": 1920, "height": 1080 },
        "target_rect_px": { "x": 40, "y": 40, "width": 320, "height": 240 },
        "dpi": 96,
        "blur_radius_px": 16,
        "position": "fill",
        "bg_rgb": 0,
        "max_edge_px": 480
    })
    .to_string()
}

/// Builds a `CursorRasterJobSpec` JSON payload for `--worker --job cursor-svg:<manifest>`.
pub(crate) fn build_cursor_svg_manifest_json(svg_path: &Path, out_cur_path: &Path) -> String {
    json!({
        "sizes_px": [32, 48, 64],
        "entries": [{
            "svg_path": svg_path,
            "out_cur_path": out_cur_path,
            "hotspot_norm": [0.125, 0.09375]
        }]
    })
    .to_string()
}

/// Waits for a child process (e.g., `--guard`) to exit within `timeout`.
pub(crate) fn wait_child_exit(
    child: &mut Child,
    timeout: Duration,
    label: &str,
) -> Result<std::process::ExitStatus, HarnessError> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(15)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(HarnessError::Probe(format!(
                    "{label} exceeded {} ms timeout",
                    timeout.as_millis()
                )));
            }
            Err(e) => return Err(HarnessError::Probe(format!("try_wait {label}: {e}"))),
        }
    }
}

/// Counts `.corrupt.` quarantine files beside `target_file`.
pub(crate) fn count_quarantined_files(target_file: &Path) -> Result<usize, HarnessError> {
    let parent = target_file
        .parent()
        .ok_or_else(|| HarnessError::Probe("missing file parent".to_owned()))?;
    let mut count = 0usize;
    for entry in fs::read_dir(parent)
        .map_err(|e| HarnessError::Probe(format!("read_dir failed: {e}")))?
        .flatten()
    {
        if entry.file_name().to_string_lossy().contains(".corrupt.") {
            count += 1;
        }
    }
    Ok(count)
}

/// Spawns `--guard` watching a dummy child, kills the child, and awaits `--guard` exit.
pub(crate) fn run_guard_after_forced_kill(
    session: &SandboxSession,
    timeout: Duration,
) -> Result<std::process::ExitStatus, HarnessError> {
    let mut sleeper = Command::new("cmd")
        .args(["/C", "ping -n 15 127.0.0.1 >nul"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| HarnessError::Probe(format!("spawn sleeper: {e}")))?;
    let pid_str = sleeper.id().to_string();
    let j_str = session.journal.to_string_lossy().into_owned();
    let mut guard_proc = session.spawn(&["--guard", "--pid", &pid_str, "--journal", &j_str])?;
    let _ = sleeper.kill();
    let _ = sleeper.wait();
    wait_child_exit(&mut guard_proc, timeout, "--guard")
}
