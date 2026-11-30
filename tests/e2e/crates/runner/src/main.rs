#![forbid(unsafe_code)]
//! CLI entrypoint for executing `deskr` opaque-box E2E test suites.

mod cli;
mod self_test;

use std::fs;
use std::process::ExitCode;

use deskr_e2e_harness::{DeskrTarget, FixtureStore, SuiteRegistry, execute_suite};

use cli::{RunnerOptions, help_text, parse_args};

fn build_registry() -> SuiteRegistry {
    let mut registry = SuiteRegistry::new();
    deskr_e2e_suite_core::register(&mut registry);
    deskr_e2e_suite_boxes::register(&mut registry);
    deskr_e2e_suite_visual_widgets::register(&mut registry);
    deskr_e2e_suite_island_ext_a11y::register(&mut registry);
    deskr_e2e_suite_cross_workloads::register(&mut registry);
    registry
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(2)
        }
    }
}

fn run() -> anyhow::Result<bool> {
    let opts = parse_args(std::env::args().skip(1))?;
    if opts.help {
        println!("{}", help_text());
        return Ok(true);
    }

    let registry = build_registry();
    let fixtures = FixtureStore::discover()?;

    if opts.self_test {
        self_test::run_all(&registry, &fixtures)?;
        return Ok(true);
    }
    if opts.list {
        print_list(&registry, &opts);
        return Ok(true);
    }

    let target = DeskrTarget::discover(opts.deskr_bin.as_deref(), opts.phase, opts.dry_run)?;
    let report = execute_suite(&registry, &target, &fixtures, &opts.to_filter())?;
    print!("{}", report.format_text());

    if let Some(json_path) = opts.json_out.as_deref() {
        let pretty = report.to_json_pretty()?;
        if let Some(parent) = json_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        fs::write(json_path, pretty)?;
    }

    Ok(report.is_success(opts.strict))
}

fn print_list(registry: &SuiteRegistry, opts: &RunnerOptions) {
    let filter = opts.to_filter();
    for case in registry.cases().iter().filter(|c| filter.matches(c)) {
        println!(
            "{} | {} | {} | {} | {}",
            case.id, case.feature, case.tier, case.min_phase, case.title
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_e2e_harness::{FeatureId, PhaseTarget, Tier};

    #[test]
    fn registry_registers_all_suites_and_passes_self_test() {
        let registry = build_registry();
        let fixtures = FixtureStore::discover().expect("discover fixtures");
        self_test::run_all(&registry, &fixtures).expect("self_test must pass");
    }

    #[test]
    fn cli_parses_feature_and_tier_filters() {
        let opts = parse_args([
            "--phase".into(),
            "0".into(),
            "--tier".into(),
            "2".into(),
            "--feature".into(),
            "F2".into(),
            "--list".into(),
        ])
        .expect("parse args");
        assert_eq!(opts.phase, PhaseTarget::Phase0);
        assert_eq!(opts.tier, Some(Tier::Tier2Boundary));
        assert!(opts.features.contains(&FeatureId::F2));
        assert!(opts.list);
    }

    #[test]
    fn cli_filters_tiers_and_enforces_full_coverage() {
        let registry = build_registry();
        registry
            .validate_full_coverage()
            .expect("full v1.0 coverage >= 183 must pass");
        assert!(registry.cases().len() >= 183);

        let opts_t3 = parse_args(["--tier".into(), "3".into(), "--list".into()]).expect("tier 3");
        let opts_t4 = parse_args(["--tier".into(), "4".into(), "--list".into()]).expect("tier 4");
        let opts_t5 = parse_args(["--tier".into(), "5".into(), "--list".into()]).expect("tier 5");
        let f3 = opts_t3.to_filter();
        let f4 = opts_t4.to_filter();
        let f5 = opts_t5.to_filter();
        let t3_count = registry.cases().iter().filter(|c| f3.matches(c)).count();
        let t4_count = registry.cases().iter().filter(|c| f4.matches(c)).count();
        let t5_count = registry.cases().iter().filter(|c| f5.matches(c)).count();
        assert!(t3_count >= 15, "Tier 3 count {t3_count} < 15");
        assert!(t4_count >= 8, "Tier 4 count {t4_count} < 8");
        assert!(t5_count >= 10, "Tier 5 count {t5_count} < 10");
    }
}
