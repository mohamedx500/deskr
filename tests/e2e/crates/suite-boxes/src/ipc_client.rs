//! Opaque-box per-user named-pipe IPC client and resident `--host` lifecycle guard.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use deskr_e2e_harness::{HarnessError, ProbeRunner, TestContext, TestOutcome};

use crate::helpers::sandbox_temp_env;
use crate::ipc_frame::{read_ipc_frame, write_ipc_frame};
use crate::ipc_types::{
    ClientMode, IpcEnvelope, IpcPayload, IpcRequest, IpcResponse, PROTOCOL_VERSION,
};

const PIPE_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const PIPE_CLEAR_TIMEOUT: Duration = Duration::from_secs(1);

static CACHED_SID: OnceLock<Result<String, String>> = OnceLock::new();

/// RAII child-process guard ensuring resident `--host` processes never leak on panic or drop.
pub(crate) struct ChildGuard(pub Option<Child>);

impl ChildGuard {
    pub(crate) fn pid(&self) -> Option<u32> {
        self.0.as_ref().map(Child::id)
    }

    pub(crate) fn try_wait(&mut self) -> Result<Option<ExitStatus>, HarnessError> {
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
    ) -> Result<Option<ExitStatus>, HarnessError> {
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

/// Live named-pipe client connected to `--host` at `\\.\pipe\deskr-<sid>-v1`.
pub(crate) struct PipeClient {
    pipe: File,
    next_id: u64,
}

impl PipeClient {
    pub(crate) fn connect(pipe_name: &str) -> std::io::Result<Self> {
        let pipe = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name)?;
        Ok(Self { pipe, next_id: 1 })
    }

    pub(crate) fn request(&mut self, req: IpcRequest) -> Result<IpcResponse, HarnessError> {
        let req_id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let env = IpcEnvelope {
            version: PROTOCOL_VERSION,
            request_id: req_id,
            payload: IpcPayload::Request(req),
        };
        write_ipc_frame(&mut self.pipe, &env)?;
        loop {
            let reply = read_ipc_frame(&mut self.pipe)?;
            match reply.payload {
                IpcPayload::Response(resp) if reply.request_id == req_id => return Ok(resp),
                IpcPayload::Event(_) => continue,
                other => {
                    return Err(HarnessError::Probe(format!(
                        "unexpected IPC payload for req {req_id}: {other:?}"
                    )));
                }
            }
        }
    }

    pub(crate) fn request_ack(
        &mut self,
        req: IpcRequest,
        op: &str,
    ) -> Result<Option<TestOutcome>, HarnessError> {
        let resp = self.request(req)?;
        if matches!(resp, IpcResponse::Ack) {
            Ok(None)
        } else {
            Ok(Some(TestOutcome::Failed {
                reason: format!("{op} expected Ack, got {resp:?}"),
            }))
        }
    }

    pub(crate) fn list_boxes(
        &mut self,
        context: &str,
    ) -> Result<Result<Vec<crate::ipc_types::BoxSummary>, TestOutcome>, HarnessError> {
        match self.request(IpcRequest::ListBoxes)? {
            IpcResponse::Boxes(boxes) => Ok(Ok(boxes)),
            other => Ok(Err(TestOutcome::Failed {
                reason: format!("ListBoxes {context} failed: {other:?}"),
            })),
        }
    }
}

/// Running portable `--host` child process paired with an authenticated IPC pipe session.
pub(crate) struct HostSession {
    pub(crate) child: ChildGuard,
    pub(crate) pipe: PipeClient,
    pub(crate) data_dir: PathBuf,
    pub(crate) staged_exe: PathBuf,
}

impl HostSession {
    /// Sends `IpcRequest::Shutdown`, expects `Ack`, and waits for clean `--host` exit.
    pub(crate) fn shutdown(mut self) -> Result<ExitStatus, HarnessError> {
        let resp = self.pipe.request(IpcRequest::Shutdown)?;
        if !matches!(resp, IpcResponse::Ack) {
            return Err(HarnessError::Probe(format!(
                "expected Ack on Shutdown, got {resp:?}"
            )));
        }
        drop(self.pipe);
        self.child
            .wait_timeout(Duration::from_secs(3))?
            .ok_or_else(|| HarnessError::Probe("--host did not exit after Shutdown".to_owned()))
    }

