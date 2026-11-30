//! Test suite execution engine and deterministic JSON/text run reporting.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::fixtures::FixtureStore;
use crate::registry::SuiteRegistry;
use crate::sandbox::SandboxEnv;
use crate::target::DeskrTarget;
use crate::types::{
    FeatureId, HarnessError, PhaseTarget, TestCase, TestContext, TestOutcome, Tier,
};

/// Filter parameters controlling which registered tests execute.
#[derive(Debug, Clone, Default)]
pub struct RunFilter {
    /// Optional tier filter (`None` runs all tiers).
    pub tier: Option<Tier>,
    /// Optional set of feature filters (empty runs all features).
    pub features: BTreeSet<FeatureId>,
}

impl RunFilter {
    /// Returns true if `case` satisfies both tier and feature filters.
    #[must_use]
    pub fn matches(&self, case: &TestCase) -> bool {
        if let Some(t) = self.tier
            && case.tier != t
        {
            return false;
        }
        self.features.is_empty() || self.features.contains(&case.feature)
    }
}

/// Recorded execution result for a single [`TestCase`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseReport {
    /// Unique test case ID.
    pub id: String,
    /// Human-readable title.
    pub title: String,
    /// Associated feature ID.
    pub feature: FeatureId,
    /// Test tier.
    pub tier: Tier,
    /// Minimum phase required by the test.
    pub min_phase: PhaseTarget,
    /// Execution outcome.
    pub outcome: TestOutcome,
    /// Elapsed milliseconds.
    pub duration_ms: u64,
}

/// Aggregated per-feature test counts and outcomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureSummary {
    /// Feature identifier.
    pub feature: FeatureId,
    /// Count of Tier 1 cases executed.
    pub tier1_total: usize,
    /// Count of Tier 2 cases executed.
    pub tier2_total: usize,
    /// Count of Tier 3 cases executed.
    pub tier3_total: usize,
    /// Count of Tier 4 cases executed.
    pub tier4_total: usize,
    /// Count of Tier 5 adversarial cases executed.
    pub tier5_total: usize,
    /// Passed test count.
    pub passed: usize,
    /// Skipped-capability test count.
    pub skipped: usize,
    /// Failed test count.
    pub failed: usize,
}

/// Complete deterministic report produced by [`execute_suite`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunReport {
    /// Report schema version (`1`).
    pub schema_version: u32,
    /// Active target phase ceiling.
    pub active_phase: PhaseTarget,
    /// True if executed in `--dry-run` mode.
    pub dry_run: bool,
    /// Total executed test cases.
    pub total: usize,
    /// Count of `Passed` outcomes.
    pub passed: usize,
    /// Count of `SkippedCapability` outcomes.
    pub skipped_capability: usize,
    /// Count of `Failed` outcomes.
    pub failed: usize,
    /// Per-feature summaries sorted deterministically by [`FeatureId`].
    pub feature_summaries: Vec<FeatureSummary>,
    /// Individual test results in execution order.
    pub cases: Vec<CaseReport>,
}

impl RunReport {
    /// Builds an aggregated report from individual case reports.
    #[must_use]
    pub fn from_cases(active_phase: PhaseTarget, dry_run: bool, cases: Vec<CaseReport>) -> Self {
        let mut passed = 0usize;
        let mut skipped_capability = 0usize;
        let mut failed = 0usize;
        let mut per_feature: BTreeMap<FeatureId, FeatureSummary> = BTreeMap::new();

        for c in &cases {
            let entry = per_feature
                .entry(c.feature)
                .or_insert_with(|| empty_summary(c.feature));
            increment_tier(entry, c.tier);
            match c.outcome {
                TestOutcome::Passed { .. } => {
                    passed += 1;
                    entry.passed += 1;
                }
                TestOutcome::SkippedCapability { .. } => {
                    skipped_capability += 1;
                    entry.skipped += 1;
                }
                TestOutcome::Failed { .. } => {
                    failed += 1;
                    entry.failed += 1;
                }
            }
        }

        Self {
            schema_version: 1,
            active_phase,
            dry_run,
            total: cases.len(),
            passed,
            skipped_capability,
            failed,
            feature_summaries: per_feature.into_values().collect(),
            cases,
        }
    }

    /// Returns true if the run satisfies pass criteria (`--strict` forbids skips).
    #[must_use]
    pub const fn is_success(&self, strict: bool) -> bool {
        self.failed == 0 && (!strict || self.skipped_capability == 0)
    }

