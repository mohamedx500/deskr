//! Shared opaque-box sandbox, spike discovery, RAII profile cleanup, and assertion helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use deskr_e2e_harness::{HarnessError, PhaseTarget, ProbeRunner, TestContext, TestOutcome};
use serde_json::Value;

/// Generous CLI timeout covering idle PDH/DComp spike measurements.
pub(crate) const CLI_TIMEOUT: Duration = Duration::from_secs(20);

/// Locates a sibling functional spike binary (`s1_spike` / `s3_spike`) relative to `deskr.exe`.
pub(crate) fn find_spike_exe(deskr_exe: &Path, name: &str) -> Option<PathBuf> {
    let bin_name = spike_bin_name(name);
    let profile_dir = deskr_exe.parent()?;
    let same_profile = profile_dir.join("examples").join(&bin_name);
    if same_profile.is_file() {
        return Some(same_profile);
    }
    let target_root = profile_dir.parent()?;
    for profile in ["release", "debug"] {
        let candidate = target_root.join(profile).join("examples").join(&bin_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Locates a performance-budget spike binary (`ADR-0003`), preferring `release\examples`
/// and never falling back to a `debug` spike when evaluating a `release` `deskr.exe`.
pub(crate) fn find_perf_spike_exe(deskr_exe: &Path, name: &str) -> Option<PathBuf> {
    let bin_name = spike_bin_name(name);
    let profile_dir = deskr_exe.parent()?;
    let is_release = profile_dir
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("release"));
    if is_release {
        let rel = profile_dir.join("examples").join(&bin_name);
        return rel.is_file().then_some(rel);
    }
    if let Some(target_root) = profile_dir.parent() {
        let rel = target_root.join("release").join("examples").join(&bin_name);
        if rel.is_file() {
            return Some(rel);
        }
    }
    let same = profile_dir.join("examples").join(&bin_name);
    same.is_file().then_some(same)
}

fn spike_bin_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// Returns `SkippedCapability` ONLY at `Phase0`; at `Phase1+`, missing spike is `Failed`.
pub(crate) fn skip_missing_spike(ctx: &TestContext<'_>, spike_name: &str) -> TestOutcome {
    if ctx.target.active_phase() == PhaseTarget::Phase0 {
        TestOutcome::SkippedCapability {
            required_phase: PhaseTarget::Phase0,
            reason: format!("{spike_name} example binary not found alongside deskr.exe"),
        }
    } else {
        TestOutcome::Failed {
            reason: format!(
                "{spike_name} example binary required at {} but not found alongside deskr.exe",
                ctx.target.active_phase()
            ),
        }
    }
}

pub(crate) use crate::scrub::SandboxProfileCleanup;
#[cfg(test)]
pub(crate) use crate::scrub::{scrub_windows_attrib_rd, scrub_windows_dir};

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

/// Returns `true` when failure output indicates a headless CI session lacking `WinSta0\Default`.
pub(crate) fn is_headless_desktop_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("opendesktop")
        || lower.contains("winsta0")
        || lower.contains("access is denied")
        || lower.contains("default desktop")
}

/// Stages `deskr.exe`, enables `portable.flag`, and writes a fixture under `bin/data/<dest>`.
pub(crate) fn stage_portable_fixture(
    ctx: &TestContext<'_>,
    fixture_rel: &str,
    dest_name: &str,
) -> Result<(PathBuf, PathBuf), HarnessError> {
    let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
    ctx.sandbox.enable_portable_flag()?;
    let dest_path = ctx.sandbox.bin_dir().join("data").join(dest_name);
    let bytes = ctx.fixtures.read_bytes(fixture_rel)?;
    ProbeRunner::write_bytes_atomic(&dest_path, &bytes)?;
    Ok((staged_exe, dest_path))
}

/// Returns a minimal valid `config.toml` conforming to `deskr_core::config::Config`.
pub(crate) fn default_valid_config_toml() -> &'static [u8] {
    br#"schema_version = 1

[general]
locale = "en"
hide_desktop_icons = false

[boxes]
inbox_box_name = "Inbox"
route_public_desktop = true

[performance]
persistence_debounce_secs = 10
"#
}

