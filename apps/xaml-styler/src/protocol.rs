//! Per-user SID-ACL Named Pipe protocol shared between `deskr-xaml-styler.dll` and `deskr`.

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};

/// Maximum single IPC frame size (8 MiB, large enough for full XAML tree dumps).
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// Initialization payload passed via `InitializeXamlDiagnosticsEx(..., wszInitializationData)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TapInitPayload {
    pub pipe_name: String,
    pub session_token: String,
    pub target_kind: String,
}

/// First handshake frame sent from `deskr-xaml-styler.dll` to the pipe server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TapHello {
    pub session_token: String,
    pub pid: u32,
    pub target_kind: String,
    pub process_name: String,
}

/// Selector matching one or more live XAML elements in the visual tree.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ElementSelector {
    /// Exact or suffix match on XAML `Type` (e.g., `"Rectangle"`, `"Windows.UI.Xaml.Shapes.Rectangle"`, `"Taskbar.TaskbarFrame"`).
    pub type_name: Option<String>,
    /// Exact match on XAML `x:Name` (`VisualElement.Name`).
    pub name: Option<String>,
    /// Optional match on immediate parent element's `Type` (exact or suffix).
    pub parent_type: Option<String>,
    /// Optional match on immediate parent element's `Name`.
    pub parent_name: Option<String>,
    /// Optional match requiring an ancestor with this `Name` or `Type` suffix.
    pub ancestor: Option<String>,
    /// Optional list of required ancestor `Type` suffixes or `Name`s (ALL must be present).
    pub ancestor_types: Vec<String>,
    /// Optional list of forbidden ancestor/self `Type` suffixes or `Name`s (ANY rejects match).
    pub excluded_ancestors: Vec<String>,
    /// Optional 0-based `ChildIndex` match.
    pub child_index: Option<u32>,
}

/// Single color stop inside [`PropertyValueSpec::LinearGradientBrush`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStopSpec {
    pub color: String,
    pub offset: f64,
}

/// Structured XAML property value specification (created via `IVisualTreeService3::CreateInstance`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PropertyValueSpec {
    /// `Windows.UI.Xaml.Media.SolidColorBrush` with `#AARRGGBB` color string.
    SolidColorBrush { color: String },
    /// `Windows.UI.Xaml.Media.AcrylicBrush` configured via `IVisualTreeService3` sub-properties.
    AcrylicBrush {
        background_source: String,
        tint_color: String,
        tint_opacity: f64,
        tint_luminosity_opacity: Option<f64>,
        fallback_color: String,
        #[serde(default)]
        opacity: Option<f64>,
    },
    /// `Windows.UI.Xaml.Media.LinearGradientBrush` for Fresnel specular rims & optical glass sheen.
    LinearGradientBrush {
        #[serde(default = "default_grad_start")]
        start_point: [f64; 2],
        #[serde(default = "default_grad_end")]
        end_point: [f64; 2],
        stops: Vec<GradientStopSpec>,
        #[serde(default)]
        opacity: Option<f64>,
    },
    /// `Windows.UI.Xaml.CornerRadius` (e.g., `"12,12,12,12"`).
    CornerRadius { value: String },
    /// `Windows.UI.Xaml.Thickness` (e.g., `"8,4,8,4"`).
    Thickness { value: String },
    /// `Windows.UI.Xaml.Visibility` (`"Visible"` or `"Collapsed"`).
    Visibility { value: String },
    /// `Double` (e.g., `"0.85"`, `"48"`).
    Double { value: f64 },
    /// `Int32` (e.g., `ItemsWrapGrid.MaximumRowsOrColumns`).
    Int32 { value: i32 },
    /// `Boolean` (e.g., `UIElement.IsHitTestVisible`).
    Boolean { value: bool },
    /// `Windows.UI.Xaml.HorizontalAlignment` (`"Left"`, `"Center"`, `"Right"`, `"Stretch"`).
    HorizontalAlignment { value: String },
    /// `Windows.UI.Xaml.VerticalAlignment` (`"Top"`, `"Center"`, `"Bottom"`, `"Stretch"`).
    VerticalAlignment { value: String },
    /// `Windows.UI.Xaml.ElementTheme` (`"Default"`, `"Light"`, `"Dark"`).
    ElementTheme { value: String },
    /// Dynamic negative top margin aligning Build 26200+ `AllAppsGrid > ItemsWrapGrid` alongside
    /// `TopLevelHeader` for genuine dual-column Side-by-Side Start Menu layouts.
    StartSideBySideOffset {
        header_name: String,
        left: f64,
        right: f64,
        bottom: f64,
        #[serde(default)]
        extra_top: f64,
    },
    /// GPU-composited `Windows.UI.Composition` origin-anchored full-canvas spring morph animation
    /// coordinator for `StartMenu.FolderModal` (60–165 Hz in DWM, 0% idle CPU, lossless revert).
    FolderMorphAnimation {
        #[serde(default = "default_open_scale")]
        open_scale: f64,
        #[serde(default = "default_close_scale")]
        close_scale: f64,
        #[serde(default = "default_offset_y")]
        offset_y: f64,
        #[serde(default = "default_damping_ratio")]
        damping_ratio: f64,
        #[serde(default = "default_period_ms")]
        period_ms: u32,
        #[serde(default = "default_fade_ms")]
        fade_ms: u32,
        #[serde(default)]
        scrim_only: bool,
        #[serde(default = "default_true")]
        full_canvas: bool,
        #[serde(default = "default_open_ms")]
        open_ms: u32,
        #[serde(default = "default_close_ms")]
        close_ms: u32,
        #[serde(default = "default_recede_scale")]
        recede_scale: f64,
    },
    /// Dynamically measured & VSync-smoothed floating capsule geometry hugging the centered icons
    /// group inside `container_name` (excluding `exclude_child_type`, e.g. left Weather widget).
    CenterIconsPillMargin {
        container_name: String,
        exclude_child_type: String,
        pad_x: f64,
        top: f64,
        bottom: f64,
        min_left: f64,
        min_right: f64,
    },
    /// Dynamically measured symmetric `Thickness` margin for the Weather/Widgets capsule
    /// (`Border#BackgroundElement` under `Taskbar.AugmentedEntryPointButton`), wrapping its live
    /// icon + text tightly without trailing empty space and aligned to the exact `top`/`bottom`.
    WeatherPillMargin {
        pad_left: f64,
        pad_right: f64,
        top: f64,
        bottom: f64,
        min_left: f64,
    },
    /// Consistent state-aware background & border highlight plates for `Taskbar.TaskListButton`:
    /// distinguishes active/focused apps, running (inactive) apps, and pinned (idle) icons cleanly.
    TaskButtonStatePlates {
        active_bg: String,
        active_border: String,
        running_bg: String,
        running_border: String,
        inactive_bg: String,
        inactive_border: String,
    },
    /// Generic `CreateInstance(type_name, value)` escape hatch for any WinRT XAML value type.
    Raw { type_name: String, value: String },
    /// Clears any local value back to style/default via `ClearProperty`.
    Clear,
}

