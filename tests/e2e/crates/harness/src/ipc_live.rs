//! Shared per-user named-pipe IPC session and RAII `--host` lifecycle runner.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::ipc_wire::{
    LiveEnvelope, PROTOCOL_VERSION, read_envelope, write_envelope, write_raw_bytes,
};
use crate::probes::ProbeRunner;
use crate::types::{HarnessError, TestContext, TestOutcome};

const PIPE_CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const PIPE_CLEAR_TIMEOUT: Duration = Duration::from_millis(1500);

static CACHED_SID: OnceLock<Result<String, String>> = OnceLock::new();

/// RAII child-process guard ensuring spawned `--host` processes never leak on panic or drop.
pub struct HostChildGuard(pub Option<Child>);

impl HostChildGuard {
    /// OS process ID if still owned.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.0.as_ref().map(Child::id)
    }

    /// Non-blocking exit check.
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>, HarnessError> {
        let Some(child) = self.0.as_mut() else {
            return Ok(None);
        };
        child
            .try_wait()
            .map_err(|e| HarnessError::Probe(format!("try_wait failed: {e}")))
    }

    /// Waits up to `timeout` for child exit.
    pub fn wait_timeout(&mut self, timeout: Duration) -> Result<Option<ExitStatus>, HarnessError> {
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

    /// Terminates and reaps the child process immediately.
    pub fn kill_and_wait(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for HostChildGuard {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

/// Connected named-pipe IPC client speaking `[len: u32 LE][LiveEnvelope]`.
pub struct LivePipeClient {
    pipe: File,
    next_id: u64,
}

impl LivePipeClient {
    /// Opens an existing per-user named pipe endpoint.
    pub fn connect(pipe_name: &str) -> std::io::Result<Self> {
        let pipe = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name)?;
        Ok(Self { pipe, next_id: 1 })
    }

    /// Connects and completes the mandatory `Hello` -> `Welcome` handshake.
    pub fn connect_authenticated(pipe_name: &str) -> Result<(Self, Value), HarnessError> {
        let mut client = Self::connect(pipe_name)
            .map_err(|e| HarnessError::Probe(format!("open pipe {pipe_name}: {e}")))?;
        let hello = json!({
            "Hello": {
                "client_version": PROTOCOL_VERSION,
                "min_supported_version": PROTOCOL_VERSION,
                "client_mode": "Cli",
                "pid": std::process::id(),
            }
        });
        let welcome = client.request_json(hello)?;
        Ok((client, welcome))
    }

    /// Sends an `IpcRequest` JSON value and returns the correlated `IpcResponse` JSON value.
    pub fn request_json(&mut self, req_json: Value) -> Result<Value, HarnessError> {
        let req_id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let env = LiveEnvelope::request(req_id, req_json);
        write_envelope(&mut self.pipe, &env)?;
        loop {
            let reply = read_envelope(&mut self.pipe)?;
            if reply.payload.get("Event").is_some() {
                continue;
            }
            if let Some(resp) = reply.payload.get("Response")
                && reply.request_id == req_id
            {
                return Ok(resp.clone());
            }
            return Err(HarnessError::Probe(format!(
                "unexpected IPC reply for req {req_id}: {}",
                reply.payload
            )));
        }
    }

    /// Writes an arbitrary `LiveEnvelope` (including non-v1 versions) and reads one reply.
    pub fn send_envelope_raw(&mut self, env: &LiveEnvelope) -> Result<LiveEnvelope, HarnessError> {
        write_envelope(&mut self.pipe, env)?;
        read_envelope(&mut self.pipe)
    }

    /// Writes unframed/malformed/oversized raw bytes directly to the pipe.
    pub fn send_raw_bytes(&mut self, raw: &[u8]) -> Result<(), HarnessError> {
        write_raw_bytes(&mut self.pipe, raw)
    }

    /// Attempts to read one framed reply from the pipe.
    pub fn try_read_envelope(&mut self) -> Result<LiveEnvelope, HarnessError> {
        read_envelope(&mut self.pipe)
    }
}

/// Running portable `--host` child process paired with an authenticated IPC pipe client.
pub struct LiveHostSession {
    /// Guarded `--host` child process.
    pub child: HostChildGuard,
    /// Authenticated named-pipe client.
    pub pipe: LivePipeClient,
    /// Portable `<sandbox>/bin/data` directory.
    pub data_dir: PathBuf,
    /// Staged `<sandbox>/bin/deskr.exe` path.
    pub staged_exe: PathBuf,
    /// `Welcome` payload returned by handshake (`server_version`, `host_pid`, `safe_mode`).
    pub welcome: Value,
}

impl LiveHostSession {
    /// Stages `deskr.exe` with `portable.flag`, writes optional `config.toml`, and starts `--host`.
    pub fn launch(
        ctx: &TestContext<'_>,
        config_toml: Option<&[u8]>,
        extra_env: &[(&str, &str)],
    ) -> Result<Self, HarnessError> {
        let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
        ctx.sandbox.enable_portable_flag()?;
        let data_dir = ctx.sandbox.bin_dir().join("data");
        if let Some(cfg) = config_toml {
            ProbeRunner::write_bytes_atomic(&data_dir.join("config.toml"), cfg)?;
        }
        let mut env = ctx.sandbox.child_env_pairs(None);
        for (k, v) in extra_env {
            env.push(((*k).to_owned(), Some((*v).to_owned())));
        }
        Self::spawn_and_connect(&staged_exe, &env, data_dir)
    }

    /// Spawns `--host` against an existing `data_dir` without overwriting staged files.
    pub fn spawn_and_connect(
        staged_exe: &Path,
        env: &[(String, Option<String>)],
        data_dir: PathBuf,
    ) -> Result<Self, HarnessError> {
        let pipe_name = current_user_pipe_name()?;
        wait_for_pipe_clear(&pipe_name)?;
        let child = ProbeRunner::spawn_child(staged_exe, &["--host"], env)?;
        let mut guard = HostChildGuard(Some(child));
        let deadline = Instant::now() + PIPE_CONNECT_TIMEOUT;
        loop {
            if let Ok((mut pipe, welcome)) = LivePipeClient::connect_authenticated(&pipe_name) {
                let pong = pipe.request_json(json!("Ping"))?;
                if pong != json!("Pong") {
                    return Err(HarnessError::Probe(format!("expected Pong, got {pong}")));
                }
                return Ok(Self {
                    child: guard,
                    pipe,
                    data_dir,
                    staged_exe: staged_exe.to_path_buf(),
                    welcome,
                });
            }
            if let Some(status) = guard.try_wait()? {
                return Err(HarnessError::Probe(format!(
                    "--host exited ({status}) before opening {pipe_name}"
                )));
            }
            if Instant::now() >= deadline {
                return Err(HarnessError::Probe(format!(
                    "timed out waiting for --host pipe {pipe_name}"
                )));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Sends `Shutdown`, verifies `Ack`, and waits for clean `--host` process exit.
    pub fn shutdown(mut self) -> Result<ExitStatus, HarnessError> {
        let resp = self.pipe.request_json(json!("Shutdown"))?;
        if resp != json!("Ack") {
            return Err(HarnessError::Probe(format!(
                "expected Ack on Shutdown, got {resp}"
            )));
        }
        drop(self.pipe);
        let status = self
            .child
            .wait_timeout(Duration::from_secs(4))?
            .ok_or_else(|| HarnessError::Probe("--host did not exit after Shutdown".to_owned()))?;
        if let Ok(pipe_name) = current_user_pipe_name() {
            let _ = wait_for_pipe_clear(&pipe_name);
        }
        Ok(status)
    }

    /// Shuts down cleanly and relaunches `--host` against the same persisted `data_dir`.
    pub fn restart(self, ctx: &TestContext<'_>) -> Result<Self, HarnessError> {
        let staged_exe = self.staged_exe.clone();
        let data_dir = self.data_dir.clone();
        let status = self.shutdown()?;
        if !status.success() {
            return Err(HarnessError::Probe(format!(
                "--host exited non-zero on restart shutdown: {status}"
            )));
        }
        let env = ctx.sandbox.child_env_pairs(None);
        Self::spawn_and_connect(&staged_exe, &env, data_dir)
    }

    /// Helper converting an unexpected `IpcResponse::Error` into `TestOutcome::Failed`.
    pub fn expect_not_error(resp: &Value, op: &str) -> Result<(), TestOutcome> {
        if let Some(err) = resp.get("Error") {
            return Err(TestOutcome::Failed {
                reason: format!("{op} returned IPC Error: {err}"),
            });
        }
        Ok(())
    }
}

/// Resolves the current Windows user SID via `whoami /user /fo csv /nh`.
pub fn current_user_sid() -> Result<String, HarnessError> {
    let cached = CACHED_SID.get_or_init(|| {
        let out = Command::new("whoami")
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .map_err(|e| format!("failed to run whoami: {e}"))?;
        if !out.status.success() {
            return Err(format!("whoami exited with {:?}", out.status.code()));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let sid = text
            .trim()
            .rsplit(',')
            .next()
            .map(|s| s.trim().trim_matches('"').to_owned())
            .filter(|s| s.starts_with("S-1-"))
            .ok_or_else(|| format!("unexpected whoami CSV output: {text}"))?;
        Ok(sid)
    });
    cached.clone().map_err(HarnessError::Probe)
}

/// Returns the versioned per-user named pipe path `\\.\pipe\deskr-<sid>-v1`.
pub fn current_user_pipe_name() -> Result<String, HarnessError> {
    let sid = current_user_sid()?;
    Ok(format!(r"\\.\pipe\deskr-{sid}-v{PROTOCOL_VERSION}"))
}

/// Waits briefly for any closing prior per-user pipe instance to clear.
pub fn wait_for_pipe_clear(pipe_name: &str) -> Result<(), HarnessError> {
    let deadline = Instant::now() + PIPE_CLEAR_TIMEOUT;
    while ProbeRunner::probe_pipe_exists(pipe_name) {
        if Instant::now() >= deadline {
            return Err(HarnessError::Probe(format!(
                "pre-existing IPC pipe {pipe_name} still active before spawning --host"
            )));
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}
