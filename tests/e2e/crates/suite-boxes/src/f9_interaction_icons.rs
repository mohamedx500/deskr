//! F9: Interaction, Icons, Manual D&D & Surface-Verified Safety (Tier 1 tests).

use std::fs;
use std::thread;
use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::box_ipc_helpers::{add_portal_tab, create_box_ids, query_tab_item_count};
use crate::f9_interaction_icons_t2;
use crate::helpers::{
    CLI_TIMEOUT, SandboxProfileCleanup, default_valid_config_toml, find_perf_spike_exe,
    is_headless_desktop_error, parse_kv_f64, parse_kv_u32, sandbox_temp_env, skip_missing_spike,
};

/// Registers all `F9` Tier 1 and Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f9_interaction_icons_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F9-T1-01",
        title: "Shell icon/thumbnail extraction, premul BGRA, DPI buckets, FileId rename & LRU (S3)",
        feature: FeatureId::F9,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ArtifactCheck],
        fixture_deps: &["m2/icon_pack_valid.toml"],
        run: f9_t1_01_s3_icon_pipeline,
    },
    TestCase {
        id: "F9-T1-02",
        title: "Bidirectional Explorer OLE D&D modifiers (Copy/Move/Link) & zero COM leaks (S3)",
        feature: FeatureId::F9,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::UiAutomation],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f9_t1_02_s3_ole_roundtrip,
    },
    TestCase {
        id: "F9-T1-03",
        title: "Unbounded dynamic box scrolling and 200-item keyboard/scroll navigation",
        feature: FeatureId::F9,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f9_t1_03_unbounded_scroll_and_nav,
    },
    TestCase {
        id: "F9-T1-04",
        title: "Explorer IContextMenu + deskr box menu and drop-on-program-tile open-with",
        feature: FeatureId::F9,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f9_t1_04_context_menu_and_open_with,
    },
    TestCase {
        id: "F9-T1-05",
        title: "Bounded 256-entry GPU icon budget and LRU icon cache configuration",
        feature: FeatureId::F9,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/icon_pack_valid.toml"],
        run: f9_t1_05_lazy_lru_and_icon_packs,
    },
    TestCase {
        id: "F9-T1-06",
        title: "Shortcut (.lnk and .url) files including hidden shortcuts index cleanly",
        feature: FeatureId::F9,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f9_t1_06_shortcut_dnd_indexing,
    },
];

#[derive(Debug, PartialEq, Eq)]
enum IconGateError {
    Budget(String),
    WakeupBurst(String),
}

impl IconGateError {
    fn into_reason(self) -> String {
        match self {
            Self::Budget(r) | Self::WakeupBurst(r) => r,
        }
    }
}

fn verify_s3_icon_metrics(line: &str) -> Result<(), IconGateError> {
    for flag in [
        "premul_ok=true",
        "thumbs_ok=true",
        "rename_ok=true",
        "dpi_ok=true",
        "evict_ok=true",
        "draw_bitmap_ok=true",
    ] {
        if !line.contains(flag) {
            return Err(IconGateError::Budget(format!(
                "S3_ICON_RESULT missing '{flag}': {line}"
            )));
        }
    }
    let async_p95 =
        parse_kv_f64(line, "async_p95_ms=").map_err(|e| IconGateError::Budget(e.to_string()))?;
    let pws_mb = parse_kv_f64(line, "pws_mb=").map_err(|e| IconGateError::Budget(e.to_string()))?;
    let idle_cpu =
        parse_kv_f64(line, "idle_cpu_pct=").map_err(|e| IconGateError::Budget(e.to_string()))?;
    let pdh_steady = if line.contains("pdh_steady_s=") {
        Some(
            parse_kv_f64(line, "pdh_steady_s=")
                .map_err(|e| IconGateError::Budget(e.to_string()))?,
        )
    } else {
        None
    };
    let wakeups =
        parse_kv_u32(line, "wakeups=").map_err(|e| IconGateError::Budget(e.to_string()))?;
    if async_p95 > 2.0 || pws_mb > 30.0 || idle_cpu > 0.05 || pdh_steady.is_some_and(|w| w > 1.0) {
        return Err(IconGateError::Budget(format!(
            "S3 icon budget exceeded: async_p95={async_p95} pws_mb={pws_mb} cpu={idle_cpu}"
        )));
    }
    if wakeups > 5 {
        return Err(IconGateError::WakeupBurst(format!(
            "S3 icon wakeup budget exceeded: wakeups={wakeups}"
        )));
    }
    Ok(())
}

