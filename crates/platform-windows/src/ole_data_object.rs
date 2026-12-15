//! Private COM `IDataObject`, `IEnumFORMATETC`, and `IDropSource` implementations.

use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::{
    DATA_S_SAMEFORMATETC, DV_E_FORMATETC, E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, GlobalFree,
    HGLOBAL, OLE_E_ADVISENOTSUPPORTED, POINT, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{
    DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject, IDataObject_Impl,
    IEnumFORMATETC, IEnumFORMATETC_Impl, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT, DROPEFFECT_NONE, ReleaseStgMedium};
use windows::Win32::UI::Shell::{CFSTR_PREFERREDDROPEFFECT, DROPFILES};
use windows_core::{BOOL, Error, HRESULT, Ref, Result as CoreResult, implement};

pub(crate) static LIVE_DATA_OBJECT_COUNT: AtomicUsize = AtomicUsize::new(0);
pub(crate) static LIVE_FORMAT_ENUM_COUNT: AtomicUsize = AtomicUsize::new(0);

static PREFERRED_EFFECT_CF: OnceLock<u16> = OnceLock::new();

pub(crate) fn preferred_drop_effect_cf() -> u16 {
    *PREFERRED_EFFECT_CF.get_or_init(|| {
        // SAFETY: `CFSTR_PREFERREDDROPEFFECT` is a static null-terminated UTF-16 shell constant.
        unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) as u16 }
    })
}

/// Builds a COM `IDataObject` serving `CF_HDROP` (`fWide = TRUE`) and optional `CFSTR_PREFERREDDROPEFFECT`.
pub(crate) fn create_file_drop_data_object(
    paths: &[PathBuf],
    preferred_effect: DROPEFFECT,
) -> IDataObject {
    let mut formats = vec![make_hglobal_format(CF_HDROP.0)];
    if preferred_effect != DROPEFFECT_NONE {
        formats.push(make_hglobal_format(preferred_drop_effect_cf()));
    }
    LIVE_DATA_OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
    FileDropDataObject {
        formats,
        paths: paths.to_vec(),
        preferred_effect: preferred_effect.0,
        extra_set_data: RefCell::new(Vec::new()),
    }
    .into()
}

