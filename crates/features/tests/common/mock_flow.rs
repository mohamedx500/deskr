use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use deskr_core::config::BoxesConfig;
use deskr_core::{DesktopDocument, IconSourceKey, ItemAvailability, TabId, TabSource};
use deskr_features::icon_cache::{IconCache, IconCacheConfig, IconCacheKey};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::portal_inbox::{PortalInboxCoordinator, invalidate_stale_icons};
use deskr_features::tab_sources::{DesktopOrigin, TabSourceCoordinator};
use deskr_features::watcher_coalescer::CoalescerConfig;
use deskr_platform::{DecodedBitmap, DirectoryScanner, FileWatcher, IconRequestKind, WatchEvent};
use deskr_ui_kit::NoopRenderer;

use super::common::{MockFs, make_entry, test_placement as placement, wait_batches};

pub type MockSetup = (
    Arc<MockFs>,
    DesktopDocument,
    TabId,
    TabId,
    BoxesConfig,
    DebouncedPersistence,
    PortalInboxCoordinator,
);

pub fn opt_in_inbox_cfg() -> BoxesConfig {
    BoxesConfig {
        auto_route_desktop_to_inbox: true,
        route_public_desktop: true,
        ..BoxesConfig::default()
    }
}

pub fn setup_mock_coordinator() -> Result<MockSetup, Box<dyn std::error::Error>> {
    let fs = Arc::new(MockFs::new(
        r"C:\Users\Demo\Desktop",
        Some(r"C:\Users\Public\Desktop"),
    ));
    fs.put_file(r"C:\Users\Demo\Desktop\shot.png", 101, 200, 10);
    fs.put_file(r"C:\Users\Public\Desktop\shared.txt", 102, 50, 10);
    fs.put_file(r"D:\Work\keep.png", 201, 400, 10);
    fs.put_file(r"D:\Work\skip.tmp", 202, 10, 10);

    let mut doc = DesktopDocument::new(8);
    let media = doc.init_canonical_media_demo(placement())?;
    let portal_box = doc.create_box("Work", "Main", placement())?.0;
    let portal_tab = doc.add_tab(
        portal_box,
        "WorkPngs",
        TabSource::FolderPortal {
            root_path: r"D:\Work".into(),
            recursive: false,
            include_globs: vec!["*.png".into()],
            exclude_globs: Vec::new(),
        },
    )?;

    let coord = PortalInboxCoordinator::new(
        Arc::clone(&fs) as Arc<dyn FileWatcher>,
        Arc::clone(&fs) as Arc<dyn DirectoryScanner>,
        CoalescerConfig {
            coalesce_window: Duration::from_millis(60),
            max_burst: Duration::from_millis(200),
        },
        placement(),
        None,
    )?;

    Ok((
        fs,
        doc,
        media.pictures_tab,
        portal_tab,
        opt_in_inbox_cfg(),
        DebouncedPersistence::default(),
        coord,
    ))
}

pub fn verify_icon_invalidation(
    fs: &MockFs,
    coord: &PortalInboxCoordinator,
    doc: &mut DesktopDocument,
    cfg: &BoxesConfig,
    persist: &mut DebouncedPersistence,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut cache = IconCache::new(IconCacheConfig::default());
    let mut renderer = NoopRenderer::default();
    let cache_key = IconCacheKey {
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id: 201,
        },
        target_px: 48,
        kind: IconRequestKind::IconOrThumbnail,
    };
    let bmp = DecodedBitmap {
        width: 1,
        height: 1,
        pixels: vec![0, 0, 0, 0],
        is_thumbnail: false,
    };
    cache.insert_cpu_only(cache_key, bmp, Some((400, 10)), &mut renderer)?;

    fs.put_file(r"D:\Work\keep.png", 201, 800, 25);
    fs.emit(
        r"D:\Work",
        vec![WatchEvent::Modified(PathBuf::from(r"D:\Work\keep.png"))],
    );
    let batches = wait_batches(coord);
    assert!(!batches.is_empty());
    let rep = coord.apply_batches(
        &batches,
        doc,
        cfg,
        Some(persist),
        Duration::from_secs(2),
        110,
    )?;
    assert!(rep.changed);
    assert_eq!(invalidate_stale_icons(&rep, &mut cache, &mut renderer), 1);
    Ok(())
}

