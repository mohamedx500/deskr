#![forbid(unsafe_code)]
//! Regression tests verifying `IconViewportCoordinator` never returns evicted `BitmapId`s on WARP.

#[cfg(windows)]
mod windows_tests {
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    use deskr_core::{
        BoxId, BoxViewKind, IconSize, IconSourceKey, ItemAvailability, ItemId, ItemKind,
        ItemMetadata, ItemRef, RectDip, TabId, TitleVisibility, ViewMode, visible_item_range,
    };
    use deskr_features::icon_cache::{
        DEFAULT_GPU_BITMAP_MAX_BYTES, DEFAULT_GPU_BITMAP_MAX_ENTRIES, IconCacheConfig,
    };
    use deskr_features::icon_viewport::IconViewportCoordinator;
    use deskr_platform::{
        DecodedBitmap, IconProvider, IconRequest, PlatformError, SurfacePresentationMode,
    };
    use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
    use deskr_platform_windows::desktop_window::{
        DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
    };
    use deskr_render_d2d::D2dRenderer;
    use deskr_ui_kit::{
        BitmapId, BoxItemView, BoxSceneInput, BoxTabPillView, Color, DesignTokens, FrameScene,
        LayoutDirection, NativeSurfaceHandle, RendererBackend, SurfaceConfig, build_box_scene,
    };

    struct SyntheticIconProvider;

    impl IconProvider for SyntheticIconProvider {
        fn resolve_source_key(&self, path: &Path) -> Result<IconSourceKey, PlatformError> {
            Ok(IconSourceKey::Path(path.to_string_lossy().into_owned()))
        }

        fn extract_icon(&self, req: &IconRequest) -> Result<DecodedBitmap, PlatformError> {
            let px = req.target_px.max(16);
            Ok(DecodedBitmap {
                width: px,
                height: px,
                pixels: vec![180u8; (px * px * 4) as usize],
                is_thumbnail: false,
            })
        }
    }

    fn make_items(count: usize) -> Vec<ItemRef> {
        (0..count)
            .map(|i| ItemRef {
                id: ItemId((i + 1) as u64),
                source: IconSourceKey::Path(format!("c:/desk/warp_item_{i}.txt")),
                path: format!("C:\\desk\\warp_item_{i}.txt"),
                display_name: format!("warp_item_{i}.txt"),
                kind: ItemKind::File,
                availability: ItemAvailability::Available,
                metadata: ItemMetadata::default(),
                manual_order: i as u32,
            })
            .collect()
    }

