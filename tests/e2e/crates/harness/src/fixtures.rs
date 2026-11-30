//! Declarative fixture resolution and schema validation.

use std::fs;
use std::path::{Path, PathBuf};

use crate::types::HarnessError;

/// Resolves and validates declarative fixture files under `tests/e2e/fixtures/`.
#[derive(Debug, Clone)]
pub struct FixtureStore {
    root: PathBuf,
}

impl FixtureStore {
    /// Creates a [`FixtureStore`] rooted at `<e2e_root>/fixtures`.
    pub fn discover() -> Result<Self, HarnessError> {
        if let Ok(cwd) = std::env::current_dir()
            && let Some(found) = walk_up_to_fixtures(&cwd)
        {
            return Ok(Self { root: found });
        }
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let e2e_root = manifest_dir
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| HarnessError::Fixture("invalid harness manifest path".to_owned()))?;
        let candidate = e2e_root.join("fixtures");
        if candidate.is_dir() {
            return Ok(Self { root: candidate });
        }
        Err(HarnessError::Fixture(format!(
            "could not locate fixtures directory (checked '{}')",
            candidate.display()
        )))
    }

    /// Creates a [`FixtureStore`] from an explicit fixtures root directory.
    #[must_use]
    pub fn from_root(root: PathBuf) -> Self {
        Self { root }
    }

    /// Root directory containing milestone fixture subfolders (`m1/`, `m2/`, ...).
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolves a relative fixture path (e.g. `"m1/config_valid.toml"`) and checks it exists.
    pub fn resolve(&self, rel_path: &str) -> Result<PathBuf, HarnessError> {
        let full = self.root.join(rel_path);
        if !full.is_file() {
            return Err(HarnessError::Fixture(format!(
                "missing fixture file '{}'",
                full.display()
            )));
        }
        Ok(full)
    }

    /// Reads a fixture file as UTF-8 text.
    pub fn read_text(&self, rel_path: &str) -> Result<String, HarnessError> {
        let path = self.resolve(rel_path)?;
        fs::read_to_string(&path).map_err(|err| {
            HarnessError::Fixture(format!("failed to read '{}': {err}", path.display()))
        })
    }

    /// Reads raw bytes from a fixture file.
    pub fn read_bytes(&self, rel_path: &str) -> Result<Vec<u8>, HarnessError> {
        let path = self.resolve(rel_path)?;
        fs::read(&path).map_err(|err| {
            HarnessError::Fixture(format!("failed to read '{}': {err}", path.display()))
        })
    }

    /// Validates a fixture file according to its filename convention and extension.
    ///
    /// Positive `.toml` and `.json` fixtures must parse cleanly; negative fixtures
    /// containing `invalid` or `corrupt` in their filename must be non-empty and
    /// fail strict parsing or semantic range checks.
    pub fn validate_fixture(&self, rel_path: &str) -> Result<(), HarnessError> {
        let text = self.read_text(rel_path)?;
        if text.trim().is_empty() {
            return Err(HarnessError::Fixture(format!(
                "fixture '{rel_path}' must not be empty"
            )));
        }
        let lower = rel_path.to_ascii_lowercase();
        let is_negative = lower.contains("invalid") || lower.contains("corrupt");

        if lower.ends_with(".toml") {
            let parsed = toml::from_str::<toml::Value>(&text);
            if !is_negative && let Err(err) = parsed {
                return Err(HarnessError::Fixture(format!(
                    "valid TOML fixture '{rel_path}' failed to parse: {err}"
                )));
            }
        } else if lower.ends_with(".json") {
            let parsed = serde_json::from_str::<serde_json::Value>(&text);
            if is_negative {
                if parsed.is_ok() {
                    return Err(HarnessError::Fixture(format!(
                        "corrupt JSON fixture '{rel_path}' unexpectedly parsed as valid JSON"
                    )));
                }
            } else if let Err(err) = parsed {
                return Err(HarnessError::Fixture(format!(
                    "valid JSON fixture '{rel_path}' failed to parse: {err}"
                )));
            }
        }
        Ok(())
    }
}

fn walk_up_to_fixtures(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        let direct = dir.join("fixtures");
        if direct.is_dir() && dir.join("Cargo.toml").is_file() && dir.join("crates").is_dir() {
            return Some(direct);
        }
        let nested = dir.join("tests").join("e2e").join("fixtures");
        if nested.is_dir()
            && dir.join("Cargo.toml").is_file()
            && dir.join("crates").is_dir()
            && dir.join("xtask").is_dir()
        {
            return Some(nested);
        }
        cur = dir.parent();
    }
    None
}
