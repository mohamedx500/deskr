# Deskr Documentation

This index maps the architecture, build, compatibility, packaging, and governance documentation for **Deskr (`v1.0.0`)**.

---

## Core Guides

| Document | Description |
| --- | --- |
| [`BUILDING_AND_RELEASE.md`](BUILDING_AND_RELEASE.md) | Prerequisites, building from source (Rust engine + Tauri Control Center + Win11 companion DLLs), testing, standalone packaging, and signed GitHub Releases |
| [`MICROSOFT_STORE.md`](MICROSOFT_STORE.md) | Microsoft Store MSIX packaging, local sideloading, WACK validation, and Partner Center submission steps |
| [`WINDOWS_COMPATIBILITY.md`](WINDOWS_COMPATIBILITY.md) | Windows 10 & Windows 11 (`21H2`–`26H2+`) compatibility matrix, CFR Start Menu resilience, runtime hardening, and OS-level boundaries |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Process topology (`--host`, `deskr-center`, `--guard`, `--worker`), 15-crate DAG, IPC protocol, Direct2D renderer, and crash recovery |
| [`DESIGN.md`](DESIGN.md) | Visual design system, obsidian glass tokens, bilingual English LTR / Arabic RTL layout mirroring, and interruptible spring motion |
| [`QA.md`](QA.md) | Automated release gates, resource budgets, and manual multi-OS / multi-DPI / lifecycle verification matrix |

---

## Licensing, Dependencies & Project Governance

| Document | Description |
| --- | --- |
| [`ASSETS.md`](ASSETS.md) | Provenance and license ledger for Deskr's original and bundled open-source assets (`assets/THIRD_PARTY_ASSETS.md`) |
| [`DEPENDENCIES.md`](DEPENDENCIES.md) | Direct and transitive Rust crate dependency ledger enforced by `deny.toml` |
| [`PLAN.md`](PLAN.md) | Milestone roadmap and post-v1.0 backlog |
| [`GOOD_FIRST_ISSUES.md`](GOOD_FIRST_ISSUES.md) | Scoped starter issues for new contributors |
| [`CONTRIBUTING.md`](../CONTRIBUTING.md) | Workspace setup, architectural rules (`cargo xtask lint-deps`), and PR checklist |
| [`SECURITY.md`](../SECURITY.md) | Security boundaries, code signing guidance, and private vulnerability reporting |
| [`CHANGELOG.md`](../CHANGELOG.md) | Release history and milestone changelog |

---

## Architecture Decision Records (`adr/`)

| ADR | Topic |
| --- | --- |
| [`0001-s1-desktop-layer-and-icon-restoration.md`](adr/0001-s1-desktop-layer-and-icon-restoration.md) | Desktop-layer windowing (`S1`), icon restoration (`R3`), and hook isolation (`R4`) |
| [`0002-s2-renderer-selection.md`](adr/0002-s2-renderer-selection.md) | Renderer selection (`Direct2D` / `DirectWrite` / `DirectComposition`) |
| [`0003-s3-icon-pipeline-and-ole-dnd.md`](adr/0003-s3-icon-pipeline-and-ole-dnd.md) | Shell icon extraction pipeline and bidirectional OLE drag-and-drop |
| [`0004-s6-perf-gate-harness.md`](adr/0004-s6-perf-gate-harness.md) | Release performance gate harness and idle resource budgets |
| [`0005-phase1-embedded-store.md`](adr/0005-phase1-embedded-store.md) | Embedded `redb` store (`deskr.redb`) and `portable.flag` resolution |
| [`0006-phase1-ipc-framing.md`](adr/0006-phase1-ipc-framing.md) | SID-ACL length-prefixed JSON local IPC protocol |
| [`0007-phase1-gpu-bitmap-budget.md`](adr/0007-phase1-gpu-bitmap-budget.md) | Two-tier icon cache and 256-entry GPU bitmap budget |
| [`0008-unboxed-icons-surface.md`](adr/0008-unboxed-icons-surface.md) | Zero-injection `UnboxedDesktopOverlay` desktop surface |
| [`0009-s4-wallpaper-host-research.md`](adr/0009-s4-wallpaper-host-research.md) | Wallpaper host and depth-matte research findings |
| [`0010-system-personalization-and-mod-interop.md`](adr/0010-system-personalization-and-mod-interop.md) | User-mode personalization boundaries and external mod interoperability |
| [`0011-per-app-cursor-profiles.md`](adr/0011-per-app-cursor-profiles.md) | Opt-in per-application cursor profiles via `WINEVENT_OUTOFCONTEXT` |
| [`0012-linux-wayland-desktop-layer-feasibility.md`](adr/0012-linux-wayland-desktop-layer-feasibility.md) | Linux Wayland desktop-layer feasibility (`zwlr_layer_shell_v1`) |

---

## Engineering & Testing Reports

- Milestone reports: [`phase-0.md`](reports/phase-0.md), [`phase-1.md`](reports/phase-1.md), [`phase-2.md`](reports/phase-2.md), [`phase-3.md`](reports/phase-3.md), [`phase-4.md`](reports/phase-4.md)
- Opaque-box E2E test suite: [`tests/e2e/TEST_READY.md`](../tests/e2e/TEST_READY.md) and [`tests/e2e/TEST_INFRA.md`](../tests/e2e/TEST_INFRA.md)
