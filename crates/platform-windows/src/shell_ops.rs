//! Windows `ShellExecutor` (`ShellExecuteW`) and `ShellFileOps` (`IFileOperation` / `IShellLinkW`).

use std::path::{Path, PathBuf};

use deskr_platform::{PlatformError, ShellExecutor, ShellFileOps};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI, FOF_SILENT,
    FileOperation, IFileOperation, IShellItem, IShellLinkW, SHCreateItemFromParsingName,
    ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, Interface, PCWSTR, w};

/// Windows shell launcher and file operation backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsShellOps;

struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    fn ensure_sta() -> Self {
        // SAFETY: Best-effort STA initialization for threads without an existing COM apartment.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Pairs with successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

impl ShellExecutor for WindowsShellOps {
    fn open_item(&self, path: &Path) -> Result<(), PlatformError> {
        let file_w = HSTRING::from(path.as_os_str());
        // SAFETY: `file_w` is valid UTF-16; `ShellExecuteW` opens the item with the default verb.
        let hinst = unsafe {
            ShellExecuteW(
                Some(HWND::default()),
                w!("open"),
                &file_w,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (hinst.0 as isize) <= 32 {
            return Err(PlatformError::OperationFailed(format!(
                "ShellExecuteW failed for '{}' (code {})",
                path.display(),
                hinst.0 as isize
            )));
        }
        Ok(())
    }

    fn open_with(&self, executable: &Path, targets: &[PathBuf]) -> Result<(), PlatformError> {
        if targets.is_empty() {
            return self.open_item(executable);
        }
        let exe_w = HSTRING::from(executable.as_os_str());
        let args = targets
            .iter()
            .map(|p| format!("\"{}\"", p.display()))
            .collect::<Vec<_>>()
            .join(" ");
        let args_w = HSTRING::from(args);
        let dir_w = executable
            .parent()
            .map(|p| HSTRING::from(p.as_os_str()))
            .unwrap_or_default();
        // SAFETY: `exe_w` and `args_w` are valid `HSTRING`s for `ShellExecuteW`.
        let hinst = unsafe {
            ShellExecuteW(
                Some(HWND::default()),
                w!("open"),
                &exe_w,
                &args_w,
                &dir_w,
                SW_SHOWNORMAL,
            )
        };
        if (hinst.0 as isize) <= 32 {
            return Err(PlatformError::OperationFailed(format!(
                "ShellExecuteW open_with failed for '{}' (code {})",
                executable.display(),
                hinst.0 as isize
            )));
        }
        Ok(())
    }
}

impl ShellFileOps for WindowsShellOps {
    fn copy_items(&self, sources: &[PathBuf], dest_dir: &Path) -> Result<(), PlatformError> {
        run_transfer_op(sources, dest_dir, true)
    }

    fn move_items(&self, sources: &[PathBuf], dest_dir: &Path) -> Result<(), PlatformError> {
        run_transfer_op(sources, dest_dir, false)
    }

    fn create_links(&self, sources: &[PathBuf], dest_dir: &Path) -> Result<(), PlatformError> {
        let _com = ComApartmentGuard::ensure_sta();
        std::fs::create_dir_all(dest_dir)
            .map_err(|e| PlatformError::OperationFailed(format!("create_dir_all: {e}")))?;
        for src in sources {
            let stem = src
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("shortcut");
            let link_path = unique_link_path(dest_dir, stem);
            create_single_lnk(src, &link_path)?;
        }
        Ok(())
    }

    fn rename_item(&self, path: &Path, new_name: &str) -> Result<PathBuf, PlatformError> {
        let trimmed = new_name.trim();
        if trimmed.is_empty()
            || trimmed.contains('\\')
            || trimmed.contains('/')
            || trimmed == "."
            || trimmed == ".."
        {
            return Err(PlatformError::OperationFailed(
                "invalid filename for rename".into(),
            ));
        }
        let parent = path
            .parent()
            .ok_or_else(|| PlatformError::OperationFailed("item has no parent directory".into()))?;
        let target = parent.join(trimmed);
        if target == path {
            return Ok(target);
        }
        ensure_rename_target_available(path, &target)?;
        if rename_via_shell_op(path, trimmed).is_ok() && has_exact_file_name(&target, &target) {
            return Ok(target);
        }
        std::fs::rename(path, &target)
            .map_err(|e| PlatformError::OperationFailed(format!("rename failed: {e}")))?;
        Ok(target)
    }

    fn recycle_items(&self, paths: &[PathBuf]) -> Result<(), PlatformError> {
        if paths.is_empty() {
            return Ok(());
        }
        let _com = ComApartmentGuard::ensure_sta();
        let op = create_file_op(FOF_ALLOWUNDO.0 | FOF_SILENT.0 | FOF_NOERRORUI.0)?;
        for path in paths {
            let item = shell_item_for_path(path)?;
            // SAFETY: `op` and `item` are live COM objects on this STA thread.
            unsafe { op.DeleteItem(&item, None) }
                .map_err(|e| PlatformError::OperationFailed(format!("DeleteItem: {e}")))?;
        }
        // SAFETY: Executes queued recycle-bin deletions via `IFileOperation`.
        unsafe { op.PerformOperations() }
            .map_err(|e| PlatformError::OperationFailed(format!("PerformOperations: {e}")))
    }
}

fn run_transfer_op(
    sources: &[PathBuf],
    dest_dir: &Path,
    is_copy: bool,
) -> Result<(), PlatformError> {
    if sources.is_empty() {
        return Ok(());
    }
    let _com = ComApartmentGuard::ensure_sta();
    let op = create_file_op(FOF_NOCONFIRMMKDIR.0)?;
    let dest_item = shell_item_for_path(dest_dir)?;
    for src in sources {
        let src_item = shell_item_for_path(src)?;
        // SAFETY: `op`, `src_item`, and `dest_item` are valid COM interfaces on this thread.
        let res = unsafe {
            if is_copy {
                op.CopyItem(&src_item, &dest_item, None, None)
            } else {
                op.MoveItem(&src_item, &dest_item, None, None)
            }
        };
        res.map_err(|e| PlatformError::OperationFailed(format!("Copy/MoveItem: {e}")))?;
    }
    // SAFETY: Executes queued copy/move operations.
    unsafe { op.PerformOperations() }
        .map_err(|e| PlatformError::OperationFailed(format!("PerformOperations: {e}")))
}

fn ensure_rename_target_available(path: &Path, target: &Path) -> Result<(), PlatformError> {
    if std::fs::symlink_metadata(target).is_ok() {
        let same_entry = matches!(
            (std::fs::canonicalize(path), std::fs::canonicalize(target)),
            (Ok(a), Ok(b)) if a == b
        );
        if !same_entry {
            return Err(PlatformError::OperationFailed(format!(
                "rename target already exists: '{}'",
                target.display()
            )));
        }
    }
    Ok(())
}

fn has_exact_file_name(path: &Path, expected: &Path) -> bool {
    let Ok(canon) = std::fs::canonicalize(path) else {
        return false;
    };
    canon.file_name() == expected.file_name()
}

fn rename_via_shell_op(path: &Path, new_name: &str) -> Result<(), PlatformError> {
    let _com = ComApartmentGuard::ensure_sta();
    let op = create_file_op(FOF_SILENT.0 | FOF_NOERRORUI.0 | FOF_NOCONFIRMATION.0)?;
    let item = shell_item_for_path(path)?;
    let new_w = HSTRING::from(new_name);
    // SAFETY: `op` and `item` are valid COM objects and `new_w` is a valid `HSTRING`.
    unsafe { op.RenameItem(&item, &new_w, None) }
        .map_err(|e| PlatformError::OperationFailed(format!("RenameItem: {e}")))?;
    // SAFETY: Executes the queued rename.
    unsafe { op.PerformOperations() }
        .map_err(|e| PlatformError::OperationFailed(format!("PerformOperations: {e}")))
}

fn create_file_op(flags: u32) -> Result<IFileOperation, PlatformError> {
    // SAFETY: Instantiates in-proc Shell `IFileOperation` on STA thread.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| {
            PlatformError::OperationFailed(format!("CoCreateInstance(FileOperation): {e}"))
        })?;
    // SAFETY: Configures operation flags on `op`.
    unsafe { op.SetOperationFlags(windows::Win32::UI::Shell::FILEOPERATION_FLAGS(flags)) }
        .map_err(|e| PlatformError::OperationFailed(format!("SetOperationFlags: {e}")))?;
    Ok(op)
}

fn shell_item_for_path(path: &Path) -> Result<IShellItem, PlatformError> {
    let path_w = HSTRING::from(path.as_os_str());
    // SAFETY: `path_w` is valid UTF-16 and `SHCreateItemFromParsingName` returns an `IShellItem`.
    unsafe { SHCreateItemFromParsingName(&path_w, None) }.map_err(|e| {
        PlatformError::OperationFailed(format!(
            "SHCreateItemFromParsingName('{}'): {e}",
            path.display()
        ))
    })
}

fn create_single_lnk(target: &Path, lnk_path: &Path) -> Result<(), PlatformError> {
    // SAFETY: Instantiates `IShellLinkW` on STA thread.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_ALL) }
        .map_err(|e| PlatformError::OperationFailed(format!("CoCreateInstance(ShellLink): {e}")))?;
    let target_w = HSTRING::from(target.as_os_str());
    // SAFETY: Sets shortcut target path.
    unsafe { link.SetPath(&target_w) }
        .map_err(|e| PlatformError::OperationFailed(format!("IShellLinkW::SetPath: {e}")))?;
    if let Some(parent) = target.parent() {
        let dir_w = HSTRING::from(parent.as_os_str());
        // SAFETY: Sets shortcut working directory.
        let _ = unsafe { link.SetWorkingDirectory(&dir_w) };
    }
    let persist: IPersistFile = link
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("cast<IPersistFile>: {e}")))?;
    let lnk_w = HSTRING::from(lnk_path.as_os_str());
    // SAFETY: Saves the `.lnk` file to `lnk_w`.
    unsafe { persist.Save(&lnk_w, true) }
        .map_err(|e| PlatformError::OperationFailed(format!("IPersistFile::Save: {e}")))
}

