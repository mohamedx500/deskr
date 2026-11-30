//! Core E2E test types and approved v1.0 feature inventory identifiers.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{DeskrTarget, FixtureStore, SandboxEnv};

/// Errors produced by the E2E harness infrastructure or test setup.
#[derive(Debug, Error)]
pub enum HarnessError {
    /// Failed to locate or validate a target `deskr` binary.
    #[error("target discovery failed: {0}")]
    Target(String),
    /// Sandbox filesystem or environment isolation failure.
    #[error("sandbox error: {0}")]
    Sandbox(String),
    /// Fixture resolution or parsing failure.
    #[error("fixture error: {0}")]
    Fixture(String),
    /// Process, pipe, or artifact probe error.
    #[error("probe error: {0}")]
    Probe(String),
    /// Invalid registry metadata or threshold violation.
    #[error("registry validation error: {0}")]
    Registry(String),
}

/// Five-tier opaque-box E2E classification (`docs/PLAN.md` `M-Final`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    /// Tier 1: Feature happy-path test cases.
    Tier1Feature = 1,
    /// Tier 2: Boundary, invalid input, and recovery test cases.
    Tier2Boundary = 2,
    /// Tier 3: Cross-feature pairwise interaction test cases.
    Tier3Pairwise = 3,
    /// Tier 4: Realistic multi-feature application workloads.
    Tier4Workload = 4,
    /// Tier 5: Adversarial security, framing, parser, and crash-hardening cases.
    Tier5Adversarial = 5,
}

impl Tier {
    /// Short human-readable tier label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tier1Feature => "T1",
            Self::Tier2Boundary => "T2",
            Self::Tier3Pairwise => "T3",
            Self::Tier4Workload => "T4",
            Self::Tier5Adversarial => "T5",
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for Tier {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "1" | "t1" | "tier1" => Ok(Self::Tier1Feature),
            "2" | "t2" | "tier2" => Ok(Self::Tier2Boundary),
            "3" | "t3" | "tier3" => Ok(Self::Tier3Pairwise),
            "4" | "t4" | "tier4" => Ok(Self::Tier4Workload),
            "5" | "t5" | "tier5" => Ok(Self::Tier5Adversarial),
            other => Err(format!("unknown tier '{other}' (expected 1..5)")),
        }
    }
}

/// Product roadmap milestone gate (`Phase0`..`Phase4`) required by a v1.0 test case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PhaseTarget {
    /// Phase 0: Plan, workspace scaffold, `xtask`, Spikes S1/S2/S3/S6.
    Phase0 = 0,
    /// Phase 1: Desktop Boxes MVP, resident `--host`, IPC, Safe Mode, packaging.
    Phase1 = 1,
    /// Phase 2: Frosted glass, local wallpapers, cursors, `.deskrtheme` bundles.
    Phase2 = 2,
    /// Phase 3: Widget host, 4 core widgets, open-source `assets/` library, modern Control Center.
    Phase3 = 3,
    /// Phase 4: Win32 UIA a11y, Arabic RTL, multi-DPI WARP goldens, signed updater, v1.0 release.
    Phase4 = 4,
}

impl PhaseTarget {
    /// Numeric phase index (`0`..=`4`).
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

impl fmt::Display for PhaseTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Phase{}", self.as_u8())
    }
}

impl FromStr for PhaseTarget {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "0" | "phase0" => Ok(Self::Phase0),
            "1" | "phase1" => Ok(Self::Phase1),
            "2" | "phase2" => Ok(Self::Phase2),
            "3" | "phase3" => Ok(Self::Phase3),
            "4" | "phase4" | "5" | "phase5" | "6" | "phase6" => Ok(Self::Phase4),
            other => Err(format!("unknown phase '{other}' (expected 0..4)")),
        }
    }
}

/// Opaque-box verification channel exercised by a test case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProbeMode {
    /// CLI argument parsing, stdout/stderr, and exit codes.
    Cli,
    /// TOML/JSON configuration, journal, and persistence files.
    ConfigFile,
    /// Versioned per-user named-pipe IPC protocol.
    IpcPipe,
    /// Child process lifecycle, watchdog wait, and termination recovery.
    ProcessLifecycle,
    /// Desktop/UI automation and visual verification.
    UiAutomation,
    /// Repository, packaging, manifest, and tooling compliance checks.
    ArtifactCheck,
}

