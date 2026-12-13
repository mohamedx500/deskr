#![forbid(unsafe_code)]
//! Workspace automation CLI (`cargo xtask <command>`).

mod demo;
mod demo_ipc;
mod lint_deps;
mod lint_rules;
mod package;
mod package_installer;
mod perf_budget;
mod perf_gate;
mod perf_report;
mod run;
mod rust_checks;
mod rust_scan;
mod sha256;
mod size_checks;

use anyhow::bail;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let Some(sub) = args.next() else {
        print_usage();
        return Ok(());
    };
    let rest: Vec<String> = args.collect();
    match sub.as_str() {
        "run" => run::execute(&rest),
        "demo" => demo::execute(&rest),
        "package" => package::execute(&rest),
        "perf-gate" => perf_gate::execute(&rest),
        "lint-deps" => lint_deps::execute(&rest),
        "--help" | "-h" => {
            print_usage();
            Ok(())
        }
        other => bail!("unknown xtask subcommand '{other}'; run 'cargo xtask --help'"),
    }
}

fn print_usage() {
    println!(
        "deskr workspace xtask\n\
         \n\
         Commands:\n\
         \x20 cargo xtask run [args...]                                 Build and run deskr\n\
         \x20 cargo xtask demo [--interactive] [--release]              Run isolated Phase 1 demo\n\
         \x20 cargo xtask package [--out-dir DIR] [--skip-smoke]        Build portable zip, installer, SBOM, sums\n\
         \x20 cargo xtask perf-gate [--ci] [--soak] [--idle-secs N] [--json PATH]  Run S6 perf-gate\n\
         \x20 cargo xtask lint-deps                                     Enforce crate DAG, unsafe, and WinEvent rules"
    );
}