/// Writes a non-mutating sandbox journal with `modified_by_deskr = false`.
#[allow(dead_code)]
pub(crate) fn safe_non_mutating_journal(host_pid: u32) -> Vec<u8> {
    format!(
        r#"{{"schema_version":1,"session_id":5100,"host_pid":{host_pid},"started_at_epoch_secs":1732400300,"clean_exit":false,"desktop_icons":{{"original_registry_hide_icons":0,"original_f_hide_icons":false,"original_defview_visible":false,"original_listview_visible":false,"mechanism":"None","modified_by_deskr":false}}}}"#
    )
    .into_bytes()
}

/// Parses a `key=val` floating-point token from whitespace-delimited spike output.
pub(crate) fn parse_kv_f64(line: &str, key: &str) -> Result<f64, HarnessError> {
    let raw = parse_kv_raw(line, key)?;
    let val = raw
        .parse::<f64>()
        .map_err(|err| HarnessError::Probe(format!("invalid float for '{key}' ({raw}): {err}")))?;
    if !val.is_finite() {
        return Err(HarnessError::Probe(format!(
            "non-finite float for '{key}': {raw}"
        )));
    }
    Ok(val)
}

/// Parses a `key=val` unsigned integer token from whitespace-delimited spike output.
pub(crate) fn parse_kv_u32(line: &str, key: &str) -> Result<u32, HarnessError> {
    let raw = parse_kv_raw(line, key)?;
    raw.parse::<u32>()
        .map_err(|err| HarnessError::Probe(format!("invalid u32 for '{key}' ({raw}): {err}")))
}

fn parse_kv_raw<'a>(line: &'a str, key: &str) -> Result<&'a str, HarnessError> {
    line.split_whitespace()
        .find_map(|part| part.strip_prefix(key))
        .ok_or_else(|| HarnessError::Probe(format!("missing '{key}' in output: {line}")))
}

