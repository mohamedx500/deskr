//! Minimal pure-Rust named-pipe IPC client for `cargo xtask demo` (zero workspace/Win32 deps).

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use serde_json::{Value, json};

pub struct DemoPipeClient {
    pipe: File,
    next_id: u64,
}

impl DemoPipeClient {
    pub fn connect(pipe_path: &str, timeout: Duration) -> anyhow::Result<Self> {
        let deadline = Instant::now() + timeout;
        loop {
            match OpenOptions::new().read(true).write(true).open(pipe_path) {
                Ok(pipe) => return Ok(Self { pipe, next_id: 1 }),
                Err(err) => {
                    if Instant::now() >= deadline {
                        return Err(err).with_context(|| format!("connect to pipe {pipe_path}"));
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        }
    }

    pub fn request(&mut self, req: Value) -> anyhow::Result<Value> {
        let req_id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let env = json!({
            "version": 1u32,
            "request_id": req_id,
            "payload": { "Request": req }
        });
        let body = serde_json::to_vec(&env)?;
        let len = u32::try_from(body.len()).context("IPC frame too large")?;
        let mut frame = Vec::with_capacity(4 + body.len());
        frame.extend_from_slice(&len.to_le_bytes());
        frame.extend_from_slice(&body);
        self.pipe.write_all(&frame)?;

        loop {
            let reply = read_json_frame(&mut self.pipe)?;
            let reply_id = reply.get("request_id").and_then(Value::as_u64);
            if reply_id == Some(0) && reply.pointer("/payload/Response/Error").is_some() {
                bail!("IPC server error: {reply}");
            }
            if reply_id == Some(req_id)
                && let Some(resp) = reply.get("payload").and_then(|p| p.get("Response"))
            {
                return Ok(resp.clone());
            }
        }
    }
}

fn read_json_frame(pipe: &mut File) -> anyhow::Result<Value> {
    let mut hdr = [0u8; 4];
    pipe.read_exact(&mut hdr)?;
    let len = u32::from_le_bytes(hdr);
    anyhow::ensure!(len > 0 && len <= 1_048_576, "invalid IPC frame len {len}");
    let mut buf = vec![0u8; len as usize];
    pipe.read_exact(&mut buf)?;
    serde_json::from_slice(&buf).context("decode IPC JSON frame")
}

pub fn current_user_sid() -> anyhow::Result<String> {
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
        ])
        .output()
        .context("resolve current user SID via PowerShell")?;
    if !out.status.success() {
        bail!("PowerShell SID query failed: {}", out.status);
    }
    let sid = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    anyhow::ensure!(sid.starts_with("S-1-"), "unexpected SID '{sid}'");
    Ok(sid)
}

pub fn pipe_exists(pipe_path: &str) -> bool {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(pipe_path)
        .is_ok()
}

pub fn expect_ack(client: &mut DemoPipeClient, req: Value) -> anyhow::Result<()> {
    let resp = client.request(req)?;
    anyhow::ensure!(resp == json!("Ack"), "expected Ack, got {resp}");
    Ok(())
}

pub fn exercise_phase2_look_and_feel(
    client: &mut DemoPipeClient,
    media_id: u64,
    pictures_dir: &std::path::Path,
) -> anyhow::Result<()> {
    exercise_phase2_appearance_and_wallpaper(client, media_id, pictures_dir)?;
    exercise_phase2_themes_and_cursors(client)?;
    exercise_phase3_widgets_and_oss_assets(client, pictures_dir)
}

fn exercise_phase2_appearance_and_wallpaper(
    client: &mut DemoPipeClient,
    media_id: u64,
    pictures_dir: &std::path::Path,
) -> anyhow::Result<()> {
    expect_ack(
        client,
        json!({
            "UpdateBoxSettings": {
                "box_id": media_id,
                "title": "Media",
                "frozen": false,
                "title_visibility": "Always",
                "opacity": 0.88,
                "away_opacity": 0.45,
                "color_rgb": 0x1E293Bu32,
                "title_font_family": "Segoe UI Variable",
                "title_font_size_dip": 14.0
            }
        }),
    )?;
    let wp = client.request(json!({
        "ImportWallpaperPaths": { "paths": [pictures_dir.to_string_lossy()] }
    }))?;
    anyhow::ensure!(
        wp.get("WallpaperStatus").is_some(),
        "expected WallpaperStatus, got {wp}"
    );
    Ok(())
}

fn exercise_phase2_themes_and_cursors(client: &mut DemoPipeClient) -> anyhow::Result<()> {
    let applied = client.request(json!({ "ApplyTheme": { "theme_id": "slate_dark" } }))?;
    anyhow::ensure!(
        applied.pointer("/ThemeStatus/active_theme_id") == Some(&json!("slate_dark")),
        "expected slate_dark active: {applied}"
    );
    std::thread::sleep(Duration::from_millis(120));
    let cur = client.request(json!("GetCursorStatus"))?;
    anyhow::ensure!(
        cur.pointer("/CursorStatus/enabled") == Some(&json!(true)),
        "expected cursors enabled by slate_dark: {cur}"
    );
    let exp_cur = client.request(json!({ "ExportCursorPack": { "dest_dir": "" } }))?;
    anyhow::ensure!(
        exp_cur.get("CursorPackExported").is_some(),
        "ExportCursorPack failed: {exp_cur}"
    );
    let exp_th = client.request(json!({ "ExportThemeBundle": { "out_path": "" } }))?;
    anyhow::ensure!(
        exp_th.get("ThemeExported").is_some(),
        "ExportThemeBundle failed: {exp_th}"
    );
    let rev = client.request(json!("RevertTheme"))?;
    anyhow::ensure!(
        rev.pointer("/ThemeStatus/can_revert") == Some(&json!(false)),
        "RevertTheme failed: {rev}"
    );
    let rest_cur = client.request(json!("RestoreDefaultCursors"))?;
    anyhow::ensure!(
        rest_cur.pointer("/CursorStatus/enabled") == Some(&json!(false)),
        "RestoreDefaultCursors failed: {rest_cur}"
    );
    Ok(())
}

fn exercise_phase3_widgets_and_oss_assets(
    client: &mut DemoPipeClient,
    scratch_dir: &std::path::Path,
) -> anyhow::Result<()> {
    for kind in ["clock", "date_calendar", "notes", "pomodoro"] {
        let resp = client.request(json!({ "AddWidget": { "kind": kind } }))?;
        anyhow::ensure!(
            resp.get("WidgetStatus").is_some(),
            "AddWidget {kind} failed: {resp}"
        );
    }
    let wstat = client.request(json!("GetWidgetStatus"))?;
    anyhow::ensure!(
        wstat.pointer("/WidgetStatus/active_count") == Some(&json!(4)),
        "expected 4 active core widgets: {wstat}"
    );

    let ics = scratch_dir.join("demo_agenda.ics");
    std::fs::write(
        &ics,
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nDTSTART:20261129T140000Z\r\nSUMMARY:Demo Milestone\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    )?;
    let cfg = client.request(json!("GetConfig"))?;
    let cal_id = find_widget_id_by_kind(&cfg, "date_calendar")?;
    let pomo_id = find_widget_id_by_kind(&cfg, "pomodoro")?;

    let imp = client.request(json!({
        "ImportCalendarIcs": { "widget_id": cal_id, "path": ics.to_string_lossy() }
    }))?;
    anyhow::ensure!(
        imp.get("WidgetStatus").is_some(),
        "ImportCalendarIcs failed: {imp}"
    );

    let run = client.request(json!({
        "PomodoroControl": { "widget_id": pomo_id, "action": "toggle_run" }
    }))?;
    anyhow::ensure!(
        run.get("WidgetStatus").is_some(),
        "Pomodoro ToggleRun failed: {run}"
    );
    let rst = client.request(json!({
        "PomodoroControl": { "widget_id": pomo_id, "action": "reset" }
    }))?;
    anyhow::ensure!(
        rst.get("WidgetStatus").is_some(),
        "Pomodoro Reset failed: {rst}"
    );
    Ok(())
}

fn find_widget_id_by_kind(cfg: &Value, kind: &str) -> anyhow::Result<u64> {
    cfg.pointer("/Config/widgets/instances")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|w| w.get("kind").and_then(Value::as_str) == Some(kind))
        })
        .and_then(|w| w.get("id"))
        .and_then(Value::as_u64)
        .with_context(|| format!("missing widget id for {kind}"))
}

