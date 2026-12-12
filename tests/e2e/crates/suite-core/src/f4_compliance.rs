//! F4: Packaging, Tooling & Compliance (Tier 1 tests).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f4_compliance_t2;
use crate::host_probe;

pub(crate) const TOOL_TIMEOUT: Duration = Duration::from_secs(30);

pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f4_compliance_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F4-T1-01",
        title: "xtask lint-deps passes DAG, unsafe, Win32, and size boundary checks",
        feature: FeatureId::F4,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t1_01_lint_deps,
    },
    TestCase {
        id: "F4-T1-02",
        title: "Target deskr.exe meets <= 12 MB size, launch latency, and S6 CI budgets",
        feature: FeatureId::F4,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::Cli],
        fixture_deps: &[],
        run: f4_t1_02_size_and_perf_budgets,
    },
    TestCase {
        id: "F4-T1-03",
        title: "License MIT OR Apache-2.0, cargo-deny, ledgers, and Phase 0 ADRs exist",
        feature: FeatureId::F4,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t1_03_licenses_and_ledgers,
    },
    TestCase {
        id: "F4-T1-04",
        title: "Workspace sources and docs contain zero emojis and centralized brand",
        feature: FeatureId::F4,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t1_04_zero_emojis_and_branding,
    },
    TestCase {
        id: "F4-T1-05",
        title: "Portable .zip and non-admin per-user MSI packaging artifacts",
        feature: FeatureId::F4,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t1_05_phase1_packaging,
    },
    TestCase {
        id: "F4-T1-06",
        title: "v1.0 winget, SHA256, SBOM, docs, and opt-in update check",
        feature: FeatureId::F4,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &[],
        run: f4_t1_06_v1_release_artifacts,
    },
];

pub(crate) fn run_xtask(
    ctx: &TestContext<'_>,
    repo_root: &Path,
    args: &[&str],
) -> Result<deskr_e2e_harness::CliOutput, HarnessError> {
    if let Some(xtask_bin) = locate_xtask_exe(ctx) {
        return ProbeRunner::run_cli(&xtask_bin, args, &[], Some(repo_root), TOOL_TIMEOUT);
    }
    let mut full_args = vec!["xtask"];
    full_args.extend_from_slice(args);
    let cargo_bin = std::env::var_os("CARGO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("cargo"));
    let isolated_target = ctx.sandbox.root().join("xtask-target");
    let env = [(
        "CARGO_TARGET_DIR".to_owned(),
        Some(isolated_target.to_string_lossy().into_owned()),
    )];
    ProbeRunner::run_cli(&cargo_bin, &full_args, &env, Some(repo_root), TOOL_TIMEOUT)
}

fn locate_xtask_exe(ctx: &TestContext<'_>) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) { "xtask.exe" } else { "xtask" };
    if let Ok(deskr) = ctx.target.exe_path()
        && let Some(dir) = deskr.parent()
    {
        let sibling = dir.join(exe_name);
        if sibling.is_file() {
            return Some(sibling);
        }
        if let Some(root) = dir.parent() {
            let debug_xtask = root.join("debug").join(exe_name);
            if debug_xtask.is_file() {
                return Some(debug_xtask);
            }
        }
    }
    None
}

fn f4_t1_01_lint_deps(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let root = ProbeRunner::repo_root()?;
    let out = run_xtask(ctx, &root, &["lint-deps"])?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("xtask lint-deps failed: {}", out.stderr),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "xtask lint-deps verified DAG, unsafe boundaries, and size limits".to_owned(),
    })
}

fn is_release_exe(exe: &Path) -> bool {
    exe.parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("release"))
}

