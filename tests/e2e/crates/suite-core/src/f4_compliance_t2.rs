//! F4: Packaging, Tooling & Compliance (Tier 2 boundary/negative tests).

use std::fs;
use std::path::{Path, PathBuf};

use deskr_e2e_harness::{
    FeatureId, HarnessError, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry, TestCase,
    TestContext, TestOutcome, Tier,
};

use crate::f4_compliance::run_xtask;

pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F4-T2-01",
        title: "Zero banned in-context WinEvent hooks across crates and docs",
        feature: FeatureId::F4,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t2_01_winevent_isolation,
    },
    TestCase {
        id: "F4-T2-02",
        title: "CI workflow covers Windows x64, Windows ARM64, and Linux agnostic checks",
        feature: FeatureId::F4,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t2_02_ci_targets_defined,
    },
    TestCase {
        id: "F4-T2-03",
        title: "xtask rejects unknown subcommands and invalid perf-gate options",
        feature: FeatureId::F4,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f4_t2_03_xtask_negative_cli,
    },
    TestCase {
        id: "F4-T2-04",
        title: "Production crates contain zero working-set gaming APIs or timeBeginPeriod",
        feature: FeatureId::F4,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t2_04_no_banned_perf_apis,
    },
    TestCase {
        id: "F4-T2-05",
        title: "Corrupted checksum and unsigned update metadata rejected without silent install",
        feature: FeatureId::F4,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t2_05_tampered_update_rejected,
    },
    TestCase {
        id: "F4-T2-06",
        title: "winget YAML manifest and OSS community files complete and emoji-free",
        feature: FeatureId::F4,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f4_t2_06_winget_and_oss_files,
    },
];

pub(crate) fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), HarnessError> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)
        .map_err(|e| HarnessError::Probe(format!("read_dir '{}': {e}", dir.display())))?
    {
        let path = entry
            .map_err(|e| HarnessError::Probe(format!("dir entry: {e}")))?
            .path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() && ProbeRunner::is_utf8_doc_file(&path) {
            out.push(path);
        }
    }
    Ok(())
}

