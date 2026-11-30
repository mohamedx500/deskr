#![forbid(unsafe_code)]
//! Area A (`F1`–`F4`) opaque-box E2E tests for `deskr`.

mod f1_cli;
mod f1_cli_t2;
mod f2_persistence;
mod f2_persistence_t2;
mod f3_guard_restore;
mod f3_guard_restore_t2;
mod f4_compliance;
mod f4_compliance_t2;
mod host_probe;
mod host_probe_wire;

use deskr_e2e_harness::SuiteRegistry;

/// Registers all Area A (`F1`–`F4`) Tier 1 and Tier 2 test cases into `registry`.
pub fn register(registry: &mut SuiteRegistry) {
    f1_cli::register(registry);
    f2_persistence::register(registry);
    f3_guard_restore::register(registry);
    f4_compliance::register(registry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_e2e_harness::{FeatureId, FixtureStore, Tier};
    use std::collections::BTreeMap;

    #[test]
    fn area_a_meets_minimum_tier_counts_and_validates_fixtures() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        registry
            .validate_area_a_minimums()
            .expect("area A minimums must pass");

        let mut counts: BTreeMap<FeatureId, (usize, usize)> = BTreeMap::new();
        let fixtures = FixtureStore::discover().expect("discover fixtures");

        for case in registry.cases() {
            let entry = counts.entry(case.feature).or_insert((0, 0));
            match case.tier {
                Tier::Tier1Feature => entry.0 += 1,
                Tier::Tier2Boundary => entry.1 += 1,
                Tier::Tier3Pairwise | Tier::Tier4Workload | Tier::Tier5Adversarial => {}
            }
            for dep in case.fixture_deps {
                fixtures.validate_fixture(dep).expect("fixture valid");
            }
        }

        assert!(registry.cases().len() >= 40);
        for f in FeatureId::AREA_A {
            let (t1, t2) = counts.get(&f).copied().unwrap_or((0, 0));
            assert!(t1 >= 5, "{f} Tier 1 count {t1} < 5");
            assert!(t2 >= 5, "{f} Tier 2 count {t2} < 5");
        }
    }

    #[test]
    fn f4_find_s6_spike_supports_sibling_release_lookup() {
        let sb = deskr_e2e_harness::SandboxEnv::new("s6-lookup").expect("sandbox");
        let dbg_exe = sb.root().join("debug").join("deskr.exe");
        let rel_examples = sb.root().join("release").join("examples");
        std::fs::create_dir_all(dbg_exe.parent().expect("dbg dir")).expect("mkdir dbg");
        std::fs::create_dir_all(&rel_examples).expect("mkdir rel examples");
        std::fs::write(&dbg_exe, b"").expect("write dbg exe");
        let s6 = rel_examples.join(if cfg!(windows) {
            "s6_spike.exe"
        } else {
            "s6_spike"
        });
        std::fs::write(&s6, b"").expect("write s6");
        assert_eq!(f4_compliance::find_s6_spike_exe(&dbg_exe), Some(s6));
    }
}
