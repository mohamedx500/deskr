use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use deskr_core::{
    BoxId, BoxViewKind, IconSize, ItemAvailability, ItemId, ItemKind, ItemMetadata, TabId,
    TitleVisibility,
};
use deskr_platform::{DecodedBitmap, PlatformError};
use deskr_ui_kit::{
    BitmapUpload, BoxItemView, BoxSceneInput, BoxTabPillView, Color, DesignTokens, FrameScene,
    FrameStats, LayoutDirection, NativeSurfaceHandle, NoopRenderer, SurfaceConfig, UiError,
    build_box_scene,
};

use super::*;

#[derive(Default)]
struct CountingProvider {
    calls: AtomicUsize,
}

impl IconProvider for CountingProvider {
    fn resolve_source_key(&self, path: &Path) -> Result<IconSourceKey, PlatformError> {
        Ok(IconSourceKey::Path(path.to_string_lossy().into_owned()))
    }

    fn extract_icon(&self, req: &IconRequest) -> Result<DecodedBitmap, PlatformError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let px = req.target_px.max(16);
        Ok(DecodedBitmap {
            width: px,
            height: px,
            pixels: vec![200u8; (px * px * 4) as usize],
            is_thumbnail: false,
        })
    }
}

#[derive(Default)]
struct StrictNoopRenderer {
    inner: NoopRenderer,
    live: HashSet<BitmapId>,
    uploads: usize,
}

impl RendererBackend for StrictNoopRenderer {
    fn backend_name(&self) -> &'static str {
        self.inner.backend_name()
    }
    fn create_surface(&mut self, h: NativeSurfaceHandle, c: SurfaceConfig) -> Result<u64, UiError> {
        self.inner.create_surface(h, c)
    }
    fn resize_surface(&mut self, s: u64, w: u32, h: u32, d: f32) -> Result<(), UiError> {
        self.inner.resize_surface(s, w, h, d)
    }
    fn render_frame(&mut self, s: u64, scene: &FrameScene) -> Result<FrameStats, UiError> {
        for op in &scene.ops {
            if let deskr_ui_kit::DrawOp::DrawBitmap { bitmap, .. } = op
                && !self.live.contains(bitmap)
            {
                return Err(UiError::BitmapNotFound(bitmap.0));
            }
        }
        self.inner.render_frame(s, scene)
    }
    fn destroy_surface(&mut self, s: u64) -> Result<(), UiError> {
        self.inner.destroy_surface(s)
    }
    fn upload_bitmap(&mut self, upload: BitmapUpload<'_>) -> Result<BitmapId, UiError> {
        let id = self.inner.upload_bitmap(upload)?;
        self.live.insert(id);
        self.uploads += 1;
        Ok(id)
    }
    fn destroy_bitmap(&mut self, bitmap: BitmapId) -> Result<(), UiError> {
        self.live.remove(&bitmap);
        self.inner.destroy_bitmap(bitmap)
    }
    fn bitmap_epoch(&self) -> u64 {
        self.inner.bitmap_epoch()
    }
}

fn make_test_items(count: usize) -> Vec<ItemRef> {
    (0..count)
        .map(|i| ItemRef {
            id: ItemId((i + 1) as u64),
            source: IconSourceKey::Path(format!("c:/desk/item_{i}.txt")),
            path: format!("C:\\desk\\item_{i}.txt"),
            display_name: format!("item_{i}.txt"),
            kind: ItemKind::File,
            availability: ItemAvailability::Available,
            metadata: ItemMetadata::default(),
            manual_order: i as u32,
        })
        .collect()
}