    fn wait_for_cpu_drain(
        coord: &mut IconViewportCoordinator,
        renderer: &mut D2dRenderer,
        min_cpu: usize,
    ) {
        for _ in 0..80 {
            let _ = coord.drain_completed(256, renderer);
            if coord.cache().len() >= min_cpu && coord.stats().2 == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn setup_warp_surface(
        width: u32,
        height: u32,
        dpi: f32,
    ) -> (DesktopLayerWindow, D2dRenderer, u64) {
        let _desk = ensure_default_desktop_on_current_thread().ok();
        let win = DesktopLayerWindow::create(
            0,
            &DesktopWindowConfig {
                title: "deskr_warp_icon_viewport_test".into(),
                x: 16,
                y: 16,
                width: 640,
                height: 360,
                presentation: SurfacePresentationMode::DirectComposition,
                corner_radius_px: 0,
            },
        )
        .unwrap_or_else(|e| panic!("DesktopLayerWindow::create failed: {e}"));
        let mut renderer = D2dRenderer::new_warp().unwrap_or_else(|e| panic!("WARP failed: {e}"));
        let surf = renderer
            .create_surface(
                NativeSurfaceHandle(win.raw_hwnd()),
                SurfaceConfig {
                    width,
                    height,
                    dpi,
                    premultiplied_alpha: true,
                },
            )
            .unwrap_or_else(|e| panic!("create_surface failed: {e}"));
        (win, renderer, surf)
    }

    fn build_test_item_views<'a>(
        items: &[&'a ItemRef],
        bitmaps: &[Option<BitmapId>],
    ) -> Vec<BoxItemView<'a>> {
        items
            .iter()
            .zip(bitmaps.iter())
            .map(|(it, bmp)| BoxItemView {
                id: it.id,
                label: &it.display_name,
                icon: *bmp,
                is_missing: false,
                is_selected: false,
                is_focused: false,
                hover_alpha: 0.0,
                is_renaming: false,
                is_executable: false,
                is_drop_target: false,
            })
            .collect()
    }

    fn draw_box_frame(
        renderer: &mut D2dRenderer,
        surf: u64,
        items: &[&ItemRef],
        bitmaps: &[Option<BitmapId>],
        view: &ViewMode,
    ) {
        let item_views = build_test_item_views(items, bitmaps);
        let tabs = [BoxTabPillView {
            id: TabId(1),
            label: "All",
        }];
        let tokens = DesignTokens::dark(Color::rgb(0, 120, 212), false);
        let input = BoxSceneInput {
            box_id: BoxId(1),
            title: "Maximized",
            width: 1916.0,
            height: 1048.0,
            animated_height: 1048.0,
            surface_opacity: 1.0,
            rolled_up: false,
            frozen: false,
            title_visibility: TitleVisibility::Always,
            pointer_inside: true,
            box_color_rgb: None,
            title_font_family: None,
            title_font_size_dip: None,
            backdrop: None,
            tabs: &tabs,
            active_tab: TabId(1),
            tab_switch_progress: 1.0,
            items: &item_views,
            view,
            scroll_offset_dip: 0.0,
            filter_text: "",
            filter_focused: false,
            filter_placeholder: "Filter",
            empty_hint: "Empty",
            rubber_band: None,
            drag_over_box: false,
        };
        let mut scene = FrameScene::default();
        let _ = build_box_scene(&input, &tokens, LayoutDirection::Ltr, "en-US", &mut scene);
        renderer
            .render_frame(surf, &scene)
            .unwrap_or_else(|e| panic!("render_frame failed: {e}"));
    }

    fn step_and_verify_warp_frame(
        coord: &mut IconViewportCoordinator,
        renderer: &mut D2dRenderer,
        surf: u64,
        rect: RectDip,
        refs: &[&ItemRef],
        view: &ViewMode,
        dpi: f32,
    ) {
        let _ = coord.drain_completed(256, renderer);
        let out = coord.resolve_visible_icons(rect, refs, view, 0.0, dpi, renderer);
        let epoch = renderer.bitmap_epoch();
        for bmp in out.iter().flatten() {
            assert!(coord.contains_gpu_bitmap_id(*bmp, epoch));
        }
        assert!(coord.cache().gpu_bytes() <= DEFAULT_GPU_BITMAP_MAX_BYTES);
        assert!(coord.cache().gpu_len() <= DEFAULT_GPU_BITMAP_MAX_ENTRIES);
        draw_box_frame(renderer, surf, refs, &out, view);
    }

    fn run_multi_frame_warp_stress(
        item_count: usize,
        view: ViewMode,
        dpi: f32,
        expected_gpu_cap: usize,
    ) {
        let (win, mut renderer, surf) = setup_warp_surface(640, 360, dpi);
        let mut coord = IconViewportCoordinator::new(
            Arc::new(SyntheticIconProvider),
            IconCacheConfig::default(),
            1,
            None,
        );
        let items = make_items(item_count);
        let refs: Vec<&ItemRef> = items.iter().collect();
        let rect = RectDip::new(8.0, 40.0, 1900.0, 1000.0);
        let vis_len = visible_item_range(rect, refs.len(), &view, 0.0).len();
        assert!(vis_len > expected_gpu_cap);

        let _ = coord.resolve_visible_icons(rect, &refs, &view, 0.0, dpi, &mut renderer);
        wait_for_cpu_drain(&mut coord, &mut renderer, expected_gpu_cap);

        for _ in 0..120 {
            step_and_verify_warp_frame(&mut coord, &mut renderer, surf, rect, &refs, &view, dpi);
            if coord.cache().gpu_len() == expected_gpu_cap && coord.stats().2 == 0 {
                break;
            }
        }
        assert_eq!(coord.cache().gpu_len(), expected_gpu_cap);
        let stable_evictions = coord.cache().gpu_evictions();
        for _ in 0..25 {
            step_and_verify_warp_frame(&mut coord, &mut renderer, surf, rect, &refs, &view, dpi);
            assert_eq!(coord.cache().gpu_len(), expected_gpu_cap);
        }
        assert_eq!(coord.cache().gpu_evictions(), stable_evictions);
        assert!(renderer.destroy_surface(surf).is_ok());
        drop(win);
        pump_pending_messages();
    }

    #[test]
    fn warp_maximized_large_icons_144dpi_stabilizes_above_byte_budget() {
        run_multi_frame_warp_stress(
            300,
            ViewMode {
                kind: BoxViewKind::Grid,
                icon_size: IconSize::Large,
                show_names: false,
            },
            144.0,
            113,
        );
    }

    #[test]
    fn warp_maximized_small_icons_96dpi_stabilizes_above_entry_budget() {
        run_multi_frame_warp_stress(
            320,
            ViewMode {
                kind: BoxViewKind::Grid,
                icon_size: IconSize::Small,
                show_names: false,
            },
            96.0,
            DEFAULT_GPU_BITMAP_MAX_ENTRIES,
        );
    }
}