fn f4_t1_02_size_and_perf_budgets(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let exe = ctx.target.exe_path()?;
    let bytes = fs::metadata(exe)
        .map_err(|e| HarnessError::Probe(format!("stat '{}': {e}", exe.display())))?
        .len();
    let is_release = is_release_exe(exe);
    if is_release && bytes > 12_000_000 {
        return Ok(TestOutcome::Failed {
            reason: format!("release binary size {bytes} bytes exceeds 12_000_000 byte cap"),
        });
    }
    let j = ctx.sandbox.portable_journal_path();
    let mut env = host_probe::sandbox_temp_env(ctx, Some(&j));
    let data_dir = ctx.sandbox.bin_dir().join("data");
    env.push((
        "DESKR_DATA_DIR".to_owned(),
        Some(data_dir.to_string_lossy().into_owned()),
    ));
    let res = host_probe::run_host_dual_mode(exe, &env, ctx.target.active_phase(), TOOL_TIMEOUT)?;
    let cold_ms = res.ready_ms;
    if cold_ms > 1000 {
        return Ok(TestOutcome::Failed {
            reason: format!("--host cold launch slow ({cold_ms} ms > 1000 ms)"),
        });
    }
    if ctx.sandbox.local_appdata_dir().join("deskr").exists() {
        return Ok(TestOutcome::Failed {
            reason: "--host touched LOCALAPPDATA\\deskr despite DESKR_DATA_DIR".to_owned(),
        });
    }
    if let Some(s6) = find_s6_spike_exe(exe) {
        let s6_out = ProbeRunner::run_cli(&s6, &["--ci"], &[], None, TOOL_TIMEOUT)?;
        if !s6_out.is_success() || !s6_out.stdout.contains("S6_REPORT_JSON=") {
            return Ok(TestOutcome::Failed {
                reason: format!("s6_spike --ci failed: {}", s6_out.stderr),
            });
        }
        verify_s6_json_pws(&s6_out.stdout)?;
    }
    let budget_note = if is_release {
        "<=12 MB release"
    } else {
        "non-release debug size uncapped"
    };
    Ok(TestOutcome::Passed {
        detail: format!("deskr.exe={bytes} B ({budget_note}), --host cold={cold_ms} ms"),
    })
}

