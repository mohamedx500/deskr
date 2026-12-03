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
                let mut c = self
                    .sent
                    .iter()
                    .rev()
                    .find_map(|r| match r {
                        IpcRequest::UpdateConfig(cfg) => Some((**cfg).clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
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
                    xaml_styler: Default::default(),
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
    fn pick_cursor_pack_folder(&mut self) -> Option<String> {
        Some(r"C:\packs\my_pack".into())
    }
    fn pick_cursor_file(&mut self) -> Option<String> {
        Some(r"C:\packs\arrow.cur".into())
    }
    fn pick_theme_bundle_file(&mut self) -> Option<String> {
        Some(r"C:\themes\demo.deskrtheme".into())
    }
    fn pick_wallpaper_files(&mut self) -> Vec<String> {
        vec![r"C:\walls\a.png".into()]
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
            let hits = build_center_scene(&st, 960.0, 660.0, &mut scene);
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

#[test]
fn center_picker_drop_cursor_role_and_theme_actions_dispatch_expected_ipc() {
    let mut bridge = MockBridge {
        renderer: NoopRenderer::default(),
        events: Vec::new(),
        sent: Vec::new(),
        clipboard: None,
        first_run_done: true,
    };
    let mut st = CenterState::new(OsVisualPreferences::default(), "Windows 11 26300".into());
    st.nav = CenterNavTab::Wallpapers;
    actions::apply_center_action(
        &mut st,
        CenterAction::DropWallpaperFiles(vec![std::path::PathBuf::from(r"C:\walls\drop.png")]),
        &mut bridge,
    )
    .expect("drop wp");
    actions::apply_center_action(&mut st, CenterAction::ImportCursorPack, &mut bridge)
        .expect("imp cur");
    actions::apply_center_action(&mut st, CenterAction::CycleCursorRole, &mut bridge)
        .expect("cycle role");
    actions::apply_center_action(&mut st, CenterAction::PickCursorRoleOverride, &mut bridge)
        .expect("pick role");
    assert_eq!(st.config.cursors.per_role_overrides.len(), 1);
    actions::apply_center_action(&mut st, CenterAction::ClearCursorRoleOverride, &mut bridge)
        .expect("clear role");
    assert!(st.config.cursors.per_role_overrides.is_empty());
    actions::apply_center_action(&mut st, CenterAction::ImportThemeBundle, &mut bridge)
        .expect("imp theme");
    actions::apply_center_action(&mut st, CenterAction::CycleDesktopIconSpacing, &mut bridge)
        .expect("spacing");
    assert_eq!(
        st.config.themes.personalization.desktop_icon_spacing_px,
        Some(75)
    );
    assert!(
        bridge
            .sent
            .iter()
            .any(|r| matches!(r, IpcRequest::ImportWallpaperPaths { .. }))
    );
    assert!(
        bridge
            .sent
            .iter()
            .any(|r| matches!(r, IpcRequest::ImportCursorPack { .. }))
    );
    assert!(
        bridge
            .sent
            .iter()
            .any(|r| matches!(r, IpcRequest::ImportThemeBundle { .. }))
    );
}

#[test]
fn preview_before_apply_galleries_stage_without_ipc_until_explicit_apply() {
    let mut bridge = MockBridge {
        renderer: NoopRenderer::default(),
        events: Vec::new(),
        sent: Vec::new(),
        clipboard: None,
        first_run_done: true,
    };
    let mut st = CenterState::new(OsVisualPreferences::default(), "Windows 11 26300".into());
    st.config.general.first_run_completed = true;
    assert_eq!(st.available_cursor_packs.len(), 12);
    assert!(st.available_wallpapers.len() >= 24);
    assert!(st.available_theme_manifests.len() >= 9);

    actions::apply_center_action(
        &mut st,
        CenterAction::PreviewCursorPack("bibata_modern_classic".into()),
        &mut bridge,
    )
    .expect("preview cursor");
    assert_eq!(st.effective_preview_cursor_pack(), "bibata_modern_classic");
    assert_ne!(st.config.cursors.active_pack, "bibata_modern_classic");
    assert!(
        bridge.sent.is_empty(),
        "preview must not mutate host before apply"
    );

    actions::apply_center_action(&mut st, CenterAction::ApplyPreviewedCursorPack, &mut bridge)
        .expect("apply cursor");
    assert_eq!(st.config.cursors.active_pack, "bibata_modern_classic");
    assert!(st.config.cursors.enabled);

    bridge.sent.clear();
    actions::apply_center_action(
        &mut st,
        CenterAction::PreviewTheme("abyfjorden_night".into()),
        &mut bridge,
    )
    .expect("preview theme");
    assert!(
        bridge.sent.is_empty(),
        "theme preview must not apply blindly"
    );

    actions::apply_center_action(&mut st, CenterAction::ApplyPreviewedTheme, &mut bridge)
        .expect("apply theme");
    assert!(bridge.sent.iter().any(|r| matches!(
        r,
        IpcRequest::ApplyTheme { theme_id } if theme_id == "abyfjorden_night"
    )));
}
