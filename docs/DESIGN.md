# `deskr` Design System & Phase 1–2 UI Specification

`deskr` follows a calm, native-feeling Windows 11 Fluent aesthetic paired with responsive, interruptible spring motion (`prompt.md` §6). Visual clarity, low cognitive load, and zero promotional noise take priority over decorative effects.

---

## 1. Visual Principles & Restraint

- **No Decorative Noise**: Zero emojis, zero neon glows, zero stacked glassmorphism layers, zero starburst/AI sparkles, and zero exclamation-mark marketing copy across all English and Arabic strings (`crates/features/src/i18n.rs` enforces parity and restraint in CI tests).
- **Zero Third-Party Trademarks**: All product names, chrome icons, tray artwork, and localization strings are original to `deskr` (`MIT OR Apache-2.0`).
- **Single Accent Policy**: One semantic accent color (`0x0078D4` default or live OS accent when `use_system_accent = true`) highlights active tabs, focus rings, selection borders, and primary actions.

---

## 2. Design Tokens & Theme Resolution

Implemented in `crates/ui-kit/src/tokens.rs` and `crates/ui-kit/src/tokens_resolve.rs`:

| Token Category | Values & Rules |
|---|---|
| Spacing Grid | `grid_unit = 4.0` DIP (`4 / 8 / 12 / 16 / 24` DIP multiples) |
| Corner Radii | `RadiusScale { sm: 4.0, md: 8.0, lg: 12.0, full: 9999.0 }` |
| Elevations | `ElevationLevel::{Surface, Card, Overlay}` |
| Typography | `"Segoe UI Variable"` on Windows 11 (`build >= 22000`), `"Segoe UI"` on Windows 10; `text_scale` clamped `1.0..=2.25` |
| Palettes | `DesignTokens::{dark, light, high_contrast}` resolved via `DesignTokens::resolve(&AppearanceConfig, &OsVisualSnapshot, os_build, rtl)` |
| Contrast & Accessibility | High-contrast mode adopts OS `hc_bg_rgb`, `hc_text_rgb`, and `hc_highlight_rgb` (`>= 4.5:1` contrast); respects OS `transparency_enabled` and `reduce_animations` |

---

## 3. RTL Mirroring & Bilingual Localization (`en` / `ar`)

- **Layout Mirroring (`crates/ui-kit/src/geometry.rs`)**: `mirror_rect` flips child bounds horizontally inside parent containers when `LayoutDirection::Rtl` is active (`locale = "ar"`).
  - Box title bar action buttons, tab strip order, inline filter bar, list-mode icon/label columns, vertical scrollbar side, and resize hit edges mirror automatically.
  - Control Center (`--center`) mirrors its navigation rail from left to right in RTL.
- **BiDi Text Shaping (`crates/ui-kit/src/text.rs`)**: DirectWrite (`IDWriteTextFormat` + `IDWriteTextLayout`) renders English LTR and Arabic RTL/BiDi strings natively using OS fonts without bundling font binaries.
- **Catalogs (`locales/en.toml`, `locales/ar.toml`)**: 118 lines each with automated test coverage (`en_and_ar_have_exact_key_parity_and_restraint`) guaranteeing identical keys and restraint compliance.

---

## 4. Motion & Interruptible Springs

Implemented in `crates/anim/src/{lib,spring,easing}.rs`, `crates/core/src/motion.rs`, and `crates/features/src/box_anim.rs`:

- **Zero Idle Frames**: `MotionClock` emits `0.0` dt and clears active state immediately when all springs and tweens settle (`0.0%` idle CPU / `0%` idle GPU).
- **120 Hz Sub-Stepped Springs**: `SpringState` clamps incoming frame deltas to `50 ms` and advances in deterministic `1/120 s` sub-steps with velocity-preserving `retarget` on mid-flight interruptions.
- **Bounded Tweens**: `TweenState` supports `EaseOutQuad` and `EaseOutCubic` capped at `<= 400 ms`.
- **Configurable `motion.toml` Profiles**:
  - `SpringProfiles`: `box_open_close`, `box_rollup`, `box_resize_reflow`, `hover_peek`, `drag_reorder`.
  - `TransitionDurations`: `hover_ms = 140`, `tab_switch_ms = 180`, `fade_ms = 200`, `cross_fade_ms = 150`.
- **OS Reduce Motion**: When `OsVisualPreferences::reduce_animations` is enabled and `respect_reduce_motion = true`, `BoxAnimRegistry` switches cleanly to `ReduceMotionMode::{Instant, CrossFade}`.

---

## 5. Desktop Box Anatomy & Interactions

Implemented in `crates/ui-kit/src/box_scene*.rs`, `crates/ui-kit/src/box_hit.rs`, and `crates/features/src/box_interaction*.rs`:

- **Box Chrome Dimensions**:
  - `BOX_HEADER_HEIGHT_DIP = 36` (title text, search toggle, roll-up chevron, overflow menu; `TitleVisibility::{Always, Mouseover, Never, InTabMode}`).
  - `BOX_TAB_STRIP_HEIGHT_DIP = 28` (tab pills for `Manual`, `FolderPortal`, and `RuleBased` tabs).
  - `BOX_FILTER_HEIGHT_DIP = 28` (in-box instant filter input).
  - Programmatic outline vector chrome (`DrawOp::DrawLine`, `DrawOp::StrokeCircle`, `DrawOp::FillRoundedRect`) rendered directly by Direct2D.
