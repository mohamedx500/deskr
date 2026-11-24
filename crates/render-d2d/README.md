# deskr-render-d2d

## Purpose
Renderer backend skeleton prepared for Spike S2 (Direct2D / DirectWrite / DirectComposition evaluation against CPU `tiny-skia` and Slint software rendering).

## Boundaries
- Permitted to wrap Win32/COM rendering APIs behind safe traits if Direct2D/DirectComposition is selected in Spike S2 (`// SAFETY:` required on every `unsafe` block).
- Windows-only crate; excluded from Linux platform-agnostic checks.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-ui-kit`, `deskr-platform`.
- External crates: `thiserror`.

## Verification
```powershell
cargo test -p deskr-render-d2d
```
