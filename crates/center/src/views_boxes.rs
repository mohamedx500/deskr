//! `Boxes` management view inside Control Center (boxes, tabs, sort/view, snapshots).

use deskr_core::{BoxViewKind, SortMode, TabSource, TitleVisibility};
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::Rect;

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::draw_section_frame;

pub(crate) fn build_boxes_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = draw_boxes_header_and_selector(state, cat, body, ctx);
    if let Some(ref details) = state.selected_box {
        let start_y = y;
        let inner = Rect::new(
            body.x + 12.0,
            y + 10.0,
            (body.width - 24.0).max(160.0),
            body.height,
        );
        y = draw_selected_box_controls(state, details, cat, inner, inner.y, ctx);
        draw_section_frame(
            ctx,
            Rect::new(body.x, start_y, body.width, y - start_y + 4.0),
        );
        y += 14.0;
    }
    draw_snapshots_section(state, cat, body, y, ctx);
}

fn draw_boxes_header_and_selector(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut y = body.y;
    let hdr_h = ctx.row_h(34.0);
    ctx.push_text(
        Rect::new(body.x, y, body.width - 150.0, ctx.line_h(28.0)),
        &cat.center.boxes_heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    ctx.push_button(
        Rect::new(body.x + body.width - 140.0, y, 140.0, hdr_h),
        &cat.center.create_box_btn,
        false,
        CenterAction::CreateBox,
    );
    y += hdr_h + 6.0;
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(20.0)),
        &cat.center.box_empty_note,
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    y += ctx.line_h(24.0);
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, ctx.line_h(22.0)), banner);
        y += ctx.line_h(26.0);
    }
    let selected_id = state.selected_box.as_ref().map(|b| b.id);
    if !state.boxes.is_empty() {
        let mut box_row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(32.0), 8.0, 8.0);
        for b in &state.boxes {
            ctx.push_button(
                box_row.next_rect(112.0),
                &b.title,
                selected_id == Some(b.id),
                CenterAction::SelectBox(b.id),
            );
        }
        box_row.finish_y(12.0)
    } else {
        y + ctx.row_h(32.0) + 12.0
    }
}

fn draw_selected_box_controls(
    state: &CenterState,
    details: &deskr_ipc::BoxDetailsInfo,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let frozen = details.placement.as_ref().is_some_and(|p| p.frozen);
    let vis_label = match details.title_visibility {
        TitleVisibility::Always => &cat.center.title_always,
        TitleVisibility::Mouseover => &cat.center.title_mouseover,
        TitleVisibility::Never => &cat.center.title_never,
        TitleVisibility::InTabMode => &cat.center.title_tab,
    };
    let mut row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(34.0), 10.0, 8.0);
    ctx.push_button(
        row.next_rect(160.0),
        &cat.center.freeze_box,
        frozen,
        CenterAction::ToggleBoxFrozen,
    );
    ctx.push_button(
        row.next_rect(220.0),
        &format!("{}: {}", cat.center.title_visibility, vis_label),
        false,
        CenterAction::CycleTitleVisibility,
    );
    let y = row.finish_y(8.0);
    let y =
        crate::views_boxes_appearance::draw_box_appearance_rows(state, details, cat, body, y, ctx);
    draw_selected_tab_controls(details, cat, body, y, ctx)
}