const fn default_grad_start() -> [f64; 2] {
    [0.0, 0.0]
}
const fn default_grad_end() -> [f64; 2] {
    [1.0, 1.0]
}
const fn default_open_scale() -> f64 {
    0.78
}
const fn default_close_scale() -> f64 {
    0.84
}
const fn default_offset_y() -> f64 {
    16.0
}
const fn default_damping_ratio() -> f64 {
    0.90
}
const fn default_period_ms() -> u32 {
    48
}
const fn default_fade_ms() -> u32 {
    120
}
const fn default_true() -> bool {
    true
}
const fn default_open_ms() -> u32 {
    285
}
const fn default_close_ms() -> u32 {
    255
}
const fn default_recede_scale() -> f64 {
    0.92
}

/// One declarative XAML styling rule targeting matched visual elements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XamlStyleRule {
    pub id: String,
    pub selector: ElementSelector,
    pub property: String,
    pub value: PropertyValueSpec,
}

/// Command sent from host (`deskr --host` or `deskr-xaml-probe`) to `deskr-xaml-styler.dll`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum XamlCommand {
    Ping,
    DumpTree,
    InspectElement {
        handle: u64,
    },
    ApplyRules {
        #[serde(default)]
        generation: u64,
        preset_id: String,
        rules: Vec<XamlStyleRule>,
    },
    /// Re-applies active rules if Explorer/VisualStateManager overwrote a tracked property (e.g. maximize/restore).
    ReapplyActive,
    /// Invokes a UIElement's UI Automation `InvokePattern` on the XAML UI thread (probe testing).
    InvokeElement {
        handle: u64,
    },
    /// Transitions a `Control` to a named `VisualState` via `VisualStateManager::GoToState` (probe testing).
    GoToVisualState {
        handle: u64,
        state: String,
        use_transitions: bool,
    },
    /// Simulates a pointer press coordinate in `PageRoot` DIPs for live folder-morph verification.
    RecordMorphPointer {
        x: f64,
        y: f64,
    },
    /// Lists live measured folder/category tiles in `PageRoot` coordinates (probe diagnostic).
    ListFolderTiles,
    RevertAll,
    Detach,
}

/// One node in the live XAML visual tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualNodeDto {
    pub handle: u64,
    pub parent: u64,
    pub child_index: u32,
    pub type_name: String,
    pub name: String,
    pub num_children: u32,
}

