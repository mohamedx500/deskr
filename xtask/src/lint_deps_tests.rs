//! Adversarial unit tests covering Challenger bypass probes 2-9 for `lint-deps`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::lint_rules::DependencyMeta;

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempWorkspace {
    root: PathBuf,
}

impl TempWorkspace {
    fn new(tag: &str) -> Self {
        let base = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let root = base.join(format!("lint_deps_test_{tag}_{id}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create temp workspace");
        Self { root }
    }

    fn write(&self, rel: &str, content: &str) -> PathBuf {
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(&path, content).expect("write test file");
        path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn pkg(name: &str, manifest_path: PathBuf, deps: &[(&str, bool)]) -> PackageMeta {
    PackageMeta {
        id: format!("id-{name}"),
        name: name.to_owned(),
        manifest_path,
        dependencies: deps
            .iter()
            .map(|(dep_name, is_ws)| DependencyMeta {
                name: (*dep_name).to_owned(),
                path: is_ws.then(|| PathBuf::from(format!("crates/{dep_name}"))),
            })
            .collect(),
    }
}

fn check_core(content: &str) -> anyhow::Result<()> {
    let hook = ["WINEVENT", "INCONTEXT"].join("_");
    check_file_content(
        "deskr-core",
        Path::new("repo/crates/core/src/lib.rs"),
        content,
        false,
        &hook,
        Path::new("repo"),
    )
}

fn check_platform(content: &str) -> anyhow::Result<()> {
    let hook = ["WINEVENT", "INCONTEXT"].join("_");
    check_file_content(
        "deskr-platform-windows",
        Path::new("repo/crates/platform-windows/src/lib.rs"),
        content,
        true,
        &hook,
        Path::new("repo"),
    )
}

#[test]
fn dag_allows_valid_edges_and_rejects_win32_and_helper_crates() {
    let core = pkg("deskr-core", PathBuf::from("crates/core/Cargo.toml"), &[]);
    let anim = pkg("deskr-anim", PathBuf::from("crates/anim/Cargo.toml"), &[]);
    let ui_kit = pkg(
        "deskr-ui-kit",
        PathBuf::from("crates/ui-kit/Cargo.toml"),
        &[("deskr-core", true), ("deskr-anim", true)],
    );
    assert!(check_dependency_dag(&[&core, &anim, &ui_kit]).is_ok());

    for bad_dep in ["windows", "windows-result", "windows-strings", "winapi"] {
        let bad = pkg(
            "deskr-ui-kit",
            PathBuf::from("crates/ui-kit/Cargo.toml"),
            &[(bad_dep, false)],
        );
        assert!(check_dependency_dag(&[&core, &bad]).is_err(), "{bad_dep}");
    }
}

#[test]
fn probes_2_3_4_reject_all_win32_import_and_path_bypasses() {
    let bad_cases = [
        "use windows::Win32::Foundation::HWND;",
        "pub use windows::Win32::Foundation::HWND;",
        "pub(crate) use ::windows::Win32::Foundation::HWND;",
        "pub fn f(_h: windows::Win32::Foundation::HWND) {}",
        "pub fn g(_r: windows_result::Error, _s: windows_strings::HSTRING) {}",
        "pub fn h() { let _ = windows_sys::Win32::Foundation::TRUE; }",
        "pub fn k() { let _ = windows_core::GUID::zeroed(); }",
        "pub fn m() { let _ = windows_implement::implement; }",
        "pub fn n() { let _ = winapi::shared::minwindef::DWORD::default(); }",
        "use ::windows::Win32::Foundation::HWND;",
        "use windows as w;",
        "pub use windows as w;",
        "use {deskr_core::BoxId, windows as w};",
        "extern crate windows;",
        "extern\ncrate\nwindows as w;",
    ];
    for case in bad_cases {
        assert!(check_core(case).is_err(), "expected reject for: {case}");
    }

    assert!(check_core("#[cfg(windows)]\npub fn f() {}").is_ok());
    assert!(check_core("use deskr_platform_windows::WindowsPlatformStub;").is_ok());
    assert!(check_core("// use windows::Win32::Foundation::HWND;\nlet s = \"windows::\";").is_ok());
}

#[test]
fn probes_5_and_6_forbid_unsafe_rejects_commented_and_missing_bin_roots() {
    let ws1 = TempWorkspace::new("probe5");
    let m1 = ws1.write("crates/core/Cargo.toml", "");
    ws1.write(
        "crates/core/src/lib.rs",
        "// #![forbid(unsafe_code)]\npub fn oops() {}\n",
    );
    let p1 = pkg("deskr-core", m1, &[]);
    assert!(check_crate_sources(&[&p1], &ws1.root).is_err());

    let ws2 = TempWorkspace::new("probe6_main");
    let m2 = ws2.write("crates/core/Cargo.toml", "");
    ws2.write("crates/core/src/lib.rs", "#![forbid(unsafe_code)]\n");
    ws2.write("crates/core/src/main.rs", "fn main() {}\n");
    let p2 = pkg("deskr-core", m2, &[]);
    assert!(check_crate_sources(&[&p2], &ws2.root).is_err());

    let ws3 = TempWorkspace::new("probe6_bin");
    let m3 = ws3.write("crates/core/Cargo.toml", "");
    ws3.write("crates/core/src/lib.rs", "#![forbid(unsafe_code)]\n");
    ws3.write("crates/core/src/bin/tool.rs", "fn main() {}\n");
    let p3 = pkg("deskr-core", m3, &[]);
    assert!(check_crate_sources(&[&p3], &ws3.root).is_err());

    ws3.write(
        "crates/core/src/bin/tool.rs",
        "#![forbid(unsafe_code)]\nfn main() {}\n",
    );
    assert!(check_crate_sources(&[&p3], &ws3.root).is_ok());
}

#[test]
fn probe_7_safety_comments_catch_all_unsafe_forms_and_reject_strings() {
    let bad_cases = [
        "pub unsafe fn raw_call() {}",
        "pub(crate) unsafe fn raw_call() {}",
        "pub unsafe extern \"system\" fn cb() {}",
        "pub fn f() { unsafe{ } }",
        "pub unsafe trait Marker {}",
        "unsafe impl Send for Foo {}",
        "let _ = \"// SAFETY: fake\";\nunsafe { foo(); }",
        "// SAFETY: separated by blank line\n\nunsafe { foo(); }",
        "let _ = \"\n// SAFETY: fake multiline\n\";\nunsafe { foo(); }",
    ];
    for case in bad_cases {
        assert!(check_platform(case).is_err(), "expected reject for: {case}");
    }

    let ok_cases = [
        "// SAFETY: valid pointer\nunsafe { foo(); }",
        "// SAFETY: caller invariants\n/// Doc comment\npub unsafe fn raw_call() {}",
        "// SAFETY: Windows callback ABI\npub unsafe extern \"system\" fn cb() {}",
        "pub fn my_unsafe_helper() { let unsafe_code = 1; let _ = unsafe_code; }",
        "pub fn r#unsafe() {}",
    ];
    for case in ok_cases {
        assert!(check_platform(case).is_ok(), "expected ok for: {case}");
    }
}

#[test]
fn probe_8_winevent_requires_outofcontext_in_every_invocation_args() {
    let hook_fn = ["SetWin", "EventHook"].concat();
    let bad_hook = ["WINEVENT", "INCONTEXT"].join("_");

    assert!(check_platform(&format!("let _ = {bad_hook};")).is_err());
    assert!(
        check_platform(&format!(
            "// Note: WINEVENT_OUTOFCONTEXT\npub fn hook() {{ {hook_fn}(0, 0, None, None, 0, 0, 0); }}"
        ))
        .is_err()
    );
    assert!(
        check_platform(&format!(
            "/* /* WINEVENT_OUTOFCONTEXT */ */ pub fn hook() {{ {hook_fn}(0, 0, None, None, 0, 0, /* WINEVENT_OUTOFCONTEXT */ 0); }}"
        ))
        .is_err()
    );
    assert!(
        check_platform(&format!(
            "fn a() {{ {hook_fn}(0, 0, None, None, 0, 0, WINEVENT_OUTOFCONTEXT); }}\n\
             fn b() {{ {hook_fn}(0, 0, None, None, 0, 0, 0); }}"
        ))
        .is_err()
    );
    assert!(
        check_platform(&format!(
            "use windows::Win32::UI::Accessibility::{hook_fn};\n\
             fn a() {{\n    {hook_fn}(\n        0,\n        0,\n        None,\n        None,\n        0,\n        0,\n        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,\n    );\n}}"
        ))
        .is_ok()
    );
}

#[test]
fn probe_9_scans_build_rs_tests_benches_and_examples() {
    let bad_hook = ["WINEVENT", "INCONTEXT"].join("_");
    for rel_path in [
        "crates/core/build.rs",
        "crates/core/tests/evil.rs",
        "crates/core/benches/evil.rs",
        "crates/core/examples/evil.rs",
    ] {
        for payload in [
            "fn f() { unsafe { } }\n",
            "use windows::Win32::Foundation::HWND;\n",
            &format!("fn f() {{ let _ = {bad_hook}; }}\n"),
        ] {
            let ws = TempWorkspace::new("probe9");
            let m = ws.write("crates/core/Cargo.toml", "");
            ws.write("crates/core/src/lib.rs", "#![forbid(unsafe_code)]\n");
            ws.write(rel_path, payload);
            let p = pkg("deskr-core", m, &[]);
            assert!(
                check_crate_sources(&[&p], &ws.root).is_err(),
                "expected reject for {rel_path}: {payload}"
            );
        }
    }
}

#[test]
fn size_limits_enforce_400_line_files_and_60_line_functions() {
    let ok_file = format!("#![forbid(unsafe_code)]\n{}", "fn a() {}\n".repeat(399));
    assert!(check_core(&ok_file).is_ok());
    let bad_file = format!("#![forbid(unsafe_code)]\n{}", "fn a() {}\n".repeat(400));
    assert!(check_core(&bad_file).is_err());

    let body_58 = "    let _x = 1;\n".repeat(58);
    let ok_fn = format!("#![forbid(unsafe_code)]\nfn exact_60() {{\n{body_58}}}\n");
    assert!(check_core(&ok_fn).is_ok());

    let body_59 = "    let _x = 1;\n".repeat(59);
    let bad_fn = format!("#![forbid(unsafe_code)]\nfn too_long_61() {{\n{body_59}}}\n");
    assert!(check_core(&bad_fn).is_err());
}

#[test]
fn size_limits_ignore_fn_pointers_traits_comments_and_strings() {
    let trait_and_ptrs = format!(
        "#![forbid(unsafe_code)]\n\
         pub type Cb = extern \"C\" fn(u32) -> u32;\n\
         pub trait T {{ fn decl(&self, buf: [u8; 4]); }}\n\
         fn short_with_noise() {{\n\
             let _s = \"{}\";\n\
             /* {} */\n\
         }}\n",
        "{".repeat(70),
        "}".repeat(70),
    );
    assert!(check_core(&trait_and_ptrs).is_ok());
}

#[test]
fn docs_scan_rejects_banned_winevent_flag() {
    let ws = TempWorkspace::new("docs_hook");
    let bad_hook = ["WINEVENT", "INCONTEXT"].join("_");
    ws.write("docs/adr/0001.md", &format!("never use {bad_hook}\n"));
    assert!(check_docs_for_forbidden_hook(&ws.root).is_err());

    ws.write("docs/adr/0001.md", "use WINEVENT_OUTOFCONTEXT only\n");
    assert!(check_docs_for_forbidden_hook(&ws.root).is_ok());
}