const fn make_hglobal_format(cf: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: cf,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

#[implement(IDataObject)]
struct FileDropDataObject {
    formats: Vec<FORMATETC>,
    paths: Vec<PathBuf>,
    preferred_effect: u32,
    extra_set_data: RefCell<Vec<(FORMATETC, Vec<u8>)>>,
}

impl Drop for FileDropDataObject {
    fn drop(&mut self) {
        LIVE_DATA_OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
}

impl FileDropDataObject {
    fn matches_format(requested: &FORMATETC, available: &FORMATETC) -> bool {
        requested.cfFormat == available.cfFormat
            && (requested.dwAspect & available.dwAspect) != 0
            && (requested.tymed & available.tymed) != 0
    }

    fn has_format(&self, fmt: &FORMATETC) -> bool {
        if self.formats.iter().any(|f| Self::matches_format(fmt, f)) {
            return true;
        }
        self.extra_set_data
            .borrow()
            .iter()
            .any(|(f, _)| Self::matches_format(fmt, f))
    }
}

impl IDataObject_Impl for FileDropDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> CoreResult<STGMEDIUM> {
        if pformatetcin.is_null() {
            return Err(Error::from(E_INVALIDARG));
        }
        // SAFETY: Null check passed; COM caller supplies a valid `FORMATETC` for this call.
        let fmt = unsafe { &*pformatetcin };
        let hglobal = if fmt.cfFormat == CF_HDROP.0 && (fmt.tymed & TYMED_HGLOBAL.0 as u32) != 0 {
            build_hdrop_hglobal(&self.paths)?
        } else if self.preferred_effect != DROPEFFECT_NONE.0
            && fmt.cfFormat == preferred_drop_effect_cf()
            && (fmt.tymed & TYMED_HGLOBAL.0 as u32) != 0
        {
            build_bytes_hglobal(&self.preferred_effect.to_le_bytes())?
        } else if let Some((_, bytes)) = self
            .extra_set_data
            .borrow()
            .iter()
            .find(|(f, _)| FileDropDataObject::matches_format(fmt, f))
        {
            build_bytes_hglobal(bytes)?
        } else {
            return Err(Error::from(DV_E_FORMATETC));
        };
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: hglobal },
            pUnkForRelease: ManuallyDrop::new(None),
        })
    }

    fn GetDataHere(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> CoreResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        if pformatetc.is_null() {
            return E_INVALIDARG;
        }
        // SAFETY: Null check passed; COM caller supplies a valid `FORMATETC` for this call.
        let fmt = unsafe { &*pformatetc };
        if self.has_format(fmt) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if pformatectin.is_null() || pformatetcout.is_null() {
            return E_INVALIDARG;
        }
        // SAFETY: Both pointers were verified non-null for this synchronous COM call.
        unsafe {
            *pformatetcout = *pformatectin;
            (*pformatetcout).ptd = std::ptr::null_mut();
        }
        DATA_S_SAMEFORMATETC
    }

    fn SetData(
        &self,
        pformatetc: *const FORMATETC,
        pmedium: *const STGMEDIUM,
        frelease: BOOL,
    ) -> CoreResult<()> {
        if pformatetc.is_null() || pmedium.is_null() {
            return Err(Error::from(E_INVALIDARG));
        }
        // SAFETY: Both pointers are non-null for this synchronous COM call.
        let fmt = unsafe { *pformatetc };
        // SAFETY: `pmedium` is non-null.
        let medium = unsafe { &*pmedium };
        if (medium.tymed & TYMED_HGLOBAL.0 as u32) == 0 {
            return Err(Error::from(DV_E_FORMATETC));
        }
        // SAFETY: `medium.tymed` was verified to be `TYMED_HGLOBAL`.
        let hglobal = unsafe { medium.u.hGlobal };
        let bytes = read_hglobal_bytes(hglobal)?;
        if frelease.as_bool() {
            // SAFETY: Caller transferred ownership of `*pmedium` via `frelease = TRUE`.
            unsafe {
                let mut owned = std::ptr::read(pmedium);
                ReleaseStgMedium(&raw mut owned);
            }
        }
        let mut extra = self.extra_set_data.borrow_mut();
        if let Some(existing) = extra.iter_mut().find(|(f, _)| f.cfFormat == fmt.cfFormat) {
            existing.0 = fmt;
            existing.1 = bytes;
        } else {
            extra.push((fmt, bytes));
        }
        Ok(())
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> CoreResult<IEnumFORMATETC> {
        if dwdirection != DATADIR_GET.0 as u32 {
            return Err(Error::from(E_NOTIMPL));
        }
        let mut list = self.formats.clone();
        for (fmt, _) in self.extra_set_data.borrow().iter() {
            if !list.iter().any(|f| f.cfFormat == fmt.cfFormat) {
                list.push(*fmt);
            }
        }
        LIVE_FORMAT_ENUM_COUNT.fetch_add(1, Ordering::Relaxed);
        Ok(FormatEtcEnum {
            formats: list,
            cursor: Cell::new(0),
        }
        .into())
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Ref<'_, IAdviseSink>,
    ) -> CoreResult<u32> {
        Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
    }

    fn DUnadvise(&self, _dwconnection: u32) -> CoreResult<()> {
        Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
    }

    fn EnumDAdvise(&self) -> CoreResult<IEnumSTATDATA> {
        Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
    }
}

#[implement(IEnumFORMATETC)]
struct FormatEtcEnum {
    formats: Vec<FORMATETC>,
    cursor: Cell<usize>,
}

