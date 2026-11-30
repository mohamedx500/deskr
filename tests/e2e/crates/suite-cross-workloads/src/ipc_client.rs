//! Opaque-box per-user named-pipe IPC client, `--host` session guard, and zip builder.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use deskr_e2e_harness::{HarnessError, PhaseTarget, ProbeRunner, TestContext, TestOutcome};

use crate::helpers::{ChildGuard, sandbox_temp_env, stage_portable_exe};
use crate::ipc_frame::{read_ipc_frame, write_ipc_frame};
use crate::ipc_types::{
    ClientMode, IpcEnvelope, IpcPayload, IpcRequest, IpcResponse, PROTOCOL_VERSION,
};

const PIPE_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const PIPE_CLEAR_TIMEOUT: Duration = Duration::from_secs(1);
static CACHED_SID: OnceLock<Result<String, String>> = OnceLock::new();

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
}

/// Active portable `--host` child process paired with an authenticated IPC pipe session.
pub(crate) struct HostSession {
    pub(crate) child: ChildGuard,
    pub(crate) pipe: PipeClient,
    pub(crate) data_dir: PathBuf,
}

impl HostSession {
    pub(crate) fn shutdown(mut self) -> Result<std::process::ExitStatus, HarnessError> {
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
}

/// Result of launching portable `--host` and negotiating `Hello` + `Ping`.
pub(crate) enum HostLaunch {
    Ready(HostSession),
    Failed(TestOutcome),
}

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
        text.trim()
            .rsplit(',')
            .next()
            .map(|s| s.trim().trim_matches('"').to_owned())
            .filter(|s| s.starts_with("S-1-"))
            .ok_or_else(|| format!("unexpected whoami CSV output: {text}"))
    });
    cached.clone().map_err(HarnessError::Probe)
}

