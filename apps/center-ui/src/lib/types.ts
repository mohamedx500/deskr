/** Typed DTOs mirroring `deskr-core`, `deskr-ipc`, and `apps/center-ui/src-tauri/src/catalog_dto.rs`. */

export type NavTabId =
  | 'boxes'
  | 'wallpapers'
  | 'personalization'
  | 'cursors'
  | 'themes'
  | 'widgets'
  | 'snapshots'
  | 'settings'
  | 'diagnostics'
  | 'about';

export type PersonalizationSubTab = 'themes' | 'taskbar' | 'start_menu' | 'desktop_icons' | 'mouse';

export type TaskbarStylePreset =
  | 'initial_setting'
  | 'transparent_clear'
  | 'transparent_accented'
  | 'transparent_black'
  | 'transparent_white'
  | 'acrylic_clear'
  | 'acrylic_accented'
  | 'acrylic_black'
  | 'acrylic_white'
  | 'window_glass'
  | 'bubbles'
  | 'dock_like'
  | 'matter'
  | 'squircle';

export type StartMenuStylePreset =
  | 'initial_setting'
  | 'translucent'
  | 'liquid_glass'
  | 'no_recommended'
  | 'down_aero'
  | 'everblush'
  | 'fluent2_inspired'
  | 'minimal_compact'
  | 'clean_pinned_focus'
  | 'side_by_side'
  | 'side_by_side_reversal'
  | 'side_by_side_minimal'
  | 'university_menu';

export type DesktopIconStylePreset =
  | 'initial_setting'
  | 'apple_style'
  | 'samsung_style'
  | 'circular_style';

export interface DesktopIconStyleConfig {
  preset: DesktopIconStylePreset;
  corner_curvature_pct: number;
  backing_opacity_pct: number;
  backing_tint_rgb: number | null;
  inner_icon_scale_pct: number;
  subtle_border: boolean;
}

export type ThemeMode = 'system' | 'light' | 'dark' | 'high_contrast';
export type TitleVisibility = 'Always' | 'Mouseover' | 'Never' | 'InTabMode';
export type BoxViewKind = 'Grid' | 'List';
export type SortMode =
  | 'None'
  | 'Name'
  | 'Size'
  | 'ItemType'
  | 'DateCreated'
  | 'DateModified'
  | 'DateAdded'
  | 'UsageFrequency'
  | 'ReverseOrder';
export type WallpaperMode =
  | 'disabled'
  | 'static_per_monitor'
  | 'slideshow'
  | 'day_night'
  | 'live_video';
export type OnlineAssetKind = 'wallpaper' | 'live_wallpaper' | 'cursor_pack';
export type CatalogDownloadPhase = 'queued' | 'downloading' | 'verifying' | 'installing' | 'completed' | 'failed';
export type WallpaperFit = 'center' | 'tile' | 'stretch' | 'fit' | 'fill' | 'span';
export type WidgetKind = 'clock' | 'date_calendar' | 'notes' | 'pomodoro';
export type ClockSkin = 'digital' | 'analog_minimal' | 'analog_classic';
export type TaskbarAlignment = 'left' | 'center';
export type NativeDialogKind = 'wallpapers' | 'cursor_pack' | 'cursor_file' | 'theme_bundle' | 'ics_file';

export interface LaunchTarget {
  tab: NavTabId | null;
  box_id: number | null;
}

export interface OsVisualPrefsDto {
  dark_mode: boolean;
  high_contrast: boolean;
  transparency_enabled: boolean;
  reduced_motion: boolean;
  accent_rgb: number;
  text_scale_factor: number;
}

export interface HostStatusInfo {
  host_pid: number;
  safe_mode: boolean;
  safe_mode_reason?: string | null;
  recent_crash_count: number;
  locale: string;
  desktop_icons_hidden: boolean;
  box_count: number;
}

