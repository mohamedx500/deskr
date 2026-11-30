//! Shared single-process scene builder for the 4 v1.0 core widgets (`M3`, `prompt.md` §5.3).

use deskr_core::{LocalWallTime, WidgetInstance, WidgetKind};

use crate::LayoutDirection;
use crate::geometry::{Rect, mirror_rect};
use crate::scene::{DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};
use crate::tokens_contrast::rendered_contrast;
use crate::widget_scene_cards::{draw_calendar_body, draw_notes_body, draw_pomodoro_body};
use crate::widget_scene_clock::draw_clock_body;

/// Interactive hit action inside a rendered desktop widget surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetHitAction {
    /// Drag the widget header to reposition (only emitted when `!pinned`).
    DragHeader,
    /// Toggle `pinned` state on this widget.
    TogglePin,
    /// Start or pause the Pomodoro timer.
    PomodoroToggleRun,
    /// Reset the Pomodoro timer to full phase duration.
    PomodoroReset,
    /// Skip to the next Pomodoro phase (`Focus <-> ShortBreak`).
    PomodoroSkip,
    /// Open `.ics` picker to import calendar agenda events.
    ImportIcs,
    /// Focus inline text input on a Notes widget.
    FocusNotes,
}

/// Physical-layout DIP bounds and action for a widget click/drag target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetHitRegion {
    /// Already RTL-mirrored bounds in surface DIPs.
    pub rect: Rect,
    /// Semantic widget action.
    pub action: WidgetHitAction,
}

/// Localized strings supplied to [`build_widget_scene`].
#[derive(Debug, Clone)]
pub struct WidgetLabels<'a> {
    /// Title for Clock widget.
    pub clock_title: &'a str,
    /// Title for Date/Calendar widget.
    pub calendar_title: &'a str,
    /// Title for Notes widget.
    pub notes_title: &'a str,
    /// Title for Pomodoro widget.
    pub pomodoro_title: &'a str,
    /// Short badge label when pinned.
    pub pinned_label: &'a str,
    /// Short badge label when unpinned.
    pub unpinned_label: &'a str,
    /// Button label to import `.ics`.
    pub import_ics: &'a str,
    /// Placeholder when no `.ics` events are scheduled.
    pub empty_agenda: &'a str,
    /// Focus phase label.
    pub pomo_focus: &'a str,
    /// Break phase label.
    pub pomo_break: &'a str,
    /// Start button label.
    pub pomo_start: &'a str,
    /// Pause button label.
    pub pomo_pause: &'a str,
    /// Reset button label.
    pub pomo_reset: &'a str,
    /// Skip button label.
    pub pomo_skip: &'a str,
}

impl Default for WidgetLabels<'static> {
    fn default() -> Self {
        Self {
            clock_title: "Clock",
            calendar_title: "Calendar",
            notes_title: "Notes",
            pomodoro_title: "Pomodoro",
            pinned_label: "Pinned",
            unpinned_label: "Pin",
            import_ics: "Import .ics",
            empty_agenda: "No upcoming events",
            pomo_focus: "Focus",
            pomo_break: "Break",
            pomo_start: "Start",
            pomo_pause: "Pause",
            pomo_reset: "Reset",
            pomo_skip: "Skip",
        }
    }
}

/// Complete state snapshot needed to render one widget surface into a [`FrameScene`].
#[derive(Debug, Clone)]
pub struct WidgetSceneInput<'a> {
    /// Configured widget instance.
    pub instance: &'a WidgetInstance,
    /// Surface width in DIPs.
    pub width_dip: f32,
    /// Surface height in DIPs.
    pub height_dip: f32,
    /// Layout flow direction (`Ltr` or `Rtl`).
    pub dir: LayoutDirection,
    /// Active BCP-47 locale tag (`"en"` or `"ar"`).
    pub locale: &'a str,
    /// Current local wall-clock time.
    pub local_time: LocalWallTime,
    /// Current UTC Unix timestamp in seconds.
    pub unix_secs: u64,
    /// Whether Pomodoro countdown is actively ticking.
    pub pomodoro_running: bool,
    /// Whether Notes inline keyboard input is focused.
    pub notes_focused: bool,
    /// Localized UI strings.
    pub labels: &'a WidgetLabels<'a>,
}

