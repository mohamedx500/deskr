#![forbid(unsafe_code)]
//! On-demand `--center` Control Center UI entrypoint for `deskr` (exits cleanly on close).

mod actions;
mod actions_cursors;
mod actions_wallpaper;
pub mod bridge;
pub mod scene;
pub mod state;
mod views_boxes;
mod views_boxes_appearance;
mod views_cursors;
mod views_settings;
mod views_wallpapers;
mod views_wizard;

use deskr_anim::SpringParams;
use deskr_core::ThemeTokens;
use deskr_core::brand::PRODUCT_NAME;
use deskr_features::FeatureError;
use deskr_ipc::{IpcError, PROTOCOL_VERSION};
use deskr_platform::PlatformError;
use deskr_ui_kit::{FrameScene, LayoutDirection, Point, SurfaceConfig, UiError};
use thiserror::Error;

pub use bridge::{CenterEvent, CenterPlatformBridge};
pub use scene::{CenterHitEntry, build_center_scene};
pub use state::{CenterAction, CenterNavTab, CenterState, WizardState};

/// Optional initial navigation target passed via `--center` CLI flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CenterLaunchTarget {
    /// Initial left-rail tab (`Boxes` or `Settings`).
    pub nav: Option<CenterNavTab>,
    /// Initial box to select in the `Boxes` tab.
    pub box_id: Option<deskr_core::BoxId>,
}