fn wait_and_drain_all(
    coord: &mut IconViewportCoordinator,
    renderer: &mut impl RendererBackend,
    min_cpu: usize,
) {
    for _ in 0..60 {
        let _ = coord.drain_completed(256, renderer);
        if coord.cache().len() >= min_cpu && coord.stats().2 == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn build_item_views<'a>(
    items: &'a [&ItemRef],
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

fn render_resolved_scene(
    renderer: &mut StrictNoopRenderer,
    surf: u64,
    items: &[&ItemRef],
    bitmaps: &[Option<BitmapId>],
    view: &ViewMode,
    scroll_offset_dip: f32,
) {
    let views = build_item_views(items, bitmaps);
    let tabs = [BoxTabPillView {
        id: TabId(1),
        label: "All",
    }];
    let tokens = DesignTokens::dark(Color::rgb(0, 120, 212), false);
    let input = BoxSceneInput {
        box_id: BoxId(1),
        title: "Stress",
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
        tab_renaming: false,
        items: &views,
        view,
        scroll_offset_dip,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter",
        empty_hint: "Empty",
        rubber_band: None,
        drag_over_box: false,
    };
    let mut scene = FrameScene::default();
    let _ = build_box_scene(&input, &tokens, LayoutDirection::Ltr, "en-US", &mut scene);
    assert!(renderer.render_frame(surf, &scene).is_ok());
}

#[test]
fn lazy_viewport_only_submits_visible_items_not_1000() {
    let provider = Arc::new(CountingProvider::default());
    let mut coord =
        IconViewportCoordinator::new(provider.clone(), IconCacheConfig::default(), 1, None);
    let mut renderer = NoopRenderer::default();
    let items = make_test_items(1000);
    let refs: Vec<&ItemRef> = items.iter().collect();
    let view = ViewMode {
        kind: BoxViewKind::Grid,
        icon_size: IconSize::Medium,
        show_names: true,
    };
    let rect = RectDip::new(8.0, 40.0, 320.0, 220.0);
    let _ = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 96.0, &mut renderer);
    std::thread::sleep(Duration::from_millis(80));
    let drained = coord.drain_completed(64, &mut renderer);
    let calls = provider.calls.load(Ordering::Relaxed);
    assert!(calls > 0 && calls <= 24, "expected <= 24, got {calls}");
    assert!(drained > 0);
}

#[test]
fn fallback_bitmaps_never_returns_evicted_gpu_bitmap_after_dpi_change() {
    let provider = Arc::new(CountingProvider::default());
    let cfg = IconCacheConfig {
        max_entries: 32,
        max_bytes: 1024 * 1024,
        max_gpu_entries: 4,
        max_gpu_bytes: 1024 * 1024,
    };
    let mut coord = IconViewportCoordinator::new(provider, cfg, 1, None);
    let mut renderer = NoopRenderer::default();
    let items = make_test_items(6);
    let refs: Vec<&ItemRef> = items.iter().collect();
    let view = ViewMode {
        kind: BoxViewKind::Grid,
        icon_size: IconSize::Small,
        show_names: true,
    };
    let rect = RectDip::new(8.0, 40.0, 500.0, 300.0);

    let _ = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 96.0, &mut renderer);
    wait_and_drain_all(&mut coord, &mut renderer, 6);
    let first = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 96.0, &mut renderer);
    let live_first: Vec<BitmapId> = first.into_iter().flatten().collect();
    assert_eq!(live_first.len(), 4);
    assert_eq!(coord.stats().1, 4);
    for bmp in live_first {
        assert!(coord.contains_gpu_bitmap_id(bmp, renderer.bitmap_epoch()));
    }

    let next = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 144.0, &mut renderer);
    let live: Vec<BitmapId> = next.into_iter().flatten().collect();
    assert!(live.len() <= 4);
    for bmp in live {
        assert!(coord.contains_gpu_bitmap_id(bmp, renderer.bitmap_epoch()));
    }
}

#[test]
fn fallback_bitmaps_cleared_on_device_loss_epoch_bump() {
    let provider = Arc::new(CountingProvider::default());
    let mut coord = IconViewportCoordinator::new(provider, IconCacheConfig::default(), 1, None);
    let mut renderer = NoopRenderer::default();
    let items = make_test_items(2);
    let refs: Vec<&ItemRef> = items.iter().collect();
    let view = ViewMode::default();
    let rect = RectDip::new(8.0, 40.0, 400.0, 260.0);

    let _ = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 96.0, &mut renderer);
    wait_and_drain_all(&mut coord, &mut renderer, 2);
    let seeded = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 96.0, &mut renderer);
    assert_eq!(seeded.iter().flatten().count(), 2);

    renderer.simulate_device_loss();
    let after_loss = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 144.0, &mut renderer);
    assert!(after_loss.iter().all(Option::is_none));
}

#[test]
fn resolve_visible_icons_stabilizes_above_max_gpu_bytes_without_dead_bitmaps() {
    let view = ViewMode {
        kind: BoxViewKind::Grid,
        icon_size: IconSize::Large,
        show_names: false,
    };
    run_budget_stress_case(300, view, 144.0, 113);
}

#[test]
fn resolve_visible_icons_stabilizes_above_max_gpu_entries_without_dead_bitmaps() {
    let view = ViewMode {
        kind: BoxViewKind::Grid,
        icon_size: IconSize::Small,
        show_names: false,
    };
    run_budget_stress_case(320, view, 96.0, 256);
}

