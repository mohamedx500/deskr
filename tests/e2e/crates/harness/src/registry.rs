//! Test suite registry and v1.0 coverage validation (`F1`–`F14` + `F19`, Tiers 1–5).

use std::collections::{BTreeMap, BTreeSet};

use crate::types::{FeatureId, HarnessError, TestCase, Tier};

/// Registry collecting test cases from all `suite-*` crates.
#[derive(Default)]
pub struct SuiteRegistry {
    cases: Vec<TestCase>,
    seen_ids: BTreeSet<&'static str>,
    duplicate_ids: Vec<&'static str>,
}

impl SuiteRegistry {
    /// Creates an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a test case, tracking any duplicate IDs for validation.
    pub fn register(&mut self, case: TestCase) {
        if !self.seen_ids.insert(case.id) {
            self.duplicate_ids.push(case.id);
        }
        self.cases.push(case);
    }

    /// Returns all registered test cases in deterministic registration order.
    #[must_use]
    pub fn cases(&self) -> &[TestCase] {
        &self.cases
    }

    /// Verifies there are no duplicate test case IDs or empty probe lists.
    pub fn validate_integrity(&self) -> Result<(), HarnessError> {
        if !self.duplicate_ids.is_empty() {
            return Err(HarnessError::Registry(format!(
                "duplicate test IDs detected: {:?}",
                self.duplicate_ids
            )));
        }
        for case in &self.cases {
            if case.id.trim().is_empty() || case.title.trim().is_empty() {
                return Err(HarnessError::Registry(
                    "test case id and title must not be empty".to_owned(),
                ));
            }
            if case.probe_modes.is_empty() {
                return Err(HarnessError::Registry(format!(
                    "test case '{}' must declare at least one ProbeMode",
                    case.id
                )));
            }
        }
        Ok(())
    }

    /// Enforces `>= 5` Tier 1 and `>= 5` Tier 2 tests for each Area A feature (`F1`–`F4`).
    pub fn validate_area_a_minimums(&self) -> Result<(), HarnessError> {
        self.validate_integrity()?;
        let mut counts: BTreeMap<FeatureId, (usize, usize)> = BTreeMap::new();
        for case in &self.cases {
            let entry = counts.entry(case.feature).or_insert((0, 0));
            match case.tier {
                Tier::Tier1Feature => entry.0 += 1,
                Tier::Tier2Boundary => entry.1 += 1,
                Tier::Tier3Pairwise | Tier::Tier4Workload | Tier::Tier5Adversarial => {}
            }
        }
        for feature in FeatureId::AREA_A {
            let (t1, t2) = counts.get(&feature).copied().unwrap_or((0, 0));
            if t1 < 5 || t2 < 5 {
                return Err(HarnessError::Registry(format!(
                    "feature {feature} has Tier1={t1}, Tier2={t2} (minimum is 5 and 5)"
                )));
            }
        }
        Ok(())
    }

    /// Enforces reconciled v1.0 `M-Final` coverage across all 15 active features (`F1`–`F14`, `F19`):
    /// `>= 5` T1 and `>= 5` T2 per feature (`>= 75` each), `>= 1` T3 per feature (`>= 15` total),
    /// `>= 8` T4 workloads, `>= 10` T5 adversarial cases, and `>= 183` total test cases.
    pub fn validate_full_coverage(&self) -> Result<(), HarnessError> {
        self.validate_integrity()?;
        let mut counts: BTreeMap<FeatureId, [usize; 5]> = BTreeMap::new();
        let mut totals = [0usize; 5];
        for case in &self.cases {
            let idx = match case.tier {
                Tier::Tier1Feature => 0,
                Tier::Tier2Boundary => 1,
                Tier::Tier3Pairwise => 2,
                Tier::Tier4Workload => 3,
                Tier::Tier5Adversarial => 4,
            };
            let entry = counts.entry(case.feature).or_insert([0; 5]);
            entry[idx] += 1;
            totals[idx] += 1;
        }
        for feature in FeatureId::ALL {
            let [t1, t2, t3, _, _] = counts.get(&feature).copied().unwrap_or([0; 5]);
            if t1 < 5 || t2 < 5 || t3 < 1 {
                return Err(HarnessError::Registry(format!(
                    "feature {feature} has T1={t1} T2={t2} T3={t3} (minimum is 5, 5, 1)"
                )));
            }
        }
        if totals[0] < 75 || totals[1] < 75 || totals[2] < 15 || totals[3] < 8 || totals[4] < 10 {
            return Err(HarnessError::Registry(format!(
                "tier totals T1={} T2={} T3={} T4={} T5={} below 75/75/15/8/10 minimums",
                totals[0], totals[1], totals[2], totals[3], totals[4]
            )));
        }
        if self.cases.len() < 183 {
            return Err(HarnessError::Registry(format!(
                "total cases {} below 183 minimum",
                self.cases.len()
            )));
        }
        Ok(())
    }
}
