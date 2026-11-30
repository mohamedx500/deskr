# Good First Issues for Contributors

New to the `deskr` codebase? Each issue below is scoped to 1–3 modules with clear acceptance tests so you can learn the workspace boundaries quickly.

---

## 1. Additional Localization Catalogs (`fr`, `de`, `es`, `he`, `ur`)
- **Crates**: `locales/`, `crates/features/src/i18n.rs`, `crates/core/src/config_reload.rs`
- **Scope**: Add a new `.toml` locale catalog matching all keys in `locales/en.toml`, extend `en_and_ar_have_exact_key_parity_and_restraint` to verify key parity and restraint rules, and mark RTL locales (`he`, `ur`, `fa`) as `LayoutDirection::Rtl`.

## 2. Custom Keyboard Shortcut Editor in Control Center `Settings`
- **Crates**: `crates/center/src/views_settings.rs`, `crates/core/src/hotkeys.rs`
- **Scope**: Allow recording a valid hotkey chord (`Ctrl`/`Alt`/`Shift`/`Win` + key) interactively in `Settings` using `validate_hotkey_chord` and persisting via `IpcRequest::UpdateConfig`.

## 3. `.deskrtheme` Batch Export CLI Subcommand
- **Crates**: `crates/app/src/cli.rs`, `crates/features/src/theme_bundle_io.rs`
- **Scope**: Add a short-lived CLI flag (`deskr --export-theme <output.deskrtheme>`) that packages the current `config.toml` appearance, wallpaper, and cursor pack into a portable `.deskrtheme` archive with unit tests.

## 4. Pomodoro Session History Counter Reset & Custom Minute Stepper
- **Crates**: `crates/core/src/widgets.rs`, `crates/center/src/views_widgets_active.rs`
- **Scope**: Add `+5m / -5m` focus-duration buttons (`5..=90` minutes) and a session counter reset action in the `Widgets` tab of Control Center.

## 5. Additional Permissively Licensed (`MIT` / `CC0-1.0`) Cursor & Wallpaper Packs
- **Paths**: `assets/cursors/`, `assets/wallpapers/`, `assets/THIRD_PARTY_ASSETS.md`, `ASSETS.md`
- **Scope**: Curate high-DPI open-source 17-role `.cur`/`.ani` packs or `CC0-1.0` Day/Night wallpaper pairs, verify every file via `validate_cursor_bytes`, and document full author/license provenance.

## 6. Granular Child `IRawElementProviderFragment` Navigation Inside `--center`
- **Crates**: `crates/platform-windows/src/uia_provider.rs`, `crates/center/src/scene.rs`
- **Scope**: Extend our window-level `IRawElementProviderSimple` (`WM_GETOBJECT`) with `IRawElementProviderFragmentRoot` / `IRawElementProviderFragment` so screen readers can enumerate individual `CenterHitEntry` buttons directly alongside keyboard `Tab` focus.