    /// Shuts down `--host`, verifies `deskr.redb` exists, and restarts `--host` on the same store.
    pub(crate) fn restart_persisted(
        self,
        ctx: &TestContext<'_>,
    ) -> Result<HostLaunch, HarnessError> {
        let staged_exe = self.staged_exe.clone();
        let data_dir = self.data_dir.clone();
        self.shutdown()?;
        if !data_dir.join("deskr.redb").is_file() {
            return Ok(HostLaunch::Failed(TestOutcome::Failed {
                reason: "deskr.redb missing after Shutdown".to_owned(),
            }));
        }
        let env = sandbox_temp_env(ctx, None);
        connect_spawned_host(&staged_exe, &env, data_dir)
    }
}

/// Result of attempting to launch `--host` and open `\\.\pipe\deskr-<sid>-v1`.
pub(crate) enum HostLaunch {
    Ready(HostSession),
    Failed(TestOutcome),
}

/// Resolves the current Windows user SID via `whoami /user /fo csv /nh`.
pub(crate) fn current_user_sid() -> Result<String, HarnessError> {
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
pub(crate) fn user_pipe_name() -> Result<String, HarnessError> {
    let sid = current_user_sid()?;
    Ok(format!(r"\\.\pipe\deskr-{sid}-v{PROTOCOL_VERSION}"))
}

/// Stages `config.toml` (when provided) and launches portable `--host`, waiting for IPC.
pub(crate) fn launch_host_session(
    ctx: &TestContext<'_>,
    config_toml: Option<&[u8]>,
    extra_env: &[(&str, &str)],
) -> Result<HostLaunch, HarnessError> {
    let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
    ctx.sandbox.enable_portable_flag()?;
    let data_dir = ctx.sandbox.bin_dir().join("data");
    if let Some(cfg) = config_toml {
        ProbeRunner::write_bytes_atomic(&data_dir.join("config.toml"), cfg)?;
    }
    let mut env = sandbox_temp_env(ctx, None);
    for (k, v) in extra_env {
        env.push(((*k).to_owned(), Some((*v).to_owned())));
    }
    connect_spawned_host(&staged_exe, &env, data_dir)
}

/// Waits up to 1 second for any closing prior per-user pipe instance to clear.
pub(crate) fn wait_for_pipe_clear(pipe_name: &str) -> Result<(), HarnessError> {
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

/// Connects to an already-staged portable `--host` without overwriting staged state.
pub(crate) fn connect_spawned_host(
    staged_exe: &Path,
    env: &[(String, Option<String>)],
    data_dir: PathBuf,
) -> Result<HostLaunch, HarnessError> {
    let pipe_name = user_pipe_name()?;
    wait_for_pipe_clear(&pipe_name)?;
    let child = ProbeRunner::spawn_child(staged_exe, &["--host"], env)?;
    let mut guard = ChildGuard(Some(child));
    let deadline = Instant::now() + PIPE_CONNECT_TIMEOUT;
    loop {
        if let Ok(pipe) = PipeClient::connect(&pipe_name) {
            return complete_handshake(guard, pipe, data_dir, staged_exe.to_path_buf());
        }
        if let Some(status) = guard.try_wait()? {
            return Ok(HostLaunch::Failed(TestOutcome::Failed {
                reason: format!("--host exited ({status}) without opening IPC pipe {pipe_name}"),
            }));
        }
        if Instant::now() >= deadline {
            return Ok(HostLaunch::Failed(TestOutcome::Failed {
                reason: format!("timed out waiting for --host IPC pipe {pipe_name}"),
            }));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Launches `--host`, verifies `Hello`+`Ping`, runs `on_ready`, shuts down, or fails honestly.
#[allow(dead_code)]
pub(crate) fn probe_host_and_surface_gap(
    ctx: &TestContext<'_>,
    config_toml: Option<&[u8]>,
    extra_env: &[(&str, &str)],
    on_ready: impl FnOnce(&mut HostSession) -> Result<(), HarnessError>,
    missing_surface_reason: &str,
) -> Result<TestOutcome, HarnessError> {
    let mut session = match launch_host_session(ctx, config_toml, extra_env)? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    on_ready(&mut session)?;
    let status = session.shutdown()?;
    if !status.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--host Shutdown exited with {status}"),
        });
    }
    Ok(TestOutcome::Failed {
        reason: missing_surface_reason.to_owned(),
    })
}

fn complete_handshake(
    guard: ChildGuard,
    mut pipe: PipeClient,
    data_dir: PathBuf,
    staged_exe: PathBuf,
) -> Result<HostLaunch, HarnessError> {
    let host_pid = guard.pid();
    let hello = IpcRequest::Hello {
        client_version: PROTOCOL_VERSION,
        min_supported_version: PROTOCOL_VERSION,
        client_mode: ClientMode::Cli,
        pid: std::process::id(),
    };
    let welcome = pipe.request(hello)?;
    if !matches!(
        welcome,
        IpcResponse::Welcome {
            server_version: 1,
            host_pid: actual_pid,
            ..
        } if Some(actual_pid) == host_pid
    ) {
        return Ok(HostLaunch::Failed(TestOutcome::Failed {
            reason: format!(
                "unexpected Hello response or host_pid mismatch (expected {host_pid:?}): {welcome:?}"
            ),
        }));
    }
    let pong = pipe.request(IpcRequest::Ping)?;
    if !matches!(pong, IpcResponse::Pong) {
        return Ok(HostLaunch::Failed(TestOutcome::Failed {
            reason: format!("expected Pong after Hello, got {pong:?}"),
        }));
    }
    Ok(HostLaunch::Ready(HostSession {
        child: guard,
        pipe,
        data_dir,
        staged_exe,
    }))
}