fn run_budget_stress_case(item_count: usize, view: ViewMode, dpi: f32, expected_gpu_cap: usize) {
    let provider = Arc::new(CountingProvider::default());
    let mut coord = IconViewportCoordinator::new(provider, IconCacheConfig::default(), 1, None);
    let mut renderer = StrictNoopRenderer::default();
    let surf = renderer
        .create_surface(NativeSurfaceHandle(1), SurfaceConfig::default())
        .unwrap_or_else(|e| panic!("surface: {e}"));
    let items = make_test_items(item_count);
    let refs: Vec<&ItemRef> = items.iter().collect();
    let rect = RectDip::new(8.0, 40.0, 1900.0, 1000.0);
    let vis_len = visible_item_range(rect, refs.len(), &view, 0.0).len();
    assert!(vis_len > expected_gpu_cap);

    let _ = coord.resolve_visible_icons(rect, &refs, &view, 0.0, dpi, &mut renderer);
    wait_and_drain_all(&mut coord, &mut renderer, expected_gpu_cap);

    for _ in 0..80 {
        let _ = coord.drain_completed(64, &mut renderer);
        let out = coord.resolve_visible_icons(rect, &refs, &view, 0.0, dpi, &mut renderer);
        assert_live_and_render(&coord, &mut renderer, surf, &refs, &out, &view);
        if coord.cache().gpu_len() == expected_gpu_cap && coord.stats().2 == 0 {
            break;
        }
    }
    assert_eq!(coord.cache().gpu_len(), expected_gpu_cap);
    let stable_uploads = renderer.uploads;
    let stable_evictions = coord.cache().gpu_evictions();
    for _ in 0..25 {
        let _ = coord.drain_completed(64, &mut renderer);
        let out = coord.resolve_visible_icons(rect, &refs, &view, 0.0, dpi, &mut renderer);
        assert_live_and_render(&coord, &mut renderer, surf, &refs, &out, &view);
        assert_eq!(coord.cache().gpu_len(), expected_gpu_cap);
    }
    assert_eq!(coord.cache().gpu_evictions(), stable_evictions);
    assert_eq!(renderer.uploads, stable_uploads);
}

fn assert_live_and_render(
    coord: &IconViewportCoordinator,
    renderer: &mut StrictNoopRenderer,
    surf: u64,
    refs: &[&ItemRef],
    out: &[Option<BitmapId>],
    view: &ViewMode,
) {
    let epoch = renderer.bitmap_epoch();
    for bmp in out.iter().flatten() {
        assert!(coord.contains_gpu_bitmap_id(*bmp, epoch));
        assert!(renderer.live.contains(bmp));
    }
    render_resolved_scene(renderer, surf, refs, out, view, 0.0);
}

#[test]
fn resolve_visible_icons_scrolling_evicts_offscreen_for_newly_visible_items() {
    let provider = Arc::new(CountingProvider::default());
    let cfg = IconCacheConfig {
        max_entries: 64,
        max_bytes: 1024 * 1024,
        max_gpu_entries: 4,
        max_gpu_bytes: 1024 * 1024,
    };
    let mut coord = IconViewportCoordinator::new(provider, cfg, 1, None);
    let mut renderer = StrictNoopRenderer::default();
    let items = make_test_items(16);
    let refs: Vec<&ItemRef> = items.iter().collect();
    let view = ViewMode {
        kind: BoxViewKind::List,
        icon_size: IconSize::Small,
        show_names: true,
    };
    let rect = RectDip::new(8.0, 40.0, 300.0, 192.0);

    let _ = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 96.0, &mut renderer);
    wait_and_drain_all(&mut coord, &mut renderer, 4);
    let top = coord.resolve_visible_icons(rect, &refs, &view, 0.0, 96.0, &mut renderer);
    assert_eq!(top[0..4].iter().flatten().count(), 4);

    let _ = coord.resolve_visible_icons(rect, &refs, &view, 384.0, 96.0, &mut renderer);
    wait_and_drain_all(&mut coord, &mut renderer, 8);
    let scrolled = coord.resolve_visible_icons(rect, &refs, &view, 384.0, 96.0, &mut renderer);
    let range = visible_item_range(rect, refs.len(), &view, 384.0);
    assert_eq!(scrolled[range].iter().flatten().count(), 4);
    for bmp in scrolled.iter().flatten() {
        assert!(coord.contains_gpu_bitmap_id(*bmp, renderer.bitmap_epoch()));
        assert!(renderer.live.contains(bmp));
    }
}

#[test]
fn worker_pool_keeps_in_flight_until_drained_preventing_duplicate_submissions() {
    let provider = Arc::new(CountingProvider::default());
    let pool = crate::icon_worker::IconWorkerPool::new(Arc::clone(&provider) as _, 1, 16, None);
    let key = IconCacheKey {
        source: IconSourceKey::Path("C:\\dup_check.txt".into()),
        target_px: 32,
        kind: IconRequestKind::IconOrThumbnail,
    };
    let req = IconRequest {
        path: std::path::PathBuf::from("C:\\dup_check.txt"),
        source_hint: Some(key.source.clone()),
        target_px: 32,
        kind: IconRequestKind::IconOrThumbnail,
        crop_square: false,
    };
    assert!(pool.submit(key.clone(), req.clone(), Some((10, 20))));
    let deadline = Instant::now() + Duration::from_secs(2);
    while provider.calls.load(Ordering::Relaxed) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(pool.in_flight_count(), 1);
    assert!(!pool.submit(key, req, Some((10, 20))));
    assert_eq!(pool.drain_completed(4).len(), 1);
    assert_eq!(pool.in_flight_count(), 0);
    assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
}
