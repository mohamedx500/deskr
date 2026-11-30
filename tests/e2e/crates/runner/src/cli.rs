//! Command-line parser for `deskr-e2e-runner`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::str::FromStr;

use anyhow::{Context, bail};
use deskr_e2e_harness::{FeatureId, PhaseTarget, RunFilter, Tier};

/// Parsed execution options for `deskr-e2e-runner`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerOptions {
    /// Optional explicit path to `deskr.exe`.
    pub deskr_bin: Option<PathBuf>,
    /// Target roadmap phase ceiling (`0..=6`; `--phase all` sets `Phase6`).
    pub phase: PhaseTarget,
    /// Optional tier filter (`None` runs all tiers).
    pub tier: Option<Tier>,
    /// Optional feature filters (empty runs all features).
    pub features: BTreeSet<FeatureId>,
    /// Validate metadata, fixtures, and sandboxes without spawning `deskr.exe`.
    pub dry_run: bool,
    /// Run internal harness/registry/gating/sandbox self-tests.
    pub self_test: bool,
    /// List matching test cases without executing them.
    pub list: bool,
    /// Optional path to write deterministic JSON `RunReport`.
    pub json_out: Option<PathBuf>,
    /// Treat `SkippedCapability` outcomes as failures.
    pub strict: bool,
    /// Print help usage and exit 0.
    pub help: bool,
}

impl Default for RunnerOptions {
    fn default() -> Self {
        Self {
            deskr_bin: None,
            phase: PhaseTarget::Phase0,
            tier: None,
            features: BTreeSet::new(),
            dry_run: false,
            self_test: false,
            list: false,
            json_out: None,
            strict: false,
            help: false,
        }
    }
}

impl RunnerOptions {
    /// Converts tier and feature flags into a [`RunFilter`].
    #[must_use]
    pub fn to_filter(&self) -> RunFilter {
        RunFilter {
            tier: self.tier,
            features: self.features.clone(),
        }
    }
}

/// Parses runner CLI flags from `args` (excluding `argv[0]`).
pub fn parse_args<I>(args: I) -> anyhow::Result<RunnerOptions>
where
    I: IntoIterator<Item = String>,
{
    let mut opts = RunnerOptions::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => opts.help = true,
            "--dry-run" => opts.dry_run = true,
            "--self-test" => opts.self_test = true,
            "--list" => opts.list = true,
            "--strict" => opts.strict = true,
            "--deskr-bin" => {
                opts.deskr_bin = Some(PathBuf::from(next_val(&mut iter, "--deskr-bin")?))
            }
            "--json" => opts.json_out = Some(PathBuf::from(next_val(&mut iter, "--json")?)),
            "--phase" => opts.phase = parse_phase(&next_val(&mut iter, "--phase")?)?,
            "--tier" => opts.tier = parse_tier(&next_val(&mut iter, "--tier")?)?,
            "--feature" => {
                let raw = next_val(&mut iter, "--feature")?;
                let feature = FeatureId::from_str(&raw).map_err(anyhow::Error::msg)?;
                opts.features.insert(feature);
            }
            other => bail!("unknown flag '{other}'; run with --help for usage"),
        }
    }
    Ok(opts)
}

fn next_val<I>(iter: &mut I, flag: &str) -> anyhow::Result<String>
where
    I: Iterator<Item = String>,
{
    iter.next()
        .with_context(|| format!("{flag} requires a value"))
}

fn parse_phase(raw: &str) -> anyhow::Result<PhaseTarget> {
    if raw.trim().eq_ignore_ascii_case("all") {
        return Ok(PhaseTarget::Phase4);
    }
    PhaseTarget::from_str(raw).map_err(anyhow::Error::msg)
}

fn parse_tier(raw: &str) -> anyhow::Result<Option<Tier>> {
    if raw.trim().eq_ignore_ascii_case("all") {
        return Ok(None);
    }
    Tier::from_str(raw).map(Some).map_err(anyhow::Error::msg)
}

/// Returns runner usage text.
#[must_use]
pub const fn help_text() -> &'static str {
    "deskr-e2e-runner\n\
     \n\
     Usage:\n\
     \x20 deskr-e2e-runner [OPTIONS]\n\
     \n\
     Options:\n\
     \x20 --deskr-bin <path>     Path to target deskr.exe binary\n\
     \x20 --phase <0..4|all>     Target phase capability ceiling (default: 0)\n\
     \x20 --tier <1..5|all>      Filter by test tier (default: all)\n\
     \x20 --feature <F1..F14|F19> Filter by v1.0 feature ID (repeatable)\n\
     \x20 --dry-run              Validate metadata, fixtures, and sandboxes without deskr.exe\n\
     \x20 --self-test            Verify harness, CLI, sandbox, gating, and v1.0 coverage (>=183)\n\
     \x20 --list                 Print matching test inventory and exit\n\
     \x20 --json <path>          Write JSON RunReport to path\n\
     \x20 --strict               Fail if any test returns SkippedCapability\n\
     \x20 --help, -h             Show this help message"
}
