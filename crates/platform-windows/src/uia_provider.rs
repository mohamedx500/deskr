//! Lightweight Win32 UI Automation (`IRawElementProviderSimple`) server-side provider (`M4`).

use std::sync::{Arc, Mutex};

use deskr_platform::{AccessibleSurfaceRole, PlatformError};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IRawElementProviderSimple, IRawElementProviderSimple_Impl, IUIAutomation,
    ProviderOptions, ProviderOptions_ServerSideProvider, ProviderOptions_UseComThreading,
    UIA_AutomationIdPropertyId, UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId,
    UIA_GroupControlTypeId, UIA_IsContentElementPropertyId, UIA_IsControlElementPropertyId,
    UIA_IsKeyboardFocusablePropertyId, UIA_LocalizedControlTypePropertyId, UIA_NamePropertyId,
    UIA_PATTERN_ID, UIA_PROPERTY_ID, UIA_PaneControlTypeId, UIA_WindowControlTypeId,
    UiaHostProviderFromHwnd, UiaReturnRawElementProvider, UiaRootObjectId,
};
use windows::Win32::UI::WindowsAndMessaging::WM_GETOBJECT;
use windows_core::{BSTR, Error, IUnknown, Result as CoreResult, implement};

#[derive(Debug, Clone)]
struct AccessibleMetaInner {
    role: AccessibleSurfaceRole,
    name: String,
    localized_role: String,
    automation_id: String,
}

/// Thread-safe accessible metadata shared between a window's `wndproc` and its UIA COM provider.
#[derive(Debug, Clone)]
pub struct AccessibleWindowState {
    inner: Arc<Mutex<AccessibleMetaInner>>,
}

impl AccessibleWindowState {
    /// Initializes accessible metadata for `role` and `title`.
    #[must_use]
    pub fn new(role: AccessibleSurfaceRole, title: &str, automation_id: &str) -> Self {
        let default_localized = default_localized_role(role);
        Self {
            inner: Arc::new(Mutex::new(AccessibleMetaInner {
                role,
                name: title.to_owned(),
                localized_role: default_localized.to_owned(),
                automation_id: automation_id.to_owned(),
            })),
        }
    }

    /// Updates accessible metadata dynamically (e.g., on box rename or Arabic locale switch).
    pub fn update(
        &self,
        role: AccessibleSurfaceRole,
        name: &str,
        localized_role: &str,
        automation_id: &str,
    ) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.role = role;
            guard.name.clear();
            guard.name.push_str(name);
            guard.localized_role.clear();
            guard.localized_role.push_str(if localized_role.is_empty() {
                default_localized_role(role)
            } else {
                localized_role
            });
            guard.automation_id.clear();
            guard.automation_id.push_str(automation_id);
        }
    }
}

const fn default_localized_role(role: AccessibleSurfaceRole) -> &'static str {
    match role {
        AccessibleSurfaceRole::DesktopBox => "Desktop Box",
        AccessibleSurfaceRole::DesktopWidget => "Desktop Widget",
        AccessibleSurfaceRole::ControlCenter => "Control Center",
    }
}

const fn control_type_for_role(role: AccessibleSurfaceRole) -> UIA_CONTROLTYPE_ID {
    match role {
        AccessibleSurfaceRole::DesktopBox => UIA_GroupControlTypeId,
        AccessibleSurfaceRole::DesktopWidget => UIA_PaneControlTypeId,
        AccessibleSurfaceRole::ControlCenter => UIA_WindowControlTypeId,
    }
}

#[implement(IRawElementProviderSimple)]
struct DeskrUiaProvider {
    hwnd_raw: isize,
    meta: Arc<Mutex<AccessibleMetaInner>>,
}