pub(crate) struct WidgetDrawCtx<'a> {
    pub(crate) w: f32,
    pub(crate) dir: LayoutDirection,
    pub(crate) locale: &'a str,
    pub(crate) tokens: &'a DesignTokens,
    pub(crate) bg: Color,
    pub(crate) scene: &'a mut FrameScene,
    pub(crate) hits: &'a mut Vec<WidgetHitRegion>,
}

impl WidgetDrawCtx<'_> {
    pub(crate) fn safe_accent(&self) -> Color {
        let opaque_bg = Color::rgb(self.bg.r, self.bg.g, self.bg.b);
        if rendered_contrast(self.tokens.accent, opaque_bg) >= 4.5 {
            self.tokens.accent
        } else {
            self.tokens.text_primary
        }
    }

    pub(crate) fn push_text(
        &mut self,
        logical: Rect,
        text: &str,
        size: f32,
        bold: bool,
        color: Color,
        align: TextAlign,
    ) {
        let fs = (size * self.tokens.text_scale.clamp(0.85, 1.35)).round();
        let sized = Rect::new(
            logical.x,
            logical.y,
            logical.width.max(8.0),
            logical.height.max(fs + 4.0),
        );
        let bounds = mirror_rect(self.w, sized, self.dir);
        self.scene.push(DrawOp::DrawText {
            request: TextRequest {
                text: text.to_owned(),
                bounds,
                style: TextStyle {
                    font_family: self.tokens.font_family.clone(),
                    font_size: fs,
                    weight: if bold {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Regular
                    },
                    color,
                    align,
                    direction: TextDirection::from_layout(self.dir),
                    locale: self.locale.to_owned(),
                },
                single_line: true,
            },
        });
    }

    pub(crate) fn push_pill_btn(
        &mut self,
        logical: Rect,
        label: &str,
        active: bool,
        action: WidgetHitAction,
    ) {
        let rect = mirror_rect(self.w, logical, self.dir);
        let fill = if active {
            self.tokens.selected_bg
        } else {
            self.tokens.card_bg
        };
        let border = if active {
            self.tokens.accent
        } else {
            self.tokens.border_subtle
        };
        self.scene.push(DrawOp::FillRoundedRect {
            rect,
            radius: self.tokens.radii.sm,
            color: fill,
        });
        self.scene.push(DrawOp::StrokeRoundedRect {
            rect,
            radius: self.tokens.radii.sm,
            stroke_width: 1.0,
            color: border,
        });
        self.push_text(
            Rect::new(
                logical.x + 6.0,
                logical.y + 4.0,
                (logical.width - 12.0).max(8.0),
                logical.height - 8.0,
            ),
            label,
            11.5,
            active,
            self.tokens.text_primary,
            TextAlign::Center,
        );
        self.hits.push(WidgetHitRegion { rect, action });
    }
}

/// Builds a [`FrameScene`] and hit regions for any of the 4 core widgets at `origin = (0, 0)`.
pub fn build_widget_scene(
    input: &WidgetSceneInput<'_>,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) -> Vec<WidgetHitRegion> {
    let w = input.width_dip.max(140.0);
    let h = input.height_dip.max(96.0);
    scene.clear_preserving_capacity(w, h, input.dir);
    let mut hits = Vec::with_capacity(6);
    render_widget_into_rect(input, Rect::new(0.0, 0.0, w, h), tokens, scene, &mut hits);
    hits
}