/// Recursively collects regular file paths under `dir`.
pub(crate) fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), HarnessError> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)
        .map_err(|err| HarnessError::Probe(format!("read_dir '{}': {err}", dir.display())))?
    {
        let path = entry
            .map_err(|err| HarnessError::Probe(format!("dir entry: {err}")))?
            .path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() && ProbeRunner::is_utf8_doc_file(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// Reads and validates a JSON value from `path` cleanly.
pub(crate) fn read_json_value(path: &Path) -> Result<Value, HarnessError> {
    ProbeRunner::read_json::<Value>(path)
}

/// Returns the file's `modified` timestamp if available.
pub(crate) fn modified_stamp(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

/// Increments `writes` when `path` has a new non-`None` modification timestamp.
pub(crate) fn record_mtime_change(
    path: &Path,
    last_mtime: &mut Option<SystemTime>,
    writes: &mut u32,
) {
    let cur = modified_stamp(path);
    if cur != *last_mtime && cur.is_some() {
        *writes = writes.saturating_add(1);
        *last_mtime = cur;
    }
}

/// Verifies `deskr.redb`, `deskr.redb.bak`, and zero leftover `.tmp.` files in `data_dir`.
pub(crate) fn verify_store_and_bak(
    data_dir: &Path,
    detail: &str,
) -> Result<TestOutcome, HarnessError> {
    if !data_dir.join("deskr.redb").is_file() || !data_dir.join("deskr.redb.bak").is_file() {
        return Ok(TestOutcome::Failed {
            reason: "deskr.redb or deskr.redb.bak missing after Shutdown".to_owned(),
        });
    }
    let has_tmp = fs::read_dir(data_dir)
        .map_err(|e| HarnessError::Probe(format!("read data_dir: {e}")))?
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
    if has_tmp {
        return Ok(TestOutcome::Failed {
            reason: "leftover .tmp file detected in portable data_dir".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: detail.to_owned(),
    })
}

/// Returns `true` when `path` is missing or contains only draining `DELETE_PENDING` entries.
#[cfg(test)]
pub(crate) fn is_draining_delete_pending(path: &Path) -> bool {
    let is_gone = |e: &std::io::Error| {
        matches!(
            e.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
        )
    };
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(err) => return is_gone(&err),
    };
    let mut entry_count = 0usize;
    for entry in entries.flatten() {
        entry_count += 1;
        let child = entry.path();
        match fs::metadata(&child) {
            Ok(meta) if meta.is_dir() && !is_draining_delete_pending(&child) => return false,
            Ok(meta) if !meta.is_dir() => return false,
            Ok(_) => {}
            Err(err) if is_gone(&err) => {}
            Err(_) => return false,
        }
    }
    if entry_count == 0 {
        let probe = path.join(".drain_probe");
        return match fs::File::create(&probe) {
            Ok(file) => {
                drop(file);
                let _ = fs::remove_file(&probe);
                false
            }
            Err(err) => is_gone(&err),
        };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_e2e_harness::{DeskrTarget, FixtureStore, SandboxEnv};

    #[test]
    fn kv_parsers_and_headless_detection_work() {
        let line = "S3_ICON_RESULT async_p95_ms=1.250 wakeups=3";
        assert_eq!(parse_kv_f64(line, "async_p95_ms=").expect("f64"), 1.25);
        assert_eq!(parse_kv_u32(line, "wakeups=").expect("u32"), 3);
        assert!(parse_kv_f64("async_p95_ms=NaN", "async_p95_ms=").is_err());
        assert!(parse_kv_u32(line, "missing=").is_err());
        assert!(is_headless_desktop_error("OpenDesktopW(Default) failed"));
        assert!(!is_headless_desktop_error("unrelated error"));
    }

    #[test]
    fn safe_non_mutating_journal_has_modified_false() {
        let bytes = safe_non_mutating_journal(1234);
        let val: Value = serde_json::from_slice(&bytes).expect("valid json");
        assert_eq!(val["host_pid"], 1234);
        assert_eq!(val["desktop_icons"]["modified_by_deskr"], false);
        assert_eq!(val["desktop_icons"]["mechanism"], "None");
    }

    #[test]
    fn perf_spike_finder_never_mixes_debug_into_release() {
        let tmp = SandboxEnv::new("perf-spike-finder").expect("sandbox");
        let (dbg_dir, rel_dir) = (tmp.root().join("debug"), tmp.root().join("release"));
        fs::create_dir_all(dbg_dir.join("examples")).expect("mkdir debug");
        fs::create_dir_all(&rel_dir).expect("mkdir release");
        let (rel_exe, dbg_exe) = (rel_dir.join("deskr.exe"), dbg_dir.join("deskr.exe"));
        fs::write(&rel_exe, b"").expect("rel exe");
        fs::write(&dbg_exe, b"").expect("dbg exe");
        let dbg_spike = dbg_dir.join("examples").join("s3_spike.exe");
        fs::write(&dbg_spike, b"").expect("dbg spike");
        assert_eq!(find_perf_spike_exe(&rel_exe, "s3_spike"), None);
        assert_eq!(find_perf_spike_exe(&dbg_exe, "s3_spike"), Some(dbg_spike));
        fs::create_dir_all(rel_dir.join("examples")).expect("mkdir rel examples");
        let rel_spike = rel_dir.join("examples").join("s3_spike.exe");
        fs::write(&rel_spike, b"").expect("rel spike");
        assert_eq!(
            find_perf_spike_exe(&dbg_exe, "s3_spike"),
            Some(rel_spike.clone())
        );
        assert_eq!(find_perf_spike_exe(&rel_exe, "s3_spike"), Some(rel_spike));
    }

    #[test]
    fn skip_missing_spike_only_skips_at_phase0() {
        let sandbox = SandboxEnv::new("skip-phase-gate").expect("sandbox");
        let fixtures = FixtureStore::discover().expect("fixtures");
        let run_skip = |phase| {
            let target = DeskrTarget::for_testing(None, phase, true);
            let ctx = TestContext {
                target: &target,
                sandbox: &sandbox,
                fixtures: &fixtures,
                dry_run: true,
            };
            skip_missing_spike(&ctx, "s3_spike")
        };
        assert!(matches!(
            run_skip(PhaseTarget::Phase0),
            TestOutcome::SkippedCapability { .. }
        ));
        assert!(matches!(
            run_skip(PhaseTarget::Phase1),
            TestOutcome::Failed { .. }
        ));
    }
}
