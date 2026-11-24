//! `cargo xtask lint-deps` implementation enforcing layering, safety, and WinEvent rules.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};

use crate::lint_rules::{
    CargoMetadata, PackageMeta, check_dependency_dag, is_platform_or_render_crate,
};

const FORBIDDEN_WIN32_PREFIXES: &[&str] = &[
    "windows::",
    "windows_sys::",
    "windows_core::",
    "windows_implement::",
    "winapi::",
];

/// Runs all workspace dependency, `unsafe`, Win32 isolation, and WinEvent checks.
pub fn execute(args: &[String]) -> anyhow::Result<()> {
    if !args.is_empty() {
        bail!("lint-deps takes no positional arguments");
    }
    let meta = load_metadata()?;
    let members: BTreeSet<&str> = meta.workspace_members.iter().map(String::as_str).collect();
    let workspace_pkgs: Vec<&PackageMeta> = meta
        .packages
        .iter()
        .filter(|pkg| members.contains(pkg.id.as_str()))
        .collect();

    check_dependency_dag(&workspace_pkgs)?;
    check_crate_sources(&workspace_pkgs, &meta.workspace_root)?;
    println!("lint-deps: all dependency DAG, unsafe, Win32 isolation, and WinEvent checks passed");
    Ok(())
}

fn load_metadata() -> anyhow::Result<CargoMetadata> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let output = Command::new(cargo)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .context("failed to execute cargo metadata")?;
    if !output.status.success() {
        bail!("cargo metadata failed with status {}", output.status);
    }
    serde_json::from_slice(&output.stdout).context("failed to parse cargo metadata JSON")
}

fn check_crate_sources(pkgs: &[&PackageMeta], root: &Path) -> anyhow::Result<()> {
    let forbidden_hook = ["WINEVENT", "INCONTEXT"].join("_");
    for pkg in pkgs {
        let crate_dir = pkg
            .manifest_path
            .parent()
            .with_context(|| format!("missing parent dir for {}", pkg.manifest_path.display()))?;
        let src_dir = crate_dir.join("src");
        let allow_unsafe = is_platform_or_render_crate(&pkg.name);
        if !allow_unsafe {
            verify_forbid_unsafe(&pkg.name, &src_dir)?;
        }
        let mut rs_files = Vec::new();
        collect_rs_files(&src_dir, &mut rs_files)?;
        for file in rs_files {
            let content = std::fs::read_to_string(&file)
                .with_context(|| format!("failed to read {}", file.display()))?;
            check_file_content(
                &pkg.name,
                &file,
                &content,
                allow_unsafe,
                &forbidden_hook,
                root,
            )?;
        }
    }
    Ok(())
}

fn verify_forbid_unsafe(crate_name: &str, src_dir: &Path) -> anyhow::Result<()> {
    let root_file = if src_dir.join("lib.rs").exists() {
        src_dir.join("lib.rs")
    } else {
        src_dir.join("main.rs")
    };
    let text = std::fs::read_to_string(&root_file)
        .with_context(|| format!("missing crate root {}", root_file.display()))?;
    if !text.contains("#![forbid(unsafe_code)]") {
        bail!(
            "crate '{crate_name}' must declare #![forbid(unsafe_code)] in {}",
            root_file.display()
        );
    }
    Ok(())
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir).with_context(|| format!("read_dir {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn check_file_content(
    crate_name: &str,
    file: &Path,
    content: &str,
    allow_win32_and_unsafe: bool,
    forbidden_hook: &str,
    root: &Path,
) -> anyhow::Result<()> {
    let rel = file.strip_prefix(root).unwrap_or(file);
    if content.contains(forbidden_hook) {
        bail!(
            "forbidden WinEvent flag '{forbidden_hook}' detected in {}",
            rel.display()
        );
    }
    let hook_fn = ["SetWin", "EventHook"].concat();
    if content.contains(&hook_fn) && !content.contains("WINEVENT_OUTOFCONTEXT") {
        bail!(
            "{hook_fn} usage in {} must specify WINEVENT_OUTOFCONTEXT",
            rel.display()
        );
    }
    if !allow_win32_and_unsafe {
        for line in content.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("use ") {
                for prefix in FORBIDDEN_WIN32_PREFIXES {
                    if rest.starts_with(prefix) {
                        bail!(
                            "forbidden Win32 import 'use {prefix}' in non-platform crate '{crate_name}' ({})",
                            rel.display()
                        );
                    }
                }
            }
        }
    } else {
        verify_safety_comments(rel, content)?;
    }
    Ok(())
}

