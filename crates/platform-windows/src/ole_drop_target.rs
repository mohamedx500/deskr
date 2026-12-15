//! Private COM `IDropTarget` wrapper, `CF_HDROP` decoder, and `RevokeDragDrop` guard.

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use deskr_platform::{
    DragModifiers, DragPayload, DropEffect, DropEffectMask, DropFeedback, DropTargetHandler,
    PlatformError,
};
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, E_INVALIDARG, HANDLE, HWND,
    POINT, POINTL, S_OK,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM,
    TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
    IDropSource, IDropSource_Impl, IDropTarget, IDropTarget_Impl, MK_ALT, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::{
    MK_CONTROL, MK_LBUTTON, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, DragQueryFileW, HDROP, IDropTargetHelper};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, RemovePropW, SetPropW};
use windows::core::w;
use windows_core::{BOOL, Error, HRESULT, Ref, Result as CoreResult, implement};

pub(crate) static LIVE_DROP_TARGET_COUNT: AtomicUsize = AtomicUsize::new(0);
pub(crate) static LIVE_DROP_SOURCE_COUNT: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn create_drop_source(cancel_immediately: bool) -> (IDropSource, Rc<Cell<bool>>) {
    let escaped = Rc::new(Cell::new(false));
    LIVE_DROP_SOURCE_COUNT.fetch_add(1, Ordering::Relaxed);
    let src = DeskrDropSource {
        cancel_immediately,
        escaped: Rc::clone(&escaped),
    }
    .into();
    (src, escaped)
}

#[implement(IDropSource)]
struct DeskrDropSource {
    cancel_immediately: bool,
    escaped: Rc<Cell<bool>>,
}

