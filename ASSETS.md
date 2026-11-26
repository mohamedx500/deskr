# Assets Provenance and Licensing

All assets shipped with or referenced by `deskr` must be original or permissively licensed (compatible with `MIT OR Apache-2.0` or CC0/SIL OFL where documented). Zero copied code, zero proprietary third-party assets, and zero third-party product trademarks are permitted. The floating live-activity pill is named `Island`.

## Asset Ledger

| Asset Path | Category | Origin / Author | License | Attribution Required | Phase Added | Notes |
|---|---|---|---|---|---|---|
| OS system UI fonts (`Segoe UI Variable` / `Segoe UI`) | Typography | Microsoft Windows OS | OS-provided (not bundled) | No | Phase 0 (baseline) | Referenced by name only; zero font binaries bundled in repo |
| Box UI outline chrome icons (search, chevron, overflow menu, missing indicator) | Icons | Original programmatic vector `DrawOp::DrawLine` / `DrawOp::StrokeCircle` (`crates/ui-kit/src/box_scene_items.rs`) | MIT OR Apache-2.0 (`deskr` original) | No | Phase 1 (M1.4) | Rendered directly via Direct2D stroke primitives on the 4 px grid; zero external icon assets |
| System tray icon (`16x16` four-quadrant rounded frame) | Icons | Original programmatic 32bpp DIB (`crates/platform-windows/src/tray_icon.rs`) | MIT OR Apache-2.0 (`deskr` original) | No | Phase 1 (M1.4) | Generated in memory via `CreateDIBSection` + `CreateIconIndirect`; zero `.ico` binaries bundled |
| Built-in sample wallpapers (planned) | Wallpapers | Original / CC0 | CC0-1.0 | No | Phase 2 (planned) | Minimal bundled set only |
