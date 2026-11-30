use std::fs;
use std::path::PathBuf;

use crate::{
    DeskrTarget, FeatureId, FixtureStore, PhaseTarget, ProbeMode, RunFilter, RunReport, SandboxEnv,
    SuiteRegistry, TestCase, TestContext, TestOutcome, Tier, execute_suite,
};

fn dummy_pass(_ctx: &TestContext<'_>) -> Result<TestOutcome, crate::HarnessError> {
    Ok(TestOutcome::Passed {
        detail: "ok".to_owned(),
    })
}

fn gated_phase1(ctx: &TestContext<'_>) -> Result<TestOutcome, crate::HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "needs phase 1") {
        return Ok(skip);
    }
    Ok(TestOutcome::Passed {
        detail: "phase 1 live".to_owned(),
    })
}

#[test]
fn sandbox_creates_isolated_dirs_and_drops_cleanly() {
    let root_path: PathBuf;
    {
        let sb = SandboxEnv::new("unit-sb").expect("create sandbox");
        root_path = sb.root().to_path_buf();
        assert!(root_path.is_dir());
        assert!(sb.bin_dir().is_dir());
        assert!(sb.local_appdata_dir().is_dir());
        let flag = sb.enable_portable_flag().expect("write portable.flag");
        assert!(flag.is_file());
        assert!(sb.portable_journal_path().starts_with(sb.bin_dir()));
        assert!(sb.journal_path().starts_with(sb.local_appdata_dir()));
    }
    assert!(
        !root_path.exists(),
        "sandbox root '{}' should be deleted on Drop",
        root_path.display()
    );
}

#[test]
fn capability_gating_skips_future_phases_and_runs_enabled_phases() {
    let p0 = DeskrTarget::for_testing(None, PhaseTarget::Phase0, false);
    assert!(p0.supports(PhaseTarget::Phase0));
    assert!(!p0.supports(PhaseTarget::Phase1));
    assert!(matches!(
        p0.gate_or_ok(PhaseTarget::Phase1, "phase 1 feature"),
        Some(TestOutcome::SkippedCapability {
            required_phase: PhaseTarget::Phase1,
            ..
        })
    ));

    let p1 = DeskrTarget::for_testing(None, PhaseTarget::Phase1, false);
    assert!(
        p1.gate_or_ok(PhaseTarget::Phase1, "phase 1 feature")
            .is_none()
    );
}

#[test]
fn registry_rejects_duplicate_ids_and_validates_execution() {
    let mut reg = SuiteRegistry::new();
    let case = TestCase {
        id: "F1-T1-01",
        title: "sample",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: dummy_pass,
    };
    reg.register(case);
    reg.register(case);
    assert!(reg.validate_integrity().is_err());
}

#[test]
fn dry_run_and_phase_gating_produce_deterministic_report() {
    let mut reg = SuiteRegistry::new();
    reg.register(TestCase {
        id: "F1-T1-01",
        title: "p0 case",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &["m1/config_valid.toml", "m1/config_invalid.toml"],
        run: dummy_pass,
    });
    reg.register(TestCase {
        id: "F1-T1-02",
        title: "p1 case",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe],
        fixture_deps: &[],
        run: gated_phase1,
    });

    let fixtures = FixtureStore::discover().expect("discover fixtures");
    let dry_target = DeskrTarget::discover(None, PhaseTarget::Phase0, true).expect("dry target");
    let dry_report =
        execute_suite(&reg, &dry_target, &fixtures, &RunFilter::default()).expect("dry run");
    assert_eq!(dry_report.total, 2);
    assert_eq!(dry_report.passed, 2);
    assert!(dry_report.is_success(true));

    let live_target = DeskrTarget::for_testing(None, PhaseTarget::Phase0, false);
    let live_report =
        execute_suite(&reg, &live_target, &fixtures, &RunFilter::default()).expect("live run");
    assert_eq!(live_report.passed, 1);
    assert_eq!(live_report.skipped_capability, 1);
    assert!(live_report.is_success(false));
    assert!(!live_report.is_success(true));

    let json = live_report.to_json_pretty().expect("json");
    let roundtrip: RunReport = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(roundtrip, live_report);
}

#[test]
fn fixture_store_rejects_missing_or_corrupt_positive_fixtures() {
    let sb = SandboxEnv::new("fixture-neg").expect("sandbox");
    let fix_dir = sb.root().join("fix");
    fs::create_dir_all(&fix_dir).expect("mkdir");
    fs::write(fix_dir.join("good.toml"), "a = 1\n").expect("write good");
    fs::write(fix_dir.join("bad_positive.toml"), "[broken").expect("write bad");
    fs::write(fix_dir.join("journal_corrupt.json"), "{broken").expect("write corrupt");

    let store = FixtureStore::from_root(fix_dir);
    assert!(store.validate_fixture("good.toml").is_ok());
    assert!(store.validate_fixture("journal_corrupt.json").is_ok());
    assert!(store.validate_fixture("bad_positive.toml").is_err());
    assert!(store.validate_fixture("missing.toml").is_err());
}

