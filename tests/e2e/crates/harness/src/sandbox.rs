//! Ephemeral per-test sandbox with isolated environment variables and RAII cleanup.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::types::HarnessError;

static SANDBOX_SEQ: AtomicU64 = AtomicU64::new(1);

/// Isolated temporary workspace for a single E2E test execution.
///
/// Directs `APPDATA`, `LOCALAPPDATA`, `USERPROFILE`, and `DESKR_JOURNAL_PATH`
/// into an ephemeral temp root and removes all contents on [`Drop`].
pub struct SandboxEnv {
    root: PathBuf,
    bin_dir: PathBuf,
    appdata_dir: PathBuf,
    local_appdata_dir: PathBuf,
    userprofile_dir: PathBuf,
    logs_dir: PathBuf,
}

impl SandboxEnv {
    /// Creates a new isolated sandbox directory tree under the system temp root.
    pub fn new(label: &str) -> Result<Self, HarnessError> {
        let base = std::env::var_os("DESKR_E2E_SANDBOX_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("deskr-e2e"));
        let safe_label: String = label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let pid = std::process::id();
        let seq = SANDBOX_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = base.join(format!("{safe_label}-{pid}-{seq}-{nanos}"));
        Self::create_layout(root)
    }

    fn create_layout(root: PathBuf) -> Result<Self, HarnessError> {
        let bin_dir = root.join("bin");
        let data_dir = bin_dir.join("data");
        let appdata_dir = root.join("appdata");
        let local_appdata_dir = root.join("localappdata");
        let userprofile_dir = root.join("userprofile");
        let logs_dir = root.join("logs");

        for dir in [
            &root,
            &bin_dir,
            &data_dir,
            &appdata_dir,
            &local_appdata_dir,
            &userprofile_dir,
            &logs_dir,
        ] {
            fs::create_dir_all(dir).map_err(|err| {
                HarnessError::Sandbox(format!("failed to create '{}': {err}", dir.display()))
            })?;
        }

        Ok(Self {
            root,
            bin_dir,
            appdata_dir,
            local_appdata_dir,
            userprofile_dir,
            logs_dir,
        })
    }

    /// Root directory of this ephemeral sandbox.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Isolated binary staging directory (`<root>/bin`).
    #[must_use]
    pub fn bin_dir(&self) -> &Path {
        &self.bin_dir
    }

    /// Isolated `LOCALAPPDATA` directory (`<root>/localappdata`).
    #[must_use]
    pub fn local_appdata_dir(&self) -> &Path {
        &self.local_appdata_dir
    }

    /// Isolated `APPDATA` directory (`<root>/appdata`).
    #[must_use]
    pub fn appdata_dir(&self) -> &Path {
        &self.appdata_dir
    }

    /// Isolated `USERPROFILE` directory (`<root>/userprofile`).
    #[must_use]
    pub fn userprofile_dir(&self) -> &Path {
        &self.userprofile_dir
    }

    /// Isolated logs directory (`<root>/logs`).
    #[must_use]
    pub fn logs_dir(&self) -> &Path {
        &self.logs_dir
    }

    /// Default isolated journal path under `LOCALAPPDATA/deskr/journal.json`.
    #[must_use]
    pub fn journal_path(&self) -> PathBuf {
        self.local_appdata_dir.join("deskr").join("journal.json")
    }

    /// Portable-mode journal path under `<root>/bin/data/journal.json`.
    #[must_use]
    pub fn portable_journal_path(&self) -> PathBuf {
        self.bin_dir.join("data").join("journal.json")
    }

    /// Creates `portable.flag` inside `<root>/bin/`.
    pub fn enable_portable_flag(&self) -> Result<PathBuf, HarnessError> {
        let flag = self.bin_dir.join("portable.flag");
        fs::write(&flag, b"").map_err(|err| {
            HarnessError::Sandbox(format!("failed to write '{}': {err}", flag.display()))
        })?;
        Ok(flag)
    }

    /// Copies `src_exe` into `<root>/bin/` for isolated `portable.flag` testing.
    pub fn stage_binary(&self, src_exe: &Path) -> Result<PathBuf, HarnessError> {
        let file_name = src_exe
            .file_name()
            .ok_or_else(|| HarnessError::Sandbox("binary path has no filename".to_owned()))?;
        let dest = self.bin_dir.join(file_name);
        fs::copy(src_exe, &dest).map_err(|err| {
            HarnessError::Sandbox(format!(
                "failed to stage '{}' -> '{}': {err}",
                src_exe.display(),
                dest.display()
            ))
        })?;
        Ok(dest)
    }

    /// Returns isolated environment overrides for spawned child processes.
    ///
    /// When `journal_override` is `Some(path)`, sets `DESKR_JOURNAL_PATH`;
    /// when `None`, explicitly clears `DESKR_JOURNAL_PATH` from child env.
    #[must_use]
    pub fn child_env_pairs(
        &self,
        journal_override: Option<&Path>,
    ) -> Vec<(String, Option<String>)> {
        let tmp_dir = self.root.join("tmp");
        let _ = fs::create_dir_all(&tmp_dir);
        let mut vars = vec![
            (
                "APPDATA".to_owned(),
                Some(self.appdata_dir.to_string_lossy().into_owned()),
            ),
            (
                "LOCALAPPDATA".to_owned(),
                Some(self.local_appdata_dir.to_string_lossy().into_owned()),
            ),
            (
                "USERPROFILE".to_owned(),
                Some(self.userprofile_dir.to_string_lossy().into_owned()),
            ),
            (
                "TEMP".to_owned(),
                Some(tmp_dir.to_string_lossy().into_owned()),
            ),
            (
                "TMP".to_owned(),
                Some(tmp_dir.to_string_lossy().into_owned()),
            ),
            (
                "DESKR_TEST_HEADLESS_DESKTOP".to_owned(),
                Some("1".to_owned()),
            ),
            ("DESKR_NO_AUTOSTART_HOST".to_owned(), Some("1".to_owned())),
        ];
        if let Ok(repo) = crate::probes::ProbeRunner::repo_root() {
            let assets = repo.join("assets");
            if assets.is_dir() {
                vars.push((
                    "DESKR_ASSETS_DIR".to_owned(),
                    Some(assets.to_string_lossy().into_owned()),
                ));
            }
        }
        match journal_override {
            Some(path) => vars.push((
                "DESKR_JOURNAL_PATH".to_owned(),
                Some(path.to_string_lossy().into_owned()),
            )),
            None => vars.push(("DESKR_JOURNAL_PATH".to_owned(), None)),
        }
        vars
    }

    /// Applies sandbox environment isolation directly to a [`Command`].
    pub fn apply_env(&self, cmd: &mut Command, journal_override: Option<&Path>) {
        for (key, val) in self.child_env_pairs(journal_override) {
            match val {
                Some(v) => {
                    cmd.env(key, v);
                }
                None => {
                    cmd.env_remove(key);
                }
            }
        }
    }
}

impl Drop for SandboxEnv {
    fn drop(&mut self) {
        let backoff_ms = [25_u64, 50, 75, 100];
        for (idx, delay) in backoff_ms.iter().enumerate() {
            if fs::symlink_metadata(&self.root).is_err() {
                return;
            }
            if fs::remove_dir_all(&self.root).is_ok() {
                return;
            }
            scrub_tree_junction_safe(&self.root);
            if fs::symlink_metadata(&self.root).is_err() {
                return;
            }
            if idx < backoff_ms.len() {
                thread::sleep(Duration::from_millis(*delay));
            }
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn scrub_tree_junction_safe(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if is_reparse_or_symlink(&meta) {
        clear_readonly_via_std(path, &meta);
        if fs::remove_dir(path).is_err() {
            let _ = fs::remove_file(path);
        }
        return;
    }
    if meta.is_dir() {
        scrub_normal_dir(path, &meta);
    } else {
        clear_non_reparse_attrs(path, &meta);
        let _ = fs::remove_file(path);
    }
}

fn scrub_normal_dir(dir: &Path, meta: &fs::Metadata) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => Some(entries),
        Err(_) => {
            clear_non_reparse_attrs(dir, meta);
            fs::read_dir(dir).ok()
        }
    };
    if let Some(entries) = entries {
        for entry in entries.flatten() {
            scrub_tree_junction_safe(&entry.path());
        }
    }
    clear_non_reparse_attrs(dir, meta);
    let _ = fs::remove_dir(dir);
}

fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn clear_readonly_via_std(path: &Path, meta: &fs::Metadata) {
    if meta.permissions().readonly() {
        let mut perms = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        let _ = fs::set_permissions(path, perms);
    }
}

fn clear_non_reparse_attrs(path: &Path, meta: &fs::Metadata) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const RHS_ATTR_MASK: u32 = 0x01 | 0x02 | 0x04;
        clear_readonly_via_std(path, meta);
        if meta.file_attributes() & RHS_ATTR_MASK != 0 {
            let arg = clean_attrib_arg(path);
            let _ = Command::new("attrib")
                .args(["-R", "-S", "-H", &arg])
                .output();
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().readonly() {
            let mut perms = meta.permissions();
            perms.set_mode(perms.mode() | 0o200);
            let _ = fs::set_permissions(path, perms);
        }
    }
    #[cfg(not(any(windows, unix)))]
    let _ = (path, meta);
}

#[cfg(windows)]
fn clean_attrib_arg(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if raw.len() > 3 {
        raw.trim_end_matches(['\\', '/']).to_owned()
    } else {
        raw.into_owned()
    }
}
