//! Panic-safe COM TAP (`IClassFactory`, `IObjectWithSite`, `IVisualTreeServiceCallback2`)
//! instantiated inside `explorer.exe` and `StartMenuExperienceHost.exe` by `InitializeXamlDiagnosticsEx`.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{
    CLASS_E_NOAGGREGATION, E_FAIL, E_NOINTERFACE, E_POINTER, S_FALSE, S_OK,
};
use windows::core::{BOOL, GUID, HRESULT};

use crate::pipe_client::spawn_pipe_worker;
use crate::styler::SharedStyler;
use crate::ui_dispatch::UiDispatcherSlot;
use crate::xaml_om::{
    ComPtr, IClassFactoryVtbl, IID_ICLASSFACTORY, IID_IOBJECTWITHSITE, IID_IUNKNOWN,
    IID_IVISUALTREESERVICE3, IID_IVISUALTREESERVICECALLBACK, IID_IVISUALTREESERVICECALLBACK2,
    IID_IXAMLDIAGNOSTICS, IObjectWithSiteVtbl, IUnknownVtbl, IVisualTreeService3Vtbl,
    IVisualTreeServiceCallback2Vtbl, IXamlDiagnosticsVtbl, InstanceHandle, ParentChildRelation,
    RawBstr, VisualElement, VisualMutationType, bstr_to_string, free_raw_bstr, query_interface,
};

/// Global live COM object + worker-thread reference count used by `DllCanUnloadNow`.
pub static ACTIVE_OBJECTS: AtomicU32 = AtomicU32::new(0);

/// COM `IClassFactory` creating [`DeskrTapSite`] instances.
#[repr(C)]
pub struct TapClassFactory {
    vtbl: *const IClassFactoryVtbl,
    refs: AtomicU32,
}

static FACTORY_VTBL: IClassFactoryVtbl = IClassFactoryVtbl {
    base: IUnknownVtbl {
        QueryInterface: factory_qi,
        AddRef: factory_add_ref,
        Release: factory_release,
    },
    CreateInstance: factory_create_instance,
    LockServer: factory_lock_server,
};

impl TapClassFactory {
    pub fn new_raw() -> *mut c_void {
        ACTIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
        let obj = Box::new(Self {
            vtbl: &raw const FACTORY_VTBL,
            refs: AtomicU32::new(1),
        });
        Box::into_raw(obj).cast::<c_void>()
    }
}

unsafe extern "system" fn factory_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if this.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        // SAFETY: Valid non-null out-pointer and IID pointer.
        unsafe {
            *ppv = std::ptr::null_mut();
            let iid = *riid;
            if iid == IID_IUNKNOWN || iid == IID_ICLASSFACTORY {
                factory_add_ref(this);
                *ppv = this;
                S_OK
            } else {
                E_NOINTERFACE
            }
        }
    }))
    .unwrap_or(E_FAIL)
}

unsafe extern "system" fn factory_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live heap-allocated `TapClassFactory`.
    let obj = unsafe { &*(this.cast::<TapClassFactory>()) };
    obj.refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "system" fn factory_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live heap-allocated `TapClassFactory`.
    let prev = unsafe {
        (&*(this.cast::<TapClassFactory>()))
            .refs
            .fetch_sub(1, Ordering::AcqRel)
    };
    let next = prev.saturating_sub(1);
    if next == 0 {
        // SAFETY: Reference count reached 0; destroy Box once.
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            drop(Box::from_raw(this.cast::<TapClassFactory>()));
        }));
        ACTIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
    }
    next
}

unsafe extern "system" fn factory_create_instance(
    _this: *mut c_void,
    outer: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        // SAFETY: Valid non-null out-pointer.
        unsafe { *ppv = std::ptr::null_mut() };
        if !outer.is_null() {
            return CLASS_E_NOAGGREGATION;
        }
        let site = DeskrTapSite::new_raw();
        // SAFETY: `site` is a freshly allocated `DeskrTapSite` with refcount 1.
        let hr = unsafe { site_qi(site, riid, ppv) };
        // SAFETY: Drop our creation reference (caller owns the ref from `site_qi` on success).
        unsafe { site_release(site) };
        hr
    }))
    .unwrap_or(E_FAIL)
}

