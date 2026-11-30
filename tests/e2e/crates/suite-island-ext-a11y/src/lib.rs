#![forbid(unsafe_code)]
//! Area D (`F19`) opaque-box E2E test suite for `deskr` v1.0:
//! Accessibility, Win32 UI Automation, Keyboard Navigation, and Arabic RTL Localization.

mod f19_a11y_rtl;
mod f19_a11y_rtl_t2;
mod f19_helpers;
mod f19_phase0_checks;
mod helpers;
mod helpers_json;
#[cfg(test)]
mod unit_checks;

use deskr_e2e_harness::{FeatureId, SuiteRegistry};

/// Active v1.0 feature IDs in Area D (`F19`).
pub const AREA_D: [FeatureId; 1] = [FeatureId::F19];

/// Registers all Area D (`F19`) Tier 1 and Tier 2 test cases into `registry`.
pub fn register(registry: &mut SuiteRegistry) {
    f19_a11y_rtl::register(registry);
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
    fn area_d_registers_12_f19_cases_and_validates_all_m4_fixtures() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        registry
            .validate_integrity()
            .expect("area D registry integrity must pass");

        let banned = ["WINEVENT", "INCONTEXT"].join("_");
        let mut counts: BTreeMap<FeatureId, (usize, usize)> = BTreeMap::new();
        let mut referenced_m4 = BTreeSet::new();
        let fixtures = FixtureStore::discover().expect("discover fixtures");

        for case in registry.cases() {
            assert_eq!(case.feature, FeatureId::F19);
            assert!(!case.probe_modes.is_empty());
            assert!(!case.id.contains(&banned) && !case.title.contains(&banned));
            let entry = counts.entry(case.feature).or_insert((0, 0));
            match case.tier {
                Tier::Tier1Feature => entry.0 += 1,
                Tier::Tier2Boundary => entry.1 += 1,
                Tier::Tier3Pairwise | Tier::Tier4Workload | Tier::Tier5Adversarial => {
                    panic!("unexpected tier in suite-island-ext-a11y: {:?}", case.tier);
                }
            }
            for &dep in case.fixture_deps {
                fixtures.validate_fixture(dep).expect("fixture valid");
                referenced_m4.insert(dep.to_owned());
            }
        }

        assert_eq!(registry.cases().len(), 12);
        assert_eq!(counts.get(&FeatureId::F19), Some(&(6, 6)));

        let m4_dir = fixtures.root().join("m4");
        let mut m4_count = 0usize;
        for entry in std::fs::read_dir(&m4_dir).expect("read m4 dir").flatten() {
            let rel = format!("m4/{}", entry.file_name().to_string_lossy());
            fixtures.validate_fixture(&rel).expect("validate m4");
            assert!(referenced_m4.contains(&rel), "unreferenced {rel}");
            m4_count += 1;
        }
        assert_eq!(m4_count, 1);
    }

    #[test]
    fn dry_run_strict_phase4_passes_all_12_cases() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");
        let target =
            DeskrTarget::discover(None, PhaseTarget::Phase4, true).expect("dry-run target");
        let report = execute_suite(&registry, &target, &fixtures, &RunFilter::default())
            .expect("execute dry-run suite");
        assert!(report.is_success(true), "{}", report.format_text());
        assert_eq!((report.total, report.passed, report.failed), (12, 12, 0));
    }

    #[test]
    fn phase0_gating_runs_3_phase0_cases_and_skips_9_phase4_cases() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");
        let target = DeskrTarget::for_testing(None, PhaseTarget::Phase0, false);
        let report = execute_suite(&registry, &target, &fixtures, &RunFilter::default())
            .expect("execute phase0 suite");
        let skipped = report
            .cases
            .iter()
            .filter(|c| matches!(c.outcome, TestOutcome::SkippedCapability { .. }))
            .count();
        assert_eq!(skipped, 9);
    }

    #[test]
    fn helpers_enforce_wcag_rtl_and_emoji_rules() {
        assert!(helpers::wcag_contrast_ratio([255, 255, 255], [0, 0, 0]) > 20.0);
        assert!(helpers::wcag_contrast_ratio([76, 82, 94], [248, 249, 252]) >= 4.5);
        assert!((helpers::mirror_rect_x(420.0, 16.0, 100.0) - 304.0).abs() < f32::EPSILON);
        assert_eq!(helpers::mirror_rect_x(200.0, 150.0, 100.0), 0.0);
        assert!(helpers::contains_rtl_script("مرحبا deskr"));
        assert!(!helpers::contains_rtl_script("deskr 2026"));
        assert!(!helpers::is_emoji_codepoint('A'));
        assert!(helpers::is_emoji_codepoint('\u{1F600}'));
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
            "unexpected Area D live failures: {:#?}",
            report.cases
        );
        assert_eq!(report.passed, 12);
    }
}