fn push_widget_card_chrome(
    card_rect: Rect,
    w: f32,
    h: f32,
    opacity: f32,
    notes_focused: bool,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) -> Color {
    let mut bg = tokens.surface_bg;
    bg.a = if tokens.high_contrast {
        255
    } else {
        (opacity.clamp(0.15, 1.0) * 255.0).round() as u8
    };
    scene.push(DrawOp::PushTransform {
        offset: crate::geometry::Point::new(card_rect.x, card_rect.y),
        scale: 1.0,
    });
    scene.push(DrawOp::PushClip {
        rect: Rect::new(0.0, 0.0, w, h),
    });
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, w, h),
        radius: tokens.radii.lg,
        color: bg,
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: Rect::new(0.5, 0.5, w - 1.0, h - 1.0),
        radius: tokens.radii.lg,
        stroke_width: if notes_focused { 1.5 } else { 1.0 },
        color: if notes_focused {
            tokens.accent
        } else {
            tokens.border_subtle
        },
    });
    bg
}

/// Renders a widget card inside an arbitrary sub-rectangle (reused by Control Center live previews).
pub fn render_widget_into_rect(
    input: &WidgetSceneInput<'_>,
    card_rect: Rect,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
    hits: &mut Vec<WidgetHitRegion>,
) {
    let w = card_rect.width.max(140.0);
    let h = card_rect.height.max(96.0);
    let bg = push_widget_card_chrome(
        card_rect,
        w,
        h,
        input.instance.opacity,
        input.notes_focused,
        tokens,
        scene,
    );

    let mut local_hits = Vec::new();
    {
        let mut ctx = WidgetDrawCtx {
            w,
            dir: input.dir,
            locale: input.locale,
            tokens,
            bg,
            scene,
            hits: &mut local_hits,
        };
        draw_widget_header(input, &mut ctx);
        match input.instance.kind {
            WidgetKind::Clock => draw_clock_body(input, h, &mut ctx),
            WidgetKind::DateCalendar => draw_calendar_body(input, h, &mut ctx),
            WidgetKind::Notes => draw_notes_body(input, h, &mut ctx),
            WidgetKind::Pomodoro => draw_pomodoro_body(input, h, &mut ctx),
        }
    }
    scene.push(DrawOp::PopClip);
    scene.push(DrawOp::PopTransform);

    for mut hit in local_hits {
        hit.rect.x += card_rect.x;
        hit.rect.y += card_rect.y;
        hits.push(hit);
    }
}

fn draw_widget_header(input: &WidgetSceneInput<'_>, ctx: &mut WidgetDrawCtx<'_>) {
    let title = match input.instance.kind {
        WidgetKind::Clock => input.labels.clock_title,
        WidgetKind::DateCalendar => &input.instance.notes.title[..0],
        WidgetKind::Notes => &input.instance.notes.title,
        WidgetKind::Pomodoro => input.labels.pomodoro_title,
    };
    let resolved_title = if input.instance.kind == WidgetKind::DateCalendar {
        input.labels.calendar_title
    } else {
        title
    };
    ctx.push_text(
        Rect::new(12.0, 8.0, (ctx.w - 84.0).max(48.0), 20.0),
        resolved_title,
        12.0,
        true,
        ctx.tokens.text_secondary,
        TextAlign::Leading,
    );
    let pin_lbl = if input.instance.pinned {
        input.labels.pinned_label
    } else {
        input.labels.unpinned_label
    };
    ctx.push_pill_btn(
        Rect::new(ctx.w - 68.0, 6.0, 56.0, 24.0),
        pin_lbl,
        input.instance.pinned,
        WidgetHitAction::TogglePin,
    );
    if !input.instance.pinned {
        let drag = mirror_rect(
            ctx.w,
            Rect::new(0.0, 0.0, (ctx.w - 72.0).max(40.0), 32.0),
            ctx.dir,
        );
        ctx.hits.push(WidgetHitRegion {
            rect: drag,
            action: WidgetHitAction::DragHeader,
        });
    }
}
