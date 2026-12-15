use std::mem::ManuallyDrop;

use super::*;
use crate::desktop_window::{DesktopLayerWindow, DesktopWindowConfig};
use deskr_platform::{DragPayload, DropFeedback, DropTargetHit};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};

static OLE_TEST_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        for _ in 0..10 {
            if !self.0.exists() || std::fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct NoopDropHandler;

impl DropTargetHandler for NoopDropHandler {
    fn on_drag_enter(
        &mut self,
        _hwnd: isize,
        _x_dip: f32,
        _y_dip: f32,
        _payload: &DragPayload,
        _modifiers: DragModifiers,
        _allowed: DropEffectMask,
    ) -> DropFeedback {
        DropFeedback {
            effect: DropEffect::Copy,
            hit: DropTargetHit::None,
        }
    }

    fn on_drag_over(
        &mut self,
        _hwnd: isize,
        _x_dip: f32,
        _y_dip: f32,
        _modifiers: DragModifiers,
        _allowed: DropEffectMask,
    ) -> DropFeedback {
        DropFeedback::default()
    }

    fn on_drag_leave(&mut self, _hwnd: isize) {}

    fn on_drop(
        &mut self,
        _hwnd: isize,
        _x_dip: f32,
        _y_dip: f32,
        _payload: &DragPayload,
        _modifiers: DragModifiers,
        _allowed: DropEffectMask,
    ) -> DropFeedback {
        DropFeedback::default()
    }
}

#[test]
fn shell_folder_drop_target_accepts_deskr_data_object() {
    let _guard = OLE_TEST_MUTEX.lock();
    let temp_dir = TempTestDir::new("deskr_ole_sh");
    let _ole = match OleStaGuard::init() {
        Ok(g) => g,
        Err(e) => panic!("OleStaGuard::init failed: {e}"),
    };
    let file = temp_dir.path().join("مرحبا.txt");
    assert!(std::fs::write(&file, "hello").is_ok());

    let eff = probe_shell_folder_drop_target(temp_dir.path(), std::slice::from_ref(&file));
    assert_eq!(eff, Ok(DropEffect::Copy));
    crate::desktop_window_state::pump_pending_messages();
    let counts = com_live_object_counts();
    assert!(counts.all_zero(), "non-zero COM counts: {counts:?}");
}

#[test]
fn self_canceling_do_drag_drop_exits_with_zero_com_refs() {
    let _guard = OLE_TEST_MUTEX.lock();
    let temp_dir = TempTestDir::new("deskr_ole_dd");
    let _ole = match OleStaGuard::init() {
        Ok(g) => g,
        Err(e) => panic!("OleStaGuard::init failed: {e}"),
    };
    let file = temp_dir.path().join("drag.txt");
    assert!(std::fs::write(&file, "hello").is_ok());

    let out = run_self_canceling_do_drag_drop(std::slice::from_ref(&file), DropEffectMask::ALL);
    assert_eq!(out, Ok(DragOutOutcome::Cancelled));
    let counts = com_live_object_counts();
    assert!(counts.all_zero(), "non-zero COM counts: {counts:?}");
}

#[test]
fn duplicate_register_drop_target_on_same_host_returns_err() {
    let _guard = OLE_TEST_MUTEX.lock();
    let _zlock = crate::desktop_zorder::lock_live_zorder_test();
    let _ole = match OleStaGuard::init() {
        Ok(g) => g,
        Err(e) => panic!("OleStaGuard::init failed: {e}"),
    };
    let cfg = DesktopWindowConfig {
        title: "deskr_ole_dup_test".into(),
        x: -32_000,
        y: -32_000,
        width: 120,
        height: 120,
        ..DesktopWindowConfig::default()
    };
    let win = match DesktopLayerWindow::create(0, &cfg) {
        Ok(w) => w,
        Err(e) => panic!("DesktopLayerWindow::create failed: {e}"),
    };
    let mut host = WindowsDragDropHost::default();
    assert!(
        host.register_drop_target(win.raw_hwnd(), Box::new(NoopDropHandler))
            .is_ok()
    );
    let dup = host.register_drop_target(win.raw_hwnd(), Box::new(NoopDropHandler));
    assert!(matches!(dup, Err(PlatformError::OperationFailed(_))));
    assert!(host.revoke_drop_target(win.raw_hwnd()).is_ok());
    drop(host);
    drop(win);
    crate::desktop_window_state::pump_pending_messages();
    assert!(com_live_object_counts().all_zero());
}

#[test]
fn data_object_set_data_with_frelease_uses_release_stg_medium() {
    let _guard = OLE_TEST_MUTEX.lock();
    let _ole = match OleStaGuard::init() {
        Ok(g) => g,
        Err(e) => panic!("OleStaGuard::init failed: {e}"),
    };
    {
        let obj = create_file_drop_data_object(&[], DROPEFFECT_COPY);
        let payload = [0xAAu8, 0xBB, 0xCC, 0xDD];
        // SAFETY: Allocates moveable `HGLOBAL` for `SetData(frelease = TRUE)` test.
        let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload.len()) }
            .unwrap_or_else(|e| panic!("GlobalAlloc failed: {e}"));
        // SAFETY: `hglobal` is valid for `payload.len()` bytes.
        let ptr = unsafe { GlobalLock(hglobal) }.cast::<u8>();
        assert!(!ptr.is_null());
        // SAFETY: Copies `payload` into locked `HGLOBAL`.
        unsafe {
            std::ptr::copy_nonoverlapping(payload.as_ptr(), ptr, payload.len());
            let _ = GlobalUnlock(hglobal);
        }
        let fmt = FORMATETC {
            cfFormat: 0xC123,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: hglobal },
            pUnkForRelease: ManuallyDrop::new(None),
        };
        // SAFETY: Transfers ownership of `medium` (`frelease = true`) to `obj.SetData`.
        let set_res = unsafe { obj.SetData(&fmt, &medium, true) };
        assert!(set_res.is_ok(), "SetData failed: {set_res:?}");
        // SAFETY: Queries stored custom format back from `obj`.
        let got = unsafe { obj.GetData(&fmt) };
        match got {
            Ok(mut out_med) => {
                // SAFETY: Releases `out_med` returned by `GetData`.
                unsafe { windows::Win32::System::Ole::ReleaseStgMedium(&raw mut out_med) };
            }
            Err(err) => panic!("GetData failed: {err}"),
        }
    }
    assert!(com_live_object_counts().all_zero());
}

