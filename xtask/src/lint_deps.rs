//! `cargo xtask lint-deps` implementation enforcing layering, safety, and WinEvent rules.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};

use crate::lint_rules::{
    CargoMetadata, PackageMeta, check_dependency_dag, is_platform_or_render_crate,
};
use crate::rust_checks::{
    find_any_unsafe_keyword, find_forbidden_win32_use, find_missing_winevent_outofcontext,
    find_undocumented_unsafe, has_forbid_unsafe_attr,
};
use crate::rust_scan::scan_rust;
use crate::size_checks::{
    MAX_FILE_LINES, MAX_FN_LINES, find_oversized_file, find_oversized_function,
};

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
    check_docs_for_forbidden_hook(&meta.workspace_root)?;
    println!(
        "lint-deps: all dependency DAG, unsafe, Win32 isolation, size, and WinEvent checks passed"
    );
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

pub(crate) fn check_crate_sources(pkgs: &[&PackageMeta], root: &Path) -> anyhow::Result<()> {
    let forbidden_hook = ["WINEVENT", "INCONTEXT"].join("_");
    for pkg in pkgs {
        let crate_dir = pkg
            .manifest_path
            .parent()
            .with_context(|| format!("missing parent dir for {}", pkg.manifest_path.display()))?;
        let allow_unsafe = is_platform_or_render_crate(&pkg.name);
        if !allow_unsafe {
            verify_forbid_unsafe(&pkg.name, crate_dir)?;
        }
        let rs_files = collect_crate_rs_files(crate_dir)?;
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

fn verify_forbid_unsafe(crate_name: &str, crate_dir: &Path) -> anyhow::Result<()> {
    let roots = collect_root_targets(crate_dir)?;
    if roots.is_empty() {
        bail!("missing crate root under {}", crate_dir.display());
    }
    for root_file in roots {
        let text = std::fs::read_to_string(&root_file)
            .with_context(|| format!("failed to read crate root {}", root_file.display()))?;
        let scanned = scan_rust(&text);
        if !has_forbid_unsafe_attr(&scanned.code_only) {
            bail!(
                "crate '{crate_name}' must declare #![forbid(unsafe_code)] in {}",
                root_file.display()
            );
        }
    }
    Ok(())
}

fn collect_root_targets(crate_dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let src_dir = crate_dir.join("src");
    let mut roots = Vec::new();
    for candidate in ["lib.rs", "main.rs"] {
        let path = src_dir.join(candidate);
        if path.is_file() {
            roots.push(path);
        }
    }
    let bin_dir = src_dir.join("bin");
    if bin_dir.is_dir() {
        for entry in std::fs::read_dir(&bin_dir)
            .with_context(|| format!("read_dir {}", bin_dir.display()))?
        {
            let path = entry?.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("rs") {
                roots.push(path);
            } else if path.is_dir() && path.join("main.rs").is_file() {
                roots.push(path.join("main.rs"));
            }
        }
    }
    Ok(roots)
}

fn collect_crate_rs_files(crate_dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut rs_files = Vec::new();
    for sub in ["src", "tests", "benches", "examples"] {
        collect_rs_files(&crate_dir.join(sub), &mut rs_files)?;
    }
    let build_rs = crate_dir.join("build.rs");
    if build_rs.is_file() {
        rs_files.push(build_rs);
    }
    Ok(rs_files)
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

pub(crate) fn check_file_content(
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
    let scanned = scan_rust(content);
    check_size_limits(rel, content, &scanned.code_only)?;
    let hook_fn = ["SetWin", "EventHook"].concat();
    if let Some(line) = find_missing_winevent_outofcontext(&scanned.code_only, &hook_fn) {
        bail!(
            "{hook_fn} usage at {}:{} must specify WINEVENT_OUTOFCONTEXT",
            rel.display(),
            line
        );
    }
    if !allow_win32_and_unsafe {
        if let Some(reason) = find_forbidden_win32_use(&scanned.code_only) {
            bail!(
                "{reason} in non-platform crate '{crate_name}' ({})",
                rel.display()
            );
        }
        if let Some(line) = find_any_unsafe_keyword(&scanned.code_only) {
            bail!(
                "forbidden 'unsafe' keyword in non-platform crate '{crate_name}' at {}:{}",
                rel.display(),
                line
            );
        }
    } else if let Some(line) = find_undocumented_unsafe(&scanned) {
        bail!(
            "unsafe block/item at {}:{} lacks adjacent '// SAFETY:' comment",
            rel.display(),
            line
        );
    }
    Ok(())
}

fn check_size_limits(rel: &Path, content: &str, code_only: &str) -> anyhow::Result<()> {
    if let Some(lines) = find_oversized_file(content, MAX_FILE_LINES) {
        bail!(
            "file {} has {lines} lines (limit is {MAX_FILE_LINES})",
            rel.display()
        );
    }
    if let Some((fn_name, start_line, span)) = find_oversized_function(code_only, MAX_FN_LINES) {
        bail!(
            "function '{fn_name}' at {}:{} spans {span} lines (limit is {MAX_FN_LINES})",
            rel.display(),
            start_line
        );
    }
    Ok(())
}

pub(crate) fn check_docs_for_forbidden_hook(root: &Path) -> anyhow::Result<()> {
    let docs_dir = root.join("docs");
    if !docs_dir.is_dir() {
        return Ok(());
    }
    let forbidden_hook = ["WINEVENT", "INCONTEXT"].join("_");
    let mut files = Vec::new();
    collect_docs_files(&docs_dir, &mut files)?;
    for file in files {
        let content = std::fs::read_to_string(&file)
            .with_context(|| format!("failed to read doc {}", file.display()))?;
        if content.contains(&forbidden_hook) {
            let rel = file.strip_prefix(root).unwrap_or(&file);
            bail!(
                "forbidden WinEvent flag '{forbidden_hook}' detected in {}",
                rel.display()
            );
        }
    }
    Ok(())
}

fn collect_docs_files(dir: &Path, out: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("read_dir {}", dir.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            collect_docs_files(&path, out)?;
        } else if path.is_file() {
            let is_binary_media = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "png" | "gif" | "jpg" | "jpeg" | "webp" | "ico" | "cur" | "ani"
                )
            });
            if !is_binary_media {
                out.push(path);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "lint_deps_tests.rs"]
mod tests;