unsafe extern "system" fn factory_lock_server(_this: *mut c_void, lock: BOOL) -> HRESULT {
    if lock.as_bool() {
        ACTIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
    } else {
        ACTIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
    }
    S_OK
}

/// Multi-interface COM object implementing BOTH `IObjectWithSite` (primary vtable at offset 0)
/// AND `IVisualTreeServiceCallback2` (secondary vtable at offset 8).
#[repr(C)]
pub struct DeskrTapSite {
    site_vtbl: *const IObjectWithSiteVtbl,
    cb_vtbl: *const IVisualTreeServiceCallback2Vtbl,
    refs: AtomicU32,
    shutdown: Arc<AtomicBool>,
    styler: Arc<SharedStyler>,
    dispatcher: Arc<UiDispatcherSlot>,
    diag: Mutex<Option<Arc<ComPtr<IXamlDiagnosticsVtbl>>>>,
}

static SITE_VTBL: IObjectWithSiteVtbl = IObjectWithSiteVtbl {
    base: IUnknownVtbl {
        QueryInterface: site_qi,
        AddRef: site_add_ref,
        Release: site_release,
    },
    SetSite: site_set_site,
    GetSite: site_get_site,
};

static CB_VTBL: IVisualTreeServiceCallback2Vtbl = IVisualTreeServiceCallback2Vtbl {
    base: IUnknownVtbl {
        QueryInterface: cb_qi,
        AddRef: cb_add_ref,
        Release: cb_release,
    },
    OnVisualTreeChange: cb_on_visual_tree_change,
    OnElementStateChanged: cb_on_element_state_changed,
};

impl DeskrTapSite {
    pub fn new_raw() -> *mut c_void {
        ACTIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
        let obj = Box::new(Self {
            site_vtbl: &raw const SITE_VTBL,
            cb_vtbl: &raw const CB_VTBL,
            refs: AtomicU32::new(1),
            shutdown: Arc::new(AtomicBool::new(false)),
            styler: Arc::new(SharedStyler::default()),
            dispatcher: Arc::new(UiDispatcherSlot::default()),
            diag: Mutex::new(None),
        });
        Box::into_raw(obj).cast::<c_void>()
    }

    /// Returns the secondary `IVisualTreeServiceCallback2*` interface pointer for this object.
    ///
    /// # Safety
    /// `site_ptr` must be a valid non-null `DeskrTapSite` pointer.
    pub unsafe fn callback_iface(site_ptr: *mut DeskrTapSite) -> *mut c_void {
        // SAFETY: `cb_vtbl` is the second field inside `#[repr(C)] DeskrTapSite`.
        unsafe { (&raw mut (*site_ptr).cb_vtbl).cast::<c_void>() }
    }

    /// Converts an `IVisualTreeServiceCallback2*` back to the owning `*mut DeskrTapSite`.
    ///
    /// # Safety
    /// `cb_ptr` must have been produced by `DeskrTapSite::callback_iface`.
    unsafe fn from_callback_iface(cb_ptr: *mut c_void) -> *mut DeskrTapSite {
        let offset = std::mem::offset_of!(DeskrTapSite, cb_vtbl);
        // SAFETY: Reverses the field offset within `DeskrTapSite`.
        unsafe { cb_ptr.cast::<u8>().sub(offset).cast::<DeskrTapSite>() }
    }
}

unsafe extern "system" fn site_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if this.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        // SAFETY: Valid COM pointers.
        unsafe {
            *ppv = std::ptr::null_mut();
            let iid = *riid;
            if iid == IID_IUNKNOWN || iid == IID_IOBJECTWITHSITE {
                site_add_ref(this);
                *ppv = this;
                S_OK
            } else if iid == IID_IVISUALTREESERVICECALLBACK
                || iid == IID_IVISUALTREESERVICECALLBACK2
            {
                site_add_ref(this);
                *ppv = DeskrTapSite::callback_iface(this.cast::<DeskrTapSite>());
                S_OK
            } else {
                E_NOINTERFACE
            }
        }
    }))
    .unwrap_or(E_FAIL)
}

