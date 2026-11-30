//! Opaque-box process, file, config, named-pipe, and repository probe helpers.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;

use crate::types::HarnessError;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Captured result of running a child CLI command with timeout enforcement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutput {
    /// Process exit code (`None` only if terminated abnormally without status code).
    pub exit_code: Option<i32>,
    /// Captured UTF-8 stdout.
    pub stdout: String,
    /// Captured UTF-8 stderr.
    pub stderr: String,
    /// Wall-clock execution duration in milliseconds.
    pub elapsed_ms: u64,
}

impl CliOutput {
    /// Returns true if process exited cleanly with status code `0`.
    #[must_use]
    pub const fn is_success(&self) -> bool {
        matches!(self.exit_code, Some(0))
    }
}

/// Pure-`std` opaque-box probe helpers for CLI, files, named pipes, and repo artifacts.
pub struct ProbeRunner;

impl ProbeRunner {
    /// Runs `exe` with `args`, `env` overrides, and `timeout`, capturing stdout/stderr.
    pub fn run_cli(
        exe: &Path,
        args: &[&str],
        env: &[(String, Option<String>)],
        cwd: Option<&Path>,
        timeout: Duration,
    ) -> Result<CliOutput, HarnessError> {
        let mut cmd = Command::new(exe);
        cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        apply_env_overrides(&mut cmd, env);

        let start = Instant::now();
        let mut child = cmd.spawn().map_err(|err| {
            HarnessError::Probe(format!("failed to spawn '{}': {err}", exe.display()))
        })?;
        collect_child_output(&mut child, exe, start, timeout)
    }

    /// Spawns a child process with isolated env for lifecycle/watchdog testing.
    pub fn spawn_child(
        exe: &Path,
        args: &[&str],
        env: &[(String, Option<String>)],
    ) -> Result<Child, HarnessError> {
        let mut cmd = Command::new(exe);
        cmd.args(args).stdout(Stdio::null()).stderr(Stdio::null());
        apply_env_overrides(&mut cmd, env);
        cmd.spawn().map_err(|err| {
            HarnessError::Probe(format!("failed to spawn child '{}': {err}", exe.display()))
        })
    }

    /// Reads and deserializes a JSON file, stripping an optional UTF-8 BOM.
    pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, HarnessError> {
        let bytes = fs::read(path).map_err(|err| {
            HarnessError::Probe(format!("failed to read '{}': {err}", path.display()))
        })?;
        let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
        serde_json::from_slice(slice).map_err(|err| {
            HarnessError::Probe(format!("failed to parse JSON '{}': {err}", path.display()))
        })
    }

    /// Parses a TOML string into a generic [`toml::Value`].
    pub fn parse_toml_value(raw: &str) -> Result<toml::Value, HarnessError> {
        toml::from_str(raw)
            .map_err(|err| HarnessError::Probe(format!("failed to parse TOML: {err}")))
    }

    /// Writes `bytes` atomically to `path` via a unique temp sibling + rename.
    pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), HarnessError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|err| {
                HarnessError::Probe(format!("create_dir_all '{}': {err}", parent.display()))
            })?;
        }
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("artifact");
        let tmp = path.with_file_name(format!("{name}.e2e_tmp.{seq}.{nanos}"));
        fs::write(&tmp, bytes).map_err(|err| {
            HarnessError::Probe(format!("failed to write '{}': {err}", tmp.display()))
        })?;
        fs::rename(&tmp, path).map_err(|err| {
            let _ = fs::remove_file(&tmp);
            HarnessError::Probe(format!(
                "failed to rename '{}' -> '{}': {err}",
                tmp.display(),
                path.display()
            ))
        })
    }

    /// Probes whether a Windows named pipe endpoint currently exists.
    #[must_use]
    pub fn probe_pipe_exists(pipe_name: &str) -> bool {
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name)
            .is_ok()
    }

    /// Returns true if `path` is a UTF-8 text document rather than a binary image/archive asset.
    #[must_use]
    pub fn is_utf8_doc_file(path: &Path) -> bool {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return true;
        };
        !matches!(
            ext.to_ascii_lowercase().as_str(),
            "png"
                | "gif"
                | "jpg"
                | "jpeg"
                | "webp"
                | "bmp"
                | "ico"
                | "cur"
                | "ani"
                | "zip"
                | "deskrtheme"
                | "redb"
                | "exe"
                | "msi"
                | "pdb"
        )
    }

    /// Locates the repository root relative to current working dir or `CARGO_MANIFEST_DIR`.
    pub fn repo_root() -> Result<PathBuf, HarnessError> {
        if let Ok(cwd) = std::env::current_dir()
            && let Some(root) = walk_up_to_repo(&cwd)
        {
            return Ok(root);
        }
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(root) = walk_up_to_repo(&manifest_dir) {
            return Ok(root);
        }
        Err(HarnessError::Probe(
            "could not resolve deskr repository root".to_owned(),
        ))
    }
}

fn walk_up_to_repo(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        if dir.join("Cargo.toml").is_file()
            && dir.join("crates").is_dir()
            && dir.join("xtask").is_dir()
        {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

fn apply_env_overrides(cmd: &mut Command, env: &[(String, Option<String>)]) {
    for (k, v) in env {
        match v {
            Some(val) => {
                cmd.env(k, val);
            }
            None => {
                cmd.env_remove(k);
            }
        }
    }
}

fn collect_child_output(
    child: &mut Child,
    exe: &Path,
    start: Instant,
    timeout: Duration,
) -> Result<CliOutput, HarnessError> {
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let (status, stdout, stderr) = thread::scope(|scope| {
        let out_reader = scope.spawn(|| read_pipe(stdout_pipe));
        let err_reader = scope.spawn(|| read_pipe(stderr_pipe));
        let status = wait_with_timeout(child, exe, timeout);
        let stdout = out_reader.join().unwrap_or_default();
        let stderr = err_reader.join().unwrap_or_default();
        (status, stdout, stderr)
    });
    let status = status?;
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(CliOutput {
        exit_code: status.code(),
        stdout,
        stderr,
        elapsed_ms,
    })
}

fn wait_with_timeout(
    child: &mut Child,
    exe: &Path,
    timeout: Duration,
) -> Result<std::process::ExitStatus, HarnessError> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(HarnessError::Probe(format!(
                        "'{}' timed out after {} ms",
                        exe.display(),
                        timeout.as_millis()
                    )));
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(err) => {
                return Err(HarnessError::Probe(format!(
                    "try_wait failed for '{}': {err}",
                    exe.display()
                )));
            }
        }
    }
}

fn read_pipe<R: Read>(pipe: Option<R>) -> String {
    let Some(mut reader) = pipe else {
        return String::new();
    };
    let mut buf = Vec::new();
    let _ = reader.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}
