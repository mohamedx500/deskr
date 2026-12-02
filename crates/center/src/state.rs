//! State model and `--host` IPC synchronization for `--center`.

use std::collections::BTreeMap;
use std::path::Path;

use deskr_core::{
    Config, CursorPackManifest, CursorRole, ThemeManifest, ThemeMode, WidgetId, WidgetKind,
};
use deskr_features::asset_library::{
    WallpaperLibraryItem, discover_cursor_pack_manifests, discover_wallpaper_library,
};
use deskr_features::i18n::LocaleCatalog;
use deskr_features::theme_engine::list_available_themes;
use deskr_ipc::{
    BoxDetailsInfo, BoxSummary, CursorStatusInfo, DiagnosticsInfo, HostStatusInfo, SnapshotSummary,
    ThemeStatusInfo, WallpaperStatusInfo, WidgetStatusInfo,
};
use deskr_platform::OsVisualPreferences;
use deskr_ui_kit::{BitmapId, LayoutDirection, OsVisualSnapshot};

use crate::CenterError;
use crate::bridge::CenterPlatformBridge;
pub use crate::state_actions::CenterAction;

/// Left-rail navigation tabs active in Control Center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CenterNavTab {
    /// Desktop box, tab, view, sort, and snapshot controls.
    #[default]
    Boxes,
    /// Local `IDesktopWallpaper` gallery, modes, fit, schedules, and auto-pause controls (`M2.2`).
    Wallpapers,
    /// `.deskrtheme` gallery, preview-before-apply, apply/revert, and personalization (`M2.4`).
    Themes,
    /// Single-process widget host and 4 v1.0 core widgets (`M3`).
    Widgets,
    /// Custom cursor theme gallery, live multi-role preview, overlays, and default restore (`M2.3`).
    Cursors,
    /// Language, theme, autostart, desktop icons, hotkeys, and diagnostics.
    Settings,
}

/// Interactive `<= 3`-step First-Run Wizard state (`!config.general.first_run_completed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WizardState {
    /// Active wizard step (`1..=3`).
    pub step: u8,
    /// `true` = Media + Inbox rule boxes; `false` = single empty box.
    pub auto_organize: bool,
    /// Selected theme mode.
    pub theme_mode: ThemeMode,
    /// Selected locale (`"en"` or `"ar"`).
    pub locale: String,
}

impl Default for WizardState {
    fn default() -> Self {
        Self {
            step: 1,
            auto_organize: true,
            theme_mode: ThemeMode::System,
            locale: "en".to_owned(),
        }
    }
}

/// Complete Control Center UI state projected from `--host` over IPC.
#[derive(Debug, Clone)]
pub struct CenterState {
    /// Active host status.
    pub status: Option<HostStatusInfo>,
    /// Active configuration.
    pub config: Config,
    /// All desktop boxes.
    pub boxes: Vec<BoxSummary>,
    /// Selected box details.
    pub selected_box: Option<BoxDetailsInfo>,
    /// Retained snapshots.
    pub snapshots: Vec<SnapshotSummary>,
    /// Host diagnostic metadata.
    pub diagnostics: Option<DiagnosticsInfo>,
    /// Live local wallpaper engine status (`M2.2`).
    pub wallpaper_status: Option<WallpaperStatusInfo>,
    /// Live custom cursor engine status (`M2.3`).
    pub cursor_status: Option<CursorStatusInfo>,
    /// Live theme and personalization status (`M2.4`).
    pub theme_status: Option<ThemeStatusInfo>,
    /// Live single-process widget host status (`M3`).
    pub widget_status: Option<WidgetStatusInfo>,
    /// Discovered cursor pack manifests (`deskr_vector` + bundled MIT packs + user imports).
    pub available_cursor_packs: Vec<CursorPackManifest>,
    /// Discovered curated `CC0-1.0` and user-imported wallpapers.
    pub available_wallpapers: Vec<WallpaperLibraryItem>,
    /// Discovered built-in, curated library, and imported `.deskrtheme` manifests.
    pub available_theme_manifests: Vec<ThemeManifest>,
    /// Cursor pack currently staged in the Live Preview Stage before applying.
    pub preview_cursor_pack: Option<String>,
    /// Wallpaper path currently staged in the Wallpaper Preview Stage before applying.
    pub preview_wallpaper_path: Option<String>,
    /// Theme ID currently staged in the Theme Composition Preview Stage before applying.
    pub preview_theme_id: Option<String>,
    /// Core widget kind currently highlighted in the Widget Catalog before adding.
    pub preview_widget_kind: WidgetKind,
    /// Decoded preview thumbnail bitmaps registered on the active renderer.
    pub thumb_bitmaps: BTreeMap<String, BitmapId>,
    /// Selected widget ID in the `Widgets` tab (`M3`).
    pub selected_widget_id: Option<WidgetId>,
    /// Instant cross-section search query (`M3`).
    pub search_query: String,
    /// Whether keyboard characters target `search_query` (`M3`).
    pub search_focused: bool,
    /// Current left-rail section.
    pub nav: CenterNavTab,
    /// First-run wizard state.
    pub wizard: WizardState,
    /// Vertical scroll offset in DIPs.
    pub scroll_y: f32,
    /// Optional status feedback banner text.
    pub status_banner: Option<String>,
    /// Current OS visual preferences.
    pub os_prefs: OsVisualPreferences,
    /// OS build string (`Segoe UI Variable` vs `Segoe UI`).
    pub os_build: String,
    /// Index of currently hovered interactive control.
    pub hovered_idx: Option<usize>,
    /// Index of keyboard-focused interactive control (`Tab`/`Arrows`).
    pub focused_idx: Option<usize>,
    /// Currently selected cursor role for per-role override controls (`M2.3`).
    pub selected_cursor_role: CursorRole,
}

