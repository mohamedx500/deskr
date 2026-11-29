//! `<= 3`-step First-Run Wizard view (`prompt.md` §6, `en`/`ar` RTL mirrored).

use deskr_core::ThemeMode;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::Rect;

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};

/// Renders the 3-step onboarding flow (`Step 1` layout -> `Step 2` language/theme -> `Step 3` ready).
pub(crate) fn build_wizard_scene(
    state: &CenterState,
    cat: &LocaleCatalog,
    w: f32,
    h: f32,
    ctx: &mut UiCtx<'_>,
) {
    let left = 48.0;
    let body_w = (w - 96.0).max(400.0);
    ctx.push_text(
        Rect::new(left, 32.0, body_w, 32.0),
        &cat.wizard.title,
        20.0,
        true,
        ctx.tokens.text_primary,
    );
    let step_label = format!("{} / 3", state.wizard.step);
    ctx.push_text(
        Rect::new(left, 68.0, 120.0, 22.0),
        &step_label,
        12.0,
        false,
        ctx.tokens.text_secondary,
    );

    match state.wizard.step {
        1 => draw_step_1(state, cat, left, body_w, ctx),
        2 => draw_step_2(state, cat, left, body_w, ctx),
        _ => draw_step_3(state, cat, left, body_w, ctx),
    }

    let foot_h = ctx.row_h(36.0);
    let foot_y = (h - foot_h - 32.0).max(320.0);
    if state.wizard.step > 1 {
        ctx.push_button(
            Rect::new(left, foot_y, 120.0, foot_h),
            &cat.wizard.back,
            false,
            CenterAction::WizardBack,
        );
    }
    if state.wizard.step < 3 {
        ctx.push_button(
            Rect::new(w - 180.0, foot_y, 132.0, foot_h),
            &cat.wizard.next,
            true,
            CenterAction::WizardNext,
        );
    } else {
        ctx.push_button(
            Rect::new(w - 180.0, foot_y, 132.0, foot_h),
            &cat.wizard.finish,
            true,
            CenterAction::WizardFinish,
        );
    }
}

fn draw_step_1(
    state: &CenterState,
    cat: &LocaleCatalog,
    left: f32,
    body_w: f32,
    ctx: &mut UiCtx<'_>,
) {
    ctx.push_text(
        Rect::new(left, 108.0, body_w, 28.0),
        &cat.wizard.step_1_title,
        16.0,
        true,
        ctx.tokens.text_primary,
    );
    ctx.push_text(
        Rect::new(left, 138.0, body_w, 22.0),
        &cat.wizard.step_1_subtitle,
        12.5,
        false,
        ctx.tokens.text_secondary,
    );
    ctx.push_button(
        Rect::new(left, 180.0, body_w, 44.0),
        &cat.wizard.preset_auto,
        state.wizard.auto_organize,
        CenterAction::WizardSelectPreset(true),
    );
    ctx.push_text(
        Rect::new(left + 12.0, 230.0, body_w - 24.0, 22.0),
        &cat.wizard.preset_auto_desc,
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    ctx.push_button(
        Rect::new(left, 268.0, body_w, 44.0),
        &cat.wizard.preset_empty,
        !state.wizard.auto_organize,
        CenterAction::WizardSelectPreset(false),
    );
    ctx.push_text(
        Rect::new(left + 12.0, 318.0, body_w - 24.0, 22.0),
        &cat.wizard.preset_empty_desc,
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
}

fn draw_step_2(
    state: &CenterState,
    cat: &LocaleCatalog,
    left: f32,
    body_w: f32,
    ctx: &mut UiCtx<'_>,
) {
    ctx.push_text(
        Rect::new(left, 108.0, body_w, 28.0),
        &cat.wizard.step_2_title,
        16.0,
        true,
        ctx.tokens.text_primary,
    );
    ctx.push_text(
        Rect::new(left, 138.0, body_w, 22.0),
        &cat.wizard.step_2_subtitle,
        12.5,
        false,
        ctx.tokens.text_secondary,
    );
    let btn_h = ctx.row_h(44.0);
    let mut lang_row = FlowRow::new(left, 182.0, left + body_w, ctx.row_h(38.0), 16.0, 8.0);
    let _ = btn_h;
    ctx.push_button(
        lang_row.next_rect(160.0),
        &cat.wizard.locale_en,
        state.wizard.locale == "en",
        CenterAction::WizardSelectLocale("en".into()),
    );
    ctx.push_button(
        lang_row.next_rect(180.0),
        &cat.wizard.locale_ar,
        state.wizard.locale == "ar",
        CenterAction::WizardSelectLocale("ar".into()),
    );

    let themes = [
        (ThemeMode::System, &cat.center.theme_system),
        (ThemeMode::Light, &cat.center.theme_light),
        (ThemeMode::Dark, &cat.center.theme_dark),
        (ThemeMode::HighContrast, &cat.center.theme_hc),
    ];
    let mut theme_row = FlowRow::new(
        left,
        lang_row.finish_y(24.0),
        left + body_w,
        ctx.row_h(38.0),
        10.0,
        8.0,
    );
    for (mode, label) in themes {
        ctx.push_button(
            theme_row.next_rect(126.0),
            label,
            state.wizard.theme_mode == mode,
            CenterAction::WizardSelectTheme(mode),
        );
    }
}

fn draw_step_3(
    state: &CenterState,
    cat: &LocaleCatalog,
    left: f32,
    body_w: f32,
    ctx: &mut UiCtx<'_>,
) {
    ctx.push_text(
        Rect::new(left, 108.0, body_w, 28.0),
        &cat.wizard.step_3_title,
        16.0,
        true,
        ctx.tokens.text_primary,
    );
    ctx.push_text(
        Rect::new(left, 138.0, body_w, 22.0),
        &cat.wizard.step_3_subtitle,
        12.5,
        false,
        ctx.tokens.text_secondary,
    );
    let summary = if state.wizard.auto_organize {
        &cat.wizard.summary_auto
    } else {
        &cat.wizard.summary_empty
    };
    ctx.push_text(
        Rect::new(left, 184.0, body_w, 24.0),
        summary,
        13.0,
        false,
        ctx.tokens.text_primary,
    );
    let lang = if state.wizard.locale == "ar" {
        &cat.wizard.locale_ar
    } else {
        &cat.wizard.locale_en
    };
    ctx.push_text(
        Rect::new(left, 218.0, body_w, 24.0),
        lang,
        13.0,
        false,
        ctx.tokens.text_secondary,
    );
}
