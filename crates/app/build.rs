#![forbid(unsafe_code)]
//! Embeds official Deskr icon, Win32 VERSIONINFO (`FileDescription = "Deskr"`), and `asInvoker`
//! DPI-aware application manifest into `deskr.exe` for clean Task Manager & Store presentation.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=deskr.manifest");
    println!("cargo:rerun-if-changed=../../assets/shell_menu/deskr.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Ok(manifest_dir) = env::var("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        return;
    };
    let Ok(out_dir) = env::var("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=Windows SDK rc.exe not found; skipping deskr.exe resource embed");
        return;
    };
    let icon_path = manifest_dir
        .join("..")
        .join("..")
        .join("assets")
        .join("shell_menu")
        .join("deskr.ico");
    let manifest_path = manifest_dir.join("deskr.manifest");
    if !icon_path.is_file() || !manifest_path.is_file() {
        return;
    }
    let rc_path = out_dir.join("deskr.rc");
    let res_path = out_dir.join("deskr.res");
    let rc_content = render_rc(&icon_path, &manifest_path);
    if fs::write(&rc_path, rc_content).is_err() {
        return;
    }
    let status = Command::new(rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status();
    if status.is_ok_and(|s| s.success()) && res_path.is_file() {
        println!("cargo:rustc-link-arg-bin=deskr={}", res_path.display());
    }
}

fn render_rc(icon_path: &Path, manifest_path: &Path) -> String {
    let icon = escape_rc_path(icon_path);
    let manifest = escape_rc_path(manifest_path);
    format!(
        "1 ICON \"{icon}\"\r\n\
         1 24 \"{manifest}\"\r\n\
         1 VERSIONINFO\r\n\
         FILEVERSION 1,0,5,0\r\n\
         PRODUCTVERSION 1,0,5,0\r\n\
         FILEOS 0x40004L\r\n\
         FILETYPE 0x1L\r\n\
         BEGIN\r\n\
           BLOCK \"StringFileInfo\"\r\n\
           BEGIN\r\n\
             BLOCK \"040904B0\"\r\n\
             BEGIN\r\n\
               VALUE \"CompanyName\", \"Deskr Contributors\"\r\n\
               VALUE \"FileDescription\", \"Deskr\"\r\n\
               VALUE \"FileVersion\", \"1.0.5.0\"\r\n\
               VALUE \"InternalName\", \"deskr\"\r\n\
               VALUE \"OriginalFilename\", \"deskr.exe\"\r\n\
               VALUE \"ProductName\", \"Deskr\"\r\n\
               VALUE \"ProductVersion\", \"1.0.5.0\"\r\n\
             END\r\n\
           END\r\n\
           BLOCK \"VarFileInfo\"\r\n\
           BEGIN\r\n\
             VALUE \"Translation\", 0x0409, 1200\r\n\
           END\r\n\
         END\r\n"
    )
}

fn escape_rc_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\")
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(kits)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for dir in versions.into_iter().rev() {
        let cand = dir.join("x64").join("rc.exe");
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}
