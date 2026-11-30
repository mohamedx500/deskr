use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use deskr_core::config::BoxesConfig;
use deskr_core::{BoxPlacement, DesktopDocument, RectDip, TabId, TabSource};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_features::tab_sources::TabSourceCoordinator;
use deskr_features::watcher_coalescer::CoalescerConfig;
use deskr_platform::{DesktopFolders, DirectoryScanner, FileWatcher};
use deskr_platform_windows::{WindowsFileWatcher, WindowsFilesystem};

pub struct TempWorkspace {
    pub root: PathBuf,
    pub user_desktop: PathBuf,
    pub public_desktop: PathBuf,
    pub pictures_dir: PathBuf,
    pub videos_dir: PathBuf,
}

static WS_SEQ: AtomicU64 = AtomicU64::new(1);

impl TempWorkspace {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let seq = WS_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "deskr_m1_2_e2e_{}_{nanos}_{seq}",
            std::process::id()
        ));
        let user_desktop = root.join("UserDesktop");
        let public_desktop = root.join("PublicDesktop");
        let pictures_dir = root.join("Pictures");
        let videos_dir = root.join("Videos");
        for dir in [&user_desktop, &public_desktop, &pictures_dir, &videos_dir] {
            fs::create_dir_all(dir)?;
        }
        Ok(Self {
            root,
            user_desktop,
            public_desktop,
            pictures_dir,
            videos_dir,
        })
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn placement() -> BoxPlacement {
    BoxPlacement {
        monitor_id: "DISPLAY1".into(),
        rect_dip: RectDip {
            x: 24.0,
            y: 24.0,
            width: 360.0,
            height: 260.0,
        },
        z_order: 0,
        frozen: false,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    }
}