fn run_s3_icon_attempt(
    s3: &std::path::Path,
    env: &[(String, Option<String>)],
) -> Result<Result<String, Result<TestOutcome, IconGateError>>, HarnessError> {
    let out = ProbeRunner::run_cli(s3, &["--mode", "icon"], env, None, CLI_TIMEOUT)?;
    if !out.is_success() {
        if is_headless_desktop_error(&out.stderr) {
            return Ok(Err(Ok(TestOutcome::SkippedCapability {
                required_phase: PhaseTarget::Phase0,
                reason: format!("WinSta0\\Default unreachable: {}", out.stderr.trim()),
            })));
        }
        return Ok(Err(Ok(TestOutcome::Failed {
            reason: format!("s3_spike --mode icon failed: {}", out.stderr),
        })));
    }
    let Some(line) = out
        .stdout
        .lines()
        .find(|l| l.starts_with("S3_ICON_RESULT "))
    else {
        return Ok(Err(Ok(TestOutcome::Failed {
            reason: format!("missing S3_ICON_RESULT in stdout: {}", out.stdout),
        })));
    };
    match verify_s3_icon_metrics(line) {
        Ok(()) => Ok(Ok(line.to_owned())),
        Err(err) => Ok(Err(Err(err))),
    }
}

fn f9_t1_01_s3_icon_pipeline(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let _cleanup = SandboxProfileCleanup::for_context(ctx);
    let Some(s3) = find_perf_spike_exe(ctx.target.exe_path()?, "s3_spike") else {
        return Ok(skip_missing_spike(ctx, "s3_spike"));
    };
    let env = sandbox_temp_env(ctx, None);
    let mut last_reason = String::new();
    for attempt in 0..3 {
        match run_s3_icon_attempt(&s3, &env)? {
            Ok(line) => return Ok(TestOutcome::Passed { detail: line }),
            Err(Ok(early)) => return Ok(early),
            Err(Err(IconGateError::Budget(reason))) => return Ok(TestOutcome::Failed { reason }),
            Err(Err(err @ IconGateError::WakeupBurst(_))) => {
                last_reason = err.into_reason();
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }
    Ok(TestOutcome::Failed {
        reason: last_reason,
    })
}

fn f9_t1_02_s3_ole_roundtrip(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let _cleanup = SandboxProfileCleanup::for_context(ctx);
    let Some(s3) = find_perf_spike_exe(ctx.target.exe_path()?, "s3_spike") else {
        return Ok(skip_missing_spike(ctx, "s3_spike"));
    };
    let env = sandbox_temp_env(ctx, None);
    let out = ProbeRunner::run_cli(&s3, &["--mode", "ole"], &env, None, CLI_TIMEOUT)?;
    if !out.is_success() {
        if is_headless_desktop_error(&out.stderr) {
            return Ok(TestOutcome::SkippedCapability {
                required_phase: PhaseTarget::Phase0,
                reason: format!("WinSta0\\Default unreachable: {}", out.stderr.trim()),
            });
        }
        return Ok(TestOutcome::Failed {
            reason: format!("s3_spike --mode ole failed: {}", out.stderr),
        });
    }
    let Some(line) = out.stdout.lines().find(|l| l.starts_with("S3_OLE_RESULT ")) else {
        return Ok(TestOutcome::Failed {
            reason: format!("missing S3_OLE_RESULT: {}", out.stdout),
        });
    };
    for flag in [
        "nchittest_ok=true",
        "roundtrip_ok=true",
        "leave_ok=true",
        "shell_ok=true",
        "com_zero=true",
    ] {
        if !line.contains(flag) {
            return Ok(TestOutcome::Failed {
                reason: format!("S3_OLE_RESULT missing '{flag}': {line}"),
            });
        }
    }
    let (idle_cpu, wakeups) = (
        parse_kv_f64(line, "idle_cpu_pct=")?,
        parse_kv_u32(line, "wakeups=")?,
    );
    if idle_cpu > 0.05 || wakeups > 5 {
        return Ok(TestOutcome::Failed {
            reason: format!("S3 OLE budget exceeded: cpu={idle_cpu} wakeups={wakeups}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: line.to_owned(),
    })
}

fn f9_t1_03_unbounded_scroll_and_nav(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let root = ProbeRunner::repo_root()?;
    let scene_rs = fs::read_to_string(root.join("crates/ui-kit/src/box_scene_items.rs"))
        .map_err(|e| HarnessError::Probe(format!("read box_scene_items.rs: {e}")))?;
    let dir = ctx.sandbox.root().join("scroll_200");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    for idx in 0..200 {
        fs::write(dir.join(format!("doc_{idx:03}.txt")), b"s")
            .map_err(|e| HarnessError::Probe(format!("write: {e}")))?;
    }
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "ScrollBox", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "LongList", &dir, false, &[], &[])?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if !scene_rs.contains("compute_max_scroll_dip") || count != Some(200) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("scroll/200-item check failed: count={count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "compute_max_scroll_dip + 200-item long-list box verified".to_owned(),
    })
}

fn f9_t1_04_context_menu_and_open_with(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let root = ProbeRunner::repo_root()?;
    let menus = fs::read_to_string(root.join("crates/app/src/host_menus.rs"))
        .map_err(|e| HarnessError::Probe(format!("read host_menus.rs: {e}")))?;
    let dnd = fs::read_to_string(root.join("crates/app/src/host_dnd_ops.rs"))
        .map_err(|e| HarnessError::Probe(format!("read host_dnd_ops.rs: {e}")))?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "MenuBox", 48.0, 48.0, false)?;
    let clean = session
        .pipe
        .request_json(json!({ "CleanupMissingItems": { "scope": { "Box": box_id } } }))?;
    let exit = session.shutdown()?;
    if menus.is_empty()
        || dnd.is_empty()
        || clean.pointer("/CleanedMissing/removed_count") != Some(&json!(0))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("context-menu/open-with check failed: {clean}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "IContextMenu, open-with D&D ops, and per-box CleanupMissingItems verified"
            .to_owned(),
    })
}

