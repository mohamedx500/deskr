use deskr_core::{BoxId, TabId, TitleVisibility};
use deskr_ipc::{BoxDetailsInfo, BoxSummary, IpcErrorCode, IpcRequest, IpcResponse};
use deskr_platform::OsVisualPreferences;
use deskr_ui_kit::{NativeSurfaceHandle, NoopRenderer, RendererBackend};

use super::*;
use crate::bridge::CenterEvent;

struct CreateBoxMock {
    renderer: NoopRenderer,
    boxes: Vec<BoxSummary>,
    fail_create: bool,
}

impl CenterPlatformBridge for CreateBoxMock {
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
    fn copy_to_clipboard(&mut self, _: &str) -> Result<(), CenterError> {
        Ok(())
    }
    fn send_ipc(&mut self, req: IpcRequest) -> Result<IpcResponse, CenterError> {
        match req {
            IpcRequest::CreateBox { title, placement } => {
                if self.fail_create {
                    return Ok(IpcResponse::Error {
                        code: IpcErrorCode::Validation,
                        message: "quota".into(),
                    });
                }
                let id = BoxId((self.boxes.len() + 1) as u64);
                self.boxes.push(BoxSummary {
                    id,
                    title,
                    active_tab: TabId(1),
                    tab_count: 1,
                    item_count: 0,
                    placement: Some(placement),
                    auto_rollup: false,
                    title_visibility: TitleVisibility::Always,
                    opacity: 0.82,
                    away_opacity: 0.45,
                    color_rgb: None,
                    tab_names: vec!["Main".into()],
                });
                Ok(IpcResponse::BoxCreated {
                    box_id: id,
                    tab_id: TabId(1),
                })
            }
            IpcRequest::ListBoxes => Ok(IpcResponse::Boxes(self.boxes.clone())),
            IpcRequest::GetBoxDetails(id) => {
                let b = self.boxes.iter().find(|x| x.id == id).expect("box");
                Ok(IpcResponse::BoxDetails(BoxDetailsInfo {
                    id: b.id,
                    title: b.title.clone(),
                    active_tab: TabId(1),
                    tabs: Vec::new(),
                    placement: b.placement.clone(),
                    title_visibility: TitleVisibility::Always,
                    opacity: 0.9,
                    away_opacity: 0.4,
                    color_rgb: None,
                    title_font_family: None,
                    title_font_size_dip: None,
                    auto_rollup: false,
                }))
            }
            _ => Ok(IpcResponse::Ack),
        }
    }
}

#[test]
fn create_center_box_selects_new_box_and_propagates_ipc_errors() {
    let mut state = CenterState::new(OsVisualPreferences::default(), "Win11".into());
    let mut bridge = CreateBoxMock {
        renderer: NoopRenderer::default(),
        boxes: Vec::new(),
        fail_create: true,
    };
    assert!(apply_center_action(&mut state, CenterAction::CreateBox, &mut bridge).is_err());

    bridge.fail_create = false;
    state.status_banner = Some("stale error".into());
    apply_center_action(&mut state, CenterAction::CreateBox, &mut bridge).expect("b1");
    apply_center_action(&mut state, CenterAction::CreateBox, &mut bridge).expect("b2");
    assert_eq!(state.status_banner, None);
    assert_eq!(state.boxes.len(), 2);
    assert_eq!(state.selected_box.as_ref().map(|b| b.id), Some(BoxId(2)));
}