unsafe extern "system" fn site_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live `DeskrTapSite`.
    let obj = unsafe { &*(this.cast::<DeskrTapSite>()) };
    obj.refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "system" fn site_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live `DeskrTapSite`.
    let prev = unsafe {
        (&*(this.cast::<DeskrTapSite>()))
            .refs
            .fetch_sub(1, Ordering::AcqRel)
    };
    let next = prev.saturating_sub(1);
    if next == 0 {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: Reference count hit 0; drop Box once.
            unsafe { drop(Box::from_raw(this.cast::<DeskrTapSite>())) };
        }));
        ACTIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
    }
    next
}

unsafe extern "system" fn cb_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if this.is_null() {
        return E_POINTER;
    }
    // SAFETY: Adjusts secondary vtable pointer back to base `DeskrTapSite`.
    let base = unsafe { DeskrTapSite::from_callback_iface(this).cast::<c_void>() };
    // SAFETY: Delegates to `site_qi`.
    unsafe { site_qi(base, riid, ppv) }
}

unsafe extern "system" fn cb_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: Adjusts secondary vtable pointer back to base `DeskrTapSite`.
    let base = unsafe { DeskrTapSite::from_callback_iface(this).cast::<c_void>() };
    // SAFETY: Delegates to `site_add_ref`.
    unsafe { site_add_ref(base) }
}

unsafe extern "system" fn cb_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: Adjusts secondary vtable pointer back to base `DeskrTapSite`.
    let base = unsafe { DeskrTapSite::from_callback_iface(this).cast::<c_void>() };
    // SAFETY: Delegates to `site_release`.
    unsafe { site_release(base) }
}

unsafe extern "system" fn site_set_site(this: *mut c_void, punk_site: *mut c_void) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if this.is_null() {
            return E_POINTER;
        }
        let site_ptr = this.cast::<DeskrTapSite>();
        // SAFETY: `this` is a valid `DeskrTapSite`.
        let site = unsafe { &*site_ptr };

        if punk_site.is_null() {
            site.shutdown.store(true, Ordering::Release);
            site.styler.wake_for_shutdown();
            if let Ok(mut g) = site.diag.lock() {
                *g = None;
            }
            return S_OK;
        }

        // SAFETY: Query `IXamlDiagnostics` and `IVisualTreeService3` from the host site.
        let diag = match unsafe {
            query_interface::<IXamlDiagnosticsVtbl>(punk_site, &IID_IXAMLDIAGNOSTICS)
        } {
            Ok(d) => d,
            Err(hr) => return hr,
        };
        // SAFETY: Query `IVisualTreeService3` from the same site.
        let vts = match unsafe {
            query_interface::<IVisualTreeService3Vtbl>(punk_site, &IID_IVISUALTREESERVICE3)
        } {
            Ok(v) => v,
            Err(hr) => return hr,
        };

        let mut init_bstr: RawBstr = std::ptr::null_mut();
        // SAFETY: Reads `wszInitializationData` passed to `InitializeXamlDiagnosticsEx`.
        let init_hr =
            unsafe { (diag.vtbl().GetInitializationData)(diag.as_raw(), &raw mut init_bstr) };
        let init_data = if init_hr.is_ok() {
            // SAFETY: `init_bstr` was allocated by `IXamlDiagnostics::GetInitializationData`.
            let s = unsafe { bstr_to_string(init_bstr) };
            // SAFETY: Frees `init_bstr` returned by COM out-parameter.
            unsafe { free_raw_bstr(init_bstr) };
            s
        } else {
            String::new()
        };

        // AddRef `DeskrTapSite` for the worker thread so our callback stays alive until Unadvise.
        // SAFETY: Increments COM reference count for transfer into worker thread.
        unsafe { site_add_ref(this) };
        // SAFETY: Secondary callback interface pointer valid while refcount > 0.
        let cb_raw = unsafe { DeskrTapSite::callback_iface(site_ptr) };

        let diag_arc = Arc::new(diag);
        site.dispatcher.capture_from_diagnostics(&diag_arc);

        if let Ok(mut g) = site.diag.lock() {
            *g = Some(Arc::clone(&diag_arc));
        }

        // SAFETY: Transfers owned refcounted `this` + secondary `cb_raw` to background pipe worker.
        unsafe {
            spawn_pipe_worker(
                init_data,
                diag_arc,
                Arc::new(vts),
                this,
                cb_raw,
                Arc::clone(&site.styler),
                Arc::clone(&site.dispatcher),
                Arc::clone(&site.shutdown),
            );
        }

        S_OK
    }))
    .unwrap_or(E_FAIL)
}