impl Drop for DeskrDropSource {
    fn drop(&mut self) {
        LIVE_DROP_SOURCE_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
}

impl IDropSource_Impl for DeskrDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
        if self.cancel_immediately || fescapepressed.as_bool() {
            if fescapepressed.as_bool() {
                self.escaped.set(true);
            }
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate & (MK_LBUTTON | MK_RBUTTON)).0 == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

struct StgMediumGuard(STGMEDIUM);

impl Drop for StgMediumGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` was populated by `IDataObject::GetData` and is released once here.
        unsafe { ReleaseStgMedium(&raw mut self.0) };
    }
}

/// RAII registration handle for `RegisterDragDrop` / `RevokeDragDrop`.
pub(crate) struct OleDropTargetGuard {
    hwnd: HWND,
    target: IDropTarget,
}

impl OleDropTargetGuard {
    pub(crate) fn register(
        hwnd: HWND,
        handler: Box<dyn DropTargetHandler>,
    ) -> Result<Self, PlatformError> {
        let drop_helper: Option<IDropTargetHelper> = {
            // SAFETY: Best-effort creation of Shell drag ghost helper; safe to degrade to `None`.
            unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }
        }
        .ok();
        LIVE_DROP_TARGET_COUNT.fetch_add(1, Ordering::Relaxed);
        let target: IDropTarget = DeskrDropTarget {
            hwnd,
            handler: RefCell::new(handler),
            cached_payload: RefCell::new(None),
            drop_helper,
        }
        .into();
        // SAFETY: `hwnd` is a valid window on the current OLE STA thread and `target` implements `IDropTarget`.
        unsafe { RegisterDragDrop(hwnd, &target) }
            .map_err(|e| PlatformError::OperationFailed(format!("RegisterDragDrop failed: {e}")))?;
        // SAFETY: Stores a type-safe registration sentinel on any HWND without touching `GWLP_USERDATA`.
        let _ = unsafe {
            SetPropW(
                hwnd,
                w!("DeskrOleDropRegistered"),
                Some(HANDLE(std::ptr::dangling_mut())),
            )
        };
        Ok(Self { hwnd, target })
    }

    pub(crate) fn target(&self) -> &IDropTarget {
        &self.target
    }

    pub(crate) fn revoke(&mut self) {
        // SAFETY: `IsWindow` verifies `hwnd` has not already been destroyed by `WM_CLOSE`.
        if unsafe { IsWindow(Some(self.hwnd)).as_bool() } {
            revoke_drag_drop_if_registered(self.hwnd);
        }
    }
}

impl Drop for OleDropTargetGuard {
    fn drop(&mut self) {
        self.revoke();
    }
}

pub(crate) fn revoke_drag_drop_if_registered(hwnd: HWND) {
    // SAFETY: `RemovePropW` atomically removes our sentinel if this HWND was registered for OLE D&D.
    if unsafe { RemovePropW(hwnd, w!("DeskrOleDropRegistered")) }.is_ok() {
        // SAFETY: Called on the owning STA thread while `hwnd` is still valid (`WM_DESTROY` or guard drop).
        let _ = unsafe { RevokeDragDrop(hwnd) };
    }
}

#[implement(IDropTarget)]
struct DeskrDropTarget {
    hwnd: HWND,
    handler: RefCell<Box<dyn DropTargetHandler>>,
    cached_payload: RefCell<Option<DragPayload>>,
    drop_helper: Option<IDropTargetHelper>,
}

impl Drop for DeskrDropTarget {
    fn drop(&mut self) {
        LIVE_DROP_TARGET_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
}

impl DeskrDropTarget {
    fn local_dip(&self, pt: &POINTL) -> (f32, f32, POINT) {
        let mut client_pt = POINT { x: pt.x, y: pt.y };
        // SAFETY: `self.hwnd` is a valid `HWND` and `client_pt` is a writable `POINT`.
        let _ = unsafe { ScreenToClient(self.hwnd, &raw mut client_pt) };
        // SAFETY: `GetDpiForWindow` returns DPI for a valid `HWND` (or 0 -> fallback 96).
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32;
        let scale = 96.0 / dpi;
        (
            client_pt.x as f32 * scale,
            client_pt.y as f32 * scale,
            POINT { x: pt.x, y: pt.y },
        )
    }
}

impl IDropTarget_Impl for DeskrDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> CoreResult<()> {
        let Some(obj) = pdataobj.as_ref() else {
            return Err(Error::from(E_INVALIDARG));
        };
        if pdweffect.is_null() {
            return Err(Error::from(E_INVALIDARG));
        }
        let payload = extract_cf_hdrop(obj).unwrap_or_else(|_| DragPayload::Files(Vec::new()));
        *self.cached_payload.borrow_mut() = Some(payload.clone());
        let (x_dip, y_dip, screen_pt) = self.local_dip(pt);
        let modifiers = to_drag_modifiers(grfkeystate);
        // SAFETY: `pdweffect` was verified non-null above.
        let allowed = win32_to_mask(unsafe { *pdweffect });
        let feedback = if let Ok(mut handler) = self.handler.try_borrow_mut() {
            handler.on_drag_enter(
                self.hwnd.0 as isize,
                x_dip,
                y_dip,
                &payload,
                modifiers,
                allowed,
            )
        } else {
            DropFeedback::default()
        };
        let eff = effect_to_win32(feedback.effect);
        // SAFETY: `pdweffect` is a valid out pointer from `IDropTarget::DragEnter`.
        unsafe { *pdweffect = eff };
        if let Some(helper) = &self.drop_helper {
            // SAFETY: Best-effort forwarding to `IDropTargetHelper`.
            let _ = unsafe { helper.DragEnter(self.hwnd, obj, &screen_pt, eff) };
        }
        Ok(())
    }

    fn DragOver(
        &self,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> CoreResult<()> {
        if pdweffect.is_null() {
            return Err(Error::from(E_INVALIDARG));
        }
        let (x_dip, y_dip, screen_pt) = self.local_dip(pt);
        let modifiers = to_drag_modifiers(grfkeystate);
        // SAFETY: `pdweffect` was verified non-null above.
        let allowed = win32_to_mask(unsafe { *pdweffect });
        let feedback = if let Ok(mut handler) = self.handler.try_borrow_mut() {
            handler.on_drag_over(self.hwnd.0 as isize, x_dip, y_dip, modifiers, allowed)
        } else {
            DropFeedback::default()
        };
        let eff = effect_to_win32(feedback.effect);
        // SAFETY: `pdweffect` is a valid out pointer from `IDropTarget::DragOver`.
        unsafe { *pdweffect = eff };
        if let Some(helper) = &self.drop_helper {
            // SAFETY: Best-effort forwarding to `IDropTargetHelper`.
            let _ = unsafe { helper.DragOver(&screen_pt, eff) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> CoreResult<()> {
        *self.cached_payload.borrow_mut() = None;
        if let Ok(mut handler) = self.handler.try_borrow_mut() {
            handler.on_drag_leave(self.hwnd.0 as isize);
        }
        if let Some(helper) = &self.drop_helper {
            // SAFETY: Best-effort forwarding to `IDropTargetHelper`.
            let _ = unsafe { helper.DragLeave() };
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> CoreResult<()> {
        let Some(obj) = pdataobj.as_ref() else {
            return Err(Error::from(E_INVALIDARG));
        };
        if pdweffect.is_null() {
            return Err(Error::from(E_INVALIDARG));
        }
        let payload = extract_cf_hdrop(obj).unwrap_or_else(|_| {
            self.cached_payload
                .borrow()
                .clone()
                .unwrap_or_else(|| DragPayload::Files(Vec::new()))
        });
        *self.cached_payload.borrow_mut() = None;
        let (x_dip, y_dip, screen_pt) = self.local_dip(pt);
        let modifiers = to_drag_modifiers(grfkeystate);
        // SAFETY: `pdweffect` was verified non-null above.
        let allowed = win32_to_mask(unsafe { *pdweffect });
        let feedback = if let Ok(mut handler) = self.handler.try_borrow_mut() {
            handler.on_drop(
                self.hwnd.0 as isize,
                x_dip,
                y_dip,
                &payload,
                modifiers,
                allowed,
            )
        } else {
            DropFeedback::default()
        };
        let eff = effect_to_win32(feedback.effect);
        // SAFETY: `pdweffect` is a valid out pointer from `IDropTarget::Drop`.
        unsafe { *pdweffect = eff };
        if let Some(helper) = &self.drop_helper {
            // SAFETY: Best-effort forwarding to `IDropTargetHelper`.
            let _ = unsafe { helper.Drop(obj, &screen_pt, eff) };
        }
        Ok(())
    }
}

pub(crate) fn extract_cf_hdrop(obj: &IDataObject) -> CoreResult<DragPayload> {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: `obj` is a valid `IDataObject` and `fmt` requests `CF_HDROP` in `TYMED_HGLOBAL`.
    let medium = unsafe { obj.GetData(&fmt) }?;
    let guard = StgMediumGuard(medium);
    if (guard.0.tymed & TYMED_HGLOBAL.0 as u32) == 0 {
        return Ok(DragPayload::Files(Vec::new()));
    }
    // SAFETY: `guard.0.tymed` was verified to contain `TYMED_HGLOBAL`.
    let hglobal = unsafe { guard.0.u.hGlobal };
    let hdrop = HDROP(hglobal.0);
    if hdrop.is_invalid() {
        return Ok(DragPayload::Files(Vec::new()));
    }
    // SAFETY: `hdrop` is a valid `HDROP` handle owned by `guard` until drop.
    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
    let mut paths = Vec::with_capacity(count as usize);
    for idx in 0..count {
        // SAFETY: Queries UTF-16 character length for file `idx`.
        let len = unsafe { DragQueryFileW(hdrop, idx, None) };
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; len as usize + 1];
        // SAFETY: `buf` holds `len + 1` UTF-16 units including null terminator.
        let written = unsafe { DragQueryFileW(hdrop, idx, Some(&mut buf)) };
        if written > 0 {
            let os = OsString::from_wide(&buf[..written as usize]);
            paths.push(PathBuf::from(os));
        }
    }
    Ok(DragPayload::Files(paths))
}

pub(crate) fn to_drag_modifiers(flags: MODIFIERKEYS_FLAGS) -> DragModifiers {
    DragModifiers {
        ctrl: (flags & MK_CONTROL).0 != 0,
        shift: (flags & MK_SHIFT).0 != 0,
        alt: (flags.0 & MK_ALT) != 0,
        primary_button: (flags & MK_LBUTTON).0 != 0,
        secondary_button: (flags & MK_RBUTTON).0 != 0,
    }
}

pub(crate) const fn win32_to_mask(eff: DROPEFFECT) -> DropEffectMask {
    let mut bits = 0u8;
    if (eff.0 & DROPEFFECT_COPY.0) != 0 {
        bits |= DropEffectMask::COPY.bits();
    }
    if (eff.0 & DROPEFFECT_MOVE.0) != 0 {
        bits |= DropEffectMask::MOVE.bits();
    }
    if (eff.0 & DROPEFFECT_LINK.0) != 0 {
        bits |= DropEffectMask::LINK.bits();
    }
    DropEffectMask::from_bits_truncate(bits)
}

pub(crate) const fn effect_to_win32(effect: DropEffect) -> DROPEFFECT {
    match effect {
        DropEffect::None => DROPEFFECT_NONE,
        DropEffect::Copy => DROPEFFECT_COPY,
        DropEffect::Move => DROPEFFECT_MOVE,
        DropEffect::Link => DROPEFFECT_LINK,
    }
}

pub(crate) const fn mask_to_win32(mask: DropEffectMask) -> DROPEFFECT {
    let mut raw = 0u32;
    if mask.contains(DropEffectMask::COPY) {
        raw |= DROPEFFECT_COPY.0;
    }
    if mask.contains(DropEffectMask::MOVE) {
        raw |= DROPEFFECT_MOVE.0;
    }
    if mask.contains(DropEffectMask::LINK) {
        raw |= DROPEFFECT_LINK.0;
    }
    DROPEFFECT(raw)
}