export interface RectDip {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface BoxPlacement {
  monitor_id: string;
  rect_dip: RectDip;
  z_order: number;
  rolled_up: boolean;
  visible: boolean;
  maximized: boolean;
  frozen: boolean;
  restore_rect_dip?: RectDip | null;
  [key: string]: unknown;
}

export interface BoxSummary {
  id: number;
  title: string;
  active_tab: number;
  tab_count: number;
  item_count: number;
  placement?: BoxPlacement | null;
  auto_rollup?: boolean;
  title_visibility?: TitleVisibility;
  opacity?: number;
  away_opacity?: number;
  color_rgb?: number | null;
  tab_names?: string[];
}

export interface TabSort {
  mode: SortMode;
  descending: boolean;
}

export interface ViewMode {
  kind: BoxViewKind;
  icon_size: 'Small' | 'Medium' | 'Large' | { Custom: number };
  show_names: boolean;
}

export interface TabDetailsInfo {
  id: number;
  name: string;
  source: unknown;
  sort: TabSort;
  view: ViewMode;
  item_count: number;
}

export interface BoxDetailsInfo {
  id: number;
  title: string;
  active_tab: number;
  title_visibility: TitleVisibility;
  opacity: number;
  away_opacity: number;
  color_rgb: number | null;
  title_font_family: string | null;
  title_font_size_dip: number | null;
  auto_rollup: boolean;
  placement: BoxPlacement | null;
  tabs: TabDetailsInfo[];
}

export interface SnapshotSummary {
  id: number;
  created_epoch_secs: number;
  kind: unknown;
  box_count: number;
}

export interface XamlStylerStatusInfo {
  attached_taskbar: boolean;
  attached_start_menu: boolean;
  active_taskbar_preset: string;
  active_start_preset: string;
  safe_disabled: boolean;
  disable_reason: string | null;
  os_build_number: number;
  warnings: string[];
}

export interface DiagnosticsInfo {
  version: string;
  is_portable: boolean;
  data_dir: string;
  logs_dir: string;
  last_config_error: string | null;
  last_store_notice: string | null;
  xaml_styler?: XamlStylerStatusInfo;
}

export interface WallpaperStatusInfo {
  mode: WallpaperMode;
  paused_reason: string | null;
  candidate_count: number;
  active_monitors: [string, string][];
}

export interface CursorStatusInfo {
  enabled: boolean;
  active_pack: string;
  size_px: number;
  available_packs: string[];
  override_count: number;
  click_ripple_enabled: boolean;
  spotlight_enabled: boolean;
}

export interface ThemeStatusInfo {
  active_theme_id: string | null;
  can_revert: boolean;
  available_themes: [string, string][];
}

export interface WidgetStatusInfo {
  enabled: boolean;
  active_count: number;
  running_pomodoros: number[];
  provider_minute_refs: number;
  provider_second_refs: number;
}

export interface WallpaperDto {
  id: string;
  title: string;
  path: string;
  thumb_url: string | null;
  image_url: string | null;
  author: string;
  source_url: string;
  license: string;
  license_url: string;
  attribution: string;
  width: number;
  height: number;
  tone: string;
  category: string;
  quality_tier: string;
  night_pair_path: string | null;
  is_user_asset: boolean;
}

export interface LiveWallpaperDto {
  id: string;
  title: string;
  video_path: string;
  video_url: string | null;
  poster_path: string | null;
  poster_url: string | null;
  thumb_url: string | null;
  author: string;
  source_url: string;
  license: string;
  width: number;
  height: number;
  fps: number;
  duration_secs: number;
  category: string;
  tone: string;
  is_user_asset: boolean;
}

export interface OnlineCatalogDto {
  id: string;
  kind: OnlineAssetKind;
  title: string;
  category: string;
  quality_tier: string;
  author: string;
  license: string;
  source_url: string;
  preview_url: string | null;
  expected_bytes: number;
  width: number;
  height: number;
  fps: number | null;
  duration_secs: number | null;
  installed: boolean;
}

export interface CatalogDownloadProgress {
  asset_id: string;
  phase: CatalogDownloadPhase;
  bytes_downloaded: number;
  total_bytes: number;
  installed_path: string | null;
  error: string | null;
}

export interface CursorPackDto {
  id: string;
  name: string;
  author: string;
  license: string;
  license_url: string;
  source_url: string;
  attribution: string;
  preview_url: string | null;
  role_count: number;
  roles: Record<string, string>;
  is_user_asset: boolean;
}

export interface ThemeDto {
  id: string;
  name: string;
  author: string;
  license: string;
  license_url: string;
  source_url: string;
  attribution: string;
  theme_mode: ThemeMode;
  accent_rgb: number;
  wallpaper_id: string | null;
  wallpaper_path: string | null;
  thumb_url: string | null;
  cursor_pack_id: string;
  paired_taskbar_style: string | null;
  paired_icon_style: string | null;
  is_builtin: boolean;
  is_user_asset: boolean;
}

export interface ShellPresetMetaDto {
  id: string;
  name_en: string;
  name_ar: string;
  desc_en: string;
  desc_ar: string;
  supports_custom_tint: boolean;
  supports_custom_opacity: boolean;
}

export interface AssetCatalogsDto {
  wallpapers: WallpaperDto[];
  live_wallpapers: LiveWallpaperDto[];
  cursor_packs: CursorPackDto[];
  themes: ThemeDto[];
  online_catalog: OnlineCatalogDto[];
}

export interface LocaleBundleDto {
  locale: 'en' | 'ar' | string;
  direction: 'ltr' | 'rtl';
  strings: {
    center: Record<string, string>;
    wizard: Record<string, string>;
    widgets: Record<string, string>;
    tray: Record<string, string>;
    box_ui: Record<string, string>;
    box_menu: Record<string, string>;
  };
}

export interface WallpaperAutoPausePolicy {
  pause_on_fullscreen: boolean;
  pause_on_covered_desktop: boolean;
  pause_on_battery_saver: boolean;
  pause_on_screen_off_or_locked: boolean;
  pause_on_remote_session: boolean;
  pause_on_user_idle: boolean;
  user_idle_threshold_secs: number;
}

export interface PersonalizationConfig {
  enabled: boolean;
  taskbar_alignment: TaskbarAlignment | null;
  taskbar_auto_hide: boolean | null;
  taskbar_transparency: boolean | null;
  desktop_icon_size_px: number | null;
  desktop_icon_spacing_px: number | null;
  os_theme_mode: ThemeMode | null;
  os_accent_rgb: number | null;
  auto_match_wallpaper_accent: boolean;
  taskbar_style: TaskbarStylePreset;
  taskbar_native_explorer_only: boolean;
  taskbar_opacity_pct: number;
  taskbar_tint_rgb: number | null;
  start_menu_style: StartMenuStylePreset;
  start_menu_opacity_pct: number;
  start_menu_tint_rgb: number | null;
  start_menu_folder_morph: boolean;
  start_menu_hotkey: string;
  desktop_icon_style: DesktopIconStyleConfig;
  xaml_styler_safe_disabled: boolean;
  xaml_styler_disable_reason: string | null;
}

export interface WidgetInstance {
  id: number;
  kind: WidgetKind;
  enabled: boolean;
  pinned: boolean;
  opacity: number;
  placement: BoxPlacement;
  clock: {
    skin: ClockSkin;
    use_24h: boolean;
    show_seconds: boolean;
    arabic_indic_digits: boolean;
    world_clocks: Array<{ label: string; utc_offset_mins: number }>;
  };
  calendar: {
    ics_source_path: string | null;
    agenda_events: Array<{ summary: string; [key: string]: unknown }>;
  };
  notes: {
    title: string;
    body: string;
  };
  pomodoro: {
    focus_mins: number;
    break_mins: number;
    phase: 'focus' | 'short_break';
    remaining_secs: number;
    completed_sessions: number;
  };
}

export interface DeskrConfig {
  schema_version: number;
  general: {
    locale: string;
    autostart: boolean;
    first_run_completed: boolean;
    hide_desktop_icons: boolean;
    unboxed_icons_stay_visible: boolean;
    safe_mode_crash_threshold: number;
    safe_mode_window_secs: number;
    check_for_updates: boolean;
  };
  appearance: {
    theme_mode: ThemeMode;
    use_system_accent: boolean;
    custom_accent_rgb: number;
    respect_transparency_effects: boolean;
    default_box_opacity: number;
    default_away_opacity: number;
    title_visibility: TitleVisibility;
    title_font_family: string;
    title_font_size_dip: number;
    default_box_color_rgb: number | null;
    frosted_glass_enabled: boolean;
  };
  layout: Record<string, unknown>;
  boxes: {
    double_click_desktop_toggles: boolean;
    cursor_away_fade_enabled: boolean;
    cursor_away_delay_ms: number;
    inbox_box_name: string;
    route_public_desktop: boolean;
    auto_route_desktop_to_inbox: boolean;
    confirm_destructive_actions: boolean;
    max_auto_snapshots: number;
  };
  hotkeys: {
    toggle_boxes: string;
    open_control_center: string;
    quick_filter_focus: string;
    quick_create_box: string;
  };
  performance: Record<string, unknown>;
  logging: Record<string, unknown>;
  wallpaper: {
    mode: WallpaperMode;
    fit: WallpaperFit;
    background_rgb: number;
    per_monitor_images: Record<string, string>;
    default_image: string | null;
    slideshow_folders: string[];
    imported_images: string[];
    schedule: { interval_secs: number } | { time_of_day_hours: number[] } | 'on_login';
    shuffle: boolean;
    day_image: string | null;
    night_image: string | null;
    day_start_hour: number;
    night_start_hour: number;
    live_video_path: string | null;
    live_poster_path: string | null;
    live_fps_cap: number;
    auto_pause: WallpaperAutoPausePolicy;
  };
  cursors: {
    enabled: boolean;
    active_pack: string;
    size_px: number;
    per_role_overrides: Record<string, string>;
    click_ripple_enabled: boolean;
    spotlight_enabled: boolean;
    per_app_profiles: Record<string, string>;
  };
  themes: {
    active_theme_id: string | null;
    personalization: PersonalizationConfig;
  };
  widgets: {
    enabled: boolean;
    instances: WidgetInstance[];
  };
}

export type UpdateCheckDto =
  | { status: 'managed_by_store' }
  | { status: 'opt_in_disabled' }
  | { status: 'up_to_date'; current_version: string }
  | {
      status: 'update_available';
      version: string;
      tag: string;
      download_url: string;
      release_url: string;
      sha256: string;
      notes: string;
      verified_signed: boolean;
      can_in_app_update: boolean;
      install_mode: 'installed' | 'portable' | 'store' | string;
      artifact_name: string | null;
      artifact_size_bytes: number;
    };

export interface UpdateInstallProgressDto {
  phase:
    | 'fetching_checksums'
    | 'downloading'
    | 'verifying'
    | 'staging'
    | 'applying'
    | 'cancelled'
    | 'failed'
    | string;
  bytes_downloaded: number;
  total_bytes: number;
  bytes_per_sec: number;
  message: string;
}

export interface DesktopWallpaperDto {
  url: string | null;
  bg_color_hex: string;
  fit: string;
}

export interface OsCompatDto {
  os_build_number: number;
  tier_label: string;
  supports_desktop_boxes: boolean;
  supports_xaml_taskbar: boolean;
  supports_xaml_start_menu: boolean;
  supports_win11_taskbar_alignment: boolean;
  supports_win11_modern_context_menu: boolean;
  supports_start_folder_morph: boolean;
  xaml_unsupported_notice: string | null;
  is_store_packaged: boolean;
  package_family_name: string | null;
  is_elevated: boolean;
}

export interface AutostartStatusDto {
  enabled: boolean;
  disabled_by_user: boolean;
  disabled_by_policy: boolean;
  backend: 'registry_run' | 'msix_startup_task' | string;
}

export interface BootstrapStateDto {
  connected: boolean;
  engine_starting: boolean;
  os_build: string;
  os_build_number: number;
  os_compat: OsCompatDto;
  autostart_status: AutostartStatusDto;
  is_portable: boolean;
  config_path: string;
  data_dir: string;
  logs_dir: string;
  last_host_error: string | null;
  host_status: HostStatusInfo | null;
  config: DeskrConfig;
  boxes: BoxSummary[];
  selected_box: BoxDetailsInfo | null;
  snapshots: SnapshotSummary[];
  diagnostics: DiagnosticsInfo | null;
  wallpaper_status: WallpaperStatusInfo | null;
  cursor_status: CursorStatusInfo | null;
  theme_status: ThemeStatusInfo | null;
  widget_status: WidgetStatusInfo | null;
  os_prefs: OsVisualPrefsDto;
  catalogs: AssetCatalogsDto;
  catalogs_ready: boolean;
  taskbar_presets: ShellPresetMetaDto[];
  start_menu_presets: ShellPresetMetaDto[];
  locale_bundle: LocaleBundleDto;
  launch_target: LaunchTarget;
}
