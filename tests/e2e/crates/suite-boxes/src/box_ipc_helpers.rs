//! Concise JSON IPC request builders and response extractors for `suite-boxes`.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use deskr_e2e_harness::{HarnessError, LiveHostSession, ProbeRunner};
use serde_json::{Value, json};

use crate::helpers::record_mtime_change;
use crate::ipc_client::HostSession;
use crate::ipc_types::{BoxId, IpcRequest, IpcResponse, default_placement};

/// Builds a `CreateBox` IPC request JSON payload.
pub(crate) fn create_box_json(title: &str, x: f32, y: f32, frozen: bool) -> Value {
    json!({
        "CreateBox": {
            "title": title,
            "placement": {
                "monitor_id": "DISPLAY1",
                "rect_dip": { "x": x, "y": y, "width": 340.0, "height": 400.0 },
                "z_order": 0,
                "frozen": frozen,
                "rolled_up": false,
                "visible": true
            }
        }
    })
}

/// Creates a box on `session` and returns `(box_id, default_tab_id)`.
pub(crate) fn create_box_ids(
    session: &mut LiveHostSession,
    title: &str,
    x: f32,
    y: f32,
    frozen: bool,
) -> Result<(u64, u64), HarnessError> {
    let resp = session
        .pipe
        .request_json(create_box_json(title, x, y, frozen))?;
    let box_id = resp
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| HarnessError::Probe(format!("CreateBox failed: {resp}")))?;
    let tab_id = resp
        .pointer("/BoxCreated/tab_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Ok((box_id, tab_id))
}

/// Appends a `FolderPortal` tab to `box_id` and returns `tab_id`.
pub(crate) fn add_portal_tab(
    session: &mut LiveHostSession,
    box_id: u64,
    name: &str,
    root: &Path,
    recursive: bool,
    include_globs: &[&str],
    exclude_globs: &[&str],
) -> Result<u64, HarnessError> {
    let resp = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": name,
            "source": {
                "FolderPortal": {
                    "root_path": root.to_string_lossy(),
                    "recursive": recursive,
                    "include_globs": include_globs,
                    "exclude_globs": exclude_globs,
                }
            }
        }
    }))?;
    resp.pointer("/TabCreated/tab_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| HarnessError::Probe(format!("AddTab failed: {resp}")))
}

/// Queries `GetBoxDetails(box_id)` and returns `item_count` for `tab_id`.
pub(crate) fn query_tab_item_count(
    session: &mut LiveHostSession,
    box_id: u64,
    tab_id: u64,
) -> Result<Option<u64>, HarnessError> {
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    Ok(details
        .pointer("/BoxDetails/tabs")
        .and_then(Value::as_array)
        .and_then(|tabs| {
            tabs.iter()
                .find(|t| t.get("id").and_then(Value::as_u64) == Some(tab_id))
        })
        .and_then(|t| t.get("item_count"))
        .and_then(Value::as_u64))
}

/// Validates Spike S1 stdout metrics (`z_order_valid`, `survived_win_d`, `win_events_outofctx`, `wm_dpichanged`).
pub(crate) fn verify_s1_report_stdout(stdout: &str) -> Result<(), String> {
    let field = |key: &str| -> Result<&str, String> {
        stdout
            .lines()
            .find_map(|line| {
                let (lhs, rhs) = line.split_once(':')?;
                (lhs.trim() == key).then_some(rhs.trim())
            })
            .ok_or_else(|| format!("missing S1 field '{key}' in stdout"))
    };
    let (z_val, excl, cloak) = (
        field("z_order_valid")?,
        field("excluded_taskbar_alt")?,
        field("not_cloaked")?,
    );
    let (win_d, events, dpi) = (
        field("survived_win_d")?,
        field("win_events_outofctx")?,
        field("wm_dpichanged")?,
    );
    if !z_val.starts_with("true") || excl != "true" || cloak != "true" {
        return Err(format!(
            "S1 window flags failed: z={z_val} excl={excl} cloak={cloak}"
        ));
    }
    if !win_d.starts_with("true") || !win_d.contains("z_valid=true") {
        return Err(format!("S1 Win+D survival failed: {win_d}"));
    }
    if events.parse::<u32>().map_err(|e| e.to_string())? == 0 {
        return Err("win_events_outofctx == 0".to_owned());
    }
    if !dpi.contains("dpi=144") || dpi.starts_with("count=0") {
        return Err(format!("S1 wm_dpichanged failed: {dpi}"));
    }
    Ok(())
}