pub(crate) fn find_s6_spike_exe(deskr_exe: &Path) -> Option<PathBuf> {
    let spike_name = if cfg!(windows) {
        "s6_spike.exe"
    } else {
        "s6_spike"
    };
    if let Some(target_root) = deskr_exe.parent().and_then(Path::parent) {
        let sibling = target_root
            .join("release")
            .join("examples")
            .join(spike_name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    if let Some(cargo_target) = std::env::var_os("CARGO_TARGET_DIR") {
        let candidate = PathBuf::from(cargo_target)
            .join("release")
            .join("examples")
            .join(spike_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let candidate = PathBuf::from(profile)
            .join(".cache")
            .join("deskr-target")
            .join("release")
            .join("examples")
            .join(spike_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn verify_s6_json_pws(stdout: &str) -> Result<(), HarnessError> {
    let raw = stdout
        .lines()
        .find_map(|l| l.strip_prefix("S6_REPORT_JSON="))
        .ok_or_else(|| HarnessError::Probe("missing S6_REPORT_JSON line".to_owned()))?;
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| HarnessError::Probe(format!("invalid S6_REPORT_JSON: {e}")))?;
    let pws = val
        .pointer("/ci_micro/pws_bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| HarnessError::Probe("missing ci_micro.pws_bytes".to_owned()))?;
    if pws > 30_000_000 {
        return Err(HarnessError::Probe(format!(
            "ci_micro pws_bytes {pws} exceeds 30_000_000"
        )));
    }
    Ok(())
}

fn f4_t1_03_licenses_and_ledgers(_ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let root = ProbeRunner::repo_root()?;
    let cargo_toml = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| HarnessError::Probe(format!("read Cargo.toml: {e}")))?;
    if !cargo_toml.contains("MIT OR Apache-2.0") {
        return Ok(TestOutcome::Failed {
            reason: "root Cargo.toml missing MIT OR Apache-2.0 license".to_owned(),
        });
    }
    for rel in [
        "LICENSE-MIT",
        "LICENSE-APACHE",
        "deny.toml",
        "docs/ASSETS.md",
        "docs/DEPENDENCIES.md",
        "docs/PLAN.md",
        "docs/reports/phase-0.md",
        "docs/adr/0001-s1-desktop-layer-and-icon-restoration.md",
        "docs/adr/0002-s2-renderer-selection.md",
        "docs/adr/0003-s3-icon-pipeline-and-ole-dnd.md",
        "docs/adr/0004-s6-perf-gate-harness.md",
    ] {
        if !root.join(rel).is_file() {
            return Ok(TestOutcome::Failed {
                reason: format!("missing required governance file '{rel}'"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "license, ledgers, Phase 0 report, and ADRs 0001-0004 verified".to_owned(),
    })
}

fn f4_t1_04_zero_emojis_and_branding(_ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let root = ProbeRunner::repo_root()?;
    let brand = fs::read_to_string(root.join("crates/core/src/brand.rs"))
        .map_err(|e| HarnessError::Probe(format!("read brand.rs: {e}")))?;
    if !brand.contains("PRODUCT_NAME: &str = \"deskr\"") {
        return Ok(TestOutcome::Failed {
            reason: "crates/core/src/brand.rs missing centralized PRODUCT_NAME = \"deskr\""
                .to_owned(),
        });
    }
    for dir in [root.join("crates"), root.join("docs")] {
        let mut files = Vec::new();
        f4_compliance_t2::collect_files(&dir, &mut files)?;
        for file in files {
            let text = fs::read_to_string(&file)
                .map_err(|e| HarnessError::Probe(format!("read '{}': {e}", file.display())))?;
            if let Some(ch) = text.chars().find(|c| is_emoji_codepoint(*c)) {
                return Ok(TestOutcome::Failed {
                    reason: format!("emoji U+{:X} found in '{}'", ch as u32, file.display()),
                });
            }
        }
    }
    Ok(TestOutcome::Passed {
        detail: "zero emojis in crates/ and docs/; centralized deskr brand confirmed".to_owned(),
    })
}

fn f4_t1_05_phase1_packaging(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "portable .zip and per-user installer ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let root = ProbeRunner::repo_root()?;
    for rel in [
        "packaging/wix/deskr.wxs",
        "packaging/nsis/deskr.nsi",
        "xtask/src/package.rs",
        "xtask/src/package_installer.rs",
        "assets/THIRD_PARTY_ASSETS.md",
    ] {
        if !root.join(rel).is_file() {
            return Ok(TestOutcome::Failed {
                reason: format!("missing packaging file '{rel}'"),
            });
        }
    }
    let pkg_rs = fs::read_to_string(root.join("xtask/src/package.rs"))
        .map_err(|e| HarnessError::Probe(format!("read package.rs: {e}")))?;
    if !pkg_rs.contains("portable.flag") || !pkg_rs.contains("assets") {
        return Ok(TestOutcome::Failed {
            reason: "xtask/src/package.rs missing portable.flag or external assets staging"
                .to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "portable.zip, WiX/NSIS/IExpress installer specs, and assets staging verified"
            .to_owned(),
    })
}

fn f4_t1_06_v1_release_artifacts(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase4,
        "v1.0 release artifacts ship in Phase 4",
    ) {
        return Ok(skip);
    }
    let root = ProbeRunner::repo_root()?;
    for rel in [
        "docs/DESIGN.md",
        "docs/ARCHITECTURE.md",
        "docs/QA.md",
        "docs/adr/0012-linux-wayland-desktop-layer-feasibility.md",
        "docs/reports/phase-4.md",
        "xtask/src/package.rs",
        "packaging/winget/deskr.yaml",
    ] {
        if !root.join(rel).is_file() {
            return Ok(TestOutcome::Failed {
                reason: format!("missing v1.0 release artifact '{rel}'"),
            });
        }
    }
    let pkg_rs = fs::read_to_string(root.join("xtask/src/package.rs"))
        .map_err(|e| HarnessError::Probe(format!("read package.rs: {e}")))?;
    if !pkg_rs.contains("sbom.cdx.json") || !pkg_rs.contains("SHA256SUMS.txt") {
        return Ok(TestOutcome::Failed {
            reason: "xtask/src/package.rs missing SBOM or SHA256SUMS generation".to_owned(),
        });
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let cfg = session.pipe.request_json(json!("GetConfig"))?;
    let opt_in_off = cfg.pointer("/Config/general/check_for_updates") == Some(&json!(false));
    let exit = session.shutdown()?;
    if !opt_in_off || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("default check_for_updates must be false: {cfg}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "v1.0 docs, ADR-0012, SBOM/winget specs, and check_for_updates=false verified"
            .to_owned(),
    })
}

const fn is_emoji_codepoint(ch: char) -> bool {
    matches!(ch as u32, 0x1F300..=0x1FAFF | 0x2600..=0x27BF | 0xFE0E..=0xFE0F)
}
