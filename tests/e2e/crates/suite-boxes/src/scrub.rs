//! Junction-safe Windows sandbox profile and temporary artifact scrubbing.

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;

use deskr_e2e_harness::TestContext;

/// RAII cleanup guard clearing Windows ReadOnly/Hidden/System/ReparsePoint Shell/WinINet
/// artifacts inside `SandboxEnv` before `SandboxEnv::drop` runs `fs::remove_dir_all`.
pub(crate) struct SandboxProfileCleanup {
    dirs: Vec<PathBuf>,
}

impl SandboxProfileCleanup {
    /// Captures the four `SandboxEnv` profile/temp roots for cleanup on `Drop`.
    pub(crate) fn for_context(ctx: &TestContext<'_>) -> Self {
        Self {
            dirs: vec![
                ctx.sandbox.userprofile_dir().to_path_buf(),
                ctx.sandbox.local_appdata_dir().to_path_buf(),
                ctx.sandbox.appdata_dir().to_path_buf(),
                ctx.sandbox.root().join("tmp"),
            ],
        }
    }
}

impl Drop for SandboxProfileCleanup {
    fn drop(&mut self) {
        for dir in &self.dirs {
            scrub_windows_dir(dir);
        }
    }
}

/// Removes `dir` cleanly, falling back to junction-safe attribute scrubbing on Windows.
pub(crate) fn scrub_windows_dir(dir: &Path) {
    if fs::symlink_metadata(dir).is_err() {
        return;
    }
    if fs::remove_dir_all(dir).is_err() && cfg!(windows) {
        scrub_windows_attrib_rd(dir);
    }
}

