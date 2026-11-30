//! Shared sandbox staging, sleeper guards, compliance, WCAG, and RTL helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use deskr_e2e_harness::{
    CliOutput, HarnessError, PhaseTarget, ProbeRunner, TestContext, TestOutcome,
};

/// Standard timeout for short-lived CLI invocations inside `SandboxEnv`.
pub(crate) const CLI_TIMEOUT: Duration = Duration::from_secs(15);

/// Generous timeout for `xtask` invocations inside `SandboxEnv`.
pub(crate) const TOOL_TIMEOUT: Duration = Duration::from_secs(30);

/// RAII child-process guard ensuring spawned processes never leak on drop or panic.
pub(crate) struct ChildGuard(pub(crate) Option<Child>);

impl ChildGuard {
    pub(crate) fn pid(&self) -> Option<u32> {
        self.0.as_ref().map(Child::id)
    }

    pub(crate) fn try_wait(&mut self) -> Result<Option<std::process::ExitStatus>, HarnessError> {
        let Some(child) = self.0.as_mut() else {
            return Ok(None);
        };
        child
            .try_wait()
            .map_err(|e| HarnessError::Probe(format!("try_wait failed: {e}")))
    }

    pub(crate) fn wait_timeout(
        &mut self,
        timeout: Duration,
    ) -> Result<Option<std::process::ExitStatus>, HarnessError> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.try_wait()? {
                self.0 = None;
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub(crate) fn kill_and_wait(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

/// Validates fixture dependencies, handles `--dry-run`, and enforces `min_phase`.
pub(crate) fn check_gate(
    ctx: &TestContext<'_>,
    deps: &[&str],
    min_phase: PhaseTarget,
    reason: &str,
) -> Result<Option<TestOutcome>, HarnessError> {
    for rel in deps {
        ctx.fixtures.validate_fixture(rel)?;
    }
    if ctx.dry_run {
        return Ok(Some(TestOutcome::Passed {
            detail: format!("dry-run validated {} fixture(s)", deps.len()),
        }));
    }
    Ok(ctx.target.gate_or_ok(min_phase, reason))
}

/// Builds an isolated child environment with `TEMP` and `TMP` redirected into `SandboxEnv`.
pub(crate) fn sandbox_temp_env(
    ctx: &TestContext<'_>,
    journal_override: Option<&Path>,
) -> Vec<(String, Option<String>)> {
    let mut env = ctx.sandbox.child_env_pairs(journal_override);
    let tmp = ctx.sandbox.root().join("tmp");
    let _ = fs::create_dir_all(&tmp);
    let tmp_str = tmp.to_string_lossy().into_owned();
    env.push(("TEMP".to_owned(), Some(tmp_str.clone())));
    env.push(("TMP".to_owned(), Some(tmp_str)));
    env
}

/// Stages `deskr.exe` beside `portable.flag` inside `SandboxEnv`.
pub(crate) fn stage_portable_exe(ctx: &TestContext<'_>) -> Result<PathBuf, HarnessError> {
    let exe = ctx.target.exe_path()?;
    let staged = ctx.sandbox.stage_binary(exe)?;
    ctx.sandbox.enable_portable_flag()?;
    Ok(staged)
}

/// Copies fixture `rel` to `<sandbox>/bin/data/<dest_rel>`.
pub(crate) fn stage_fixture_to_data(
    ctx: &TestContext<'_>,
    rel: &str,
    dest_rel: &str,
) -> Result<PathBuf, HarnessError> {
    let dest = ctx.sandbox.bin_dir().join("data").join(dest_rel);
    let bytes = ctx.fixtures.read_bytes(rel)?;
    ProbeRunner::write_bytes_atomic(&dest, &bytes)?;
    Ok(dest)
}

/// Spawns a single-process sleeper (`ping -n 15 127.0.0.1` on Windows, `sleep 15` elsewhere)
/// with no `cmd /C` shell wrapper so `TerminateProcess` leaves zero orphan processes.
pub(crate) fn spawn_sleeper_child() -> Result<ChildGuard, HarnessError> {
    let child = if cfg!(windows) {
        Command::new("ping")
            .args(["-n", "15", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else {
        Command::new("sleep")
            .arg("15")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    }
    .map_err(|e| HarnessError::Probe(format!("failed to spawn sleeper: {e}")))?;
    Ok(ChildGuard(Some(child)))
}

/// Executes `cargo xtask <args>` (or cached `xtask.exe`) inside `SandboxEnv`.
pub(crate) fn run_xtask(
    ctx: &TestContext<'_>,
    repo_root: &Path,
    args: &[&str],
) -> Result<CliOutput, HarnessError> {
    if let Some(xtask_bin) = locate_xtask_exe(ctx) {
        return ProbeRunner::run_cli(&xtask_bin, args, &[], Some(repo_root), TOOL_TIMEOUT);
    }
    let mut full_args = vec!["xtask"];
    full_args.extend_from_slice(args);
    let cargo_bin = std::env::var_os("CARGO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("cargo"));
    let isolated_target = ctx.sandbox.root().join("xtask-target");
    let env = [(
        "CARGO_TARGET_DIR".to_owned(),
        Some(isolated_target.to_string_lossy().into_owned()),
    )];
    ProbeRunner::run_cli(&cargo_bin, &full_args, &env, Some(repo_root), TOOL_TIMEOUT)
}

fn locate_xtask_exe(ctx: &TestContext<'_>) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) { "xtask.exe" } else { "xtask" };
    if let Ok(deskr) = ctx.target.exe_path()
        && let Some(dir) = deskr.parent()
    {
        for candidate in [
            dir.join(exe_name),
            dir.parent()
                .map_or_else(PathBuf::new, |p| p.join("debug").join(exe_name)),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let cached = PathBuf::from(profile)
            .join(".cache")
            .join("deskr-target")
            .join("debug")
            .join(exe_name);
        if cached.is_file() {
            return Some(cached);
        }
    }
    None
}

/// Recursively collects UTF-8 text/code file paths under `dir` (skipping binary media).
pub(crate) fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), HarnessError> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)
        .map_err(|e| HarnessError::Probe(format!("read_dir '{}': {e}", dir.display())))?
    {
        let path = entry
            .map_err(|e| HarnessError::Probe(format!("dir entry: {e}")))?
            .path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() && ProbeRunner::is_utf8_doc_file(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// Builds a valid minimal 24-bit uncompressed `.bmp` image in memory.
pub(crate) fn build_bmp_24(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let row_bytes = width.saturating_mul(3);
    let stride = row_bytes.div_ceil(4).saturating_mul(4);
    let img_size = stride.saturating_mul(height);
    let file_size = 54u32.saturating_add(img_size);
    let mut out = Vec::with_capacity(file_size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&img_size.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    let pad = (stride - row_bytes) as usize;
    for _ in 0..height {
        for _ in 0..width {
            out.extend_from_slice(&[rgb[2], rgb[1], rgb[0]]);
        }
        out.resize(out.len() + pad, 0);
    }
    out
}

/// Returns `true` for emoji or variation-selector codepoints banned by the specification.
pub(crate) const fn is_emoji_codepoint(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1F000..=0x1FAFF
            | 0x203C
            | 0x2049
            | 0x231A..=0x231B
            | 0x2600..=0x27BF
            | 0x2B50
            | 0x2B55
            | 0xFE0E..=0xFE0F
    )
}

/// Computes WCAG 2.1 contrast ratio between two sRGB triplets.
pub(crate) fn wcag_contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn relative_luminance(rgb: [u8; 3]) -> f64 {
    0.2126 * channel_lum(rgb[0]) + 0.7152 * channel_lum(rgb[1]) + 0.0722 * channel_lum(rgb[2])
}

fn channel_lum(c: u8) -> f64 {
    let srgb = f64::from(c) / 255.0;
    if srgb <= 0.04045 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}
