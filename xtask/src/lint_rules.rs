//! Allowed workspace crate dependency DAG and Win32 boundary rules.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use anyhow::bail;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct CargoMetadata {
    pub packages: Vec<PackageMeta>,
    pub workspace_members: Vec<String>,
    pub workspace_root: PathBuf,
}

#[derive(Debug, Deserialize)]
pub struct PackageMeta {
    pub id: String,
    pub name: String,
    pub manifest_path: PathBuf,
    pub dependencies: Vec<DependencyMeta>,
}

#[derive(Debug, Deserialize)]
pub struct DependencyMeta {
    pub name: String,
    pub path: Option<PathBuf>,
}

const FORBIDDEN_WIN32_CRATES: &[&str] = &[
    "windows",
    "windows-sys",
    "windows-core",
    "windows-implement",
    "windows-result",
    "windows-strings",
    "winapi",
];

const ALLOWED_EDGES: &[(&str, &[&str])] = &[
    ("deskr-core", &[]),
    ("deskr-anim", &[]),
    ("deskr-ui-kit", &["deskr-core", "deskr-anim"]),
    ("deskr-platform", &["deskr-core"]),
    ("deskr-plugin-api", &[]),
    ("deskr-ipc", &["deskr-core"]),
    ("deskr-platform-linux", &["deskr-core", "deskr-platform"]),
    (
        "deskr-platform-windows",
        &["deskr-core", "deskr-platform", "deskr-ipc"],
    ),
    (
        "deskr-render-d2d",
        &["deskr-core", "deskr-ui-kit", "deskr-platform"],
    ),
    (
        "deskr-plugin-host",
        &["deskr-core", "deskr-plugin-api", "deskr-platform"],
    ),
    (
        "deskr-features",
        &[
            "deskr-core",
            "deskr-anim",
            "deskr-ui-kit",
            "deskr-platform",
            "deskr-ipc",
            "deskr-plugin-api",
            "deskr-plugin-host",
        ],
    ),
    (
        "deskr-host",
        &[
            "deskr-core",
            "deskr-anim",
            "deskr-ui-kit",
            "deskr-platform",
            "deskr-features",
            "deskr-ipc",
            "deskr-plugin-api",
            "deskr-plugin-host",
        ],
    ),
    (
        "deskr-center",
        &[
            "deskr-core",
            "deskr-anim",
            "deskr-ui-kit",
            "deskr-platform",
            "deskr-features",
            "deskr-ipc",
        ],
    ),
    (
        "deskr-guard",
        &["deskr-core", "deskr-platform", "deskr-ipc"],
    ),
    (
        "deskr-worker",
        &["deskr-core", "deskr-platform", "deskr-ipc"],
    ),
    (
        "deskr",
        &[
            "deskr-core",
            "deskr-ui-kit",
            "deskr-platform",
            "deskr-features",
            "deskr-ipc",
            "deskr-host",
            "deskr-center",
            "deskr-guard",
            "deskr-worker",
            "deskr-platform-windows",
            "deskr-platform-linux",
            "deskr-render-d2d",
        ],
    ),
    ("xtask", &[]),
];

pub fn is_platform_or_render_crate(name: &str) -> bool {
    name == "deskr-platform-windows" || name.starts_with("deskr-render-")
}

pub fn check_dependency_dag(pkgs: &[&PackageMeta]) -> anyhow::Result<()> {
    let allowed: HashMap<&str, &[&str]> = ALLOWED_EDGES.iter().copied().collect();
    let ws_names: BTreeSet<&str> = pkgs.iter().map(|pkg| pkg.name.as_str()).collect();
    for pkg in pkgs {
        let Some(allowed_deps) = allowed.get(pkg.name.as_str()) else {
            bail!(
                "unregistered workspace crate '{}' in dependency table",
                pkg.name
            );
        };
        for dep in &pkg.dependencies {
            let is_ws_dep = dep.path.is_some() || ws_names.contains(dep.name.as_str());
            if is_ws_dep && !allowed_deps.contains(&dep.name.as_str()) {
                bail!(
                    "disallowed workspace dependency: '{}' -> '{}'",
                    pkg.name,
                    dep.name
                );
            }
            if !is_platform_or_render_crate(&pkg.name)
                && FORBIDDEN_WIN32_CRATES.contains(&dep.name.as_str())
            {
                bail!(
                    "forbidden Win32 dependency '{}' in non-platform crate '{}'",
                    dep.name,
                    pkg.name
                );
            }
        }
    }
    Ok(())
}
