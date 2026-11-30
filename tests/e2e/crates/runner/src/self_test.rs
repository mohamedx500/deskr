//! Internal verification checks executed by `--self-test`.

use std::fs;
use std::path::PathBuf;

use anyhow::bail;
use deskr_e2e_harness::{
    DeskrTarget, FeatureId, FixtureStore, PhaseTarget, RunFilter, RunReport, SandboxEnv,
    SuiteRegistry, TestOutcome, Tier, execute_suite,
};

use crate::cli::{RunnerOptions, parse_args};

/// Runs all harness, CLI, sandbox, capability gating, fixture, and coverage checks.
pub fn run_all(registry: &SuiteRegistry, fixtures: &FixtureStore) -> anyhow::Result<()> {
    verify_cli_parsing()?;
    verify_sandbox_isolation()?;
    verify_capability_gating()?;
    verify_fixtures(registry, fixtures)?;
    verify_full_coverage(registry)?;
    verify_dry_run_execution(registry, fixtures)?;
    verify_no_forbidden_literal(registry)?;
    println!(
        "self-test: all checks passed ({} registered test cases)",
        registry.cases().len()
    );
    Ok(())
}

fn verify_cli_parsing() -> anyhow::Result<()> {
    let parsed = parse_args([
        "--deskr-bin".into(),
        "C:\\bin\\deskr.exe".into(),
        "--phase".into(),
        "2".into(),
        "--tier".into(),
        "1".into(),
        "--feature".into(),
        "F1".into(),
        "--feature".into(),
        "F4".into(),
        "--dry-run".into(),
        "--strict".into(),
    ])?;
    if parsed.phase != PhaseTarget::Phase2
        || parsed.tier != Some(Tier::Tier1Feature)
        || parsed.features.len() != 2
        || !parsed.dry_run
        || !parsed.strict
    {
        bail!("CLI parser produced unexpected RunnerOptions: {parsed:?}");
    }
    let all_phase = parse_args([
        "--phase".into(),
        "all".into(),
        "--tier".into(),
        "all".into(),
    ])?;
    if all_phase.phase != PhaseTarget::Phase4 || all_phase.tier.is_some() {
        bail!("--phase all / --tier all parsing failed");
    }
    let tier5 = parse_args(["--tier".into(), "5".into()])?;
    if tier5.tier != Some(Tier::Tier5Adversarial) {
        bail!("--tier 5 parsing failed");
    }
    if parse_args(["--unknown".into()]).is_ok() {
        bail!("CLI parser accepted unknown flag");
    }
    if RunnerOptions::default().phase != PhaseTarget::Phase0 {
        bail!("default phase must be Phase0");
    }
    Ok(())
}

fn verify_sandbox_isolation() -> anyhow::Result<()> {
    let root_path: PathBuf;
    {
        let sb = SandboxEnv::new("self-test")?;
        root_path = sb.root().to_path_buf();
        if !root_path.is_dir() || !sb.bin_dir().is_dir() || !sb.local_appdata_dir().is_dir() {
            bail!("sandbox layout incomplete");
        }
        let flag = sb.enable_portable_flag()?;
        if !flag.is_file() {
            bail!("portable.flag was not created inside sandbox");
        }
        let env = sb.child_env_pairs(None);
        if !env
            .iter()
            .any(|(k, v)| k == "DESKR_JOURNAL_PATH" && v.is_none())
        {
            bail!("child_env_pairs(None) must explicitly unset DESKR_JOURNAL_PATH");
        }
    }
    if root_path.exists() {
        bail!(
            "sandbox Drop cleanup left directory behind: {}",
            root_path.display()
        );
    }
    Ok(())
}