/// Errors raised by Control Center initialization, rendering, or IPC sync.
#[derive(Debug, Error)]
pub enum CenterError {
    /// Feature metadata failure.
    #[error("feature failure: {0}")]
    Feature(#[from] FeatureError),
    /// Platform UI or IPC failure.
    #[error("platform failure: {0}")]
    Platform(#[from] PlatformError),
    /// IPC protocol failure.
    #[error("ipc failure: {0}")]
    Ipc(#[from] IpcError),
    /// Scene/renderer failure.
    #[error("ui failure: {0}")]
    Ui(#[from] UiError),
}

/// Runs the `--center` mode metadata check (used by `--dry-run` and non-UI checks).
pub fn run(dry_run: bool) -> Result<(), CenterError> {
    let tokens = ThemeTokens::default();
    let dir = LayoutDirection::from_theme(&tokens);
    let _spring = SpringParams::default();
    tracing::info!(
        product = PRODUCT_NAME,
        ipc_version = PROTOCOL_VERSION,
        direction = ?dir,
        dry_run,
        "initialized control center mode"
    );
    Ok(())
}

/// Runs the event-driven `--center` Control Center UI until the user closes the window.
pub fn run_with_bridge(bridge: &mut dyn CenterPlatformBridge) -> Result<(), CenterError> {
    run_with_bridge_target(bridge, CenterLaunchTarget::default())
}

/// Runs the event-driven `--center` Control Center UI starting at `target`.
pub fn run_with_bridge_target(
    bridge: &mut dyn CenterPlatformBridge,
    target: CenterLaunchTarget,
) -> Result<(), CenterError> {
    let mut state = CenterState::new(bridge.read_visual_prefs(), bridge.os_build().to_owned());
    let _ = state.refresh_from_host(bridge);
    apply_launch_target(&mut state, target, bridge);
    let title = state.catalog().center.window_title;
    let (handle, mut w_px, mut h_px, mut dpi) = bridge.create_window(&title, 880, 620)?;
    let sid = bridge.renderer_mut().create_surface(
        handle,
        SurfaceConfig {
            width: w_px.max(1),
            height: h_px.max(1),
            dpi: dpi.max(96) as f32,
            premultiplied_alpha: false,
        },
    )?;

    let mut scene = FrameScene::default();
    let mut hits = render_center_frame(&state, w_px, h_px, dpi, sid, &mut scene, bridge)?;
    loop {
        bridge.wait_for_messages(u32::MAX);
        let events = bridge.drain_events();
        if events.is_empty() {
            continue;
        }
        let (dirty, closed) = process_center_events(
            &events, &mut state, &hits, &mut w_px, &mut h_px, &mut dpi, sid, bridge,
        )?;
        if closed {
            break;
        }
        if dirty {
            hits = render_center_frame(&state, w_px, h_px, dpi, sid, &mut scene, bridge)?;
        }
    }
    let _ = bridge.renderer_mut().destroy_surface(sid);
    Ok(())
}

fn apply_launch_target(
    state: &mut CenterState,
    target: CenterLaunchTarget,
    bridge: &mut dyn CenterPlatformBridge,
) {
    if let Some(nav) = target.nav {
        state.nav = nav;
    }
    if let Some(bid) = target.box_id
        && state.boxes.iter().any(|b| b.id == bid)
        && let Ok(deskr_ipc::IpcResponse::BoxDetails(details)) =
            bridge.send_ipc(deskr_ipc::IpcRequest::GetBoxDetails(bid))
    {
        state.selected_box = Some(details);
    }
}

#[allow(clippy::too_many_arguments)]
fn process_center_events(
    events: &[CenterEvent],
    state: &mut CenterState,
    hits: &[CenterHitEntry],
    w_px: &mut u32,
    h_px: &mut u32,
    dpi: &mut u32,
    sid: u64,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<(bool, bool), CenterError> {
    let mut dirty = false;
    let mut closed = false;
    for &ev in events {
        match ev {
            CenterEvent::Resized {
                width_px,
                height_px,
                dpi: d,
            } => {
                *w_px = width_px.max(1);
                *h_px = height_px.max(1);
                *dpi = d.max(96);
                bridge
                    .renderer_mut()
                    .resize_surface(sid, *w_px, *h_px, *dpi as f32)?;
                dirty = true;
            }
            CenterEvent::PointerMoved { x_dip, y_dip } => {
                let next = hits
                    .iter()
                    .position(|h| h.rect.contains(Point::new(x_dip, y_dip)));
                if next != state.hovered_idx {
                    state.hovered_idx = next;
                    dirty = true;
                }
            }
            CenterEvent::Clicked { x_dip, y_dip } => {
                if let Some(entry) = hits
                    .iter()
                    .find(|h| h.rect.contains(Point::new(x_dip, y_dip)))
                {
                    if let Err(err) =
                        actions::apply_center_action(state, entry.action.clone(), bridge)
                    {
                        state.status_banner = Some(err.to_string());
                    }
                    dirty = true;
                }
            }
            CenterEvent::Wheel { delta_y } => {
                state.scroll_y = (state.scroll_y - delta_y).clamp(0.0, 400.0);
                dirty = true;
            }
            CenterEvent::Closed => closed = true,
        }
    }
    Ok((dirty, closed))
}

fn render_center_frame(
    state: &CenterState,
    w_px: u32,
    h_px: u32,
    dpi: u32,
    sid: u64,
    scene: &mut FrameScene,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<Vec<CenterHitEntry>, CenterError> {
    let scale = 96.0 / dpi.max(96) as f32;
    let hits = build_center_scene(state, w_px as f32 * scale, h_px as f32 * scale, scene);
    bridge.renderer_mut().render_frame(sid, scene)?;
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use deskr_core::ThemeMode;
    use deskr_ipc::{HostStatusInfo, IpcRequest, IpcResponse};
    use deskr_platform::OsVisualPreferences;
    use deskr_ui_kit::{NativeSurfaceHandle, NoopRenderer, RendererBackend};

    use super::*;

    struct MockBridge {
        renderer: NoopRenderer,
        events: Vec<CenterEvent>,
        sent: Vec<IpcRequest>,
        clipboard: Option<String>,
        first_run_done: bool,
    }

    impl CenterPlatformBridge for MockBridge {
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
            std::mem::take(&mut self.events)
        }
        fn wait_for_messages(&mut self, _: u32) {}
        fn read_visual_prefs(&self) -> OsVisualPreferences {
            OsVisualPreferences::default()
        }
        fn os_build(&self) -> &str {
            "Windows 11 26300"
        }
        fn send_ipc(&mut self, req: IpcRequest) -> Result<IpcResponse, CenterError> {
            self.sent.push(req.clone());
            match req {
                IpcRequest::GetHostStatus => Ok(IpcResponse::HostStatus(HostStatusInfo {
                    host_pid: 1,
                    safe_mode: true,
                    safe_mode_reason: Some("test".into()),
                    recent_crash_count: 3,
                    locale: "en".into(),
                    desktop_icons_hidden: false,
                    box_count: 0,
                })),
                IpcRequest::GetConfig => {
                    let mut c = deskr_core::Config::default();
                    c.general.first_run_completed = self.first_run_done;
                    Ok(IpcResponse::Config(Box::new(c)))
                }
                IpcRequest::ListBoxes => Ok(IpcResponse::Boxes(Vec::new())),
                IpcRequest::ListSnapshots => Ok(IpcResponse::Snapshots(Vec::new())),
                IpcRequest::GetDiagnostics => {
                    Ok(IpcResponse::Diagnostics(deskr_ipc::DiagnosticsInfo {
                        version: "0.1.0".into(),
                        is_portable: false,
                        data_dir: ".".into(),
                        logs_dir: ".".into(),
                        last_config_error: None,
                        last_store_notice: None,
                    }))
                }
                IpcRequest::GetDiagnosticReport => Ok(IpcResponse::DiagnosticReport {
                    text: "diag".into(),
                }),
                IpcRequest::ApplyFirstRunPreset { .. } => {
                    self.first_run_done = true;
                    Ok(IpcResponse::Ack)
                }
                _ => Ok(IpcResponse::Ack),
            }
        }
        fn copy_to_clipboard(&mut self, text: &str) -> Result<(), CenterError> {
            self.clipboard = Some(text.to_owned());
            Ok(())
        }
    }

    #[test]
    fn center_run_and_wizard_and_rtl_scenes_work() {
        assert!(run(true).is_ok());
        let mut st = CenterState::new(OsVisualPreferences::default(), "Windows 11 26300".into());
        let mut scene = FrameScene::default();
        let hits1 = build_center_scene(&st, 880.0, 620.0, &mut scene);
        assert!(hits1.iter().any(|h| h.action == CenterAction::WizardNext));
        st.wizard.step = 2;
        st.wizard.locale = "ar".into();
        st.wizard.theme_mode = ThemeMode::Dark;
        let hits2 = build_center_scene(&st, 880.0, 620.0, &mut scene);
        assert_eq!(scene.direction, LayoutDirection::Rtl);
        assert!(hits2.iter().any(|h| h.action == CenterAction::WizardBack));
        st.config.general.first_run_completed = true;
        st.config.general.locale = "ar".into();
        let hits_rtl = build_center_scene(&st, 880.0, 620.0, &mut scene);
        let nav_box = hits_rtl
            .iter()
            .find(|h| h.action == CenterAction::SelectNav(CenterNavTab::Boxes))
            .expect("nav");
        assert!(
            nav_box.rect.x > 600.0,
            "RTL left rail should mirror to right edge"
        );

        let mut bridge = MockBridge {
            renderer: NoopRenderer::default(),
            events: vec![CenterEvent::Closed],
            sent: Vec::new(),
            clipboard: None,
            first_run_done: false,
        };
        assert!(run_with_bridge(&mut bridge).is_ok());
    }

    struct OfflineBridge {
        renderer: NoopRenderer,
        step: usize,
    }

    impl CenterPlatformBridge for OfflineBridge {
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
            self.step += 1;
            if self.step == 1 {
                let mut st = CenterState::new(OsVisualPreferences::default(), "Win11".into());
                st.config.general.first_run_completed = true;
                let mut scene = FrameScene::default();
                let hits = build_center_scene(&st, 880.0, 620.0, &mut scene);
                let create_btn = hits
                    .iter()
                    .find(|h| h.action == CenterAction::CreateBox)
                    .expect("create_box hit");
                vec![CenterEvent::Clicked {
                    x_dip: create_btn.rect.x + 4.0,
                    y_dip: create_btn.rect.y + 4.0,
                }]
            } else {
                vec![CenterEvent::Closed]
            }
        }
        fn wait_for_messages(&mut self, _: u32) {}
        fn read_visual_prefs(&self) -> OsVisualPreferences {
            OsVisualPreferences::default()
        }
        fn os_build(&self) -> &str {
            "Win11"
        }
        fn send_ipc(&mut self, req: IpcRequest) -> Result<IpcResponse, CenterError> {
            match req {
                IpcRequest::GetConfig => {
                    let mut c = deskr_core::Config::default();
                    c.general.first_run_completed = true;
                    Ok(IpcResponse::Config(Box::new(c)))
                }
                _ => Err(CenterError::Ipc(IpcError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotConnected,
                    "host process is not running",
                )))),
            }
        }
        fn copy_to_clipboard(&mut self, _: &str) -> Result<(), CenterError> {
            Ok(())
        }
    }

    #[test]
    fn offline_ipc_error_shows_status_banner_without_closing_center() {
        let mut bridge = OfflineBridge {
            renderer: NoopRenderer::default(),
            step: 0,
        };
        assert!(run_with_bridge(&mut bridge).is_ok());
        assert_eq!(bridge.step, 2);
    }
}