const SUBSYSTEM_CHECKS: &[&[&str]] = &[
    &["test", "-p", "deskr-core", "instant_filter", "--locked"],
    &[
        "test",
        "-p",
        "deskr",
        "--test",
        "portal_inbox_windows",
        "live_windows_watcher_and_portal_inbox_coordinator_end_to_end",
        "--locked",
    ],
    &[
        "test",
        "-p",
        "deskr",
        "--test",
        "m1_4_integration_windows",
        "--locked",
    ],
    &[
        "test",
        "-p",
        "deskr",
        "--test",
        "cursors_windows",
        "--locked",
    ],
    &[
        "test",
        "-p",
        "deskr",
        "--test",
        "themes_windows",
        "--locked",
    ],
    &[
        "test",
        "-p",
        "deskr",
        "--test",
        "lifecycle_windows",
        "--locked",
    ],
    &[
        "test",
        "-p",
        "deskr-center",
        "center_run_and_wizard_and_rtl_scenes_work",
        "--locked",
    ],
    &[
        "test",
        "-p",
        "deskr",
        "--test",
        "e2e_phase3_windows",
        "--locked",
    ],
];

pub fn run_subsystem_demos() -> anyhow::Result<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| std::ffi::OsString::from("cargo"));
    for args in SUBSYSTEM_CHECKS {
        let status = Command::new(&cargo).args(*args).status()?;
        anyhow::ensure!(status.success(), "demo subsystem check {args:?} failed");
    }
    Ok(())
}