impl Drop for FormatEtcEnum {
    fn drop(&mut self) {
        LIVE_FORMAT_ENUM_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
}

impl IEnumFORMATETC_Impl for FormatEtcEnum_Impl {
    fn Next(&self, celt: u32, rgelt: *mut FORMATETC, pceltfetched: *mut u32) -> HRESULT {
        if rgelt.is_null() || (celt > 1 && pceltfetched.is_null()) {
            return E_INVALIDARG;
        }
        let start = self.cursor.get();
        let avail = self.formats.len().saturating_sub(start);
        let count = avail.min(celt as usize);
        for i in 0..count {
            // SAFETY: Caller guarantees `rgelt` has capacity for at least `celt` elements.
            unsafe {
                *rgelt.add(i) = self.formats[start + i];
            }
        }
        self.cursor.set(start + count);
        if !pceltfetched.is_null() {
            // SAFETY: `pceltfetched` was verified non-null before writing.
            unsafe {
                *pceltfetched = u32::try_from(count).unwrap_or(u32::MAX);
            }
        }
        if count == celt as usize {
            S_OK
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> CoreResult<()> {
        let next = self.cursor.get().saturating_add(celt as usize);
        if next > self.formats.len() {
            self.cursor.set(self.formats.len());
            return Err(Error::from(S_FALSE));
        }
        self.cursor.set(next);
        Ok(())
    }

    fn Reset(&self) -> CoreResult<()> {
        self.cursor.set(0);
        Ok(())
    }

    fn Clone(&self) -> CoreResult<IEnumFORMATETC> {
        LIVE_FORMAT_ENUM_COUNT.fetch_add(1, Ordering::Relaxed);
        Ok(FormatEtcEnum {
            formats: self.formats.clone(),
            cursor: Cell::new(self.cursor.get()),
        }
        .into())
    }
}

fn build_hdrop_hglobal(paths: &[PathBuf]) -> CoreResult<HGLOBAL> {
    let header_len = std::mem::size_of::<DROPFILES>();
    let mut utf16 = Vec::new();
    for path in paths {
        utf16.extend(path.as_os_str().encode_wide());
        utf16.push(0);
    }
    utf16.push(0);
    let total_bytes = header_len + utf16.len() * std::mem::size_of::<u16>();
    // SAFETY: Allocates moveable zero-initialized global memory for OLE `STGMEDIUM`.
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes) }
        .map_err(|_| Error::from(E_OUTOFMEMORY))?;
    // SAFETY: `hglobal` is a freshly allocated valid `HGLOBAL` of `total_bytes`.
    let ptr = unsafe { GlobalLock(hglobal) }.cast::<u8>();
    if ptr.is_null() {
        // SAFETY: Free `hglobal` when `GlobalLock` fails.
        let _ = unsafe { GlobalFree(Some(hglobal)) };
        return Err(Error::from(E_OUTOFMEMORY));
    }
    let header = DROPFILES {
        pFiles: u32::try_from(header_len).unwrap_or(20),
        pt: POINT::default(),
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    // SAFETY: `DROPFILES` is `packed(1)` and `ptr` holds `total_bytes >= header_len + utf16_bytes`.
    unsafe {
        std::ptr::write_unaligned(ptr.cast::<DROPFILES>(), header);
        std::ptr::copy_nonoverlapping(
            utf16.as_ptr().cast::<u8>(),
            ptr.add(header_len),
            utf16.len() * 2,
        );
        let _ = GlobalUnlock(hglobal);
    }
    Ok(hglobal)
}

fn build_bytes_hglobal(bytes: &[u8]) -> CoreResult<HGLOBAL> {
    // SAFETY: Allocates moveable zero-initialized global memory sized for `bytes`.
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len().max(1)) }
        .map_err(|_| Error::from(E_OUTOFMEMORY))?;
    // SAFETY: `hglobal` is a valid global handle.
    let ptr = unsafe { GlobalLock(hglobal) }.cast::<u8>();
    if ptr.is_null() {
        // SAFETY: Free `hglobal` on lock failure.
        let _ = unsafe { GlobalFree(Some(hglobal)) };
        return Err(Error::from(E_OUTOFMEMORY));
    }
    // SAFETY: `ptr` holds at least `bytes.len()` writable bytes.
    unsafe {
        if !bytes.is_empty() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        }
        let _ = GlobalUnlock(hglobal);
    }
    Ok(hglobal)
}

fn read_hglobal_bytes(hglobal: HGLOBAL) -> CoreResult<Vec<u8>> {
    // SAFETY: `GlobalSize` safely inspects a caller-supplied `HGLOBAL`.
    let size = unsafe { GlobalSize(hglobal) };
    if size == 0 {
        return Ok(Vec::new());
    }
    // SAFETY: `hglobal` is non-empty and locked read-only until `GlobalUnlock` below.
    let ptr = unsafe { GlobalLock(hglobal) }.cast::<u8>();
    if ptr.is_null() {
        return Err(Error::from(E_OUTOFMEMORY));
    }
    // SAFETY: `ptr` points to `size` bytes while locked.
    let slice = unsafe { std::slice::from_raw_parts(ptr, size) };
    let out = slice.to_vec();
    // SAFETY: Matches `GlobalLock` above.
    let _ = unsafe { GlobalUnlock(hglobal) };
    Ok(out)
}