#[test]
fn multi_item_shell_and_fallback_data_objects_preserve_all_paths_and_drag_image() {
    let _guard = OLE_TEST_MUTEX.lock();
    let dir_a = TempTestDir::new("deskr_ole_multi_a");
    let dir_b = TempTestDir::new("deskr_ole_multi_b");
    let _ole = OleStaGuard::init().expect("OleStaGuard");

    let f1 = dir_a.path().join("alpha.txt");
    let f2 = dir_a.path().join("beta.txt");
    let folder = dir_a.path().join("project_dir");
    let f_other = dir_b.path().join("gamma.txt");
    assert!(std::fs::write(&f1, "1").is_ok());
    assert!(std::fs::write(&f2, "2").is_ok());
    assert!(std::fs::create_dir_all(&folder).is_ok());
    assert!(std::fs::write(&f_other, "3").is_ok());

    {
        // Same-folder multi-selection -> genuine SHCreateDataObject carries all 3 items + drag image.
        let same_dir = vec![f1.clone(), f2.clone(), folder.clone()];
        let shell_obj = crate::ole_drag_image::try_create_shell_data_object(&same_dir)
            .expect("SHCreateDataObject for same-folder selection");
        crate::ole_drag_image::attach_shell_drag_image(&shell_obj, &same_dir);
        let DragPayload::Files(extracted) =
            crate::ole_drop_target::extract_cf_hdrop(&shell_obj).expect("extract CF_HDROP");
        assert_eq!(extracted.len(), 3);

        // Multi-folder selection -> falls back cleanly to FileDropDataObject carrying all paths.
        let cross_dir = vec![f1.clone(), f_other.clone()];
        assert!(crate::ole_drag_image::try_create_shell_data_object(&cross_dir).is_none());
        let fallback = create_file_drop_data_object(&cross_dir, DROPEFFECT_NONE);
        crate::ole_drag_image::attach_shell_drag_image(&fallback, &cross_dir);
        let DragPayload::Files(fb_extracted) =
            crate::ole_drop_target::extract_cf_hdrop(&fallback).expect("extract fallback CF_HDROP");
        assert_eq!(fb_extracted, cross_dir);
    }
    crate::desktop_window_state::pump_pending_messages();
    assert!(com_live_object_counts().all_zero());
}

#[test]
fn backdrop_window_registers_and_revokes_ole_drop_target_safely() {
    let _guard = OLE_TEST_MUTEX.lock();
    let _zlock = crate::desktop_zorder::lock_live_zorder_test();
    let _ole = OleStaGuard::init().expect("OleStaGuard");
    let root =
        crate::desktop_hierarchy::detect_desktop_hierarchy().map_or(0, |h| h.desktop_root_hwnd);
    let (tx, _rx) = std::sync::mpsc::channel();
    let bd = crate::backdrop_window::DesktopBackdropWindow::create(
        root,
        deskr_core::RectI32::new(-32_000, -32_000, 64, 64),
        tx,
        None,
    )
    .expect("backdrop");
    let mut host = WindowsDragDropHost::default();
    assert!(
        host.register_drop_target(bd.raw_hwnd(), Box::new(NoopDropHandler))
            .is_ok()
    );
    assert!(host.revoke_drop_target(bd.raw_hwnd()).is_ok());
    drop(host);
    drop(bd);
    crate::desktop_window_state::pump_pending_messages();
    assert!(com_live_object_counts().all_zero());
}