unsafe extern "system" fn site_get_site(
    this: *mut c_void,
    riid: *const GUID,
    ppv_site: *mut *mut c_void,
) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if this.is_null() || riid.is_null() || ppv_site.is_null() {
            return E_POINTER;
        }
        // SAFETY: Valid out-pointer.
        unsafe { *ppv_site = std::ptr::null_mut() };
        // SAFETY: Valid `DeskrTapSite`.
        let site = unsafe { &*(this.cast::<DeskrTapSite>()) };
        let Ok(g) = site.diag.lock() else {
            return E_FAIL;
        };
        let Some(ref d) = *g else {
            return E_FAIL;
        };
        // SAFETY: Queries stored `IXamlDiagnostics` site for requested `riid`.
        unsafe {
            let vtbl = *(d.as_raw().cast::<*const IUnknownVtbl>());
            ((*vtbl).QueryInterface)(d.as_raw(), riid, ppv_site)
        }
    }))
    .unwrap_or(E_FAIL)
}

unsafe extern "system" fn cb_on_visual_tree_change(
    this: *mut c_void,
    relation: ParentChildRelation,
    element: VisualElement,
    mutation_type: i32,
) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if this.is_null() {
            return S_OK;
        }
        // SAFETY: Converts secondary callback pointer back to `DeskrTapSite`.
        let site = unsafe { &*DeskrTapSite::from_callback_iface(this) };
        site.dispatcher.capture_from_current_ui_thread();
        let is_add = mutation_type == VisualMutationType::Add as i32;
        // SAFETY: Borrowed `BSTR`s owned by `Windows.UI.Xaml.dll` for the duration of callback.
        let type_name = unsafe { bstr_to_string(element.Type) };
        // SAFETY: Borrowed `BSTR` owned by `Windows.UI.Xaml.dll` for the duration of callback.
        let name = unsafe { bstr_to_string(element.Name) };
        site.styler.record_mutation(
            relation.Parent,
            element.Handle,
            relation.ChildIndex,
            type_name,
            name,
            element.NumChildren,
            is_add,
        );
        S_OK
    }))
    .unwrap_or(S_OK)
}

unsafe extern "system" fn cb_on_element_state_changed(
    _this: *mut c_void,
    _element: InstanceHandle,
    _element_state: i32,
    _context: *const u16,
) -> HRESULT {
    S_OK
}

/// Releases one COM reference on a raw `DeskrTapSite*` from the worker thread during teardown.
///
/// # Safety
/// Must match a prior `site_add_ref` on `site_raw`.
pub unsafe fn release_site_ref(site_raw: *mut c_void) {
    // SAFETY: Matches `site_add_ref` called before spawning the worker thread.
    unsafe { site_release(site_raw) };
}

/// Returns `S_OK` when safe to unload DLL, `S_FALSE` while any COM object or worker thread is active.
pub fn dll_can_unload_now_impl() -> HRESULT {
    if ACTIVE_OBJECTS.load(Ordering::Acquire) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