pub fn verify_file_id_restore(
    fs: &MockFs,
    coord: &PortalInboxCoordinator,
    doc: &mut DesktopDocument,
    cfg: &BoxesConfig,
) -> Result<deskr_core::ItemId, Box<dyn std::error::Error>> {
    fs.remove_file(r"C:\Users\Demo\Desktop\shot.png");
    fs.emit(
        r"C:\Users\Demo\Desktop",
        vec![WatchEvent::Removed(PathBuf::from(
            r"C:\Users\Demo\Desktop\shot.png",
        ))],
    );
    let b_del = wait_batches(coord);
    coord.apply_batches(&b_del, doc, cfg, None, Duration::from_secs(3), 120)?;
    let shot_id = doc.state().boxes[0].tabs[0].item_ids[0];
    assert!(matches!(
        doc.state().items[&shot_id].availability,
        ItemAvailability::Missing { .. }
    ));

    fs.put_file(r"C:\Users\Demo\Desktop\shot_renamed.png", 101, 200, 30);
    fs.emit(
        r"C:\Users\Demo\Desktop",
        vec![WatchEvent::Created(PathBuf::from(
            r"C:\Users\Demo\Desktop\shot_renamed.png",
        ))],
    );
    let b_rest = wait_batches(coord);
    coord.apply_batches(&b_rest, doc, cfg, None, Duration::from_secs(4), 130)?;
    assert_eq!(
        doc.state().items[&shot_id].availability,
        ItemAvailability::Available
    );
    assert_eq!(doc.state().items[&shot_id].display_name, "shot_renamed.png");
    Ok(shot_id)
}

pub fn verify_public_desktop_gating_and_query(
    coord: &mut PortalInboxCoordinator,
    doc: &mut DesktopDocument,
    cfg: &mut BoxesConfig,
    persist: &mut DebouncedPersistence,
    media_pics: TabId,
    portal_tab: TabId,
    shot_id: deskr_core::ItemId,
) -> Result<(), Box<dyn std::error::Error>> {
    cfg.route_public_desktop = false;
    coord.sync_watches(doc, cfg)?;
    assert_eq!(coord.active_watch_count(), 2);

    let mut tab_coord = TabSourceCoordinator::new();
    let ignored = tab_coord.ingest_desktop_observation(
        DesktopOrigin::PublicDesktop,
        make_entry(r"C:\Users\Public\Desktop\pub2.txt", 999, 0, 0).to_observation(),
        doc,
        persist,
        cfg,
        placement(),
        Duration::from_secs(5),
        140,
    )?;
    assert!(ignored.is_none());
    assert_eq!(
        tab_coord.query_visible_items(doc, media_pics, "renamed"),
        &[shot_id]
    );
    assert_eq!(
        tab_coord.query_visible_items(doc, portal_tab, "keep").len(),
        1
    );
    Ok(())
}

pub fn spawn_pics_portal_coord(
    fs: &Arc<MockFs>,
    doc: &DesktopDocument,
) -> Result<PortalInboxCoordinator, Box<dyn std::error::Error>> {
    let mut coord = PortalInboxCoordinator::new(
        Arc::clone(fs) as Arc<dyn FileWatcher>,
        Arc::clone(fs) as Arc<dyn DirectoryScanner>,
        CoalescerConfig {
            coalesce_window: Duration::from_millis(40),
            max_burst: Duration::from_millis(120),
        },
        placement(),
        None,
    )?;
    coord.sync_watches(doc, &opt_in_inbox_cfg())?;
    Ok(coord)
}
