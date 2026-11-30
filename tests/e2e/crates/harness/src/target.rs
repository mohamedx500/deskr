//! Target `deskr.exe` discovery and phase-capability gating.

use std::path::{Path, PathBuf};

use crate::types::{HarnessError, PhaseTarget, TestOutcome};

/// Resolved `deskr` binary target and active roadmap capability ceiling.
#[derive(Debug, Clone)]
pub struct DeskrTarget {
    binary_path: Option<PathBuf>,
    active_phase: PhaseTarget,
    dry_run: bool,
}

impl DeskrTarget {
    /// Discovers `deskr.exe` (unless `dry_run` is true) and configures phase gating.
    pub fn discover(
        explicit: Option<&Path>,
        active_phase: PhaseTarget,
        dry_run: bool,
    ) -> Result<Self, HarnessError> {
        if dry_run {
            return Ok(Self {
                binary_path: explicit.map(Path::to_path_buf),
                active_phase,
                dry_run: true,
            });
        }
        let binary_path = locate_binary(explicit)?;
        Ok(Self {
            binary_path: Some(binary_path),
            active_phase,
            dry_run: false,
        })
    }

    /// Creates a synthetic target for unit tests and `--self-test`.
    #[must_use]
    pub fn for_testing(
        binary_path: Option<PathBuf>,
        active_phase: PhaseTarget,
        dry_run: bool,
    ) -> Self {
        Self {
            binary_path,
            active_phase,
            dry_run,
        }
    }

    /// Active phase capability ceiling (`--phase`).
    #[must_use]
    pub const fn active_phase(&self) -> PhaseTarget {
        self.active_phase
    }

    /// Returns true if running in `--dry-run` mode.
    #[must_use]
    pub const fn is_dry_run(&self) -> bool {
        self.dry_run
    }

    /// Returns the discovered `deskr.exe` path or an error if unavailable.
    pub fn exe_path(&self) -> Result<&Path, HarnessError> {
        self.binary_path
            .as_deref()
            .ok_or_else(|| HarnessError::Target("no deskr binary configured".to_owned()))
    }

    /// Returns true when `active_phase >= required`.
    #[must_use]
    pub fn supports(&self, required: PhaseTarget) -> bool {
        self.active_phase >= required
    }

    /// Returns `Some(SkippedCapability)` when `required` exceeds `active_phase`.
    #[must_use]
    pub fn gate_or_ok(&self, required: PhaseTarget, reason: &str) -> Option<TestOutcome> {
        if self.supports(required) {
            None
        } else {
            Some(TestOutcome::SkippedCapability {
                required_phase: required,
                reason: format!(
                    "requires {required} (running with --phase {}); {reason}",
                    self.active_phase.as_u8()
                ),
            })
        }
    }
}

fn locate_binary(explicit: Option<&Path>) -> Result<PathBuf, HarnessError> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Ok(path.to_path_buf());
        }
        return Err(HarnessError::Target(format!(
            "explicit --deskr-bin does not exist: '{}'",
            path.display()
        )));
    }
    if let Some(env_bin) = std::env::var_os("DESKR_BIN") {
        let p = PathBuf::from(env_bin);
        if p.is_file() {
            return Ok(p);
        }
    }
    for candidate in default_binary_candidates() {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    if let Some(found) = find_on_path(exe_name()) {
        return Ok(found);
    }
    Err(HarnessError::Target(
        "could not locate deskr binary; pass --deskr-bin <path> or set DESKR_BIN".to_owned(),
    ))
}

fn default_binary_candidates() -> Vec<PathBuf> {
    let exe = exe_name();
    let mut out = Vec::new();
    if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR") {
        let base = PathBuf::from(target_dir);
        out.push(base.join("debug").join(exe));
        out.push(base.join("release").join(exe));
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let cache = PathBuf::from(profile).join(".cache").join("deskr-target");
        out.push(cache.join("debug").join(exe));
        out.push(cache.join("release").join(exe));
    }
    out
}

fn find_on_path(bin_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

const fn exe_name() -> &'static str {
    if cfg!(windows) { "deskr.exe" } else { "deskr" }
}
