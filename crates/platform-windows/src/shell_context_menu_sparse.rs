//! Tier-1 Windows 11 Sparse MSIX package registration and discovery for `WindowsShellContextMenu`.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE,
    REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::core::{PCWSTR, PWSTR, w};

use crate::reg_hkcu::to_wide;
use crate::shell_context_menu::SPARSE_PACKAGE_NAME;

fn is_developer_mode_enabled() -> bool {
    let mut hkey = HKEY::default();
    let subkey = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock");
    // SAFETY: Opens HKLM AppModelUnlock policy key read-only to check Developer Mode.
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey,
            Some(0),
            KEY_QUERY_VALUE,
            &raw mut hkey,
        )
    };
    if rc.is_err() {
        return false;
    }
    let mut val = 0u32;
    let mut len = 4u32;
    let mut ty = REG_VALUE_TYPE::default();
    // SAFETY: Queries DWORD value `AllowDevelopmentWithoutDevLicense` into stack `val`.
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            w!("AllowDevelopmentWithoutDevLicense"),
            None,
            Some(&raw mut ty),
            Some((&raw mut val).cast::<u8>()),
            Some(&raw mut len),
        )
    };
    // SAFETY: Closes opened HKLM handle unconditionally.
    let _ = unsafe { RegCloseKey(hkey) };
    q.is_ok() && ty == REG_DWORD && val == 1
}

fn find_sparse_manifest(exe_dir: &Path) -> Option<PathBuf> {
    let direct = exe_dir
        .join("assets")
        .join("shell_menu")
        .join("AppxManifest.xml");
    if direct.is_file() {
        return Some(direct);
    }
    let repo_rel = exe_dir
        .parent()
        .and_then(Path::parent)
        .map(|r| r.join("assets").join("shell_menu").join("AppxManifest.xml"));
    repo_rel.filter(|p| p.is_file())
}

pub(crate) fn try_register_sparse_package(exe_path: &Path) -> bool {
    let Some(exe_dir) = exe_path.parent() else {
        return false;
    };
    if !exe_dir.join("deskr_shell_menu.dll").is_file() {
        return false;
    }
    let ext_loc = exe_dir.to_string_lossy().replace('\'', "''");
    let signed_msix = exe_dir.join("deskr_shell_menu.msix");
    let ps_cmd = if signed_msix.is_file() {
        let p = signed_msix.to_string_lossy().replace('\'', "''");
        format!("Add-AppxPackage -Path '{p}' -ExternalLocation '{ext_loc}' -ErrorAction Stop")
    } else if is_developer_mode_enabled()
        && let Some(manifest) = find_sparse_manifest(exe_dir)
    {
        let p = manifest.to_string_lossy().replace('\'', "''");
        format!("Add-AppxPackage -Register '{p}' -ExternalLocation '{ext_loc}' -ErrorAction Stop")
    } else {
        return false;
    };
    run_hidden_powershell(&ps_cmd)
}

pub(crate) fn unregister_sparse_package() {
    let cmd = format!(
        "Get-AppxPackage -Name '{SPARSE_PACKAGE_NAME}' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue"
    );
    let _ = run_hidden_powershell(&cmd);
}

fn run_hidden_powershell(script: &str) -> bool {
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .is_ok_and(|o| o.status.success())
}

pub(crate) fn is_sparse_package_installed() -> bool {
    let sub = to_wide(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
    );
    let mut hkey = HKEY::default();
    // SAFETY: Opens per-user AppModel package repository key read-only to check presence quickly.
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            Some(0),
            KEY_ENUMERATE_SUB_KEYS,
            &raw mut hkey,
        )
    };
    if rc.is_err() {
        return false;
    }
    let prefix = format!("{SPARSE_PACKAGE_NAME}_");
    let mut found = false;
    let mut idx = 0u32;
    let mut buf = [0u16; 256];
    loop {
        let mut len = buf.len() as u32;
        // SAFETY: Enumerates subkey names into writable stack `buf`.
        let er = unsafe {
            RegEnumKeyExW(
                hkey,
                idx,
                Some(PWSTR(buf.as_mut_ptr())),
                &raw mut len,
                None,
                None,
                None,
                None,
            )
        };
        if er.is_err() {
            break;
        }
        let name = String::from_utf16_lossy(&buf[..len as usize]);
        if name.starts_with(&prefix) {
            found = true;
            break;
        }
        idx = idx.saturating_add(1);
    }
    // SAFETY: Closes opened HKCU package key unconditionally.
    let _ = unsafe { RegCloseKey(hkey) };
    found
}