pub fn wait_and_apply(
    coord: &PortalInboxCoordinator,
    doc: &mut DesktopDocument,
    cfg: &BoxesConfig,
    persist: &mut DebouncedPersistence,
    now_secs: u64,
) -> Result<bool, Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let batches = coord.poll_batches();
        if !batches.is_empty() {
            let rep = coord.apply_batches(
                &batches,
                doc,
                cfg,
                Some(persist),
                Duration::from_secs(now_secs),
                now_secs,
            )?;
            if rep.changed {
                return Ok(true);
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(false)
}

pub fn wait_apply_count(
    coord: &PortalInboxCoordinator,
    doc: &mut DesktopDocument,
    cfg: &BoxesConfig,
    persist: &mut DebouncedPersistence,
    now_secs: u64,
    min_batches: usize,
) -> Result<usize, Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut applied = 0usize;
    while Instant::now() < deadline && applied < min_batches {
        let batches = coord.poll_batches();
        if !batches.is_empty() {
            applied += batches.len();
            coord.apply_batches(
                &batches,
                doc,
                cfg,
                Some(persist),
                Duration::from_secs(now_secs),
                now_secs,
            )?;
        } else {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    Ok(applied)
}

pub fn opt_in_inbox_cfg() -> BoxesConfig {
    BoxesConfig {
        auto_route_desktop_to_inbox: true,
        route_public_desktop: true,
        ..BoxesConfig::default()
    }
}

pub fn setup_live_demo_coord(
    ws: &TempWorkspace,
) -> Result<
    (
        DesktopDocument,
        deskr_core::CanonicalMediaDemoIds,
        BoxesConfig,
        PortalInboxCoordinator,
    ),
    Box<dyn std::error::Error>,
> {
    let mut doc = DesktopDocument::new(8);
    let media = doc.build_canonical_media_portal_demo(
        &ws.pictures_dir.to_string_lossy(),
        &ws.videos_dir.to_string_lossy(),
        placement(),
    )?;
    let cfg = opt_in_inbox_cfg();
    let coord = spawn_live_coord(ws)?;
    Ok((doc, media, cfg, coord))
}

pub fn seed_windows_observation(
    path: &Path,
    usage_count: u32,
) -> Result<deskr_core::ItemObservation, Box<dyn std::error::Error>> {
    let mut obs = deskr_platform::DirectoryScanner::inspect_entry(
        &WindowsFilesystem,
        path,
        deskr_platform::ScanOptions::default(),
    )?
    .ok_or("missing seeded file")?
    .to_observation();
    obs.metadata.usage_count = usage_count;
    Ok(obs)
}

pub fn swap_and_delete_pair(
    dir: &Path,
    a: &str,
    b: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let (pa, pb, pt) = (dir.join(a), dir.join(b), dir.join("swap.tmp"));
    fs::rename(&pa, &pt)?;
    fs::rename(&pb, &pa)?;
    fs::rename(&pt, &pb)?;
    fs::remove_file(&pa)?;
    Ok(())
}

pub fn tab_names(doc: &DesktopDocument, tab_id: TabId) -> Vec<String> {
    doc.state()
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter())
        .find(|t| t.id == tab_id)
        .map(|t| {
            t.item_ids
                .iter()
                .map(|id| doc.state().items[id].display_name.clone())
                .collect()
        })
        .unwrap_or_default()
}

pub type LiveWorkspaceSetup = (
    TempWorkspace,
    DesktopDocument,
    TabId,
    TabId,
    PortalInboxCoordinator,
);

pub fn setup_live_workspace() -> Result<LiveWorkspaceSetup, Box<dyn std::error::Error>> {
    let ws = TempWorkspace::new()?;
    fs::write(ws.pictures_dir.join("hero.png"), b"pngdata")?;
    fs::write(ws.videos_dir.join("intro.mp4"), b"mp4data")?;
    fs::write(ws.user_desktop.join("notes.txt"), b"hello")?;
    fs::write(ws.public_desktop.join("public_app.lnk"), b"lnk")?;

    let mut doc = DesktopDocument::new(8);
    let media = doc.build_canonical_media_portal_demo(
        &ws.pictures_dir.to_string_lossy(),
        &ws.videos_dir.to_string_lossy(),
        placement(),
    )?;
    let (_desktop_box, _) = doc.create_box("MediaRules", "Main", placement())?;
    let pics_rule_tab = doc.add_tab(
        doc.state().boxes[1].id,
        "DesktopPics",
        TabSource::RuleBased {
            rules: vec![deskr_core::RuleExpr::Category(
                deskr_core::ItemCategory::Image,
            )],
            match_all: true,
        },
    )?;

    let coord = spawn_live_coord(&ws)?;
    Ok((ws, doc, media.pictures_tab, pics_rule_tab, coord))
}

pub fn spawn_live_coord(
    ws: &TempWorkspace,
) -> Result<PortalInboxCoordinator, Box<dyn std::error::Error>> {
    let watcher: Arc<dyn FileWatcher> = Arc::new(WindowsFileWatcher::new());
    let scanner: Arc<dyn DirectoryScanner> = Arc::new(WindowsFilesystem);
    Ok(PortalInboxCoordinator::with_desktop_folders(
        watcher,
        scanner,
        DesktopFolders {
            user_desktop: ws.user_desktop.clone(),
            public_desktop: Some(ws.public_desktop.clone()),
        },
        CoalescerConfig {
            coalesce_window: Duration::from_millis(80),
            max_burst: Duration::from_millis(250),
        },
        placement(),
        None,
    )?)
}

pub fn verify_live_filesystem_mutations(
    ws: &TempWorkspace,
    coord: &PortalInboxCoordinator,
    doc: &mut DesktopDocument,
    cfg: &BoxesConfig,
    persist: &mut DebouncedPersistence,
    pictures_tab: TabId,
    pics_rule_tab: TabId,
) -> Result<(), Box<dyn std::error::Error>> {
    fs::write(ws.pictures_dir.join("sunset.jpg"), b"jpgdata")?;
    assert!(wait_and_apply(coord, doc, cfg, persist, 1_010)?);

    fs::write(ws.user_desktop.join("desktop_shot.png"), b"shot")?;
    assert!(wait_and_apply(coord, doc, cfg, persist, 1_020)?);

    fs::rename(
        ws.pictures_dir.join("hero.png"),
        ws.pictures_dir.join("hero_renamed.png"),
    )?;
    assert!(wait_and_apply(coord, doc, cfg, persist, 1_030)?);

    let mut tab_coord = TabSourceCoordinator::new();
    for (tab, q) in [
        (pictures_tab, "renamed"),
        (pictures_tab, "sunset"),
        (pics_rule_tab, "desktop_shot"),
    ] {
        assert_eq!(tab_coord.query_visible_items(doc, tab, q).len(), 1);
    }
    Ok(())
}

pub fn verify_live_missing_recovery(
    coord: &PortalInboxCoordinator,
    doc: &mut DesktopDocument,
    cfg: &BoxesConfig,
    desktop_file: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut p_noop = DebouncedPersistence::default();
    let noop =
        coord.reconcile_initial(doc, cfg, Some(&mut p_noop), Duration::from_secs(5), 2_030)?;
    assert!(!noop.changed && !p_noop.is_dirty());

    fs::remove_file(desktop_file)?;
    let mut p_miss = DebouncedPersistence::default();
    let miss =
        coord.reconcile_initial(doc, cfg, Some(&mut p_miss), Duration::from_secs(6), 2_040)?;
    assert!(miss.changed && p_miss.is_dirty());

    fs::write(desktop_file, b"hi")?;
    let mut p_rec = DebouncedPersistence::default();
    let rec = coord.reconcile_initial(doc, cfg, Some(&mut p_rec), Duration::from_secs(7), 2_050)?;
    assert!(rec.changed && p_rec.is_dirty());
    Ok(())
}