impl CenterState {
    /// Creates initial state seeded with `os_prefs`, `os_build`, and bundled asset catalogs.
    #[must_use]
    pub fn new(os_prefs: OsVisualPreferences, os_build: String) -> Self {
        let empty = Path::new("");
        Self {
            status: None,
            config: Config::default(),
            boxes: Vec::new(),
            selected_box: None,
            snapshots: Vec::new(),
            diagnostics: None,
            wallpaper_status: None,
            cursor_status: None,
            theme_status: None,
            widget_status: None,
            available_cursor_packs: discover_cursor_pack_manifests(empty),
            available_wallpapers: discover_wallpaper_library(),
            available_theme_manifests: list_available_themes(empty),
            preview_cursor_pack: None,
            preview_wallpaper_path: None,
            preview_theme_id: None,
            preview_widget_kind: WidgetKind::Clock,
            thumb_bitmaps: BTreeMap::new(),
            selected_widget_id: None,
            search_query: String::new(),
            search_focused: false,
            nav: CenterNavTab::Boxes,
            wizard: WizardState::default(),
            scroll_y: 0.0,
            status_banner: None,
            os_prefs,
            os_build,
            hovered_idx: None,
            focused_idx: None,
            selected_cursor_role: CursorRole::Arrow,
        }
    }

    /// Returns the effective locale tag (wizard preview overrides config while onboarding).
    #[must_use]
    pub fn effective_locale(&self) -> &str {
        if !self.config.general.first_run_completed {
            &self.wizard.locale
        } else {
            &self.config.general.locale
        }
    }

    /// Loads localized string catalog for the effective locale.
    #[must_use]
    pub fn catalog(&self) -> LocaleCatalog {
        LocaleCatalog::for_locale(self.effective_locale())
    }

    /// Returns active [`LayoutDirection`] (`Rtl` for Arabic, `Ltr` otherwise).
    #[must_use]
    pub fn direction(&self) -> LayoutDirection {
        self.catalog().direction()
    }

    /// Converts OS preferences to `ui-kit` visual snapshot.
    #[must_use]
    pub fn visual_snapshot(&self) -> OsVisualSnapshot {
        OsVisualSnapshot {
            high_contrast: self.os_prefs.high_contrast,
            dark_mode: self.os_prefs.dark_mode,
            transparency_enabled: self.os_prefs.transparency_enabled,
            accent_rgb: self.os_prefs.accent_rgb,
            hc_bg_rgb: self.os_prefs.hc_bg_rgb,
            hc_text_rgb: self.os_prefs.hc_text_rgb,
            hc_highlight_rgb: self.os_prefs.hc_highlight_rgb,
            text_scale_factor: self.os_prefs.text_scale_factor,
        }
    }

    /// Effective cursor pack shown in the Live Multi-Role Preview Stage.
    #[must_use]
    pub fn effective_preview_cursor_pack(&self) -> &str {
        if let Some(p) = self.preview_cursor_pack.as_deref() {
            return p;
        }
        if self
            .available_cursor_packs
            .iter()
            .any(|m| m.id == self.config.cursors.active_pack)
        {
            return &self.config.cursors.active_pack;
        }
        self.available_cursor_packs
            .first()
            .map_or(&self.config.cursors.active_pack, |m| m.id.as_str())
    }

    /// Effective wallpaper path shown in the Wallpaper Preview Stage.
    #[must_use]
    pub fn effective_preview_wallpaper_path(&self) -> Option<String> {
        self.preview_wallpaper_path
            .clone()
            .or_else(|| self.config.wallpaper.default_image.clone())
            .or_else(|| {
                self.available_wallpapers
                    .first()
                    .map(|w| w.path.to_string_lossy().into_owned())
            })
    }

    /// Effective theme ID shown in the Complete Theme Preview Stage.
    #[must_use]
    pub fn effective_preview_theme_id(&self) -> &str {
        self.preview_theme_id
            .as_deref()
            .or(self.config.themes.active_theme_id.as_deref())
            .or_else(|| {
                self.available_theme_manifests
                    .first()
                    .map(|m| m.id.as_str())
            })
            .unwrap_or("fluent_dark")
    }

    /// Looks up a cached cursor preview bitmap registered by `warm_active_tab_thumbnails`.
    #[must_use]
    pub fn cursor_thumb(&self, pack_id: &str, role: CursorRole, size_px: u32) -> Option<BitmapId> {
        let key = format!("cur:{pack_id}:{}:{size_px}", role.key_name());
        self.thumb_bitmaps.get(&key).copied()
    }

    /// Looks up a cached wallpaper/theme image thumbnail registered by `warm_active_tab_thumbnails`.
    #[must_use]
    pub fn image_thumb(&self, path: &Path, w: u32, h: u32) -> Option<BitmapId> {
        let key = format!("img:{w}x{h}:{}", path.to_string_lossy());
        self.thumb_bitmaps.get(&key).copied()
    }

    /// Fetches status, config, boxes, selected box details, and snapshots from `--host`.
    pub fn refresh_from_host(
        &mut self,
        bridge: &mut dyn CenterPlatformBridge,
    ) -> Result<(), CenterError> {
        crate::state_sync::refresh_center_state(self, bridge)
    }
}
