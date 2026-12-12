//! First-run onboarding wizard preset handler for `--host`.

use std::time::Duration;

use deskr_core::{
    BoxAppearance, BoxPlacement, DesktopDocument, ItemCategory, RectDip, RuleExpr, TabSource,
    ThemeMode,
};
use deskr_ipc::{IpcErrorCode, IpcEvent, IpcResponse};

use crate::autostart_sync::persist_config_atomic;
use crate::ipc_center_handlers::mark_doc_updated;
use crate::ipc_dispatch::{HostRuntimeContext, err_resp};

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