fn unique_link_path(dir: &Path, base: &str) -> PathBuf {
    let first = dir.join(format!("{base}.lnk"));
    if !first.exists() {
        return first;
    }
    for idx in 2..=999 {
        let candidate = dir.join(format!("{base} ({idx}).lnk"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{base}_{}.lnk", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_ops_rename_and_create_link_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("deskr_shell_ops_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let file = dir.join("sample.txt");
        std::fs::write(&file, b"hello").expect("write");

        let ops = WindowsShellOps;
        let renamed = ops.rename_item(&file, "renamed.txt").expect("rename");
        assert!(renamed.ends_with("renamed.txt"));
        assert!(renamed.is_file());

        let lnk_dir = dir.join("links");
        ops.create_links(std::slice::from_ref(&renamed), &lnk_dir)
            .expect("create_links");
        assert!(lnk_dir.join("renamed.txt.lnk").is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_item_rejects_existing_distinct_target_without_overwrite() {
        let dir =
            std::env::temp_dir().join(format!("deskr_shell_ops_collision_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        std::fs::write(&a, b"a").expect("write a");
        std::fs::write(&b, b"b").expect("write b");

        let ops = WindowsShellOps;
        assert!(ops.rename_item(&a, "b.txt").is_err());
        assert_eq!(std::fs::read(&a).expect("read a"), b"a");
        assert_eq!(std::fs::read(&b).expect("read b"), b"b");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_item_allows_case_only_rename() {
        let dir = std::env::temp_dir().join(format!("deskr_shell_ops_case_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let file = dir.join("case.txt");
        std::fs::write(&file, b"case").expect("write");

        let ops = WindowsShellOps;
        let renamed = ops.rename_item(&file, "Case.txt").expect("case rename");
        let canon = std::fs::canonicalize(&renamed).expect("canon");
        assert_eq!(canon.file_name().and_then(|n| n.to_str()), Some("Case.txt"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