pub(crate) fn user_pipe_name() -> Result<String, HarnessError> {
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

/// Stages `config.toml` (when provided) and launches portable `--host`, waiting for IPC.
pub(crate) fn launch_host_session(
    ctx: &TestContext<'_>,
    config_toml: Option<&[u8]>,
) -> Result<HostLaunch, HarnessError> {
    let staged_exe = stage_portable_exe(ctx)?;
    let data_dir = ctx.sandbox.bin_dir().join("data");
    if let Some(cfg) = config_toml {
        ProbeRunner::write_bytes_atomic(&data_dir.join("config.toml"), cfg)?;
    }
    let env = sandbox_temp_env(ctx, None);
    let pipe_name = user_pipe_name()?;
    wait_for_pipe_clear(&pipe_name)?;
    let child = ProbeRunner::spawn_child(&staged_exe, &["--host"], &env)?;
    let mut guard = ChildGuard(Some(child));
    let deadline = Instant::now() + PIPE_CONNECT_TIMEOUT;
    loop {
        if let Ok(pipe) = PipeClient::connect(&pipe_name) {
            return complete_handshake(guard, pipe, data_dir);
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

/// Probes `--host` in Phase 0 (immediate exit `0`) OR Phase 1+ (IPC `Hello`+`Ping`+`Shutdown`).
pub(crate) fn run_host_p0_or_p1_clean(
    staged_exe: &Path,
    env: &[(String, Option<String>)],
    active_phase: PhaseTarget,
) -> Result<(), HarnessError> {
    let pipe_name = user_pipe_name()?;
    wait_for_pipe_clear(&pipe_name)?;
    let mut guard = ChildGuard(Some(ProbeRunner::spawn_child(
        staged_exe,
        &["--host"],
        env,
    )?));
    let host_pid = guard.pid();
    let deadline = Instant::now() + PIPE_CONNECT_TIMEOUT;
    loop {
        if let Some(status) = guard.try_wait()? {
            if !status.success() || active_phase >= PhaseTarget::Phase1 {
                return Err(HarnessError::Probe(format!(
                    "--host exited ({status}) before opening IPC pipe at {active_phase}"
                )));
            }
            return Ok(());
        }
        if let Ok(pipe) = PipeClient::connect(&pipe_name) {
            return shutdown_verified_p1_pipe(&mut guard, pipe, host_pid);
        }
        if Instant::now() >= deadline {
            return Err(HarnessError::Probe(
                "--host timed out before exiting or binding IPC".to_owned(),
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn hello_cli_request() -> IpcRequest {
    IpcRequest::Hello {
        client_version: PROTOCOL_VERSION,
        min_supported_version: PROTOCOL_VERSION,
        client_mode: ClientMode::Cli,
        pid: std::process::id(),
    }
}

fn shutdown_verified_p1_pipe(
    guard: &mut ChildGuard,
    mut pipe: PipeClient,
    host_pid: Option<u32>,
) -> Result<(), HarnessError> {
    let welcome = pipe.request(hello_cli_request())?;
    if !matches!(
        welcome,
        IpcResponse::Welcome {
            server_version: 1,
            host_pid: actual_pid,
            ..
        } if Some(actual_pid) == host_pid
    ) {
        return Err(HarnessError::Probe(format!(
            "unexpected Hello response or host_pid mismatch (expected {host_pid:?}): {welcome:?}"
        )));
    }
    let pong = pipe.request(IpcRequest::Ping)?;
    if !matches!(pong, IpcResponse::Pong) {
        return Err(HarnessError::Probe(format!("expected Pong, got {pong:?}")));
    }
    let ack = pipe.request(IpcRequest::Shutdown)?;
    if !matches!(ack, IpcResponse::Ack) {
        return Err(HarnessError::Probe(format!("expected Ack, got {ack:?}")));
    }
    drop(pipe);
    let status = guard
        .wait_timeout(Duration::from_secs(3))?
        .ok_or_else(|| HarnessError::Probe("--host did not exit on Shutdown".to_owned()))?;
    if !status.success() {
        return Err(HarnessError::Probe(format!(
            "--host Shutdown exited non-zero: {status}"
        )));
    }
    Ok(())
}

fn complete_handshake(
    guard: ChildGuard,
    mut pipe: PipeClient,
    data_dir: PathBuf,
) -> Result<HostLaunch, HarnessError> {
    let host_pid = guard.pid();
    let welcome = pipe.request(hello_cli_request())?;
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
    }))
}

/// Builds a minimal stored-entry PKZIP archive (`PK\x03\x04`) for `.deskrtheme` probes.
pub(crate) fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = u32::try_from(out.len()).unwrap_or(0);
        let crc = crc32_ieee(data);
        let size = u32::try_from(data.len()).unwrap_or(0);
        let nlen = u16::try_from(name.len()).unwrap_or(0);
        append_local_hdr(&mut out, nlen, crc, size, name.as_bytes(), data);
        append_central_hdr(&mut central, nlen, crc, size, offset, name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).unwrap_or(0);
    let cd_size = u32::try_from(central.len()).unwrap_or(0);
    let count = u16::try_from(entries.len()).unwrap_or(0);
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06, 0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

fn append_local_hdr(out: &mut Vec<u8>, nlen: u16, crc: u32, size: u32, name: &[u8], data: &[u8]) {
    out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&nlen.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(name);
    out.extend_from_slice(data);
}

fn append_central_hdr(cd: &mut Vec<u8>, nlen: u16, crc: u32, size: u32, offset: u32, name: &[u8]) {
    cd.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    cd.extend_from_slice(&crc.to_le_bytes());
    cd.extend_from_slice(&size.to_le_bytes());
    cd.extend_from_slice(&size.to_le_bytes());
    cd.extend_from_slice(&nlen.to_le_bytes());
    cd.extend_from_slice(&[0; 12]);
    cd.extend_from_slice(&offset.to_le_bytes());
    cd.extend_from_slice(name);
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
