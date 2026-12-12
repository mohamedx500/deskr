#![forbid(unsafe_code)]
//! Pure domain models, branding constants, layout math, configuration, and state journaling for `deskr`.

pub mod appearance;
pub mod asset_manifest;
pub mod asset_pins;
pub mod asset_security;
pub mod asset_trust;
pub mod brand;
pub mod config;
pub mod config_reload;
pub mod crash_history;
pub mod cursor_builtin;
pub mod cursor_format;
pub mod cursor_profiles;
pub mod cursor_svg;
mod cursor_svg_parse;
pub mod cursors;
pub mod diagnostics;
pub mod document;
pub mod document_box_ops;
pub mod document_routing;
pub mod document_snapshots;
pub mod document_sync;
pub mod error;
pub mod filter;
pub mod hotkeys;
pub mod ics_parser;
pub mod items;
pub mod journal;
mod journal_io;
pub mod layout;
pub mod layout_slots;
pub mod layout_topology;
pub mod live_wallpaper;
pub mod model;
pub mod motion;
pub mod motion_reload;
pub mod oklab;
pub mod online_catalog;
pub mod paths;
pub mod personalization;
pub mod personalization_presets;
pub mod preblur;
mod preblur_blur;
pub mod rules;
pub mod sha256;
pub mod shell_identity;
pub mod shell_styles;
pub mod snapshot;
pub mod sort;
pub mod tabs;
pub mod themes;
pub mod update_manifest;
pub mod wallpaper;
pub mod widget_manifest;
pub mod widgets;
pub mod windows_compat;
pub mod zip_deflate_read;
pub mod zip_inflate;
pub mod zip_store;