/// One property entry returned by `GetPropertyValuesChain`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropertyInfoDto {
    pub index: u32,
    pub property_name: String,
    pub declaring_type: String,
    pub value_type: String,
    pub value: String,
    pub base_source: i32,
    pub overridden: bool,
}

/// Per-stage microsecond timings measured inside `deskr_xaml_styler.dll`.
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct ApplyTimingsUs {
    pub ui_queue_us: u64,
    pub rules_us: u64,
    pub revert_us: u64,
    pub layout_us: u64,
    pub subs_us: u64,
    pub total_ui_us: u64,
}

/// Live diagnostic telemetry for the Start Menu origin-anchored folder morph coordinator.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct FolderMorphStatusDto {
    pub active: bool,
    pub pointer_handler_ok: bool,
    pub layout_hook_ok: bool,
    pub is_open: bool,
    pub open_count: u64,
    pub close_count: u64,
    pub last_origin_source: String,
    pub last_origin_rect: [f64; 4],
    pub last_target_rect: [f64; 4],
    pub last_morph_dx_dy_s0: [f64; 3],
    pub last_animated_icons: usize,
    pub root_rt_scale: [f64; 2],
    pub top_level_opacity: f64,
    #[serde(default)]
    pub layout_tick_count: u64,
    #[serde(default)]
    pub layout_write_count: u64,
    #[serde(default)]
    pub in_level_two: bool,
    #[serde(default)]
    pub modal_clip_active: bool,
}

/// Structured response from `deskr-xaml-styler.dll` back to host.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "resp", rename_all = "snake_case")]
pub enum XamlResponse {
    Pong {
        node_count: usize,
        mutated_count: usize,
        #[serde(default)]
        layout_subscriptions: usize,
        #[serde(default)]
        layout_recalc_runs: u64,
        #[serde(default)]
        rendering_active: bool,
        #[serde(default)]
        vsync_frames_rendered: u64,
        #[serde(default)]
        folder_morph: Option<FolderMorphStatusDto>,
    },
    TreeDump {
        nodes: Vec<VisualNodeDto>,
    },
    FolderTiles {
        tiles: Vec<(u64, String, [f64; 4], [f64; 4])>,
    },
    ElementProperties {
        handle: u64,
        properties: Vec<PropertyInfoDto>,
    },
    ApplyResult {
        preset_id: String,
        matched_elements: usize,
        applied_mutations: usize,
        warnings: Vec<String>,
        #[serde(default)]
        timings: ApplyTimingsUs,
    },
    Reverted {
        restored_count: usize,
        warnings: Vec<String>,
        #[serde(default)]
        timings: ApplyTimingsUs,
    },
    Detaching {
        restored_count: usize,
    },
    Error {
        message: String,
    },
}

/// Writes a 4-byte little-endian length-prefixed JSON frame to a Win32 pipe handle.
pub fn write_frame<T: Serialize>(handle: HANDLE, msg: &T) -> Result<(), String> {
    let payload = serde_json::to_vec(msg).map_err(|e| format!("json encode: {e}"))?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(format!("frame exceeds {MAX_FRAME_BYTES} bytes"));
    }
    let len_bytes = (payload.len() as u32).to_le_bytes();
    write_all(handle, &len_bytes)?;
    write_all(handle, &payload)
}

/// Reads a 4-byte little-endian length-prefixed JSON frame from a Win32 pipe handle.
pub fn read_frame<T: for<'de> Deserialize<'de>>(handle: HANDLE) -> Result<T, String> {
    let mut len_buf = [0u8; 4];
    read_exact(handle, &mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(format!("invalid frame length {len}"));
    }
    let mut payload = vec![0u8; len];
    read_exact(handle, &mut payload)?;
    serde_json::from_slice(&payload).map_err(|e| format!("json decode: {e}"))
}

fn write_all(handle: HANDLE, mut buf: &[u8]) -> Result<(), String> {
    while !buf.is_empty() {
        let mut written = 0u32;
        // SAFETY: `handle` is an open Win32 pipe handle and `buf` is valid for reads.
        unsafe { WriteFile(handle, Some(buf), Some(&raw mut written), None) }
            .map_err(|e| format!("WriteFile: {e}"))?;
        if written == 0 {
            return Err("WriteFile wrote 0 bytes".to_owned());
        }
        buf = &buf[written as usize..];
    }
    Ok(())
}

fn read_exact(handle: HANDLE, mut buf: &mut [u8]) -> Result<(), String> {
    while !buf.is_empty() {
        let mut read = 0u32;
        // SAFETY: `handle` is an open Win32 pipe handle and `buf` is valid for writes.
        unsafe { ReadFile(handle, Some(buf), Some(&raw mut read), None) }
            .map_err(|e| format!("ReadFile: {e}"))?;
        if read == 0 {
            return Err("pipe closed (EOF)".to_owned());
        }
        buf = &mut buf[read as usize..];
    }
    Ok(())
}
