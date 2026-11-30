//! Dual-mode Phase 0 / Phase 1+ `--host` probe and named-pipe handshake helpers.

use std::fs::{self, File};
use std::path::Path;
use std::process::{Child, Command, ExitStatus};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use deskr_e2e_harness::{HarnessError, PhaseTarget, ProbeRunner, TestContext};

use crate::host_probe_wire::{
    ClientMode, IpcReqEnvelope, IpcReqPayload, IpcRequest, IpcRespPayload, IpcResponse,
    PROTOCOL_VERSION, read_ipc_frame, verify_welcome, write_ipc_frame,
};

const PIPE_CLEAR_TIMEOUT: Duration = Duration::from_secs(1);

static CACHED_SID: OnceLock<Result<String, String>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostProbeMode {
    ExitedImmediate,
    IpcShutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HostProbeOutcome {
    pub(crate) mode: HostProbeMode,
    pub(crate) ready_ms: u128,
}

struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn pid(&self) -> Option<u32> {
        self.0.as_ref().map(Child::id)
    }

    fn try_wait(&mut self) -> Result<Option<ExitStatus>, HarnessError> {
        let Some(child) = self.0.as_mut() else {
            return Ok(None);
        };
        child
            .try_wait()
            .map_err(|e| HarnessError::Probe(format!("try_wait failed: {e}")))
    }

    fn wait_timeout(&mut self, timeout: Duration) -> Result<Option<ExitStatus>, HarnessError> {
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

    fn kill_and_wait(&mut self) {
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

struct PipeClient {
    pipe: File,
    next_id: u64,
}

impl PipeClient {
    fn connect(pipe_name: &str) -> std::io::Result<Self> {
        let pipe = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name)?;
        Ok(Self { pipe, next_id: 1 })
    }

    fn request(&mut self, req: IpcRequest) -> Result<IpcResponse, HarnessError> {
        let req_id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let env = IpcReqEnvelope {
            version: PROTOCOL_VERSION,
            request_id: req_id,
            payload: IpcReqPayload::Request(req),
        };
        write_ipc_frame(&mut self.pipe, &env)?;
        loop {
            let reply = read_ipc_frame(&mut self.pipe)?;
            match reply.payload {
                IpcRespPayload::Response(resp) if reply.request_id == req_id => return Ok(resp),
                IpcRespPayload::Event(_) => continue,
                other => {
                    return Err(HarnessError::Probe(format!(
                        "unexpected IPC payload for req {req_id}: {other:?}"
                    )));
                }
            }
        }
    }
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

/// Runs `exe --host` supporting Phase 0 immediate exit `0` OR Phase 1+ IPC `Hello`+`Ping`+`Shutdown`.
pub(crate) fn run_host_dual_mode(
    exe: &Path,
    env: &[(String, Option<String>)],
    active_phase: PhaseTarget,
    timeout: Duration,
) -> Result<HostProbeOutcome, HarnessError> {
    let pipe_name = user_pipe_name()?;
    wait_for_pipe_clear(&pipe_name)?;
    let start = Instant::now();
    let mut guard = ChildGuard(Some(ProbeRunner::spawn_child(exe, &["--host"], env)?));
    let host_pid = guard.pid();
    let deadline = start + timeout;
    loop {
        if let Some(status) = guard.try_wait()? {
            let ready_ms = start.elapsed().as_millis();
            return classify_immediate_exit(status, active_phase, ready_ms);
        }
        if let Ok(mut pipe) = PipeClient::connect(&pipe_name) {
            handshake_and_ping(&mut pipe, host_pid)?;
            let ready_ms = start.elapsed().as_millis();
            shutdown_and_wait(&mut guard, pipe)?;
            return Ok(HostProbeOutcome {
                mode: HostProbeMode::IpcShutdown,
                ready_ms,
            });
        }
        if Instant::now() >= deadline {
            return Err(HarnessError::Probe(
                "--host timed out before exiting or binding IPC".to_owned(),
            ));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn classify_immediate_exit(
    status: ExitStatus,
    active_phase: PhaseTarget,
    ready_ms: u128,
) -> Result<HostProbeOutcome, HarnessError> {
    if !status.success() {
        return Err(HarnessError::Probe(format!(
            "--host exited non-zero: {status}"
        )));
    }
    if active_phase >= PhaseTarget::Phase1 {
        return Err(HarnessError::Probe(format!(
            "--host exited ({status}) before opening IPC pipe at {active_phase}"
        )));
    }
    Ok(HostProbeOutcome {
        mode: HostProbeMode::ExitedImmediate,
        ready_ms,
    })
}

fn current_user_sid() -> Result<String, HarnessError> {
    let cached = CACHED_SID.get_or_init(|| {
        let out = Command::new("whoami")
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .map_err(|e| format!("failed to run whoami: {e}"))?;
        if !out.status.success() {
            return Err(format!("whoami exited with {:?}", out.status.code()));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        text.trim()
            .rsplit(',')
            .next()
            .map(|s| s.trim().trim_matches('"').to_owned())
            .filter(|s| s.starts_with("S-1-"))
            .ok_or_else(|| format!("unexpected whoami CSV output: {text}"))
    });
    cached.clone().map_err(HarnessError::Probe)
}

fn user_pipe_name() -> Result<String, HarnessError> {
    let sid = current_user_sid()?;
    Ok(format!(r"\\.\pipe\deskr-{sid}-v{PROTOCOL_VERSION}"))
}

fn wait_for_pipe_clear(pipe_name: &str) -> Result<(), HarnessError> {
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

fn handshake_and_ping(pipe: &mut PipeClient, host_pid: Option<u32>) -> Result<(), HarnessError> {
    let welcome = pipe.request(IpcRequest::Hello {
        client_version: PROTOCOL_VERSION,
        min_supported_version: PROTOCOL_VERSION,
        client_mode: ClientMode::Cli,
        pid: std::process::id(),
    })?;
    verify_welcome(welcome, host_pid)?;
    match pipe.request(IpcRequest::Ping)? {
        IpcResponse::Pong => Ok(()),
        IpcResponse::Error { code, message } => Err(HarnessError::Probe(format!(
            "Ping error ({code:?}): {message}"
        ))),
        other => Err(HarnessError::Probe(format!(
            "expected Pong after Hello, got {other:?}"
        ))),
    }
}

fn shutdown_and_wait(guard: &mut ChildGuard, mut pipe: PipeClient) -> Result<(), HarnessError> {
    match pipe.request(IpcRequest::Shutdown)? {
        IpcResponse::Ack => {}
        IpcResponse::Error { code, message } => {
            return Err(HarnessError::Probe(format!(
                "Shutdown error ({code:?}): {message}"
            )));
        }
        other => {
            return Err(HarnessError::Probe(format!(
                "expected Ack on Shutdown, got {other:?}"
            )));
        }
    }
    drop(pipe);
    let status = guard
        .wait_timeout(Duration::from_secs(3))?
        .ok_or_else(|| HarnessError::Probe("--host did not exit after Shutdown".to_owned()))?;
    if !status.success() {
        return Err(HarnessError::Probe(format!(
            "--host Shutdown exited non-zero: {status}"
        )));
    }
    Ok(())
}
