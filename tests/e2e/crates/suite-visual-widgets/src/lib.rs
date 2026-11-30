#![forbid(unsafe_code)]
//! Area C (`F11`–`F14`) opaque-box E2E test suite for `deskr` v1.0.

mod f11_wallpapers;
mod f11_wallpapers_t2;
mod f12_cursors;
mod f12_cursors_t2;
mod f13_themes;
mod f13_themes_t2;
mod f14_widgets;
mod f14_widgets_t2;
mod helpers;
mod synth;
mod zip_verify;

use deskr_e2e_harness::{FeatureId, SuiteRegistry};

/// Feature IDs belonging to Area C (`F11`–`F14`).
pub const AREA_C: [FeatureId; 4] = [
    FeatureId::F11,
    FeatureId::F12,
    FeatureId::F13,
    FeatureId::F14,
];

/// Registers all Area C (`F11`–`F14`) Tier 1 and Tier 2 test cases into `registry`.
pub fn register(registry: &mut SuiteRegistry) {
    f11_wallpapers::register(registry);
    f12_cursors::register(registry);
    f13_themes::register(registry);
    f14_widgets::register(registry);
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;

    use deskr_e2e_harness::{
        DeskrTarget, FeatureId, FixtureStore, PhaseTarget, RunFilter, Tier, execute_suite,
    };

    use super::*;

    #[test]
    fn area_c_registry_integrity_and_coverage() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        registry
            .validate_integrity()
            .expect("area C registry integrity");
        assert_eq!(registry.cases().len(), 48);

        let banned = ["WINEVENT", "INCONTEXT"].join("_");
        let mut counts: BTreeMap<FeatureId, (usize, usize)> = BTreeMap::new();
        for case in registry.cases() {
            assert!(!case.id.contains(&banned));
            assert!(!case.title.contains(&banned));
            let expected_phase = match case.feature {
                FeatureId::F11 | FeatureId::F12 | FeatureId::F13 => PhaseTarget::Phase2,
                FeatureId::F14 => PhaseTarget::Phase3,
                other => panic!("unexpected feature in suite-visual-widgets: {other}"),
            };
            assert_eq!(
                case.min_phase, expected_phase,
                "min_phase mismatch for {}",
                case.id
            );
            let entry = counts.entry(case.feature).or_insert((0, 0));
            match case.tier {
                Tier::Tier1Feature => entry.0 += 1,
                Tier::Tier2Boundary => entry.1 += 1,
                Tier::Tier3Pairwise | Tier::Tier4Workload | Tier::Tier5Adversarial => {
                    panic!("unexpected tier in suite-visual-widgets: {:?}", case.tier);
                }
            }
        }
        for feature in AREA_C {
            let (t1, t2) = counts.get(&feature).copied().unwrap_or((0, 0));
            assert_eq!((t1, t2), (6, 6), "{feature} expected 6 T1 + 6 T2");
        }
    }

    #[test]
    fn area_c_fixtures_validate_cleanly_and_all_m3_files_are_used() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");

        let mut referenced = BTreeSet::new();
        for case in registry.cases() {
            for &dep in case.fixture_deps {
                assert!(dep.starts_with("m3/"), "unexpected fixture prefix: {dep}");
                fixtures
                    .validate_fixture(dep)
                    .unwrap_or_else(|e| panic!("fixture '{dep}' failed validation: {e}"));
                referenced.insert(dep.to_owned());
            }
        }

        let m3_dir = fixtures.root().join("m3");
        let entries = std::fs::read_dir(&m3_dir).expect("read m3 dir");
        let mut m3_count = 0usize;
        for entry in entries.flatten() {
            let rel = format!("m3/{}", entry.file_name().to_string_lossy());
            fixtures
                .validate_fixture(&rel)
                .unwrap_or_else(|e| panic!("m3 fixture '{rel}' failed validation: {e}"));
            assert!(
                referenced.contains(&rel),
                "m3 fixture '{rel}' is not referenced by any Area C test case"
            );
            m3_count += 1;
        }
        assert_eq!(m3_count, 28, "expected 28 v1.0 m3 fixtures, got {m3_count}");
    }

    #[test]
    fn area_c_dry_run_strict_passes_all_48_cases() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");
        let target = DeskrTarget::for_testing(None, PhaseTarget::Phase4, true);
        let report = execute_suite(&registry, &target, &fixtures, &RunFilter::default())
            .expect("dry-run execute_suite");
        assert_eq!(report.total, 48);
        assert_eq!(report.passed, 48);
        assert_eq!(report.skipped_capability, 0);
        assert_eq!(report.failed, 0);
        assert!(report.is_success(true));
    }

    #[test]
    fn area_c_phase0_and_phase1_skip_all_48_cleanly() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");

        for phase in [PhaseTarget::Phase0, PhaseTarget::Phase1] {
            let target = DeskrTarget::for_testing(None, phase, false);
            let report = execute_suite(&registry, &target, &fixtures, &RunFilter::default())
                .expect("gated execute_suite");
            assert_eq!(report.total, 48);
            assert_eq!(report.passed, 0);
            assert_eq!(report.skipped_capability, 48);
            assert_eq!(report.failed, 0);
        }
    }

    #[test]
    fn multi_entry_zip_validation_rejects_traversal() {
        let safe_zip = crate::synth::build_stored_zip(&[
            ("manifest.toml", b"schema_version = 1\n"),
            ("wallpaper/wall.bmp", b"BM"),
        ]);
        assert!(crate::synth::has_valid_zip_archive(&safe_zip));
        assert!(crate::synth::zip_has_entry(&safe_zip, "manifest.toml"));

        let slip = crate::synth::build_stored_zip(&[
            ("manifest.toml", b"schema_version = 1\n"),
            ("../escape.txt", b"bad"),
        ]);
        assert!(!crate::synth::has_valid_zip_archive(&slip));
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
            "unexpected Area C live failures: {:#?}",
            report.cases
        );
        assert_eq!(report.passed, 48);
    }
}