    /// Serializes the report to deterministic pretty-printed JSON.
    pub fn to_json_pretty(&self) -> Result<String, HarnessError> {
        serde_json::to_string_pretty(self)
            .map_err(|err| HarnessError::Probe(format!("report JSON serialization failed: {err}")))
    }

    /// Formats a concise human-readable summary table and failure/skip details.
    #[must_use]
    pub fn format_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "deskr-e2e report: phase={} dry_run={} total={} passed={} skipped={} failed={}",
            self.active_phase,
            self.dry_run,
            self.total,
            self.passed,
            self.skipped_capability,
            self.failed
        );
        for fs in &self.feature_summaries {
            let _ = writeln!(
                out,
                "  {}: T1={} T2={} T3={} T4={} T5={} | passed={} skipped={} failed={}",
                fs.feature,
                fs.tier1_total,
                fs.tier2_total,
                fs.tier3_total,
                fs.tier4_total,
                fs.tier5_total,
                fs.passed,
                fs.skipped,
                fs.failed
            );
        }
        for c in &self.cases {
            match &c.outcome {
                TestOutcome::Failed { reason } => {
                    let _ = writeln!(out, "  [FAIL] {} ({}): {}", c.id, c.title, reason);
                }
                TestOutcome::SkippedCapability {
                    required_phase,
                    reason,
                } => {
                    let _ = writeln!(
                        out,
                        "  [SKIP] {} (needs {}): {}",
                        c.id, required_phase, reason
                    );
                }
                TestOutcome::Passed { .. } => {}
            }
        }
        out
    }
}

/// Executes all filtered test cases sequentially inside isolated [`SandboxEnv`] instances.
pub fn execute_suite(
    registry: &SuiteRegistry,
    target: &DeskrTarget,
    fixtures: &FixtureStore,
    filter: &RunFilter,
) -> Result<RunReport, HarnessError> {
    registry.validate_integrity()?;
    let selected: Vec<&TestCase> = registry
        .cases()
        .iter()
        .filter(|c| filter.matches(c))
        .collect();
    let mut reports = Vec::with_capacity(selected.len());
    for case in selected {
        reports.push(run_single_case(case, target, fixtures));
    }
    Ok(RunReport::from_cases(
        target.active_phase(),
        target.is_dry_run(),
        reports,
    ))
}

fn run_single_case(case: &TestCase, target: &DeskrTarget, fixtures: &FixtureStore) -> CaseReport {
    let start = Instant::now();
    let outcome = match SandboxEnv::new(case.id) {
        Ok(sandbox) => {
            if target.is_dry_run() {
                run_dry_case(case, fixtures)
            } else {
                let ctx = TestContext {
                    target,
                    sandbox: &sandbox,
                    fixtures,
                    dry_run: false,
                };
                match (case.run)(&ctx) {
                    Ok(res) => res,
                    Err(err) => TestOutcome::Failed {
                        reason: err.to_string(),
                    },
                }
            }
        }
        Err(err) => TestOutcome::Failed {
            reason: format!("sandbox setup failed: {err}"),
        },
    };
    let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    CaseReport {
        id: case.id.to_owned(),
        title: case.title.to_owned(),
        feature: case.feature,
        tier: case.tier,
        min_phase: case.min_phase,
        outcome,
        duration_ms,
    }
}

fn run_dry_case(case: &TestCase, fixtures: &FixtureStore) -> TestOutcome {
    for rel in case.fixture_deps {
        if let Err(err) = fixtures.validate_fixture(rel) {
            return TestOutcome::Failed {
                reason: format!("fixture validation failed for '{rel}': {err}"),
            };
        }
    }
    TestOutcome::Passed {
        detail: format!(
            "dry-run validated metadata, {} fixture(s), and sandbox isolation",
            case.fixture_deps.len()
        ),
    }
}

const fn empty_summary(feature: FeatureId) -> FeatureSummary {
    FeatureSummary {
        feature,
        tier1_total: 0,
        tier2_total: 0,
        tier3_total: 0,
        tier4_total: 0,
        tier5_total: 0,
        passed: 0,
        skipped: 0,
        failed: 0,
    }
}

const fn increment_tier(summary: &mut FeatureSummary, tier: Tier) {
    match tier {
        Tier::Tier1Feature => summary.tier1_total += 1,
        Tier::Tier2Boundary => summary.tier2_total += 1,
        Tier::Tier3Pairwise => summary.tier3_total += 1,
        Tier::Tier4Workload => summary.tier4_total += 1,
        Tier::Tier5Adversarial => summary.tier5_total += 1,
    }
}