pub use appearance::{
    BoxAppearance, MAX_BOX_OPACITY, MAX_RGB_U32, MAX_TITLE_FONT_SIZE_DIP, MIN_BOX_OPACITY,
    MIN_TITLE_FONT_SIZE_DIP,
};
pub use asset_manifest::{
    ASSET_MANIFEST_SCHEMA_VERSION, AssetManifest, CATALOG_TRUST_SCHEMA_VERSION, CatalogTrustState,
    CursorPackManifestEntry, MAX_ASSET_MANIFEST_BYTES, SignedCatalogEnvelope, ThemeManifestEntry,
    WallpaperManifestEntry, validate_cursor_entry, validate_theme_entry, validate_wallpaper_entry,
    verify_pinned_manifest_bytes,
};
pub use asset_pins::{
    MIN_CATALOG_VERSION, OFFICIAL_CATALOG_KEY_ID, OFFICIAL_CATALOG_PUBKEY_P256_HEX,
    STARTER_CURSOR_MANIFEST_SHA256, STARTER_LIVE_WALLPAPER_MANIFEST_SHA256,
    STARTER_ONLINE_CATALOG_SHA256, STARTER_THEME_MANIFEST_SHA256,
    STARTER_WALLPAPER_MANIFEST_SHA256,
};
pub use asset_security::{
    ImageFormatKind, ImageHeaderInfo, MAX_IMAGE_DIMENSION_PX, MAX_IMAGE_FILE_BYTES,
    MAX_IMAGE_PIXELS, inspect_image_file_header, inspect_image_header, validate_contained_path,
    validate_safe_asset_id, validate_safe_relative_path,
};
pub use config::{
    AppearanceConfig, CONFIG_SCHEMA_VERSION, Config, ConfigChangeMask, ConfigHotReload, LogLevel,
    ThemeMode, fuzz_parse_config,
};
pub use crash_history::{CrashHistory, MAX_CRASH_RECORDS};
pub use cursor_builtin::builtin_vector_svg_for_role;
pub use cursor_format::{
    CursorBinaryMeta, CursorBitmapFrame, CursorFormatKind, MAX_CURSOR_FILE_BYTES,
    encode_cur_frames, fuzz_parse_cursor, validate_cursor_bytes,
};
pub use cursor_profiles::{
    MAX_PER_APP_CURSOR_PROFILES, normalize_process_key, resolve_pack_for_process,
    validate_per_app_profiles,
};
pub use cursor_svg::{
    ParsedSvgCursor, fuzz_parse_svg_cursor, parse_svg_cursor, rasterize_svg_to_cur,
};
pub use cursors::{
    BUILTIN_VECTOR_PACK_ID, CURSOR_PACK_SCHEMA_VERSION, CursorConfig, CursorPackManifest,
    CursorRasterEntry, CursorRasterJobSpec, CursorRole, CursorSnapshot,
};
pub use diagnostics::{DiagnosticInput, build_diagnostic_report, sanitize_pii};
pub use document::DesktopDocument;
pub use document_routing::{CanonicalMediaDemoIds, RouteDestination, RouteOutcome};
pub use document_sync::SyncReport;
pub use error::CoreError;
pub use filter::InstantFilter;
pub use hotkeys::{HotkeyAction, HotkeyChord, HotkeyModifiers, validate_hotkey_chord};
pub use ics_parser::{
    CalendarEvent, MAX_ICS_BYTES, MAX_ICS_EVENTS, fuzz_parse_ics, parse_ics_events,
};
pub use items::{
    ItemAvailability, ItemKind, ItemMetadata, ItemObservation, ItemRef, mark_missing,
    normalize_path_key, reconcile_observed_item,
};
pub use journal::{
    AutostartSnapshot, DesktopIconSnapshot, IconHideMechanism, JournalPhase, JournalRecovery,
    RecoveryActor, StateJournal, WallpaperMonitorEntry, WallpaperSnapshot, default_journal_path,
    should_guard_replay, should_restore_desktop_icons,
};
pub use layout::{
    BoxPlacement, ItemSlot, MonitorDescriptor, MonitorTopologyKey, RectDip, RectI32, SnapConfig,
    compute_item_slots, compute_max_scroll_dip, dip_to_px, move_box, move_box_live,
    placement_to_screen_px, px_to_dip, resize_box, resize_box_live, resolve_topology_placements,
    scroll_offset_to_reveal_index, snap_box_rect, visible_item_range,
};
pub use live_wallpaper::{
    LiveWallpaperManifestEntry, MAX_LIVE_FPS_CAP, MAX_LIVE_VIDEO_BYTES, MIN_LIVE_FPS_CAP,
    VideoContainerKind, inspect_video_file_header, inspect_video_header,
    is_supported_live_video_extension, validate_live_wallpaper_entry,
};
pub use oklab::{
    WallpaperThemeExtract, build_win11_accent_palette, encode_accent_palette_bytes,
    extract_wallpaper_theme_from_rgba, oklab_to_rgb_u32, srgb_to_oklab,
};
pub use online_catalog::{
    ALLOWED_CATALOG_HOSTS, CatalogDownloadPhase, CatalogDownloadProgress,
    MAX_ONLINE_CURSOR_ZIP_BYTES, OnlineAssetKind, OnlineCatalogEntry, max_bytes_for_online_kind,
    parse_allowed_catalog_https_url, validate_online_catalog_entry,
};
pub use model::{
    BoxId, IconSourceKey, ItemId, SnapshotId, SortMode, TabId, TabSort, ThemeTokens,
    validate_non_empty_name,
};
pub use motion::{
    MOTION_SCHEMA_VERSION, MotionConfig, ReduceMotionMode, SpringProfiles, SpringSpec,
    TransitionDurations, fuzz_parse_motion,
};
pub use motion_reload::MotionHotReload;
pub use paths::{PORTABLE_FLAG_FILE, StoragePaths, resolve_bundled_assets_dir};
pub use preblur::{
    MAX_PREBLUR_EDGE_PX, PreblurCacheKeyInput, PreblurCropPlan, PreblurJobSpec, WallpaperPosition,
    blur_premul_bgra8, compute_preblur_cache_key, fuzz_parse_preblur_job,
    map_box_to_wallpaper_crop,
};
pub use rules::{
    MAX_RULE_DEPTH, RuleEvalContext, evaluate_rule, evaluate_tab_rules, glob_match_ci,
    item_extension, item_matches_category, matches_folder_portal, validate_tab_source,
};
pub use shell_identity::{
    FileObjectId, JournaledDesktopItem, ShellIdentityMatch, ShellItemIdentity, extract_clsid,
    reconcile_shell_identity,
};
pub use shell_styles::{
    ShellBuildProfile, ShellElementSelector, ShellPresetDef, ShellStyleProfiles,
    ShellStyleRuleRaw, ShellTemplateParams, XamlCrashCircuitBreaker,
    apply_start_menu_folder_morph_overrides, expand_shell_preset_rules, load_shell_style_profiles,
    parse_windows_build_number, select_shell_profile, select_shell_profile_candidates,
    start_menu_folder_morph_rules,
};
pub use snapshot::{
    CleanupScope, DesktopBox, DestructiveAction, SnapshotKind, SnapshotRecord, TitleVisibility,
    WORKSPACE_SCHEMA_VERSION, WorkspaceState,
};
pub use sort::{
    cmp_name_natural_ci, compare_items, effective_type_label, sort_item_ids_in_place,
    sorted_tab_items,
};
pub use tabs::{
    BoxViewKind, DateField, DatePredicate, DesktopTab, IconSize, ItemCategory, RuleExpr, TabSource,
    ViewMode,
};
pub use themes::{
    DESKRTHEME_EXTENSION, DeskrThemeBundle, DesktopIconStyleConfig, DesktopIconStylePreset,
    PersonalizationConfig, PersonalizationSnapshot, StartMenuStylePreset,
    THEME_MANIFEST_SCHEMA_VERSION, TaskbarAlignment, TaskbarStylePreset, ThemeConfig,
    ThemeManifest, builtin_theme_manifests, fuzz_parse_deskrtheme, generate_theme_preview_svg,
};
pub use update_manifest::{
    ALLOWED_UPDATE_REDIRECT_HOSTS, DEFAULT_RELEASE_MANIFEST_URL, MAX_UPDATE_ARTIFACT_BYTES,
    MAX_UPDATE_MANIFEST_BYTES, OFFICIAL_SIGNING_PUBKEY_P256_HEX, SemVer,
    UPDATE_MANIFEST_SCHEMA_VERSION, UpdateManifest, fuzz_parse_update_manifest,
    is_allowed_github_https_url, parse_allowed_update_https_url,
};
pub use wallpaper::{
    LocalWallTime, SlideshowSchedule, WallpaperAutoPausePolicy, WallpaperConfig, WallpaperMode,
    is_supported_wallpaper_extension,
};
pub use widget_manifest::{
    MAX_WIDGET_MANIFEST_BYTES, WIDGET_MANIFEST_SCHEMA_VERSION, WidgetBindingSource,
    WidgetLayoutNode, WidgetManifest, builtin_widget_manifests, fuzz_parse_widget_manifest,
};
pub use widgets::{
    CalendarWidgetSettings, CivilDate, ClockSkin, ClockWidgetSettings, MAX_NOTE_BODY_BYTES,
    MAX_WIDGET_INSTANCES, MAX_WORLD_CLOCKS, NotesWidgetSettings, PomodoroPhase,
    PomodoroWidgetSettings, WidgetId, WidgetInstance, WidgetKind, WidgetsConfig, WorldClockEntry,
    format_digits, world_clock_hm_from_unix,
};
pub use windows_compat::{
    MIN_WIN10_BUILD, MIN_WIN11_25H2_BUILD, MIN_WIN11_BUILD, MIN_WIN11_START_CFR_BUILD,
    MIN_WIN11_XAML_SHELL_BUILD, WindowsBuildCapabilities, WindowsCompatTier,
};
