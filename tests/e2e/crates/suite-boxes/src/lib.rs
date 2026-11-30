#![forbid(unsafe_code)]
//! Area B (`F5`–`F10`) opaque-box E2E test suite for `deskr`.

mod box_ipc_helpers;
mod f10_appearance_glass;
mod f10_appearance_glass_t2;
mod f5_box_model;
mod f5_box_model_t2;
mod f6_tab_sources;
mod f6_tab_sources_t2;
mod f7_sorting_filter;
mod f7_sorting_filter_t2;
mod f8_lifecycle_snapshots;
mod f8_lifecycle_snapshots_t2;
mod f9_interaction_icons;
mod f9_interaction_icons_t2;
mod helpers;
mod ipc_client;
mod ipc_frame;
mod ipc_types;
mod scrub;

use deskr_e2e_harness::SuiteRegistry;

/// Registers all Area B (`F5`–`F10`) Tier 1 and Tier 2 test cases into `registry`.
pub fn register(registry: &mut SuiteRegistry) {
    f5_box_model::register(registry);
    f6_tab_sources::register(registry);
    f7_sorting_filter::register(registry);
    f8_lifecycle_snapshots::register(registry);
    f9_interaction_icons::register(registry);
    f10_appearance_glass::register(registry);
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::time::{Duration, Instant};

    use deskr_e2e_harness::{
        DeskrTarget, FeatureId, FixtureStore, PhaseTarget, RunFilter, SandboxEnv, TestOutcome,
        Tier, execute_suite,
    };

    use super::*;

    const AREA_B: [FeatureId; 6] = {
        use FeatureId::{F5, F6, F7, F8, F9, F10};
        [F5, F6, F7, F8, F9, F10]
    };

    #[test]
    fn area_b_registry_integrity_and_coverage() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        assert!(registry.validate_integrity().is_ok());
        assert_eq!(registry.cases().len(), 72);

        let banned = ["WINEVENT", "INCONTEXT"].join("_");
        let mut counts: BTreeMap<FeatureId, (usize, usize)> = BTreeMap::new();
        for case in registry.cases() {
            assert!(!case.id.contains(&banned) && !case.title.contains(&banned));
            let entry = counts.entry(case.feature).or_insert((0, 0));
            match case.tier {
                Tier::Tier1Feature => entry.0 += 1,
                Tier::Tier2Boundary => entry.1 += 1,
                Tier::Tier3Pairwise | Tier::Tier4Workload | Tier::Tier5Adversarial => {
                    panic!("unexpected tier in suite-boxes: {:?}", case.tier);
                }
            }
        }
        for feature in AREA_B {
            let (t1, t2) = counts.get(&feature).copied().unwrap_or((0, 0));
            assert!(t1 >= 5, "{feature} Tier 1 count {t1} < 5");
            assert!(t2 >= 5, "{feature} Tier 2 count {t2} < 5");
        }
    }

    #[test]
    fn area_b_fixtures_validate_cleanly_and_are_all_used() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");

        let mut referenced = BTreeSet::new();
        for case in registry.cases() {
            for dep in case.fixture_deps {
                assert!(dep.starts_with("m2/"), "unexpected fixture prefix: {dep}");
                fixtures
                    .validate_fixture(dep)
                    .unwrap_or_else(|e| panic!("fixture '{dep}' failed validation: {e}"));
                referenced.insert((*dep).to_owned());
            }
        }
        let m2_dir = fixtures.root().join("m2");
        for entry in std::fs::read_dir(&m2_dir).expect("read m2 dir").flatten() {
            let rel = format!("m2/{}", entry.file_name().to_string_lossy());
            fixtures
                .validate_fixture(&rel)
                .unwrap_or_else(|e| panic!("m2 fixture '{rel}' failed validation: {e}"));
            assert!(
                referenced.contains(&rel),
                "unused m2 fixture '{rel}' not declared in any suite-boxes test"
            );
        }
    }

    #[test]
    fn area_b_dry_run_passes_all_72_cases() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");
        let target = DeskrTarget::for_testing(None, PhaseTarget::Phase4, true);
        let report = execute_suite(&registry, &target, &fixtures, &RunFilter::default())
            .expect("dry-run execute_suite");
        assert_eq!(
            (
                report.total,
                report.passed,
                report.skipped_capability,
                report.failed
            ),
            (72, 72, 0, 0)
        );
        assert!(report.is_success(true));
    }

    #[test]
    fn area_b_capability_gating_respects_phase_boundaries() {
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");
        let run = |phase, features: &[FeatureId]| {
            let target = DeskrTarget::for_testing(None, phase, false);
            let filter = RunFilter {
                tier: None,
                features: features.iter().copied().collect(),
            };
            execute_suite(&registry, &target, &fixtures, &filter).expect("execute_suite")
        };

        let p0 = run(
            PhaseTarget::Phase0,
            &[FeatureId::F5, FeatureId::F7, FeatureId::F10],
        );
        assert_eq!((p0.total, p0.skipped_capability, p0.failed), (36, 36, 0));

        let p1 = run(PhaseTarget::Phase1, &[FeatureId::F5]);
        assert_eq!((p1.total, p1.skipped_capability, p1.failed), (12, 0, 12));
    }

    fn s1_stdout_check(stdout: &str) -> Result<(), String> {
        box_ipc_helpers::verify_s1_report_stdout(stdout)
    }

    #[test]
    fn s1_stdout_parser_rejects_broken_invariants() {
        let valid = "\
z_order_valid         : true (win=Some(10), progman=Some(11), app=Some(2))\n\
excluded_taskbar_alt  : true\n\
not_cloaked           : true\n\
survived_win_d        : true (z_valid=true)\n\
win_events_outofctx   : 8\n\
wm_dpichanged         : count=1, dpi=144\n";
        assert!(s1_stdout_check(valid).is_ok());
        assert!(
            s1_stdout_check(
                &valid.replace("win_events_outofctx   : 8", "win_events_outofctx   : 0")
            )
            .is_err()
        );
        assert!(s1_stdout_check(&valid.replace("z_valid=true", "z_valid=false")).is_err());
    }

    #[test]
    fn sandbox_scrub_clears_readonly_nested_artifacts() {
        let sandbox = SandboxEnv::new("scrub-readonly").expect("sandbox");
        for (sub, use_fallback) in [("a", false), ("b", true)] {
            let root = sandbox.userprofile_dir().join(sub);
            let fav = root.join("Favorites");
            std::fs::create_dir_all(&fav).expect("mkdir fav");
            let ini = fav.join("desktop.ini");
            std::fs::write(&ini, b"[ShellClassInfo]").expect("write ini");
            for path in [&ini, &fav] {
                let mut perms = std::fs::metadata(path).expect("meta").permissions();
                perms.set_readonly(true);
                std::fs::set_permissions(path, perms).expect("set readonly");
            }
            if use_fallback && cfg!(windows) {
                helpers::scrub_windows_attrib_rd(&root);
            } else {
                helpers::scrub_windows_dir(&root);
            }
            assert!(!ini.exists(), "readonly desktop.ini should be removed");
            assert!(!root.exists(), "scrub must not recreate empty dirs");
        }
    }

    #[test]
    fn live_phase0_and_phase5_probe_when_binary_available() {
        let Ok(p0_target) = DeskrTarget::discover(None, PhaseTarget::Phase0, false) else {
            return;
        };
        let mut registry = SuiteRegistry::new();
        register(&mut registry);
        let fixtures = FixtureStore::discover().expect("discover fixtures");

        let e2e_temp = std::env::temp_dir().join("deskr-e2e");
        let before = list_area_b_temp_dirs_for_pid(&e2e_temp, std::process::id());

        let p0 = execute_suite(&registry, &p0_target, &fixtures, &RunFilter::default())
            .expect("live phase0 run");
        assert_eq!(
            (p0.total, p0.passed, p0.skipped_capability, p0.failed),
            (72, 5, 67, 0),
            "{:#?}",
            p0.cases
        );
        assert!(p0.cases.iter().all(|c| match c.min_phase {
            PhaseTarget::Phase0 => matches!(c.outcome, TestOutcome::Passed { .. }),
            _ => matches!(c.outcome, TestOutcome::SkippedCapability { .. }),
        }));
        assert_no_area_b_temp_leaks(&e2e_temp, &before);

        let no_bin = DeskrTarget::for_testing(None, PhaseTarget::Phase4, false);
        let no_bin_report = execute_suite(&registry, &no_bin, &fixtures, &RunFilter::default())
            .expect("missing-binary phase4 run");
        assert_eq!(
            (
                no_bin_report.total,
                no_bin_report.failed,
                no_bin_report.skipped_capability
            ),
            (72, 72, 0)
        );

        let p4_target = DeskrTarget::discover(None, PhaseTarget::Phase4, false).expect("p4 target");
        let p4 = execute_suite(&registry, &p4_target, &fixtures, &RunFilter::default())
            .expect("live phase4 run");
        assert_eq!(p4.total, 72);
        assert_eq!(p4.skipped_capability, 0, "Phase4 leaked skips!");
        assert!(
            p4.cases
                .iter()
                .all(|c| matches!(c.outcome, TestOutcome::Passed { .. })),
            "unexpected Phase4 failures: {:#?}",
            p4.cases
        );
        assert_no_area_b_temp_leaks(&e2e_temp, &before);
    }

    #[test]
    fn f9_temp_dir_filter_is_pid_scoped_and_rejects_accessible_leaks() {
        let sandbox = SandboxEnv::new("area-b-pid-scope").expect("sandbox");
        let fake_temp = sandbox.root().join("fake-e2e-temp");
        for name in [
            "F5-T1-01-111-1-100",
            "F6-T1-01-111-2-100",
            "F7-T1-01-111-3-100",
            "F8-T1-01-111-4-100",
            "F9-T1-01-111-5-100",
            "F10-T2-06-111-6-100",
            "F9-T1-01-222-1-100",
            "F5-T1-01-222-2-100",
            "F1-T1-01-111-7-100",
            "F11-T1-01-111-8-100",
        ] {
            std::fs::create_dir_all(fake_temp.join(name)).expect("mkdir");
        }
        let found = list_area_b_temp_dirs_for_pid(&fake_temp, 111);
        let expected: BTreeSet<String> = [
            "F5-T1-01-111-1-100",
            "F6-T1-01-111-2-100",
            "F7-T1-01-111-3-100",
            "F8-T1-01-111-4-100",
            "F9-T1-01-111-5-100",
            "F10-T2-06-111-6-100",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(found, expected);

        let leak_dir = fake_temp.join("F5-T1-01-111-1-100");
        std::fs::write(leak_dir.join("stale.dat"), b"leak").expect("write leak");
        assert!(!helpers::is_draining_delete_pending(&leak_dir));
        let err =
            check_area_b_temp_leaks(&fake_temp, &BTreeSet::new(), 111, Duration::from_millis(50))
                .expect_err("accessible file inside Area B temp dir must fail loudly");
        assert!(err.contains("F5-T1-01-111-1-100") && err.contains("stale.dat"));
    }

    #[test]
    fn empty_accessible_dir_fails_immediately_while_delete_pending_drains() {
        let sandbox = SandboxEnv::new("empty-vs-draining").expect("sandbox");
        let fake_temp = sandbox.root().join("fake-e2e-temp");
        let empty_root = fake_temp.join("F8-T1-01-111-1-100");
        std::fs::create_dir_all(empty_root.join("empty_sub")).expect("mkdir empty");
        assert!(!helpers::is_draining_delete_pending(&empty_root));
        assert!(!empty_root.join("empty_sub").join(".drain_probe").exists());

        let start = Instant::now();
        let err =
            check_area_b_temp_leaks(&fake_temp, &BTreeSet::new(), 111, Duration::from_secs(15))
                .expect_err("empty accessible dir must fail immediately");
        assert!(err.contains("F8-T1-01-111-1-100"));
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "took {:?}",
            start.elapsed()
        );
        std::fs::remove_dir_all(&empty_root).expect("rm empty");

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let dp_dir = fake_temp.join("F9-T1-01-111-2-100");
            std::fs::create_dir_all(&dp_dir).expect("mkdir dp");
            // FILE_FLAG_BACKUP_SEMANTICS (0x0200_0000) + FILE_SHARE_READ|WRITE|DELETE (7)
            let holder = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(0x0200_0000)
                .share_mode(7)
                .open(&dp_dir)
                .expect("open dir with FILE_SHARE_DELETE");
            std::fs::remove_dir(&dp_dir).expect("mark dir STATUS_DELETE_PENDING");
            assert!(helpers::is_draining_delete_pending(&dp_dir));
            let handle = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                drop(holder);
            });
            check_area_b_temp_leaks(&fake_temp, &BTreeSet::new(), 111, Duration::from_secs(5))
                .expect("draining DELETE_PENDING dir should succeed once drained");
            handle.join().expect("join drainer");
        }
    }

    fn assert_no_area_b_temp_leaks(e2e_temp: &std::path::Path, before: &BTreeSet<String>) {
        if let Err(msg) = check_area_b_temp_leaks(
            e2e_temp,
            before,
            std::process::id(),
            Duration::from_secs(15),
        ) {
            panic!("{msg}");
        }
    }

    fn check_area_b_temp_leaks(
        e2e_temp: &std::path::Path,
        before: &BTreeSet<String>,
        pid: u32,
        grace: Duration,
    ) -> Result<(), String> {
        let deadline = Instant::now() + grace;
        loop {
            let after = list_area_b_temp_dirs_for_pid(e2e_temp, pid);
            let leaked: Vec<String> = after.difference(before).cloned().collect();
            if leaked.is_empty() {
                return Ok(());
            }
            let any_real_leak = leaked
                .iter()
                .any(|name| !helpers::is_draining_delete_pending(&e2e_temp.join(name)));
            if any_real_leak || Instant::now() >= deadline {
                let mut files = Vec::new();
                for name in &leaked {
                    let _ = helpers::collect_files(&e2e_temp.join(name), &mut files);
                }
                return Err(format!(
                    "Area B leaked temp dirs: {leaked:?} (accessible_files={files:?})"
                ));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn list_area_b_temp_dirs_for_pid(dir: &std::path::Path, pid: u32) -> BTreeSet<String> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return BTreeSet::new();
        };
        let prefixes = ["F5-", "F6-", "F7-", "F8-", "F9-", "F10-"];
        let pid_token = format!("-{pid}-");
        entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| prefixes.iter().any(|p| n.starts_with(p)) && n.contains(&pid_token))
            .collect()
    }
}