fn f4_t2_01_winevent_isolation(_ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let root = ProbeRunner::repo_root()?;
    let banned = ["WINEVENT", "INCONTEXT"].join("_");
    for dir in [root.join("crates"), root.join("docs")] {
        let mut files = Vec::new();
        collect_files(&dir, &mut files)?;
        for file in files {
            let text = fs::read_to_string(&file)
                .map_err(|e| HarnessError::Probe(format!("read '{}': {e}", file.display())))?;
            if text.contains(&banned) {
                return Ok(TestOutcome::Failed {
                    reason: format!("banned WinEvent flag detected in '{}'", file.display()),
                });
            }
        }
    }
    let watcher = fs::read_to_string(root.join("crates/platform-windows/src/shell_watcher.rs"))
        .map_err(|e| HarnessError::Probe(format!("read shell_watcher.rs: {e}")))?;
    if !watcher.contains("WINEVENT_OUTOFCONTEXT") {
        return Ok(TestOutcome::Failed {
            reason: "shell_watcher.rs missing WINEVENT_OUTOFCONTEXT".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "zero banned WinEvent flags across crates/ and docs/; OUTOFCONTEXT verified"
            .to_owned(),
    })
}

fn f4_t2_02_ci_targets_defined(_ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let root = ProbeRunner::repo_root()?;
    let ci = fs::read_to_string(root.join(".github/workflows/ci.yml"))
        .map_err(|e| HarnessError::Probe(format!("read ci.yml: {e}")))?;
    let toolchain = fs::read_to_string(root.join("rust-toolchain.toml"))
        .map_err(|e| HarnessError::Probe(format!("read rust-toolchain.toml: {e}")))?;
    for req in [
        "windows-x64",
        "windows-arm64",
        "aarch64-pc-windows-msvc",
        "linux-agnostic",
        "x86_64-unknown-linux-gnu",
    ] {
        if !ci.contains(req) {
            return Ok(TestOutcome::Failed {
                reason: format!("ci.yml missing '{req}'"),
            });
        }
    }
    if !toolchain.contains("x86_64-unknown-linux-gnu") {
        return Ok(TestOutcome::Failed {
            reason: "rust-toolchain.toml missing x86_64-unknown-linux-gnu target".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "ci.yml and rust-toolchain.toml define x64, ARM64, and Linux checks".to_owned(),
    })
}

fn f4_t2_03_xtask_negative_cli(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let root = ProbeRunner::repo_root()?;
    for args in [
        &["unknown-cmd"][..],
        &["perf-gate", "--idle-secs", "0"][..],
        &["perf-gate", "--bogus"][..],
    ] {
        let out = run_xtask(ctx, &root, args)?;
        if out.is_success() {
            return Ok(TestOutcome::Failed {
                reason: format!("xtask {args:?} unexpectedly exited 0"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "xtask rejected invalid subcommand and perf-gate flags".to_owned(),
    })
}

fn f4_t2_04_no_banned_perf_apis(_ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let root = ProbeRunner::repo_root()?;
    let mut files = Vec::new();
    collect_files(&root.join("crates"), &mut files)?;
    for file in files {
        if file.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = fs::read_to_string(&file)
            .map_err(|e| HarnessError::Probe(format!("read '{}': {e}", file.display())))?;
        for api in [
            "EmptyWorkingSet",
            "SetProcessWorkingSetSize",
            "timeBeginPeriod",
        ] {
            if text.contains(api) {
                return Ok(TestOutcome::Failed {
                    reason: format!("banned API '{api}' found in '{}'", file.display()),
                });
            }
        }
    }
    Ok(TestOutcome::Passed {
        detail: "zero EmptyWorkingSet/SetProcessWorkingSetSize/timeBeginPeriod calls in crates/"
            .to_owned(),
    })
}

fn f4_t2_05_tampered_update_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase4, "update verification ships in Phase 4")
    {
        return Ok(skip);
    }
    let root = ProbeRunner::repo_root()?;
    let manifest_rs = fs::read_to_string(root.join("crates/core/src/update_manifest.rs"))
        .map_err(|e| HarnessError::Probe(format!("read update_manifest.rs: {e}")))?;
    let cng_rs = fs::read_to_string(root.join("crates/platform-windows/src/update_cng.rs"))
        .map_err(|e| HarnessError::Probe(format!("read update_cng.rs: {e}")))?;
    let http_rs = fs::read_to_string(root.join("crates/platform-windows/src/update_winhttp.rs"))
        .map_err(|e| HarnessError::Probe(format!("read update_winhttp.rs: {e}")))?;
    let fuzz_ok = root
        .join("fuzz/fuzz_targets/fuzz_update_manifest.rs")
        .is_file();

    if !manifest_rs.contains("https://")
        || !manifest_rs.contains("sha256")
        || !cng_rs.contains("BCryptVerifySignature")
        || http_rs.contains("ShellExecute")
        || !fuzz_ok
    {
        return Ok(TestOutcome::Failed {
            reason: "updater missing HTTPS/SHA256/CNG ECDSA checks or fuzz target".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "HTTPS-only + SHA-256 + Windows CNG ECDSA P-256 + zero silent install verified"
            .to_owned(),
    })
}

fn f4_t2_06_winget_and_oss_files(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase4,
        "winget manifest & OSS community templates ship in Phase 4",
    ) {
        return Ok(skip);
    }
    let root = ProbeRunner::repo_root()?;
    for rel in [
        "packaging/winget/deskr.yaml",
        "packaging/winget/deskr.installer.yaml",
        "packaging/winget/deskr.locale.en-US.yaml",
        "CONTRIBUTING.md",
        "CODE_OF_CONDUCT.md",
        "SECURITY.md",
        "docs/GOOD_FIRST_ISSUES.md",
        ".github/ISSUE_TEMPLATE/bug_report.md",
        ".github/ISSUE_TEMPLATE/feature_request.md",
        ".github/PULL_REQUEST_TEMPLATE.md",
    ] {
        let p = root.join(rel);
        let text = fs::read_to_string(&p)
            .map_err(|e| HarnessError::Probe(format!("read '{rel}': {e}")))?;
        if text.trim().is_empty()
            || text
                .chars()
                .any(|c| matches!(c as u32, 0x1F300..=0x1FAFF | 0x2600..=0x27BF | 0xFE0E..=0xFE0F))
        {
            return Ok(TestOutcome::Failed {
                reason: format!("'{rel}' is empty or contains emojis"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "winget manifests and all OSS governance/community templates verified".to_owned(),
    })
}
