use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use deskr_features::icon_cache::{IconCache, IconCacheKey, IconWorkerPool};
use deskr_platform::{
    DecodedBitmap, IconProvider, IconRequest, IconRequestKind, IconSourceKey, PlatformError,
};
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{FrameScene, LayoutDirection};

use super::{AsyncFrameState, drain_remaining_icons};
use crate::box_scene::{BOX_H, BOX_W, BoxDirty};

struct MockIconProvider {
    fail_name: Option<&'static str>,
    slow_name: Option<&'static str>,
}

impl IconProvider for MockIconProvider {
    fn resolve_source_key(&self, path: &Path) -> Result<IconSourceKey, PlatformError> {
        Ok(IconSourceKey::Path(path.to_string_lossy().into_owned()))
    }

    fn extract_icon(&self, req: &IconRequest) -> Result<DecodedBitmap, PlatformError> {
        let name = req.path.to_string_lossy();
        if self.slow_name.is_some_and(|s| name.contains(s)) {
            std::thread::sleep(Duration::from_millis(60));
        }
        if self.fail_name.is_some_and(|f| name.contains(f)) {
            return Err(PlatformError::OperationFailed("mock extract error".into()));
        }
        Ok(DecodedBitmap {
            width: 4,
            height: 4,
            pixels: vec![200u8; 4 * 4 * 4],
            is_thumbnail: false,
        })
    }
}

fn make_state(pool: &IconWorkerPool, count: usize) -> AsyncFrameState {
    let mut keys = Vec::with_capacity(count);
    for idx in 0..count {
        let key = IconCacheKey {
            source: IconSourceKey::Path(format!("mock_{idx}")),
            target_px: 48,
            kind: IconRequestKind::IconOrThumbnail,
        };
        assert!(pool.submit(
            key.clone(),
            IconRequest {
                path: PathBuf::from(format!("mock_{idx}.txt")),
                source_hint: None,
                target_px: 48,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            },
            None,
        ));
        keys.push(key);
    }
    AsyncFrameState {
        cache: IconCache::default(),
        keys,
        tile_bitmaps: vec![None; count],
        dirty: [BoxDirty::Clean; 3],
        scene: FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 8),
        completed_count: 0,
    }
}

#[test]
fn drain_remaining_icons_waits_for_slow_worker_before_shutdown() {
    let provider: Arc<dyn IconProvider> = Arc::new(MockIconProvider {
        fail_name: None,
        slow_name: Some("mock_2"),
    });
    let pool = IconWorkerPool::new(provider, 2, 16, None);
    let mut state = make_state(&pool, 4);
    let mut renderer =
        D2dRenderer::new_warp().unwrap_or_else(|e| panic!("D2dRenderer::new_warp failed: {e}"));

    assert!(
        drain_remaining_icons(&pool, &mut renderer, &mut state, Duration::from_secs(2)).is_ok()
    );
    pool.shutdown();
    assert_eq!(state.completed_count, 4);
    assert!(state.tile_bitmaps.iter().all(Option::is_some));
    state.cache.clear(&mut renderer);
}

#[test]
fn drain_remaining_icons_propagates_worker_extraction_error() {
    let provider: Arc<dyn IconProvider> = Arc::new(MockIconProvider {
        fail_name: Some("mock_1"),
        slow_name: None,
    });
    let pool = IconWorkerPool::new(provider, 2, 16, None);
    let mut state = make_state(&pool, 2);
    let mut renderer =
        D2dRenderer::new_warp().unwrap_or_else(|e| panic!("D2dRenderer::new_warp failed: {e}"));

    let res = drain_remaining_icons(&pool, &mut renderer, &mut state, Duration::from_secs(2));
    assert!(res.is_err());
    pool.shutdown();
    state.cache.clear(&mut renderer);
}
