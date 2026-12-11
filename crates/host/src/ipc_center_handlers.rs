//! Control Center (`--center`), box/tab settings, and first-run preset IPC handlers.

use std::time::Duration;

use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{
    BoxAppearance, BoxId, BoxPlacement, Config, CoreError, DesktopDocument, ItemCategory, RectDip,
    RuleExpr, StateJournal, TabId, TabSort, TabSource, ThemeMode, ViewMode,
};
use deskr_ipc::{BoxDetailsInfo, IpcErrorCode, IpcEvent, IpcResponse, TabDetailsInfo};
use deskr_platform::JournalStore;

use crate::autostart_sync::{apply_autostart_setting, persist_config_atomic};
use crate::ipc_dispatch::{HostRuntimeContext, err_resp};

pub(crate) fn handle_set_autostart(
    ctx: &mut HostRuntimeContext,
    enabled: bool,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> IpcResponse {
    let name = if ctx.autostart_entry_name.is_empty() {
        PRODUCT_NAME
    } else {
        &ctx.autostart_entry_name
    };
    match apply_autostart_setting(
        enabled,
        ctx.autostart_mgr.as_deref(),
        name,
        ctx.autostart_command.as_deref(),
        journal_store,
        journal,
        &mut ctx.config,
        &ctx.paths.config_toml,
    ) {
        Ok(()) => IpcResponse::Ack,
        Err(e) => err_resp(IpcErrorCode::Internal, &e),
    }
}

struct ConfigChangeFlags {
    autostart: bool,
    locale: bool,
    wallpaper: bool,
    cursors: bool,
    widgets: bool,
    themes: bool,
    appearance: bool,
    icons_style: bool,
    structural: bool,
}

fn diff_config_changes(old: &Config, new: &Config) -> ConfigChangeFlags {
    let autostart = new.general.autostart != old.general.autostart;
    let locale = new.general.locale != old.general.locale;
    let structural = autostart
        || locale
        || new.general != old.general
        || new.boxes != old.boxes
        || new.layout != old.layout
        || new.hotkeys != old.hotkeys
        || new.performance != old.performance
        || new.logging != old.logging;
    ConfigChangeFlags {
        autostart,
        locale,
        wallpaper: new.wallpaper != old.wallpaper,
        cursors: new.cursors != old.cursors,
        widgets: new.widgets != old.widgets,
        themes: new.themes != old.themes,
        appearance: new.appearance != old.appearance,
        icons_style: new.themes.personalization.desktop_icon_style
            != old.themes.personalization.desktop_icon_style,
        structural,
    }
}

pub(crate) fn handle_update_config(
    ctx: &mut HostRuntimeContext,
    new_cfg: Config,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
    now_mono: Duration,
) -> IpcResponse {
    if let Err(e) = new_cfg.validate() {
        return err_resp(IpcErrorCode::Validation, &e.to_string());
    }
    let ch = diff_config_changes(&ctx.config, &new_cfg);
    let autostart_target = new_cfg.general.autostart;
    ctx.config = new_cfg;
    if ch.autostart
        && let Err(e) = apply_autostart_setting(
            autostart_target,
            ctx.autostart_mgr.as_deref(),
            &ctx.autostart_entry_name,
            ctx.autostart_command.as_deref(),
            journal_store,
            journal,
            &mut ctx.config,
            &ctx.paths.config_toml,
        )
    {
        return err_resp(IpcErrorCode::Internal, &e);
    }
    let only_theme_tweak =
        !ch.structural && !ch.wallpaper && !ch.cursors && !ch.widgets && ch.themes;
    if only_theme_tweak {
        ctx.themes.config_flush_deadline_mono = Some(now_mono + Duration::from_millis(300));
    } else {
        ctx.themes.config_flush_deadline_mono = None;
        if let Err(e) = persist_config_atomic(&ctx.config, &ctx.paths.config_toml) {
            return err_resp(IpcErrorCode::Internal, &e);
        }
    }
    if let Some(ref handle) = ctx.log_level_handle {
        handle.set_level(ctx.config.logging.level);
    }
    ctx.last_config_error = None;
    ctx.layout_dirty |= ch.structural || ch.appearance || ch.icons_style;
    ctx.rescan_requested |= ch.structural;
    ctx.wallpaper.dirty |= ch.wallpaper;
    ctx.cursors.dirty |= ch.cursors;
    ctx.themes.dirty |= ch.themes;
    ctx.widgets.dirty |= ch.widgets || ch.appearance;
    if !only_theme_tweak {
        ctx.pending_events
            .push(IpcEvent::ConfigReloaded { locale_changed: ch.locale });
    }
    IpcResponse::Ack
}

pub(crate) fn handle_get_box_details(ctx: &HostRuntimeContext, box_id: BoxId) -> IpcResponse {
    let state = ctx.doc.state();
    let Some(dbox) = state.boxes.iter().find(|b| b.id == box_id) else {
        return err_resp(IpcErrorCode::NotFound, "box not found");
    };
    let tabs = dbox
        .tabs
        .iter()
        .map(|t| TabDetailsInfo {
            id: t.id,
            name: t.name.clone(),
            source: t.source.clone(),
            sort: t.sort,
            view: t.view,
            item_count: t.item_ids.len(),
        })
        .collect();
    IpcResponse::BoxDetails(BoxDetailsInfo {
        id: dbox.id,
        title: dbox.title.clone(),
        active_tab: dbox.active_tab,
        title_visibility: dbox.title_visibility,
        opacity: dbox.opacity,
        away_opacity: dbox.away_opacity,
        color_rgb: dbox.color_rgb,
        title_font_family: dbox.title_font_family.clone(),
        title_font_size_dip: dbox.title_font_size_dip,
        auto_rollup: dbox.auto_rollup,
        placement: state.default_layouts.get(&box_id).cloned(),
        tabs,
    })
}

pub(crate) fn handle_update_box_settings(
    ctx: &mut HostRuntimeContext,
    box_id: BoxId,
    title: &str,
    frozen: bool,
    appearance: BoxAppearance,
    now_mono: Duration,
) -> IpcResponse {
    if let Err(e) = ctx.doc.rename_box(box_id, title) {
        return map_core_err(e);
    }
    if let Err(e) = ctx.doc.set_box_frozen(None, box_id, frozen) {
        return map_core_err(e);
    }
    if appearance.auto_rollup {
        let _ = ctx.doc.set_box_rolled_up(None, box_id, false);
    }
    if let Err(e) = ctx.doc.update_box_appearance(box_id, appearance) {
        return map_core_err(e);
    }
    mark_doc_updated(ctx, now_mono);
    IpcResponse::Ack
}

pub(crate) fn handle_update_tab_settings(
    ctx: &mut HostRuntimeContext,
    tab_id: TabId,
    sort: TabSort,
    view: ViewMode,
    source: TabSource,
    now_mono: Duration,
) -> IpcResponse {
    if let Err(e) = ctx.doc.set_tab_view(tab_id, view) {
        return map_core_err(e);
    }
    if let Err(e) = ctx.doc.set_tab_source(tab_id, source) {
        return map_core_err(e);
    }
    if let Err(e) = ctx.doc.set_tab_sort(tab_id, sort) {
        return map_core_err(e);
    }
    ctx.rescan_requested = true;
    mark_doc_updated(ctx, now_mono);
    IpcResponse::Ack
}

pub(crate) fn handle_add_tab(
    ctx: &mut HostRuntimeContext,
    box_id: BoxId,
    name: &str,
    source: TabSource,
    now_mono: Duration,
) -> IpcResponse {
    match ctx.doc.add_tab(box_id, name, source) {
        Ok(tab_id) => {
            ctx.rescan_requested = true;
            mark_doc_updated(ctx, now_mono);
            IpcResponse::TabCreated { tab_id }
        }
        Err(e) => map_core_err(e),
    }
}

pub(crate) fn handle_remove_tab(
    ctx: &mut HostRuntimeContext,
    box_id: BoxId,
    tab_id: TabId,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> IpcResponse {
    match ctx.doc.remove_tab(box_id, tab_id, now_epoch_secs) {
        Ok(()) => {
            mark_doc_updated(ctx, now_mono);
            IpcResponse::Ack
        }
        Err(e) => map_core_err(e),
    }
}

pub(crate) fn handle_set_active_tab(
    ctx: &mut HostRuntimeContext, box_id: BoxId, tab_id: TabId, now_mono: Duration,
) -> IpcResponse {
    match ctx.doc.set_active_tab(box_id, tab_id) {
        Ok(()) => { mark_doc_updated(ctx, now_mono); IpcResponse::Ack }
        Err(e) => map_core_err(e),
    }
}

pub(crate) fn handle_rename_tab(
    ctx: &mut HostRuntimeContext, box_id: BoxId, tab_id: TabId, name: &str, now_mono: Duration,
) -> IpcResponse {
    let owns = ctx.doc.state().boxes.iter().any(|b| b.id == box_id && b.tabs.iter().any(|t| t.id == tab_id));
    if !owns {
        return err_resp(IpcErrorCode::NotFound, "tab not found in box");
    }
    match ctx.doc.rename_tab(tab_id, name) {
        Ok(()) => { mark_doc_updated(ctx, now_mono); IpcResponse::Ack }
        Err(e) => map_core_err(e),
    }
}

pub(crate) fn handle_apply_first_run_preset(
    ctx: &mut HostRuntimeContext,
    auto_organize: bool,
    theme_mode: ThemeMode,
    locale: &str,
    now_mono: Duration,
) -> IpcResponse {
    let mut next_cfg = ctx.config.clone();
    next_cfg.general.locale = locale.to_owned();
    next_cfg.general.first_run_completed = true;
    next_cfg.appearance.theme_mode = theme_mode;
    let will_populate = ctx.doc.state().boxes.is_empty();
    if will_populate {
        // Enable clean desktop deduplication by default once replacement Boxes + rendered
        // UnboxedDesktopOverlay are verified healthy (automatically falls back on render failure).
        next_cfg.general.hide_desktop_icons = true;
        next_cfg.general.unboxed_icons_stay_visible = true;
    }
    if will_populate && auto_organize {
        let inbox_title = if locale.eq_ignore_ascii_case("ar") {
            "الوارد"
        } else {
            "Inbox"
        };
        next_cfg.boxes.inbox_box_name = inbox_title.to_owned();
    }
    if let Err(e) = next_cfg.validate() {
        return err_resp(IpcErrorCode::Validation, &e.to_string());
    }
    let locale_changed = next_cfg.general.locale != ctx.config.general.locale;
    ctx.config = next_cfg;
    if let Err(e) = persist_config_atomic(&ctx.config, &ctx.paths.config_toml) {
        return err_resp(IpcErrorCode::Internal, &e);
    }
    if will_populate {
        let app = ctx.config.appearance.default_box_appearance();
        populate_first_run_boxes(&mut ctx.doc, auto_organize, locale, app);
        ctx.rescan_requested = true;
        mark_doc_updated(ctx, now_mono);
    }
    ctx.layout_dirty = true;
    ctx.pending_events
        .push(IpcEvent::ConfigReloaded { locale_changed });
    IpcResponse::Ack
}

fn placement_rect(x: f32, y: f32, width: f32, height: f32) -> BoxPlacement {
    BoxPlacement {
        rect_dip: RectDip::new(x, y, width, height),
        ..BoxPlacement::default()
    }
}

fn populate_first_run_boxes(
    doc: &mut DesktopDocument,
    auto_organize: bool,
    locale: &str,
    app: BoxAppearance,
) {
    let is_ar = locale.eq_ignore_ascii_case("ar");
    let main_tab = if is_ar { "الرئيسية" } else { "Main" };
    if auto_organize {
        let media_title = if is_ar { "الوسائط" } else { "Media" };
        let pic_tab = if is_ar { "الصور" } else { "Pictures" };
        let vid_tab = if is_ar { "الفيديو" } else { "Videos" };
        let inbox_title = if is_ar { "الوارد" } else { "Inbox" };
        if let Ok((media_id, pic_id)) = doc.create_box_with_appearance(
            media_title,
            pic_tab,
            placement_rect(32.0, 32.0, 340.0, 260.0),
            app.clone(),
        ) {
            let _ = doc.set_tab_source(
                pic_id,
                TabSource::RuleBased {
                    rules: vec![RuleExpr::Category(ItemCategory::Image)],
                    match_all: true,
                },
            );
            let _ = doc.add_tab(
                media_id,
                vid_tab,
                TabSource::RuleBased {
                    rules: vec![RuleExpr::Category(ItemCategory::Video)],
                    match_all: true,
                },
            );
        }
        let _ = doc.create_box_with_appearance(
            inbox_title,
            main_tab,
            placement_rect(396.0, 32.0, 320.0, 260.0),
            app,
        );
    } else {
        let title = if is_ar {
            "صندوق جديد"
        } else {
            "New Box"
        };
        let _ = doc.create_box_with_appearance(
            title,
            main_tab,
            placement_rect(32.0, 32.0, 320.0, 240.0),
            app,
        );
    }
}

fn mark_doc_updated(ctx: &mut HostRuntimeContext, now_mono: Duration) {
    ctx.persistence.mark_dirty(now_mono);
    ctx.layout_dirty = true;
    ctx.pending_events.push(IpcEvent::WorkspaceChanged);
}

fn map_core_err(err: CoreError) -> IpcResponse {
    match err {
        CoreError::NotFound(msg) => err_resp(IpcErrorCode::NotFound, &msg),
        CoreError::BoxFrozen(_) => err_resp(IpcErrorCode::BoxFrozen, &err.to_string()),
        other => err_resp(IpcErrorCode::Validation, &other.to_string()),
    }
}