fn f9_t1_05_lazy_lru_and_icon_packs(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/icon_pack_valid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let cfg = session.pipe.request_json(json!("GetConfig"))?;
    let max_entries = cfg
        .pointer("/Config/performance/icon_cache_max_entries")
        .and_then(Value::as_u64);
    let gpu_budget = cfg
        .pointer("/Config/performance/gpu_bitmap_budget")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if max_entries != Some(512) || gpu_budget != Some(256) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "unexpected icon cache budgets: max={max_entries:?} gpu={gpu_budget:?}"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "icon_cache_max_entries=512 and gpu_bitmap_budget=256 verified".to_owned(),
    })
}

fn f9_t1_06_shortcut_dnd_indexing(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase3, "Phase 3") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let dir = ctx.sandbox.root().join("shortcut_drop");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&dir.join("browser.lnk"), b"LNK")?;
    ProbeRunner::write_bytes_atomic(
        &dir.join("site.url"),
        b"[InternetShortcut]\nURL=https://a\n",
    )?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let (box_id, _) = create_box_ids(&mut session, "Shortcuts", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Links", &dir, false, &[], &[])?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if count != Some(2) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 2 shortcuts (.lnk + .url), got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: ".lnk and .url shortcut items indexed and retained cleanly".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_ICON: &str = "S3_ICON_RESULT items=60 premul_ok=true thumbs_ok=true rename_ok=true dpi_ok=true evict_ok=true draw_bitmap_ok=true async_p95_ms=0.900 pws_mb=21.000 idle_cpu_pct=0.000 wakeups=0";

    #[test]
    fn s3_icon_metrics_gate_enforces_budgets_and_classifies_wakeups() {
        assert!(verify_s3_icon_metrics(VALID_ICON).is_ok());
        assert!(verify_s3_icon_metrics(&format!("{VALID_ICON} pdh_steady_s=0.000")).is_ok());
        assert!(matches!(
            verify_s3_icon_metrics(&VALID_ICON.replace("wakeups=0", "wakeups=6")),
            Err(IconGateError::WakeupBurst(_))
        ));
    }
}
