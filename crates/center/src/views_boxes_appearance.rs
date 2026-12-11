//! Per-box opacity, color swatch, and title font controls for Control Center.

use deskr_features::i18n::LocaleCatalog;
use deskr_ipc::BoxDetailsInfo;
use deskr_ui_kit::{Color, DrawOp, Point, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};

const BOX_COLOR_SWATCHES: [(u32, &str); 4] = [
    (0x1E293B, "Slate"),
    (0x0F3D5E, "Ocean"),
    (0x2B2F3A, "Graphite"),
    (0xF1F5F9, "Frost"),
];

pub(crate) fn draw_box_appearance_rows(
    state: &CenterState,
    details: &BoxDetailsInfo,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let next_y = draw_opacity_and_font_rows(state, details, cat, body, y, ctx);
    draw_color_swatch_row(details, cat, body, next_y, ctx)
}

fn draw_opacity_and_font_rows(
    state: &CenterState,
    details: &BoxDetailsInfo,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let max_right = body.x + body.width;
    let mut op_row = FlowRow::new(body.x, y, max_right, ctx.row_h(32.0), 10.0, 8.0);
    ctx.push_button(
        op_row.next_rect(165.0),
        &format!("{}: {:.0}%", cat.center.opacity, details.opacity * 100.0),
        false,
        CenterAction::CycleBoxOpacity,
    );
    ctx.push_button(
        op_row.next_rect(195.0),
        &format!(
            "{}: {:.0}%",
            cat.center.away_opacity,
            details.away_opacity * 100.0
        ),
        false,
        CenterAction::CycleAwayOpacity,
    );
    let font_y = op_row.finish_y(8.0);

    let font_label = details
        .title_font_family
        .as_deref()
        .unwrap_or(&cat.center.box_color_default);
    let font_size = details
        .title_font_size_dip
        .unwrap_or(state.config.appearance.title_font_size_dip);
    let mut font_row = FlowRow::new(body.x, font_y, max_right, ctx.row_h(32.0), 8.0, 8.0);
    ctx.push_button(
        font_row.next_rect(210.0),
        &format!("{}: {}", cat.center.title_font, font_label),
        details.title_font_family.is_some(),
        CenterAction::CycleTitleFontFamily,
    );
    ctx.push_button(
        font_row.next_rect(140.0),
        &format!("{}: {:.0}", cat.center.title_font_size, font_size),
        false,
        CenterAction::StepTitleFontSize(2),
    );
    ctx.push_button(
        font_row.next_rect(36.0),
        "-",
        false,
        CenterAction::StepTitleFontSize(-2),
    );
    font_row.finish_y(8.0)
}

fn draw_color_swatch_row(
    details: &BoxDetailsInfo,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(body.x, y + 4.0, 96.0, 24.0),
        &cat.center.box_color,
        12.5,
        false,
        ctx.tokens.text_secondary,
    );
    let mut row = FlowRow::new(
        body.x + 104.0,
        y,
        body.x + body.width,
        ctx.row_h(30.0),
        6.0,
        8.0,
    );
    ctx.push_button(
        row.next_rect(118.0),
        &cat.center.box_color_default,
        details.color_rgb.is_none(),
        CenterAction::SetBoxColor(None),
    );
    for (rgb, name) in BOX_COLOR_SWATCHES {
        let btn_logical = row.next_rect(84.0);
        ctx.push_button(
            btn_logical,
            name,
            details.color_rgb == Some(rgb),
            CenterAction::SetBoxColor(Some(rgb)),
        );
        let dot = mirror_rect(
            ctx.container_w,
            Rect::new(
                btn_logical.x + 8.0,
                btn_logical.y + btn_logical.height * 0.5 - 4.0,
                8.0,
                8.0,
            ),
            ctx.dir,
        );
        ctx.scene.push(DrawOp::StrokeCircle {
            center: Point::new(dot.x + 4.0, dot.y + 4.0),
            radius: 3.5,
            stroke_width: 2.2,
            color: Color::from_rgb_u32(rgb, 255),
        });
    }
    row.finish_y(10.0)
}

#[cfg(test)]
mod tests {
    use deskr_core::{BoxId, TabId, TitleVisibility};
    use deskr_ipc::{BoxDetailsInfo, IpcRequest, IpcResponse};
    use deskr_platform::OsVisualPreferences;
    use deskr_ui_kit::{FrameScene, NativeSurfaceHandle, NoopRenderer, RendererBackend};

    use crate::CenterError;
    use crate::actions::apply_center_action;
    use crate::bridge::{CenterEvent, CenterPlatformBridge};
    use crate::scene::build_center_scene;
    use crate::state::{CenterAction, CenterNavTab, CenterState};