- **View Modes & Item States**:
  - Grid (`Small 32 DIP`, `Medium 48 DIP`, `Large 64 DIP`, `Custom 16..=128 DIP`) and compact List view, with configurable `show_names`.
  - Dimmed badge and warning indicator for `ItemAvailability::Missing` with one-click cleanup.
- **Direct Manipulation & Keyboard/Shell Integration**:
  - Multi-select (`Ctrl`/`Shift` + rubber-band drag), arrow-key RTL-aware navigation, `F2` inline rename.
  - Bidirectional OLE Drag-and-Drop with Explorer (`Move`/`Copy`/`Link`, `ExecutableTile` `Move` safety check, tab-hover switch, drag reorder).
  - Native `IContextMenu` merged cleanly with `deskr` Box actions (`Create a Box`, `View`, `Sort by` all 9 modes, `Rules`, `Settings`, `Refresh icons`, `Rename`, `Freeze`, `Remove`).
  - Double-click desktop backdrop hide/show toggle, global hotkeys, and cursor-away fade timer.

---

## 6. Control Center (`--center`), Preview Galleries & Core Widgets

- **Control Center (`crates/center/`, `crates/platform-windows/src/{center_window.rs, preview_thumbs.rs}`)**:
  - On-demand `960 x 660` DIP `WS_OVERLAPPEDWINDOW` supporting `WM_DPICHANGED` scaling, instant cross-section Settings Search (`/`), proportional body scrollbar, structured section frames, and geometric left/right navigation rail (`Boxes`, `Wallpapers`, `Themes`, `Widgets`, `Cursors`, `Settings`); exits cleanly on `WM_CLOSE` so zero UI memory remains resident.
  - **Preview-Before-Apply Galleries**:
    - **Cursors**: Live Multi-Role Preview Stage rendering `6` roles (`Arrow`, `Hand`, `IBeam`, `Wait`, `Crosshair`, `SizeNwse`) across split Light and Dark test pads using real Win32 `LoadCursorFromFileW` + dual-pass alpha-reconstructed bitmaps before applying, backed by `9+` cursor themes (`Fluent Vector Adaptive` + `8` `MIT` open-source packs) and one-click Windows default restore.
    - **Wallpapers**: Hero preview stage + matched Day/Night inset + `17+` `CC0-1.0` wallpaper gallery cards decoded via WIC `IWICBitmapScaler` before applying.
    - **Themes**: Miniature desktop composition stage (wallpaper bitmap + frosted Box + cursor bitmap + taskbar strip) and `9+` theme gallery cards before applying, plus one-click revert.
    - **Widgets**: Visual catalog of the `4` Core Widgets (`Clock`, `Date & Calendar`, `Notes`, `Pomodoro`) before adding, plus live active instance customization.
- **System Tray (`crates/platform-windows/src/tray_icon.rs`)**:
  - `NOTIFYICON_VERSION_4` with programmatic `16x16` DIB icon, automatic `TaskbarCreated` re-registration, and localized popup menu (`Open Control Center`, `Toggle Boxes`, `Restore Windows defaults`, `Exit`).

---

## 7. Accessibility, UI Automation & Visual Verification Coverage

- **Win32 UI Automation (`crates/platform-windows/src/uia_provider.rs`)**:
  - Both `DesktopLayerWindow` (`DesktopBox` -> `UIA_GroupControlTypeId`, `DesktopWidget` -> `UIA_PaneControlTypeId`) and `CenterWindow` (`ControlCenter` -> `UIA_WindowControlTypeId`) implement a lightweight server-side COM `IRawElementProviderSimple` on `WM_GETOBJECT` (`UiaRootObjectId`), exposing live localized `Name`, `ControlType`, `LocalizedControlType`, and stable `AutomationId` properties in English and Arabic.
  - Full keyboard operation (`Tab`, `Shift+Tab`, `Up`/`Down`, `PageUp`/`PageDown`, `Home`/`End`, `Enter`, `Space`, `F2`, `/`, `Escape`) includes automatic scroll-into-view and visible focus rings across both Boxes and Control Center.
- **Direct2D WARP Golden Suite (`crates/render-d2d/src/{golden_tests.rs, golden_m4_tests.rs}`, `crates/app/tests/m4_a11y_and_golden_windows.rs`)**:
  - Verifies offscreen Direct2D WARP BGRA readback across Desktop Boxes (empty drop-zone + populated), all 4 Core Widgets (`Clock` digital & analog, `DateCalendar`, `Notes`, `Pomodoro`), and all 6 Control Center tabs + First-Run Wizard in Light, Dark, High Contrast, English LTR, Arabic RTL, and `96 / 120 / 144 / 192` DPI (`100% / 125% / 150% / 200%`).

### Golden-Rendered UI Previews

- **Cursors Live Multi-Role Preview Stage (`en` Dark)**: `screenshots/center_cursors_preview.png`
- **Themes Desktop Composition Stage (`ar` RTL Dark)**: `screenshots/center_themes_ar_rtl.png`
- **Core Widgets Catalog (`en` Light)**: `screenshots/center_widgets_light.png`