#[test]
fn run_cli_drains_large_stdout_and_stderr_concurrently_without_deadlock() {
    use std::process::Command;
    use std::time::Duration;

    let sb = SandboxEnv::new("pipe-drain-16k").expect("sandbox");
    let src = sb.root().join("emit_pipes.rs");
    let exe = sb.root().join(if cfg!(windows) {
        "emit_pipes.exe"
    } else {
        "emit_pipes"
    });
    std::fs::write(
        &src,
        "use std::io::Write; fn main() { let out = \"O\".repeat(12 * 1024); let err = \"E\".repeat(12 * 1024); std::io::stdout().write_all(out.as_bytes()).unwrap(); std::io::stderr().write_all(err.as_bytes()).unwrap(); }\n",
    )
    .expect("write rust emitter");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let status = Command::new(rustc)
        .args(["--edition", "2021", "-o"])
        .arg(&exe)
        .arg(&src)
        .status()
        .expect("compile pipe emitter");
    assert!(status.success(), "rustc failed");

    let out = crate::ProbeRunner::run_cli(&exe, &[], &[], None, Duration::from_secs(5))
        .expect("run_cli must not deadlock");
    assert!(out.is_success());
    assert_eq!(out.stdout.len(), 12 * 1024);
    assert_eq!(out.stderr.len(), 12 * 1024);
    assert!(out.stdout.len() + out.stderr.len() > 16 * 1024);
}

#[cfg(windows)]
#[test]
fn sandbox_drop_clears_readonly_and_removes_junction_without_mutating_external_target() {
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    let ext_sb = SandboxEnv::new("sb-ext-target").expect("ext sandbox");
    let ext_dir = ext_sb.root().join("external");
    fs::create_dir_all(&ext_dir).expect("mkdir ext");
    let sentinel = ext_dir.join("sentinel.txt");
    fs::write(&sentinel, b"must stay untouched").expect("write sentinel");
    let set_rhs = Command::new("attrib")
        .args(["+R", "+H", "+S"])
        .arg(&sentinel)
        .status()
        .expect("attrib +R +H +S sentinel");
    assert!(set_rhs.success());

    let inner_root: PathBuf;
    {
        let sb = SandboxEnv::new("sb-ro-junction").expect("sandbox");
        inner_root = sb.root().to_path_buf();
        let ro_dir = sb.userprofile_dir().join("Favorites");
        fs::create_dir_all(&ro_dir).expect("mkdir ro_dir");
        let ini = ro_dir.join("desktop.ini");
        fs::write(&ini, b"[ShellClassInfo]\n").expect("write desktop.ini");
        let _ = Command::new("attrib")
            .args(["+R", "+H", "+S"])
            .arg(&ini)
            .status();
        let _ = Command::new("attrib")
            .args(["+R", "+S"])
            .arg(&ro_dir)
            .status();

        let junction = sb.userprofile_dir().join("ext_junction");
        let mk = Command::new("cmd")
            .raw_arg(format!(
                "/C mklink /J \"{}\" \"{}\"",
                junction.display(),
                ext_dir.display()
            ))
            .status()
            .expect("mklink /J");
        assert!(mk.success());
    }

    assert!(!inner_root.exists(), "sandbox root must be deleted on Drop");
    assert!(sentinel.is_file(), "external sentinel must remain intact");
    let attrs = fs::metadata(&sentinel)
        .expect("sentinel meta")
        .file_attributes()
        & 0x07;
    assert_eq!(attrs, 0x07, "external sentinel +R +H +S must be preserved");
}

#[test]
fn registry_validate_full_coverage_passes_at_183_and_rejects_missing_tiers() {
    let mut reg = SuiteRegistry::new();
    let mut leaked_ids: Vec<&'static str> = Vec::new();
    for feature in FeatureId::ALL {
        for (tier, count) in [
            (Tier::Tier1Feature, 5usize),
            (Tier::Tier2Boundary, 5usize),
            (Tier::Tier3Pairwise, 1usize),
        ] {
            for idx in 0..count {
                let id: &'static str =
                    Box::leak(format!("{feature}-{tier}-{idx}").into_boxed_str());
                leaked_ids.push(id);
                reg.register(TestCase {
                    id,
                    title: "synthetic coverage case",
                    feature,
                    tier,
                    min_phase: PhaseTarget::Phase0,
                    probe_modes: &[ProbeMode::Cli],
                    fixture_deps: &[],
                    run: dummy_pass,
                });
            }
        }
    }
    assert!(
        reg.validate_full_coverage().is_err(),
        "must fail when Tier 4 < 8 and Tier 5 < 10"
    );

    for idx in 0..8 {
        let id: &'static str = Box::leak(format!("T4-{idx}").into_boxed_str());
        leaked_ids.push(id);
        reg.register(TestCase {
            id,
            title: "synthetic workload",
            feature: FeatureId::F1,
            tier: Tier::Tier4Workload,
            min_phase: PhaseTarget::Phase0,
            probe_modes: &[ProbeMode::Cli],
            fixture_deps: &[],
            run: dummy_pass,
        });
    }
    assert!(
        reg.validate_full_coverage().is_err(),
        "must fail when Tier 5 < 10"
    );

    for idx in 0..10 {
        let id: &'static str = Box::leak(format!("T5-{idx}").into_boxed_str());
        leaked_ids.push(id);
        reg.register(TestCase {
            id,
            title: "synthetic adversarial",
            feature: FeatureId::F3,
            tier: Tier::Tier5Adversarial,
            min_phase: PhaseTarget::Phase0,
            probe_modes: &[ProbeMode::IpcPipe],
            fixture_deps: &[],
            run: dummy_pass,
        });
    }
    assert_eq!(reg.cases().len(), 183);
    reg.validate_full_coverage()
        .expect("183 exact threshold coverage must pass");
    assert_eq!(leaked_ids.len(), 183);
}
