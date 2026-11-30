#![forbid(unsafe_code)]
//! Tier 3 pairwise (`T3-01`..`T3-15`), Tier 4 workload (`T4-01`..`T4-08`),
//! and Tier 5 adversarial (`T5-01`..`T5-10`) suite for `deskr` v1.0.

mod helpers;
mod ipc_client;
mod ipc_frame;
mod ipc_types;
mod tier3_pairwise_mid;
mod tier3_pairwise_p1;
mod tier3_pairwise_p2;
mod tier3_phase0;
mod tier4_workloads_a;
mod tier4_workloads_b;
mod tier5_adversarial_a;
mod tier5_adversarial_b;

use deskr_e2e_harness::SuiteRegistry;

/// Registers all Tier 3 pairwise, Tier 4 workload, and Tier 5 adversarial cases into `registry`.
pub fn register(registry: &mut SuiteRegistry) {
    tier3_phase0::register(registry);
    tier3_pairwise_p1::register(registry);
    tier3_pairwise_p2::register(registry);
    tier3_pairwise_mid::register(registry);
    tier4_workloads_a::register(registry);
    tier4_workloads_b::register(registry);
    tier5_adversarial_a::register(registry);
    tier5_adversarial_b::register(registry);
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;

    use deskr_e2e_harness::{
        DeskrTarget, FeatureId, FixtureStore, PhaseTarget, RunFilter, TestOutcome, Tier,
        execute_suite,
    };

    use super::*;

    #[test]
    fn registers_15_t3_8_t4_and_10_t5_covering_all_15_v1_features() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        registry
            .validate_integrity()
            .expect("cross-workloads registry integrity must pass");

        let mut t3_per_feature: BTreeMap<FeatureId, usize> = BTreeMap::new();
        let (mut t3_total, mut t4_total, mut t5_total) = (0usize, 0usize, 0usize);
        for case in registry.cases() {
            match case.tier {
                Tier::Tier3Pairwise => {
                    t3_total += 1;
                    *t3_per_feature.entry(case.feature).or_insert(0) += 1;
                }
                Tier::Tier4Workload => t4_total += 1,
                Tier::Tier5Adversarial => t5_total += 1,
                Tier::Tier1Feature | Tier::Tier2Boundary => {
                    panic!("unexpected T1/T2 in suite-cross-workloads: {}", case.id);
                }
            }
        }
        assert_eq!(t3_total, 15, "expected 15 Tier 3 pairwise cases");
        assert_eq!(t4_total, 8, "expected 8 Tier 4 workload cases");
        assert_eq!(t5_total, 10, "expected 10 Tier 5 adversarial cases");
        assert_eq!(registry.cases().len(), 33);

        for feature in FeatureId::ALL {
            let count = t3_per_feature.get(&feature).copied().unwrap_or(0);
            assert!(
                count >= 1,
                "feature {feature} missing primary Tier 3 pairwise case"
            );
        }
    }

    #[test]
    fn all_m5_fixtures_are_valid_emoji_free_and_100_percent_referenced() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");

        let mut referenced_m5 = BTreeSet::new();
        for case in registry.cases() {
            for dep in case.fixture_deps {
                fixtures.validate_fixture(dep).expect("validate fixture");
                if dep.starts_with("m5/") {
                    referenced_m5.insert(*dep);
                }
            }
        }

        let m5_dir = fixtures.root().join("m5");
        let entries: Vec<String> = std::fs::read_dir(&m5_dir)
            .expect("read fixtures/m5")
            .map(|e| {
                let name = e.expect("dir entry").file_name();
                format!("m5/{}", name.to_string_lossy())
            })
            .collect();
        assert_eq!(entries.len(), 9, "expected 9 v1.0 m5 fixtures");
        let banned = ["WINEVENT", "INCONTEXT"].join("_");
        for rel in &entries {
            fixtures.validate_fixture(rel).expect("validate m5 file");
            assert!(
                referenced_m5.contains(rel.as_str()),
                "unreferenced m5 fixture: {rel}"
            );
            let text = fixtures.read_text(rel).expect("read m5 text");
            assert!(!text.contains(&banned), "banned literal in {rel}");
            assert!(
                !text.chars().any(helpers::is_emoji_codepoint),
                "emoji found in {rel}"
            );
        }
    }

    #[test]
    fn dry_run_strict_phase4_passes_all_33_cases() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");
        let target = DeskrTarget::discover(None, PhaseTarget::Phase4, true).expect("dry target");
        let report = execute_suite(&registry, &target, &fixtures, &RunFilter::default())
            .expect("execute dry-run");
        assert!(report.is_success(true), "{}", report.format_text());
        assert_eq!((report.total, report.passed, report.failed), (33, 33, 0));
    }

    #[test]
    fn phase0_gating_skips_all_29_later_phase_cases() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");

        let mut later_only = SuiteRegistry::new();
        for case in registry.cases() {
            if case.min_phase != PhaseTarget::Phase0 {
                later_only.register(*case);
            }
        }
        let target = DeskrTarget::for_testing(None, PhaseTarget::Phase0, false);
        let report = execute_suite(&later_only, &target, &fixtures, &RunFilter::default())
            .expect("execute phase0 gating");
        assert_eq!(
            (report.total, report.skipped_capability, report.failed),
            (29, 29, 0)
        );
        assert!(
            report
                .cases
                .iter()
                .all(|c| matches!(c.outcome, TestOutcome::SkippedCapability { .. }))
        );
    }

    #[test]
    fn live_phase4_probe_when_binary_available() {
        let Some(bin) = std::env::var_os("DESKR_BIN").map(PathBuf::from) else {
            return;
        };
        if !bin.is_file() {
            return;
        }
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");
        let target = DeskrTarget::discover(Some(&bin), PhaseTarget::Phase4, false)
            .expect("discover deskr.exe");
        let report = execute_suite(&registry, &target, &fixtures, &RunFilter::default())
            .expect("live execute_suite");
        assert_eq!(
            report.failed, 0,
            "unexpected cross-workloads live failures: {:#?}",
            report.cases
        );
        assert_eq!(report.passed, 33);
    }
}