fn verify_safety_comments(rel: &Path, content: &str) -> anyhow::Result<()> {
    let lines: Vec<&str> = content.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") {
            continue;
        }
        let has_unsafe = trimmed.contains("unsafe {")
            || trimmed.starts_with("unsafe fn ")
            || trimmed.starts_with("unsafe impl ");
        if has_unsafe {
            let start = idx.saturating_sub(3);
            let documented = lines[start..=idx]
                .iter()
                .any(|ctx| ctx.contains("// SAFETY:"));
            if !documented {
                bail!(
                    "unsafe block/item at {}:{} lacks adjacent '// SAFETY:' comment",
                    rel.display(),
                    idx + 1
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint_rules::DependencyMeta;

    fn pkg(name: &str, deps: &[(&str, bool)]) -> PackageMeta {
        PackageMeta {
            id: format!("id-{name}"),
            name: name.to_owned(),
            manifest_path: PathBuf::from(format!("crates/{name}/Cargo.toml")),
            dependencies: deps
                .iter()
                .map(|(dep_name, is_ws)| DependencyMeta {
                    name: (*dep_name).to_owned(),
                    path: is_ws.then(|| PathBuf::from(format!("crates/{dep_name}"))),
                })
                .collect(),
        }
    }

    #[test]
    fn dag_allows_valid_edges_and_rejects_violations() {
        let core = pkg("deskr-core", &[]);
        let anim = pkg("deskr-anim", &[]);
        let ui_kit = pkg(
            "deskr-ui-kit",
            &[("deskr-core", true), ("deskr-anim", true)],
        );
        assert!(check_dependency_dag(&[&core, &anim, &ui_kit]).is_ok());

        let bad_core = pkg("deskr-core", &[("deskr-platform-windows", true)]);
        assert!(check_dependency_dag(&[&bad_core, &anim]).is_err());

        let bad_win32 = pkg("deskr-ui-kit", &[("windows", false)]);
        assert!(check_dependency_dag(&[&core, &bad_win32]).is_err());
    }

    #[test]
    fn file_content_checks_reject_forbidden_winevent_and_win32_imports() {
        let root = Path::new("repo");
        let file = Path::new("repo/crates/core/src/lib.rs");
        let bad_hook = ["WINEVENT", "INCONTEXT"].join("_");

        assert!(
            check_file_content(
                "deskr-core",
                file,
                &format!("let flags = {bad_hook};"),
                false,
                &bad_hook,
                root
            )
            .is_err()
        );
        assert!(
            check_file_content(
                "deskr-core",
                file,
                "use windows::Win32::Foundation::HWND;",
                false,
                &bad_hook,
                root
            )
            .is_err()
        );
        assert!(
            check_file_content(
                "deskr-platform-windows",
                Path::new("repo/crates/platform-windows/src/lib.rs"),
                "SetWinEventHook(0, 0, None, None, 0, 0, WINEVENT_OUTOFCONTEXT);",
                true,
                &bad_hook,
                root
            )
            .is_ok()
        );
        assert!(
            check_file_content(
                "deskr-platform-windows",
                Path::new("repo/crates/platform-windows/src/lib.rs"),
                "SetWinEventHook(0, 0, None, None, 0, 0, 0);",
                true,
                &bad_hook,
                root
            )
            .is_err()
        );
    }

    #[test]
    fn safety_comment_verifier_requires_comment_near_unsafe() {
        let rel = Path::new("crates/platform-windows/src/lib.rs");
        assert!(verify_safety_comments(rel, "// SAFETY: valid pointer\nunsafe { foo(); }").is_ok());
        assert!(verify_safety_comments(rel, "unsafe { foo(); }").is_err());
    }
}