/// Recursively removes `path` without traversing reparse points or NTFS junctions.
pub(crate) fn scrub_windows_attrib_rd(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if is_reparse_or_symlink(&meta) {
        if meta.permissions().readonly() {
            let mut perms = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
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
            scrub_windows_attrib_rd(&entry.path());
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

fn clear_non_reparse_attrs(path: &Path, meta: &fs::Metadata) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const RHS_ATTR_MASK: u32 = 0x01 | 0x02 | 0x04;
        if meta.permissions().readonly() {
            let mut perms = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_e2e_harness::SandboxEnv;

    #[cfg(windows)]
    fn apply_win_rhs(path: &Path) {
        let arg = clean_attrib_arg(path);
        let ok = Command::new("attrib")
            .args(["+R", "+H", "+S", &arg])
            .status()
            .expect("spawn attrib +R +H +S")
            .success();
        assert!(ok, "attrib +R +H +S failed for {arg}");
    }

    #[cfg(windows)]
    fn create_ntfs_junction(junction: &Path, target: &Path) {
        use std::os::windows::fs::MetadataExt;
        use std::os::windows::process::CommandExt;

        let ok = Command::new("cmd")
            .raw_arg(format!(
                "/C mklink /J \"{}\" \"{}\"",
                junction.display(),
                target.display()
            ))
            .status()
            .expect("spawn mklink /J")
            .success();
        assert!(ok, "mklink /J failed");
        let meta = fs::symlink_metadata(junction).expect("junction symlink_metadata");
        assert_ne!(meta.file_attributes() & 0x0400, 0, "expected reparse point");
    }

    #[cfg(windows)]
    fn assert_junction_scrub_preserved_sentinel(
        junction: &Path,
        scrub_root: &Path,
        sentinel: &Path,
    ) {
        use std::os::windows::fs::MetadataExt;
        assert!(
            fs::symlink_metadata(junction).is_err(),
            "junction must be removed"
        );
        assert!(
            fs::symlink_metadata(scrub_root).is_err(),
            "scrub_root must be removed"
        );
        assert!(
            sentinel.is_file(),
            "external sentinel.txt must remain intact"
        );
        let after_rhs = fs::metadata(sentinel)
            .expect("meta after")
            .file_attributes()
            & 0x07;
        assert_eq!(
            after_rhs, 0x07,
            "external sentinel.txt +R +H +S must be preserved"
        );
    }

    #[cfg(windows)]
    #[test]
    fn scrub_removes_ntfs_junction_without_mutating_external_rhs_target() {
        use std::os::windows::fs::MetadataExt;

        let sandbox = SandboxEnv::new("scrub-junction-rhs").expect("sandbox");
        let ext_dir = sandbox.root().join("external_target");
        fs::create_dir_all(&ext_dir).expect("mkdir ext");
        let sentinel = ext_dir.join("sentinel.txt");
        fs::write(&sentinel, b"do not strip attributes or delete").expect("write sentinel");
        apply_win_rhs(&sentinel);
        assert_eq!(
            fs::metadata(&sentinel).expect("meta").file_attributes() & 0x07,
            0x07
        );

        for (case_name, use_dir_wrapper) in [("via_attrib_rd", false), ("via_scrub_dir", true)] {
            let scrub_root = sandbox.userprofile_dir().join(case_name);
            let nested = scrub_root.join("nested");
            fs::create_dir_all(&nested).expect("mkdir nested");
            let local_ini = nested.join("desktop.ini");
            fs::write(&local_ini, b"[ShellClassInfo]").expect("write local ini");
            apply_win_rhs(&local_ini);

            let junction = scrub_root.join("ext_junction");
            create_ntfs_junction(&junction, &ext_dir);
            if use_dir_wrapper {
                scrub_windows_dir(&scrub_root);
            } else {
                scrub_windows_attrib_rd(&scrub_root);
            }
            assert_junction_scrub_preserved_sentinel(&junction, &scrub_root, &sentinel);
        }

        let direct_junction = sandbox.userprofile_dir().join("direct_junction");
        create_ntfs_junction(&direct_junction, &ext_dir);
        scrub_windows_attrib_rd(&direct_junction);
        assert_junction_scrub_preserved_sentinel(&direct_junction, &direct_junction, &sentinel);

        scrub_windows_attrib_rd(&ext_dir);
        assert!(fs::symlink_metadata(&ext_dir).is_err());
    }

    #[test]
    fn scrub_removes_nospace_ampersand_dir_with_rhs_nested_files() {
        let sandbox = SandboxEnv::new("scrub-amp-nospace").expect("sandbox");
        for (dir_name, use_dir_wrapper) in [("foo&bar", false), ("baz&qux", true)] {
            let amp_root = sandbox.userprofile_dir().join(dir_name);
            let nested = amp_root.join("sub&dir");
            fs::create_dir_all(&nested).expect("mkdir nested ampersand");
            let file_path = nested.join("item&1.ini");
            fs::write(&file_path, b"rhs=1").expect("write item");

            for path in [&file_path, &nested, &amp_root] {
                let mut perms = fs::metadata(path).expect("meta").permissions();
                perms.set_readonly(true);
                fs::set_permissions(path, perms).expect("set readonly");
            }
            #[cfg(windows)]
            for path in [&file_path, &nested, &amp_root] {
                apply_win_rhs(path);
            }

            if use_dir_wrapper {
                scrub_windows_dir(&amp_root);
            } else {
                scrub_windows_attrib_rd(&amp_root);
            }

            assert!(
                fs::symlink_metadata(&file_path).is_err(),
                "nested file must be deleted"
            );
            assert!(
                fs::symlink_metadata(&amp_root).is_err(),
                "{dir_name} must be deleted"
            );
        }
    }

    #[cfg(windows)]
    fn set_reparse_readonly(path: &Path) {
        use std::os::windows::fs::MetadataExt;
        let meta = fs::symlink_metadata(path).expect("reparse symlink_metadata");
        let mut perms = meta.permissions();
        perms.set_readonly(true);
        fs::set_permissions(path, perms).expect("set reparse readonly");
        let after = fs::symlink_metadata(path).expect("reparse meta after");
        assert_eq!(
            after.file_attributes() & 0x0401,
            0x0401,
            "expected readonly reparse point"
        );
    }

    #[cfg(windows)]
    #[test]
    fn scrub_removes_readonly_live_ntfs_junction_without_mutating_target() {
        let sandbox = SandboxEnv::new("scrub-ro-live-j").expect("sandbox");
        let ext_dir = sandbox.root().join("external_target");
        fs::create_dir_all(&ext_dir).expect("mkdir ext");
        let sentinel = ext_dir.join("sentinel.txt");
        fs::write(&sentinel, b"preserve rhs").expect("write sentinel");
        apply_win_rhs(&sentinel);

        for (case_name, use_dir_wrapper) in [("via_attrib_rd", false), ("via_scrub_dir", true)] {
            let scrub_root = sandbox.userprofile_dir().join(case_name);
            fs::create_dir_all(&scrub_root).expect("mkdir scrub_root");
            let ro_junction = scrub_root.join("ro_junction");
            create_ntfs_junction(&ro_junction, &ext_dir);
            set_reparse_readonly(&ro_junction);
            if use_dir_wrapper {
                scrub_windows_dir(&scrub_root);
            } else {
                scrub_windows_attrib_rd(&scrub_root);
            }
            assert_junction_scrub_preserved_sentinel(&ro_junction, &scrub_root, &sentinel);
        }

        let direct_ro = sandbox.userprofile_dir().join("direct_ro_junction");
        create_ntfs_junction(&direct_ro, &ext_dir);
        set_reparse_readonly(&direct_ro);
        scrub_windows_attrib_rd(&direct_ro);
        assert_junction_scrub_preserved_sentinel(&direct_ro, &direct_ro, &sentinel);

        scrub_windows_attrib_rd(&ext_dir);
        assert!(fs::symlink_metadata(&ext_dir).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn scrub_removes_readonly_dangling_ntfs_junction() {
        let sandbox = SandboxEnv::new("scrub-ro-dangling-j").expect("sandbox");
        for (case_name, use_dir_wrapper) in [("via_attrib_rd", false), ("via_scrub_dir", true)] {
            let target = sandbox.root().join(format!("missing_{case_name}"));
            fs::create_dir_all(&target).expect("mkdir target");
            let scrub_root = sandbox.userprofile_dir().join(case_name);
            fs::create_dir_all(&scrub_root).expect("mkdir scrub_root");
            let dangling_ro = scrub_root.join("dangling_ro");
            create_ntfs_junction(&dangling_ro, &target);
            fs::remove_dir_all(&target).expect("delete target to make dangling");
            set_reparse_readonly(&dangling_ro);
            if use_dir_wrapper {
                scrub_windows_dir(&scrub_root);
            } else {
                scrub_windows_attrib_rd(&scrub_root);
            }
            assert!(fs::symlink_metadata(&dangling_ro).is_err());
            assert!(fs::symlink_metadata(&scrub_root).is_err());
        }

        let direct_target = sandbox.root().join("missing_direct");
        fs::create_dir_all(&direct_target).expect("mkdir direct_target");
        let direct_dangling = sandbox.userprofile_dir().join("direct_dangling_ro");
        create_ntfs_junction(&direct_dangling, &direct_target);
        fs::remove_dir_all(&direct_target).expect("delete direct_target");
        set_reparse_readonly(&direct_dangling);
        scrub_windows_attrib_rd(&direct_dangling);
        assert!(fs::symlink_metadata(&direct_dangling).is_err());
    }
}