/// Approved 15 v1.0 E2E feature identifiers (`F1`–`F14` and `F19`; `F15`–`F18` deferred post-v1.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FeatureId {
    /// F1: CLI & 4-Mode Process Model.
    F1,
    /// F2: Persistence, Config & Portable Mode.
    F2,
    /// F3: Guard, R3 Restoration & Safe Mode.
    F3,
    /// F4: Packaging, Tooling, Signed Updater & Compliance.
    F4,
    /// F5: Box/Tab/Item Model (Empty-by-Default & Dynamic Scroll).
    F5,
    /// F6: Tab Sources (Manual, Folder Portal, Rule-Based) & Opt-In Inbox.
    F6,
    /// F7: 9 Sort Modes & Instant In-Box Filter.
    F7,
    /// F8: Window Lifecycle, Layout, Snap, Freeze & Snapshots.
    F8,
    /// F9: Interaction, Icons, Manual D&D & Surface-Verified Icon Safety.
    F9,
    /// F10: Box Appearance & `--worker` Pre-Blurred Frosted Glass.
    F10,
    /// F11: Local Wallpapers Engine (`IDesktopWallpaper`) & 6 Auto-Pause Rules.
    F11,
    /// F12: 17-Role Custom Cursors, SVG `--worker`, Library Packs & Restore.
    F12,
    /// F13: `.deskrtheme` Bundles, Preview & User-Mode Personalization.
    F13,
    /// F14: Single-Process Widget Host & 4 Core Widgets (`Clock`, `DateCalendar`, `Notes`, `Pomodoro`).
    F14,
    /// F19: Win32 UIA Accessibility, Keyboard Navigation & Arabic RTL Localization.
    F19,
}

impl FeatureId {
    /// All 15 approved v1.0 features in canonical order.
    pub const ALL: [Self; 15] = [
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
        Self::F13,
        Self::F14,
        Self::F19,
    ];

    /// Area A features implemented in `suite-core`.
    pub const AREA_A: [Self; 4] = [Self::F1, Self::F2, Self::F3, Self::F4];

    /// Short canonical code (`"F1"`..`"F14"`, `"F19"`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::F13 => "F13",
            Self::F14 => "F14",
            Self::F19 => "F19",
        }
    }
}

impl fmt::Display for FeatureId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl FromStr for FeatureId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let norm = s.trim().to_ascii_uppercase();
        Self::ALL
            .iter()
            .copied()
            .find(|f| f.code() == norm)
            .ok_or_else(|| format!("unknown v1.0 feature '{s}' (expected F1..F14 or F19)"))
    }
}

/// Outcome returned by executing a single opaque-box [`TestCase`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestOutcome {
    /// All assertions succeeded.
    Passed {
        /// Concise evidence summary.
        detail: String,
    },
    /// Test requires a later phase or host capability unavailable in this run.
    SkippedCapability {
        /// Minimum phase required to execute this test live.
        required_phase: PhaseTarget,
        /// Explicit explanation for the capability skip.
        reason: String,
    },
    /// Assertion failure or unexpected runtime error.
    Failed {
        /// Detailed failure explanation.
        reason: String,
    },
}

/// Execution context passed to each [`TestCase`] function.
pub struct TestContext<'a> {
    /// Discovered target binary and phase capability ceiling.
    pub target: &'a DeskrTarget,
    /// Ephemeral isolated sandbox environment for this test.
    pub sandbox: &'a SandboxEnv,
    /// Declarative fixture loader and validator.
    pub fixtures: &'a FixtureStore,
    /// True when executing in `--dry-run` validation mode.
    pub dry_run: bool,
}

/// Function pointer executed by an opaque-box [`TestCase`].
pub type TestFn = fn(&TestContext<'_>) -> Result<TestOutcome, HarnessError>;

/// Metadata and runner entrypoint for a single opaque-box E2E test case.
#[derive(Clone, Copy)]
pub struct TestCase {
    /// Stable unique identifier (e.g. `"F1-T1-01"`).
    pub id: &'static str,
    /// Human-readable test case title.
    pub title: &'static str,
    /// Primary E2E feature covered by this test.
    pub feature: FeatureId,
    /// Test tier (`T1`..`T5`).
    pub tier: Tier,
    /// Minimum product roadmap phase required to execute live.
    pub min_phase: PhaseTarget,
    /// Probe modes exercised by this test.
    pub probe_modes: &'static [ProbeMode],
    /// Relative fixture paths under `tests/e2e/fixtures/` validated in `--dry-run`.
    pub fixture_deps: &'static [&'static str],
    /// Opaque-box test execution function.
    pub run: TestFn,
}