    struct CaptureBridge {
        renderer: NoopRenderer,
        sent: Vec<IpcRequest>,
    }

    impl CenterPlatformBridge for CaptureBridge {
        fn create_window(
            &mut self,
            _: &str,
            w: i32,
            h: i32,
        ) -> Result<(NativeSurfaceHandle, u32, u32, u32), CenterError> {
            Ok((NativeSurfaceHandle(1), w as u32, h as u32, 96))
        }
        fn renderer_mut(&mut self) -> &mut dyn RendererBackend {
            &mut self.renderer
        }
        fn drain_events(&mut self) -> Vec<CenterEvent> {
            Vec::new()
        }
        fn wait_for_messages(&mut self, _: u32) {}
        fn read_visual_prefs(&self) -> OsVisualPreferences {
            OsVisualPreferences::default()
        }
        fn os_build(&self) -> &str {
            "Win11"
        }
        fn send_ipc(&mut self, req: IpcRequest) -> Result<IpcResponse, CenterError> {
            self.sent.push(req);
            Ok(IpcResponse::Ack)
        }
        fn copy_to_clipboard(&mut self, _: &str) -> Result<(), CenterError> {
            Ok(())
        }
    }

    #[test]
    fn appearance_controls_render_and_dispatch_color_font_and_away_opacity() {
        let mut st = CenterState::new(OsVisualPreferences::default(), "Win11".into());
        st.config.general.first_run_completed = true;
        st.nav = CenterNavTab::Boxes;
        st.selected_box = Some(BoxDetailsInfo {
            id: BoxId(1),
            title: "Docs".into(),
            active_tab: TabId(1),
            title_visibility: TitleVisibility::Always,
            opacity: 0.82,
            away_opacity: 0.45,
            color_rgb: None,
            title_font_family: None,
            title_font_size_dip: None,
            auto_rollup: false,
            placement: None,
            tabs: Vec::new(),
        });
        let mut scene = FrameScene::default();
        let hits = build_center_scene(&st, 880.0, 620.0, &mut scene);
        assert!(
            hits.iter()
                .any(|h| h.action == CenterAction::CycleAwayOpacity)
        );
        assert!(
            hits.iter()
                .any(|h| h.action == CenterAction::SetBoxColor(Some(0x1E293B)))
        );
        assert!(
            hits.iter()
                .any(|h| h.action == CenterAction::CycleTitleFontFamily)
        );
        assert!(
            hits.iter()
                .any(|h| h.action == CenterAction::StepTitleFontSize(2))
        );

        let mut bridge = CaptureBridge {
            renderer: NoopRenderer::default(),
            sent: Vec::new(),
        };
        apply_center_action(
            &mut st,
            CenterAction::SetBoxColor(Some(0x1E293B)),
            &mut bridge,
        )
        .expect("apply color");
        assert!(matches!(
            bridge.sent.first(),
            Some(IpcRequest::UpdateBoxSettings {
                color_rgb: Some(0x1E293B),
                ..
            })
        ));
    }

    #[test]
    fn step_title_font_size_clamps_to_full_8_to_32_dip_range() {
        let mut st = CenterState::new(OsVisualPreferences::default(), "Win11".into());
        let mut details = BoxDetailsInfo {
            id: BoxId(1),
            title: "Docs".into(),
            active_tab: TabId(1),
            title_visibility: TitleVisibility::Always,
            opacity: 0.85,
            away_opacity: 0.45,
            color_rgb: None,
            title_font_family: None,
            title_font_size_dip: Some(31.0),
            auto_rollup: false,
            placement: None,
            tabs: Vec::new(),
        };
        st.selected_box = Some(details.clone());
        let mut bridge = CaptureBridge {
            renderer: NoopRenderer::default(),
            sent: Vec::new(),
        };
        apply_center_action(&mut st, CenterAction::StepTitleFontSize(4), &mut bridge)
            .expect("step up");
        details.title_font_size_dip = Some(9.0);
        st.selected_box = Some(details);
        apply_center_action(&mut st, CenterAction::StepTitleFontSize(-4), &mut bridge)
            .expect("step down");
        let sizes: Vec<Option<f32>> = bridge
            .sent
            .iter()
            .filter_map(|req| match req {
                IpcRequest::UpdateBoxSettings {
                    title_font_size_dip,
                    ..
                } => Some(*title_font_size_dip),
                _ => None,
            })
            .collect();
        assert_eq!(sizes, vec![Some(32.0), Some(8.0)]);
    }
}