impl IRawElementProviderSimple_Impl for DeskrUiaProvider_Impl {
    fn ProviderOptions(&self) -> CoreResult<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, _patternid: UIA_PATTERN_ID) -> CoreResult<IUnknown> {
        Err(Error::empty())
    }

    fn GetPropertyValue(&self, propertyid: UIA_PROPERTY_ID) -> CoreResult<VARIANT> {
        let snap = self.meta.lock().ok().map(|g| g.clone());
        let Some(meta) = snap else {
            return Ok(VARIANT::default());
        };
        if propertyid == UIA_NamePropertyId {
            return Ok(VARIANT::from(BSTR::from(meta.name.as_str())));
        }
        if propertyid == UIA_ControlTypePropertyId {
            return Ok(VARIANT::from(control_type_for_role(meta.role).0));
        }
        if propertyid == UIA_LocalizedControlTypePropertyId {
            return Ok(VARIANT::from(BSTR::from(meta.localized_role.as_str())));
        }
        if propertyid == UIA_AutomationIdPropertyId {
            return Ok(VARIANT::from(BSTR::from(meta.automation_id.as_str())));
        }
        if propertyid == UIA_IsContentElementPropertyId
            || propertyid == UIA_IsControlElementPropertyId
            || propertyid == UIA_IsKeyboardFocusablePropertyId
        {
            return Ok(VARIANT::from(true));
        }
        Ok(VARIANT::default())
    }

    fn HostRawElementProvider(&self) -> CoreResult<IRawElementProviderSimple> {
        let hwnd = HWND(self.hwnd_raw as *mut std::ffi::c_void);
        // SAFETY: `hwnd` is the valid native window handle owning this server-side UIA provider.
        unsafe { UiaHostProviderFromHwnd(hwnd) }
    }
}

/// Intercepts `WM_GETOBJECT` for `UiaRootObjectId` and returns a `DeskrUiaProvider` COM reference.
pub(crate) fn try_handle_wm_getobject(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    a11y: &AccessibleWindowState,
) -> Option<LRESULT> {
    if msg != WM_GETOBJECT {
        return None;
    }
    if lparam.0 as i32 != UiaRootObjectId {
        return None;
    }
    let provider: IRawElementProviderSimple = DeskrUiaProvider {
        hwnd_raw: hwnd.0 as isize,
        meta: Arc::clone(&a11y.inner),
    }
    .into();
    // SAFETY: `UiaReturnRawElementProvider` marshals `provider` for `WM_GETOBJECT` on `hwnd`.
    Some(unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &provider) })
}

/// Snapshot of UI Automation element properties queried via COM `IUIAutomation::ElementFromHandle`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiaElementSnapshot {
    /// Accessible element `CurrentName`.
    pub name: String,
    /// Accessible `CurrentControlType` integer (`50026` Group, `50032` Window, `50033` Pane).
    pub control_type: i32,
    /// Accessible `CurrentLocalizedControlType`.
    pub localized_control_type: String,
    /// Stable `CurrentAutomationId`.
    pub automation_id: String,
}

/// Queries live UI Automation properties from `raw_hwnd` via the OS `CUIAutomation` client API.
pub fn query_hwnd_uia_snapshot(raw_hwnd: isize) -> Result<UiaElementSnapshot, PlatformError> {
    let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
    let uia: IUIAutomation =
        // SAFETY: Creates in-proc `CUIAutomation` COM client on an initialized apartment thread.
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| PlatformError::OperationFailed(format!("CoCreateInstance(UIA): {e}")))?;
    // SAFETY: Queries UIA element for valid `hwnd` (dispatches `WM_GETOBJECT` if same thread).
    let elem = unsafe { uia.ElementFromHandle(hwnd) }
        .map_err(|e| PlatformError::OperationFailed(format!("ElementFromHandle: {e}")))?;
    // SAFETY: Standard `IUIAutomationElement` current-property getters.
    let name = unsafe { elem.CurrentName() }
        .map_err(|e| PlatformError::OperationFailed(format!("CurrentName: {e}")))?
        .to_string();
    // SAFETY: Reads `CurrentControlType`.
    let ct = unsafe { elem.CurrentControlType() }
        .map_err(|e| PlatformError::OperationFailed(format!("CurrentControlType: {e}")))?
        .0;
    // SAFETY: Reads `CurrentLocalizedControlType`.
    let loc_ct = unsafe { elem.CurrentLocalizedControlType() }
        .map_err(|e| PlatformError::OperationFailed(format!("CurrentLocalizedControlType: {e}")))?
        .to_string();
    // SAFETY: Reads `CurrentAutomationId`.
    let auto_id = unsafe { elem.CurrentAutomationId() }
        .map_err(|e| PlatformError::OperationFailed(format!("CurrentAutomationId: {e}")))?
        .to_string();
    Ok(UiaElementSnapshot {
        name,
        control_type: ct,
        localized_control_type: loc_ct,
        automation_id: auto_id,
    })
}
