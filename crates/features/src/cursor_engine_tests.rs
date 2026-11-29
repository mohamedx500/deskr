use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use deskr_core::{
    CursorRasterJobSpec, CursorRole, CursorSnapshot, parse_svg_cursor, rasterize_svg_to_cur,
};
use deskr_platform::PlatformError;

use super::*;

struct MemJournal(RefCell<Option<StateJournal>>);
impl JournalStore for MemJournal {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, j: &StateJournal) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = Some(j.clone());
        Ok(())
    }
    fn mark_clean(&self) -> Result<(), PlatformError> {
        Ok(())
    }
    fn restore_defaults(&self) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[derive(Default)]
struct FakeCursorMgr {
    applied_count: usize,
    last_roles: BTreeMap<CursorRole, PathBuf>,
    restored_count: usize,
    worker_jobs: AtomicUsize,
}

impl CursorManager for FakeCursorMgr {
    fn capture_snapshot(&self) -> Result<CursorSnapshot, PlatformError> {
        let mut role_paths = BTreeMap::new();
        role_paths.insert(
            "Arrow".into(),
            Some(r"%SystemRoot%\cursors\aero_arrow.cur".into()),
        );
        Ok(CursorSnapshot {
            scheme_name: Some("Windows Default".into()),
            scheme_source: Some(2),
            cursor_base_size: Some(32),
            role_paths,
            modified_by_deskr: false,
        })
    }

    fn apply_scheme(
        &mut self,
        _scheme_label: &str,
        _size_px: u16,
        role_files: &BTreeMap<CursorRole, PathBuf>,
    ) -> Result<(), PlatformError> {
        self.applied_count += 1;
        self.last_roles = role_files.clone();
        Ok(())
    }

    fn restore_snapshot(&mut self, _snapshot: &CursorSnapshot) -> Result<(), PlatformError> {
        self.restored_count += 1;
        Ok(())
    }

    fn run_svg_raster_job(&self, spec: &CursorRasterJobSpec) -> Result<(), PlatformError> {
        self.worker_jobs.fetch_add(1, Ordering::Relaxed);
        for entry in &spec.entries {
            let svg = fs::read_to_string(&entry.svg_path).expect("svg");
            let doc = parse_svg_cursor(&svg).expect("parse");
            let cur = rasterize_svg_to_cur(&doc, &spec.sizes_px, entry.hotspot_norm).expect("cur");
            if let Some(p) = entry.out_cur_path.parent() {
                fs::create_dir_all(p).expect("mkdir");
            }
            fs::write(&entry.out_cur_path, cur).expect("write cur");
        }
        Ok(())
    }
}

#[test]
fn cursor_engine_rasterizes_builtin_pack_journals_before_apply_exports_and_restores() {
    let dir = std::env::temp_dir().join(format!("deskr_cur_eng_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let cursors_dir = dir.join("cursors");
    let export_root = dir.join("exports");

    let mut cfg = CursorConfig {
        enabled: true,
        size_px: 48,
        ..CursorConfig::default()
    };
    let mut eng = CursorEngine::new();
    let mut mgr = FakeCursorMgr::default();
    let jstore = MemJournal(RefCell::new(None));
    let mut journal = StateJournal::new(1, 77, 500);

    let applied = eng
        .sync_and_apply(
            &cfg,
            false,
            0x0078D4,
            &cursors_dir,
            &mut mgr,
            &jstore,
            &mut journal,
        )
        .expect("apply");
    assert!(applied);
    assert_eq!(mgr.worker_jobs.load(Ordering::Relaxed), 1);
    assert_eq!(mgr.applied_count, 1);
    assert_eq!(mgr.last_roles.len(), 17);
    assert!(journal.needs_recovery());

    let exported = export_cursor_pack_dir(&cfg, &cursors_dir, 0x0078D4, &export_root).expect("exp");
    let reimported = import_cursor_pack_dir(&exported, &cursors_dir).expect("reimport");
    assert_eq!(reimported.roles.len(), 17);

    cfg.enabled = false;
    let restored = eng
        .sync_and_apply(
            &cfg,
            false,
            0x0078D4,
            &cursors_dir,
            &mut mgr,
            &jstore,
            &mut journal,
        )
        .expect("restore");
    assert!(restored);
    assert_eq!(mgr.restored_count, 1);
    assert!(!journal.needs_recovery());

    let _ = fs::remove_dir_all(&dir);
}
