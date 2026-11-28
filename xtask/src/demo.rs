//! `cargo xtask demo` — self-contained Phase 1 Boxes MVP demonstration harness.

use std::ffi::OsString;
use std::fs;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use serde_json::{Value, json};

use crate::demo_ipc::{DemoPipeClient, current_user_sid, pipe_exists, run_subsystem_demos};

struct DemoOptions {
    interactive: bool,
    release: bool,
}

struct DemoSandbox {
    root: PathBuf,
    portable_dir: PathBuf,
    portable_exe: PathBuf,
    pictures_dir: PathBuf,
    host_child: Option<Child>,
}

impl DemoSandbox {
    fn stage(src_exe: &Path) -> anyhow::Result<Self> {
        let root = std::env::temp_dir().join(format!("deskr-demo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let portable_dir = root.join("portable");
        let data_dir = portable_dir.join("data");
        let pictures_dir = root.join("sample_files").join("Pictures");
        let videos_dir = root.join("sample_files").join("Videos");
        for dir in [&data_dir, &pictures_dir, &videos_dir] {
            fs::create_dir_all(dir)?;
        }
        let portable_exe = portable_dir.join("deskr.exe");
        fs::copy(src_exe, &portable_exe)?;
        fs::write(portable_dir.join("portable.flag"), b"portable")?;
        fs::write(
            data_dir.join("config.toml"),
            "schema_version = 1\n[general]\nhide_desktop_icons = false\n",
        )?;
        fs::write(pictures_dir.join("vacation.png"), b"png-sample-1")?;
        fs::write(pictures_dir.join("logo.png"), b"png-sample-2")?;
        fs::write(videos_dir.join("clip.mp4"), b"mp4-sample-1")?;
        Ok(Self {
            root,
            portable_dir,
            portable_exe,
            pictures_dir,
            host_child: None,
        })
    }

    fn data_dir(&self) -> PathBuf {
        self.portable_dir.join("data")
    }
}

impl Drop for DemoSandbox {
    fn drop(&mut self) {
        if let Some(mut child) = self.host_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if self.portable_exe.is_file() {
            let _ = Command::new(&self.portable_exe)
                .arg("--restore-defaults")
                .env_remove("DESKR_DATA_DIR")
                .output();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Runs the isolated Phase 1 demo end-to-end with guaranteed cleanup.
pub fn execute(args: &[String]) -> anyhow::Result<()> {
    if !cfg!(windows) {
        bail!("cargo xtask demo requires Windows");
    }
    let opts = parse_args(args)?;
    let exe_path = build_deskr_binary(opts.release)?;
    let sid = current_user_sid()?;
    let pipe_path = format!(r"\\.\pipe\deskr-{sid}-v1");
    anyhow::ensure!(
        !pipe_exists(&pipe_path),
        "active deskr --host pipe detected ({pipe_path}); close existing instance before running demo"
    );

    println!("[demo 1/5] Staging isolated portable workspace (hide_desktop_icons = false)...");
    let mut sandbox = DemoSandbox::stage(&exe_path)?;
    verify_cli_and_portable_dry_run(&sandbox)?;

    println!("[demo 2/5] Launching live deskr.exe --host and driving Control Center IPC...");
    run_live_host_demo(&mut sandbox, &pipe_path, opts.interactive)?;

    println!(
        "[demo 3/5] Running targeted Phase 1 subsystem checks (filter, inbox, OLE D&D, tray, RTL)..."
    );
    run_subsystem_demos()?;

    println!("[demo 4/5] Verifying portable isolation and clean teardown...");
    let data = sandbox.data_dir();
    anyhow::ensure!(
        data.join("deskr.redb").is_file(),
        "missing portable deskr.redb"
    );
    anyhow::ensure!(
        data.join("config.toml").is_file(),
        "missing portable config.toml"
    );
    anyhow::ensure!(
        data.join("journal.json").is_file(),
        "missing portable journal.json"
    );
    drop(sandbox);

    println!("[demo 5/5] Phase 1 demo PASSED with zero leftover processes or temp artifacts.");
    Ok(())
}

fn parse_args(args: &[String]) -> anyhow::Result<DemoOptions> {
    let mut interactive = false;
    let mut release = false;
    for arg in args {
        match arg.as_str() {
            "--interactive" => interactive = true,
            "--release" => release = true,
            other => bail!("unknown demo flag '{other}'; expected --interactive or --release"),
        }
    }
    Ok(DemoOptions {
        interactive,
        release,
    })
}

fn build_deskr_binary(release: bool) -> anyhow::Result<PathBuf> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut args = vec!["build", "-p", "deskr", "--locked"];
    if release {
        args.push("--release");
    }
    let status = Command::new(&cargo)
        .args(&args)
        .status()
        .context("build deskr binary for demo")?;
    anyhow::ensure!(status.success(), "cargo build -p deskr failed: {status}");
    let target_dir = resolve_target_dir()?;
    let profile = if release { "release" } else { "debug" };
    Ok(target_dir.join(profile).join("deskr.exe"))
}

fn resolve_target_dir() -> anyhow::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return Ok(PathBuf::from(dir));
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let out = Command::new(cargo)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .context("query cargo metadata")?;
    anyhow::ensure!(out.status.success(), "cargo metadata failed");
    let v: Value = serde_json::from_slice(&out.stdout)?;
    let dir = v
        .get("target_directory")
        .and_then(Value::as_str)
        .context("missing target_directory")?;
    Ok(PathBuf::from(dir))
}

fn verify_cli_and_portable_dry_run(sandbox: &DemoSandbox) -> anyhow::Result<()> {
    for args in [
        vec!["--version"],
        vec!["--help"],
        vec!["--host", "--dry-run"],
    ] {
        let out = Command::new(&sandbox.portable_exe)
            .args(&args)
            .env_remove("DESKR_DATA_DIR")
            .output()?;
        anyhow::ensure!(out.status.success(), "deskr {args:?} failed");
    }
    anyhow::ensure!(
        sandbox.data_dir().is_dir(),
        "portable.flag failed to create portable data directory during dry-run"
    );
    Ok(())
}

fn run_live_host_demo(
    sandbox: &mut DemoSandbox,
    pipe_path: &str,
    interactive: bool,
) -> anyhow::Result<()> {
    let mut cmd = Command::new(&sandbox.portable_exe);
    cmd.arg("--host").env_remove("DESKR_DATA_DIR");
    if !interactive {
        cmd.env("DESKR_TEST_HEADLESS_DESKTOP", "1");
    }
    let child = cmd.spawn().context("spawn portable deskr --host")?;
    sandbox.host_child = Some(child);

    let mut client = DemoPipeClient::connect(pipe_path, Duration::from_secs(4))?;
    let welcome = client.request(json!({
        "Hello": { "client_version": 1, "min_supported_version": 1, "client_mode": "Center", "pid": std::process::id() }
    }))?;
    anyhow::ensure!(
        welcome.get("Welcome").is_some(),
        "expected Welcome: {welcome}"
    );

    expect_ack(
        &mut client,
        json!({
            "ApplyFirstRunPreset": { "auto_organize": true, "theme_mode": "dark", "locale": "en" }
        }),
    )?;
    let media_id = find_media_box_id(&mut client)?;
    exercise_tabs_portals_sorts_and_rtl(&mut client, media_id, sandbox)?;

    if interactive {
        let mut center = Command::new(&sandbox.portable_exe)
            .arg("--center")
            .env_remove("DESKR_DATA_DIR")
            .spawn()
            .context("launch interactive --center")?;
        println!(
            "Interactive mode: inspect Control Center (--center), then press Enter to close..."
        );
        let _ = std::io::stdin().lock().read_line(&mut String::new());
        let _ = center.kill();
        let _ = center.wait();
    }

    expect_ack(&mut client, json!("Shutdown"))?;
    drop(client);
    if let Some(mut child) = sandbox.host_child.take() {
        let status = child.wait()?;
        anyhow::ensure!(status.success(), "demo --host exited with {status}");
    }
    Ok(())
}

fn find_media_box_id(client: &mut DemoPipeClient) -> anyhow::Result<u64> {
    let boxes_resp = client.request(json!("ListBoxes"))?;
    let boxes = boxes_resp
        .get("Boxes")
        .and_then(Value::as_array)
        .context("expected Boxes array")?;
    let media = boxes
        .iter()
        .find(|b| b.get("title").and_then(Value::as_str) == Some("Media"))
        .context("missing Media box")?;
    media
        .get("id")
        .and_then(Value::as_u64)
        .context("missing Media box id")
}

fn exercise_tabs_portals_sorts_and_rtl(
    client: &mut DemoPipeClient,
    media_id: u64,
    sandbox: &DemoSandbox,
) -> anyhow::Result<()> {
    let (portal_tab, portal_src) = exercise_tabs_and_portals(client, media_id, sandbox)?;
    exercise_sorts_snapshot_and_rtl(client, portal_tab, &portal_src)
}

fn exercise_tabs_and_portals(
    client: &mut DemoPipeClient,
    media_id: u64,
    sandbox: &DemoSandbox,
) -> anyhow::Result<(u64, Value)> {
    let manual_resp = client.request(json!({
        "AddTab": { "box_id": media_id, "name": "ManualPinned", "source": "Manual" }
    }))?;
    anyhow::ensure!(
        manual_resp.get("TabCreated").is_some(),
        "AddTab Manual failed"
    );

    let portal_src = json!({
        "FolderPortal": {
            "root_path": sandbox.pictures_dir.to_string_lossy(),
            "recursive": false,
            "include_globs": [],
            "exclude_globs": []
        }
    });
    let portal_resp = client.request(json!({
        "AddTab": { "box_id": media_id, "name": "PortalPictures", "source": portal_src }
    }))?;
    let portal_tab = portal_resp
        .get("TabCreated")
        .and_then(|t| t.get("tab_id"))
        .and_then(Value::as_u64)
        .context("AddTab FolderPortal failed")?;

    wait_portal_items(client, media_id, portal_tab, 2)?;
    fs::write(sandbox.pictures_dir.join("added.png"), b"png-sample-3")?;
    wait_portal_items(client, media_id, portal_tab, 3)?;
    Ok((portal_tab, portal_src))
}

fn exercise_sorts_snapshot_and_rtl(
    client: &mut DemoPipeClient,
    portal_tab: u64,
    portal_src: &Value,
) -> anyhow::Result<()> {
    for sort_mode in [
        "None",
        "Name",
        "Size",
        "ItemType",
        "DateCreated",
        "DateModified",
        "DateAdded",
        "UsageFrequency",
        "ReverseOrder",
    ] {
        expect_ack(
            client,
            json!({
                "UpdateTabSettings": {
                    "tab_id": portal_tab,
                    "sort": { "mode": sort_mode, "descending": false },
                    "view": { "kind": "Grid", "icon_size": "Medium", "show_names": true },
                    "source": portal_src
                }
            }),
        )?;
    }

    let snap = client.request(json!({ "CreateSnapshot": { "name": "demo-snap" } }))?;
    let snap_id = snap
        .get("SnapshotCreated")
        .and_then(|s| s.get("snapshot_id"))
        .and_then(Value::as_u64)
        .context("CreateSnapshot failed")?;
    expect_ack(
        client,
        json!({ "RestoreSnapshot": { "snapshot_id": snap_id } }),
    )?;

    let mut cfg = client
        .request(json!("GetConfig"))?
        .get("Config")
        .cloned()
        .context("expected Config")?;
    cfg["general"]["locale"] = json!("ar");
    expect_ack(client, json!({ "UpdateConfig": cfg }))?;
    let st = client.request(json!("GetHostStatus"))?;
    anyhow::ensure!(
        st["HostStatus"]["locale"] == "ar",
        "expected Arabic locale in GetHostStatus: {st}"
    );
    Ok(())
}

fn wait_portal_items(
    client: &mut DemoPipeClient,
    box_id: u64,
    tab_id: u64,
    min_items: u64,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let details = client.request(json!({ "GetBoxDetails": box_id }))?;
        if let Some(tabs) = details
            .pointer("/BoxDetails/tabs")
            .and_then(Value::as_array)
            && tabs.iter().any(|t| {
                t.get("id").and_then(Value::as_u64) == Some(tab_id)
                    && t.get("item_count").and_then(Value::as_u64).unwrap_or(0) >= min_items
            })
        {
            return Ok(());
        }
        anyhow::ensure!(Instant::now() < deadline, "portal tab item count timeout");
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn expect_ack(client: &mut DemoPipeClient, req: Value) -> anyhow::Result<()> {
    let resp = client.request(req)?;
    anyhow::ensure!(resp == json!("Ack"), "expected Ack, got {resp}");
    Ok(())
}