/// Verifies portable `--host` + `--guard` leave `journal.json` clean without touching `LOCALAPPDATA`.
pub(crate) fn verify_portable_host_guard_safe(
    ctx: &deskr_e2e_harness::TestContext<'_>,
) -> Result<(), HarnessError> {
    let session = LiveHostSession::launch(ctx, None, &[])?;
    let staged_exe = session.staged_exe.clone();
    let portable_j = session.data_dir.join("journal.json");
    let _ = session.shutdown()?;
    let env = crate::helpers::sandbox_temp_env(ctx, None);
    let guard_out = deskr_e2e_harness::ProbeRunner::run_cli(
        &staged_exe,
        &["--guard"],
        &env,
        None,
        crate::helpers::CLI_TIMEOUT,
    )?;
    if !guard_out.is_success() {
        return Err(HarnessError::Probe(format!(
            "--guard failed: {}",
            guard_out.stderr
        )));
    }
    let parsed = crate::helpers::read_json_value(&portable_j)?;
    if parsed.get("clean_exit").and_then(Value::as_bool) != Some(true)
        || ctx.sandbox.journal_path().exists()
    {
        return Err(HarnessError::Probe(
            "portable journal did not mark clean_exit=true or leaked to LOCALAPPDATA".to_owned(),
        ));
    }
    Ok(())
}

/// Verifies `shell_watcher.rs` uses `WINEVENT_OUTOFCONTEXT` exclusively.
pub(crate) fn verify_shell_watcher_outofcontext() -> Result<(), HarnessError> {
    let root = ProbeRunner::repo_root()?;
    let watcher = fs::read_to_string(root.join("crates/platform-windows/src/shell_watcher.rs"))
        .map_err(|e| HarnessError::Probe(format!("read shell_watcher.rs: {e}")))?;
    let banned = ["WINEVENT", "INCONTEXT"].join("_");
    if watcher.contains(&banned) || !watcher.contains("WINEVENT_OUTOFCONTEXT") {
        return Err(HarnessError::Probe(
            "shell_watcher.rs violated R4 WINEVENT_OUTOFCONTEXT invariant".to_owned(),
        ));
    }
    Ok(())
}

/// Sends a 19-edit IPC burst over ~400ms and counts `deskr.redb` modification batches.
pub(crate) fn burst_edits_and_count_writes(
    session: &mut HostSession,
    box_id: BoxId,
    db_path: &Path,
    mut last_mtime: Option<SystemTime>,
) -> Result<u32, HarnessError> {
    let mut writes = 0u32;
    record_mtime_change(db_path, &mut last_mtime, &mut writes);
    for step in 0..19u32 {
        let resp = session.pipe.request(IpcRequest::UpdateBoxLayout {
            box_id,
            placement: default_placement(24.0 + (step as f32) * 4.0, 32.0, false),
        })?;
        if !matches!(resp, IpcResponse::Ack) {
            return Err(HarnessError::Probe(format!(
                "burst UpdateBoxLayout failed: {resp:?}"
            )));
        }
        thread::sleep(Duration::from_millis(20));
        record_mtime_change(db_path, &mut last_mtime, &mut writes);
    }
    let deadline = Instant::now() + Duration::from_millis(1150);
    while Instant::now() < deadline {
        record_mtime_change(db_path, &mut last_mtime, &mut writes);
        thread::sleep(Duration::from_millis(100));
    }
    Ok(writes)
}