fn verify_capability_gating() -> anyhow::Result<()> {
    let p0 = DeskrTarget::for_testing(None, PhaseTarget::Phase0, false);
    if p0.gate_or_ok(PhaseTarget::Phase0, "p0").is_some() {
        bail!("Phase0 gate unexpectedly skipped on Phase0 target");
    }
    let Some(TestOutcome::SkippedCapability { required_phase, .. }) =
        p0.gate_or_ok(PhaseTarget::Phase1, "needs p1")
    else {
        bail!("Phase1 gate did not return SkippedCapability on Phase0 target");
    };
    if required_phase != PhaseTarget::Phase1 {
        bail!("unexpected required_phase in SkippedCapability: {required_phase}");
    }
    let p2 = DeskrTarget::for_testing(None, PhaseTarget::Phase2, false);
    if p2.gate_or_ok(PhaseTarget::Phase2, "p2").is_some() {
        bail!("Phase2 gate skipped on Phase2 target");
    }
    Ok(())
}

fn verify_fixtures(registry: &SuiteRegistry, fixtures: &FixtureStore) -> anyhow::Result<()> {
    for subdir in ["m1", "m2", "m3", "m4", "m5"] {
        let dir = fixtures.root().join(subdir);
        if !dir.is_dir() {
            bail!("missing fixture subdirectory '{subdir}/'");
        }
        let mut count = 0usize;
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.path().is_file() {
                let rel = format!("{subdir}/{}", entry.file_name().to_string_lossy());
                fixtures.validate_fixture(&rel)?;
                count += 1;
            }
        }
        if count == 0 {
            bail!("fixture subdirectory '{subdir}/' is empty");
        }
    }
    for case in registry.cases() {
        for dep in case.fixture_deps {
            fixtures.validate_fixture(dep)?;
        }
    }
    Ok(())
}

fn verify_full_coverage(registry: &SuiteRegistry) -> anyhow::Result<()> {
    registry.validate_full_coverage()?;
    let (mut total_t1, mut total_t2, mut total_t3, mut total_t4, mut total_t5) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for f in FeatureId::ALL {
        let count_tier = |tier| {
            registry
                .cases()
                .iter()
                .filter(|c| c.feature == f && c.tier == tier)
                .count()
        };
        let t1 = count_tier(Tier::Tier1Feature);
        let t2 = count_tier(Tier::Tier2Boundary);
        let t3 = count_tier(Tier::Tier3Pairwise);
        let t4 = count_tier(Tier::Tier4Workload);
        let t5 = count_tier(Tier::Tier5Adversarial);
        if t1 < 5 || t2 < 5 || t3 < 1 {
            bail!("coverage violation for {f}: T1={t1} T2={t2} T3={t3}");
        }
        total_t1 += t1;
        total_t2 += t2;
        total_t3 += t3;
        total_t4 += t4;
        total_t5 += t5;
    }
    if total_t1 < 75
        || total_t2 < 75
        || total_t3 < 15
        || total_t4 < 8
        || total_t5 < 10
        || registry.cases().len() < 183
    {
        bail!(
            "global coverage threshold violation: total={} T1={total_t1} T2={total_t2} T3={total_t3} T4={total_t4} T5={total_t5}",
            registry.cases().len()
        );
    }
    Ok(())
}

fn verify_dry_run_execution(
    registry: &SuiteRegistry,
    fixtures: &FixtureStore,
) -> anyhow::Result<()> {
    let target = DeskrTarget::discover(None, PhaseTarget::Phase4, true)?;
    let report = execute_suite(registry, &target, fixtures, &RunFilter::default())?;
    if !report.is_success(true) || report.total < 183 {
        bail!(
            "dry-run failed self-test: total={} passed={} failed={} skipped={}",
            report.total,
            report.passed,
            report.failed,
            report.skipped_capability
        );
    }
    let json = report.to_json_pretty()?;
    let decoded: RunReport = serde_json::from_str(&json)?;
    if decoded != report {
        bail!("RunReport JSON round-trip mismatch");
    }
    Ok(())
}

fn verify_no_forbidden_literal(registry: &SuiteRegistry) -> anyhow::Result<()> {
    let banned = ["WINEVENT", "INCONTEXT"].join("_");
    for case in registry.cases() {
        if case.title.contains(&banned) || case.id.contains(&banned) {
            bail!("forbidden identifier found in case metadata '{}'", case.id);
        }
    }
    Ok(())
}