fn draw_selected_tab_controls(
    details: &deskr_ipc::BoxDetailsInfo,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(body.x, y, 172.0, 24.0),
        &cat.center.tabs_heading,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    let max_right = body.x + body.width;
    let mut hdr_row = FlowRow::new(
        body.x + 180.0,
        y - 4.0,
        max_right,
        ctx.row_h(30.0),
        8.0,
        8.0,
    );
    ctx.push_button(
        hdr_row.next_rect(110.0),
        &cat.center.add_tab,
        false,
        CenterAction::AddTab,
    );
    if details.tabs.len() > 1 {
        ctx.push_button(
            hdr_row.next_rect(110.0),
            &cat.center.remove_tab,
            false,
            CenterAction::RemoveTab,
        );
    }
    let mut y = hdr_row.finish_y(10.0);

    if !details.tabs.is_empty() {
        let mut tab_row = FlowRow::new(body.x, y, max_right, ctx.row_h(30.0), 8.0, 8.0);
        for t in &details.tabs {
            ctx.push_button(
                tab_row.next_rect(108.0),
                &t.name,
                t.id == details.active_tab,
                CenterAction::SelectTab(t.id),
            );
        }
        y = tab_row.finish_y(10.0);
    } else {
        y += ctx.row_h(30.0) + 10.0;
    }

    if let Some(tab) = details.tabs.iter().find(|t| t.id == details.active_tab) {
        y = draw_active_tab_options(tab, cat, body, y, ctx);
    }
    y
}

fn draw_active_tab_options(
    tab: &deskr_ipc::TabDetailsInfo,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let sort_name = sort_label(tab.sort.mode, cat);
    let view_name = match tab.view.kind {
        BoxViewKind::Grid => &cat.box_menu.view_grid,
        BoxViewKind::List => &cat.box_menu.view_list,
    };
    let mut row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(34.0), 12.0, 8.0);
    ctx.push_button(
        row.next_rect(220.0),
        &format!("{}: {}", cat.center.sort_mode, sort_name),
        false,
        CenterAction::CycleSortMode,
    );
    ctx.push_button(
        row.next_rect(210.0),
        &format!(
            "{}: {} ({} px)",
            cat.center.view_mode,
            view_name,
            tab.view.icon_size.dip()
        ),
        false,
        CenterAction::CycleViewMode,
    );
    let y = row.finish_y(6.0);
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &format!("{}: {}", cat.box_menu.rules, source_summary(&tab.source)),
        12.5,
        false,
        ctx.tokens.text_secondary,
    );
    y + ctx.line_h(30.0)
}

fn source_summary(source: &TabSource) -> String {
    match source {
        TabSource::Manual => "Manual".to_owned(),
        TabSource::FolderPortal { root_path, .. } => format!("Folder portal ({root_path})"),
        TabSource::RuleBased { rules, .. } => format!("{} rule(s)", rules.len()),
    }
}

fn draw_snapshots_section(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) {
    ctx.push_text(
        Rect::new(body.x, y, 172.0, 24.0),
        &cat.center.snapshots_heading,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    let max_right = body.x + body.width;
    let mut hdr_row = FlowRow::new(
        body.x + 180.0,
        y - 4.0,
        max_right,
        ctx.row_h(30.0),
        8.0,
        8.0,
    );
    ctx.push_button(
        hdr_row.next_rect(150.0),
        &cat.center.create_snapshot,
        false,
        CenterAction::CreateSnapshot,
    );
    let y = hdr_row.finish_y(12.0);
    let mut snap_row = FlowRow::new(body.x, y, max_right, ctx.row_h(30.0), 8.0, 8.0);
    for snap in state.snapshots.iter().take(3) {
        ctx.push_button(
            snap_row.next_rect(148.0),
            &format!("{} #{}", cat.center.restore_snapshot, snap.id.0),
            false,
            CenterAction::RestoreSnapshot(snap.id),
        );
    }
}

fn sort_label(mode: SortMode, cat: &LocaleCatalog) -> &str {
    match mode {
        SortMode::None => &cat.box_menu.sort_none,
        SortMode::Name => &cat.box_menu.sort_name,
        SortMode::Size => &cat.box_menu.sort_size,
        SortMode::ItemType => &cat.box_menu.sort_type,
        SortMode::DateCreated => &cat.box_menu.sort_date_created,
        SortMode::DateModified => &cat.box_menu.sort_date_modified,
        SortMode::DateAdded => &cat.box_menu.sort_date_added,
        SortMode::UsageFrequency => &cat.box_menu.sort_usage,
        SortMode::ReverseOrder => &cat.box_menu.sort_reverse,
    }
}
