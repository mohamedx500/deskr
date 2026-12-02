//! Host IPC state synchronization and lazy thumbnail warming for [`crate::state::CenterState`].

use std::path::{Path, PathBuf};

use deskr_core::CursorRole;
use deskr_features::asset_library::{
    WallpaperLibraryItem, discover_cursor_pack_manifests, discover_wallpaper_library_merged,
    resolve_theme_wallpaper_path,
};
use deskr_features::theme_engine::list_available_themes;
use deskr_ipc::{IpcRequest, IpcResponse};

use crate::CenterError;
use crate::bridge::CenterPlatformBridge;
use crate::state::{CenterNavTab, CenterState};

pub(crate) const CURSOR_PREVIEW_ROLES: [CursorRole; 6] = [
    CursorRole::Arrow,
    CursorRole::Hand,
    CursorRole::IBeam,
    CursorRole::Wait,
    CursorRole::Crosshair,
    CursorRole::SizeNwse,
];

pub(crate) const CURSOR_CARD_ROLES: [CursorRole; 3] =
    [CursorRole::Arrow, CursorRole::Hand, CursorRole::Wait];

pub(crate) fn refresh_center_state(
    state: &mut CenterState,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(), CenterError> {
    state.os_prefs = bridge.read_visual_prefs();
    if let Ok(IpcResponse::HostStatus(st)) = bridge.send_ipc(IpcRequest::GetHostStatus) {
        state.status = Some(st);
    }
    if let Ok(IpcResponse::Config(cfg)) = bridge.send_ipc(IpcRequest::GetConfig) {
        state.wizard.locale = cfg.general.locale.clone();
        state.wizard.theme_mode = cfg.appearance.theme_mode;
        state.config = *cfg;
    }
    if let Ok(IpcResponse::Boxes(boxes)) = bridge.send_ipc(IpcRequest::ListBoxes) {
        state.boxes = boxes;
    }
    let target_id = state
        .selected_box
        .as_ref()
        .map(|b| b.id)
        .filter(|id| state.boxes.iter().any(|b| b.id == *id))
        .or_else(|| state.boxes.first().map(|b| b.id));
    state.selected_box =
        target_id.and_then(|id| match bridge.send_ipc(IpcRequest::GetBoxDetails(id)) {
            Ok(IpcResponse::BoxDetails(d)) => Some(d),
            _ => None,
        });
    sync_feature_statuses(state, bridge);
    refresh_asset_catalogs(state);
    Ok(())
}

fn sync_feature_statuses(state: &mut CenterState, bridge: &mut dyn CenterPlatformBridge) {
    if let Ok(IpcResponse::Snapshots(snaps)) = bridge.send_ipc(IpcRequest::ListSnapshots) {
        state.snapshots = snaps;
    }
    if let Ok(IpcResponse::Diagnostics(diag)) = bridge.send_ipc(IpcRequest::GetDiagnostics) {
        state.diagnostics = Some(diag);
    }
    if let Ok(IpcResponse::WallpaperStatus(ws)) = bridge.send_ipc(IpcRequest::GetWallpaperStatus) {
        state.wallpaper_status = Some(ws);
    }
    if let Ok(IpcResponse::CursorStatus(cs)) = bridge.send_ipc(IpcRequest::GetCursorStatus) {
        state.cursor_status = Some(cs);
    }
    if let Ok(IpcResponse::ThemeStatus(ts)) = bridge.send_ipc(IpcRequest::GetThemeStatus) {
        state.theme_status = Some(ts);
    }
    if let Ok(IpcResponse::WidgetStatus(wstat)) = bridge.send_ipc(IpcRequest::GetWidgetStatus) {
        state.widget_status = Some(wstat);
    }
    if state
        .selected_widget_id
        .is_none_or(|id| !state.config.widgets.instances.iter().any(|w| w.id == id))
    {
        state.selected_widget_id = state.config.widgets.instances.first().map(|w| w.id);
    }
}

fn refresh_asset_catalogs(state: &mut CenterState) {
    let data_root = state
        .diagnostics
        .as_ref()
        .map(|d| PathBuf::from(&d.data_dir))
        .unwrap_or_default();
    let cursors_dir = if data_root.as_os_str().is_empty() {
        PathBuf::new()
    } else {
        data_root.join("cursors")
    };
    let themes_dir = if data_root.as_os_str().is_empty() {
        PathBuf::new()
    } else {
        data_root.join("themes")
    };
    state.available_cursor_packs = discover_cursor_pack_manifests(&cursors_dir);
    state.available_theme_manifests = list_available_themes(&themes_dir);

    let user_wp_dir = (!data_root.as_os_str().is_empty())
        .then(|| data_root.join("assets").join("wallpapers"));
    let mut walls = discover_wallpaper_library_merged(user_wp_dir.as_deref());
    for raw in &state.config.wallpaper.imported_images {
        let p = PathBuf::from(raw);
        if p.is_file() && !walls.iter().any(|w| w.path == p) {
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("imported")
                .to_owned();
            walls.push(WallpaperLibraryItem {
                id: stem.clone(),
                title: stem,
                path: p,
                thumb_path: None,
                author: "Local User".to_owned(),
                source_url: String::new(),
                license: "Local".to_owned(),
                license_url: String::new(),
                attribution: String::new(),
                sha256: String::new(),
                width: 0,
                height: 0,
                tone: "neutral".to_owned(),
                category: "nature".to_owned(),
                quality_tier: "custom".to_owned(),
                night_pair_path: None,
                is_user_asset: true,
            });
        }
    }
    state.available_wallpapers = walls;
}

pub(crate) fn warm_active_tab_thumbnails(
    state: &mut CenterState,
    bridge: &mut dyn CenterPlatformBridge,
) {
    match state.nav {
        CenterNavTab::Cursors => warm_cursor_tab_thumbs(state, bridge),
        CenterNavTab::Wallpapers => warm_wallpaper_tab_thumbs(state, bridge),
        CenterNavTab::Themes => warm_theme_tab_thumbs(state, bridge),
        _ => {}
    }
}

fn warm_cursor_tab_thumbs(state: &mut CenterState, bridge: &mut dyn CenterPlatformBridge) {
    let preview_pack = state.effective_preview_cursor_pack().to_owned();
    for role in CURSOR_PREVIEW_ROLES {
        ensure_cursor_bmp(state, bridge, &preview_pack, role, 48);
    }
    let pack_ids: Vec<String> = state
        .available_cursor_packs
        .iter()
        .map(|m| m.id.clone())
        .collect();
    for pid in pack_ids {
        for role in CURSOR_CARD_ROLES {
            ensure_cursor_bmp(state, bridge, &pid, role, 32);
        }
    }
}

fn warm_wallpaper_tab_thumbs(state: &mut CenterState, bridge: &mut dyn CenterPlatformBridge) {
    if let Some(hero) = state.effective_preview_wallpaper_path() {
        ensure_img_bmp(state, bridge, Path::new(&hero), 320, 180);
    }
    let paths: Vec<(PathBuf, Option<PathBuf>)> = state
        .available_wallpapers
        .iter()
        .map(|w| (w.path.clone(), w.night_pair_path.clone()))
        .collect();
    for (p, night) in paths {
        ensure_img_bmp(state, bridge, &p, 160, 96);
        if let Some(np) = night {
            ensure_img_bmp(state, bridge, &np, 160, 96);
        }
    }
}

fn warm_theme_tab_thumbs(state: &mut CenterState, bridge: &mut dyn CenterPlatformBridge) {
    let themes_dir = state
        .diagnostics
        .as_ref()
        .map(|d| PathBuf::from(&d.data_dir).join("themes"));
    let hero_id = state.effective_preview_theme_id().to_owned();
    let manifests = state.available_theme_manifests.clone();
    for m in &manifests {
        let wp = resolve_theme_wallpaper_path(m, themes_dir.as_deref());
        if m.id == hero_id {
            if let Some(ref p) = wp {
                ensure_img_bmp(state, bridge, p, 280, 160);
            }
            ensure_cursor_bmp(state, bridge, &m.cursor_pack_id, CursorRole::Arrow, 48);
        }
        if let Some(ref p) = wp {
            ensure_img_bmp(state, bridge, p, 160, 96);
        }
        ensure_cursor_bmp(state, bridge, &m.cursor_pack_id, CursorRole::Arrow, 32);
    }
}

fn ensure_cursor_bmp(
    state: &mut CenterState,
    bridge: &mut dyn CenterPlatformBridge,
    pack_id: &str,
    role: CursorRole,
    size_px: u32,
) {
    let key = format!("cur:{pack_id}:{}:{size_px}", role.key_name());
    if state.thumb_bitmaps.contains_key(&key) {
        return;
    }
    if let Some(id) = bridge.load_cursor_preview(pack_id, role, size_px) {
        state.thumb_bitmaps.insert(key, id);
    }
}

fn ensure_img_bmp(
    state: &mut CenterState,
    bridge: &mut dyn CenterPlatformBridge,
    path: &Path,
    w: u32,
    h: u32,
) {
    let key = format!("img:{w}x{h}:{}", path.to_string_lossy());
    if state.thumb_bitmaps.contains_key(&key) {
        return;
    }
    if let Some(id) = bridge.load_image_thumbnail(path, w, h) {
        state.thumb_bitmaps.insert(key, id);
    }
}
