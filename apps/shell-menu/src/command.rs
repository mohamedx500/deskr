//! Windows 11 `IExplorerCommand`, `IEnumExplorerCommand`, and `IClassFactory` implementations.

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::{
    CLASS_E_NOAGGREGATION, E_INVALIDARG, E_NOTIMPL, E_POINTER, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{IBindCtx, IClassFactory, IClassFactory_Impl};
use windows::Win32::UI::Shell::{
    ECF_DEFAULT, ECF_HASSUBCOMMANDS, ECF_ISSEPARATOR, ECS_ENABLED, ECS_HIDDEN,
    IEnumExplorerCommand, IEnumExplorerCommand_Impl, IExplorerCommand, IExplorerCommand_Impl,
    IShellItemArray,
};
use windows::core::{BOOL, GUID, HRESULT, Interface, PWSTR, Ref, Result, implement};

use crate::state::{
    DEFAULT_STATE_SUBKEY, RuntimeMenuState, alloc_co_task_pwstr, is_desktop_background_target,
    launch_deskr_command,
};

/// COM CLSID declared in `assets/shell_menu/AppxManifest.xml`.
pub const CLSID_DESKR_DESKTOP_MENU: GUID = GUID::from_u128(0xA9E4D2C1_7B3F_4E8A_9C12_5D6F0E8B4A73);
const CLSID_CMD_CREATE_BOX: GUID = GUID::from_u128(0xA9E4D2C1_7B3F_4E8A_9C12_5D6F0E8B4A74);
const CLSID_CMD_TOGGLE_BOXES: GUID = GUID::from_u128(0xA9E4D2C1_7B3F_4E8A_9C12_5D6F0E8B4A75);
const CLSID_CMD_SETTINGS: GUID = GUID::from_u128(0xA9E4D2C1_7B3F_4E8A_9C12_5D6F0E8B4A76);
const CLSID_CMD_SEPARATOR: GUID = GUID::from_u128(0xA9E4D2C1_7B3F_4E8A_9C12_5D6F0E8B4A77);
const CLSID_CMD_RESTORE: GUID = GUID::from_u128(0xA9E4D2C1_7B3F_4E8A_9C12_5D6F0E8B4A78);

static ACTIVE_OBJECTS: AtomicUsize = AtomicUsize::new(0);

/// Returns `S_OK` when no COM objects or server locks remain active.
pub fn dll_can_unload_now() -> HRESULT {
    if ACTIVE_OBJECTS.load(Ordering::Acquire) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

struct ObjectRefGuard;

impl ObjectRefGuard {
    fn new() -> Self {
        ACTIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for ObjectRefGuard {
    fn drop(&mut self) {
        ACTIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// COM class factory instantiating [`DeskrRootCommand`].
#[implement(IClassFactory)]
pub struct DeskrClassFactory {
    _guard: ObjectRefGuard,
}

impl DeskrClassFactory {
    /// Creates an `IClassFactory` interface pointer for `DllGetClassObject`.
    pub fn create() -> IClassFactory {
        Self {
            _guard: ObjectRefGuard::new(),
        }
        .into()
    }
}

impl IClassFactory_Impl for DeskrClassFactory_Impl {
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    fn CreateInstance(
        &self,
        punkouter: Ref<'_, windows::core::IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> Result<()> {
        if riid.is_null() || ppvobject.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: `ppvobject` was verified non-null above.
        unsafe { *ppvobject = std::ptr::null_mut() };
        if punkouter.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let cmd: IExplorerCommand = DeskrRootCommand::new(DEFAULT_STATE_SUBKEY).into();
        // SAFETY: Delegates standard COM `QueryInterface` for requested `riid`.
        unsafe { cmd.query(riid, ppvobject) }.ok()
    }

    fn LockServer(&self, flock: BOOL) -> Result<()> {
        if flock.as_bool() {
            ACTIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
        } else {
            ACTIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
        }
        Ok(())
    }
}

/// Top-level `Deskr >` cascading submenu command for Windows 11 desktop context menu.
#[implement(IExplorerCommand)]
pub struct DeskrRootCommand {
    state_subkey: String,
    _guard: ObjectRefGuard,
}

impl DeskrRootCommand {
    /// Creates a root command bound to `HKCU\<state_subkey>`.
    pub fn new(state_subkey: impl Into<String>) -> Self {
        Self {
            state_subkey: state_subkey.into(),
            _guard: ObjectRefGuard::new(),
        }
    }
}

impl IExplorerCommand_Impl for DeskrRootCommand_Impl {
    fn GetTitle(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        let state = RuntimeMenuState::load_from(&self.state_subkey);
        alloc_co_task_pwstr(&state.title_root)
    }

    fn GetIcon(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        let state = RuntimeMenuState::load_from(&self.state_subkey);
        alloc_co_task_pwstr(&state.icon_spec)
    }

    fn GetToolTip(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID_DESKR_DESKTOP_MENU)
    }

    fn GetState(
        &self,
        psiitemarray: Ref<'_, IShellItemArray>,
        _foktobeslow: BOOL,
    ) -> Result<u32> {
        let state = RuntimeMenuState::load_from(&self.state_subkey);
        if !state.is_host_alive() {
            return Ok(ECS_HIDDEN.0 as u32);
        }
        if !is_desktop_background_target(psiitemarray.as_ref()) {
            return Ok(ECS_HIDDEN.0 as u32);
        }
        Ok(ECS_ENABLED.0 as u32)
    }

    fn Invoke(
        &self,
        _psiitemarray: Ref<'_, IShellItemArray>,
        _pbc: Ref<'_, IBindCtx>,
    ) -> Result<()> {
        Ok(())
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_HASSUBCOMMANDS.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        let state = RuntimeMenuState::load_from(&self.state_subkey);
        let cmds: Vec<IExplorerCommand> = vec![
            DeskrSubCommand::new(SubAction::CreateBox, &state).into(),
            DeskrSubCommand::new(SubAction::ToggleBoxes, &state).into(),
            DeskrSubCommand::new(SubAction::Settings, &state).into(),
            DeskrSubCommand::new(SubAction::Separator, &state).into(),
            DeskrSubCommand::new(SubAction::RestoreDefaults, &state).into(),
        ];
        Ok(DeskrEnumCommands::new(cmds).into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubAction {
    CreateBox,
    ToggleBoxes,
    Settings,
    Separator,
    RestoreDefaults,
}

#[implement(IExplorerCommand)]
struct DeskrSubCommand {
    action: SubAction,
    title: String,
    exe_path: std::path::PathBuf,
    _guard: ObjectRefGuard,
}

impl DeskrSubCommand {
    fn new(action: SubAction, state: &RuntimeMenuState) -> Self {
        let title = match action {
            SubAction::CreateBox => state.title_create_box.clone(),
            SubAction::ToggleBoxes => state.title_toggle_boxes.clone(),
            SubAction::Settings => state.title_settings.clone(),
            SubAction::Separator => String::new(),
            SubAction::RestoreDefaults => state.title_restore_defaults.clone(),
        };
        Self {
            action,
            title,
            exe_path: state.exe_path.clone(),
            _guard: ObjectRefGuard::new(),
        }
    }
}

impl IExplorerCommand_Impl for DeskrSubCommand_Impl {
    fn GetTitle(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        if self.action == SubAction::Separator {
            return Err(E_NOTIMPL.into());
        }
        alloc_co_task_pwstr(&self.title)
    }

    fn GetIcon(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetToolTip(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(match self.action {
            SubAction::CreateBox => CLSID_CMD_CREATE_BOX,
            SubAction::ToggleBoxes => CLSID_CMD_TOGGLE_BOXES,
            SubAction::Settings => CLSID_CMD_SETTINGS,
            SubAction::Separator => CLSID_CMD_SEPARATOR,
            SubAction::RestoreDefaults => CLSID_CMD_RESTORE,
        })
    }

    fn GetState(
        &self,
        _psiitemarray: Ref<'_, IShellItemArray>,
        _foktobeslow: BOOL,
    ) -> Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }

    fn Invoke(
        &self,
        _psiitemarray: Ref<'_, IShellItemArray>,
        _pbc: Ref<'_, IBindCtx>,
    ) -> Result<()> {
        match self.action {
            SubAction::CreateBox => {
                launch_deskr_command(&self.exe_path, &["--desktop-action", "create-box"])
            }
            SubAction::ToggleBoxes => {
                launch_deskr_command(&self.exe_path, &["--desktop-action", "toggle-boxes"])
            }
            SubAction::Settings => {
                launch_deskr_command(&self.exe_path, &["--center", "--tab", "settings"])
            }
            SubAction::RestoreDefaults => {
                launch_deskr_command(&self.exe_path, &["--restore-defaults"])
            }
            SubAction::Separator => Ok(()),
        }
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(if self.action == SubAction::Separator {
            ECF_ISSEPARATOR.0 as u32
        } else {
            ECF_DEFAULT.0 as u32
        })
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IEnumExplorerCommand)]
struct DeskrEnumCommands {
    items: Vec<IExplorerCommand>,
    cursor: AtomicUsize,
    _guard: ObjectRefGuard,
}

impl DeskrEnumCommands {
    fn new(items: Vec<IExplorerCommand>) -> Self {
        Self {
            items,
            cursor: AtomicUsize::new(0),
            _guard: ObjectRefGuard::new(),
        }
    }
}

impl IEnumExplorerCommand_Impl for DeskrEnumCommands_Impl {
    fn Next(
        &self,
        celt: u32,
        puicommand: *mut Option<IExplorerCommand>,
        pceltfetched: *mut u32,
    ) -> HRESULT {
        if puicommand.is_null() {
            return E_POINTER;
        }
        if celt > 1 && pceltfetched.is_null() {
            return E_INVALIDARG;
        }
        let mut fetched = 0u32;
        while fetched < celt {
            let idx = self.cursor.load(Ordering::Relaxed);
            if idx >= self.items.len() {
                break;
            }
            self.cursor.store(idx + 1, Ordering::Relaxed);
            let cmd = self.items[idx].clone();
            // SAFETY: Caller supplies array of at least `celt` `IExplorerCommand*` slots.
            unsafe { std::ptr::write(puicommand.add(fetched as usize), Some(cmd)) };
            fetched += 1;
        }
        if !pceltfetched.is_null() {
            // SAFETY: Non-null caller output slot for fetched item count.
            unsafe { *pceltfetched = fetched };
        }
        if fetched == celt { S_OK } else { S_FALSE }
    }

    fn Skip(&self, celt: u32) -> Result<()> {
        let next = self
            .cursor
            .load(Ordering::Relaxed)
            .saturating_add(celt as usize)
            .min(self.items.len());
        self.cursor.store(next, Ordering::Relaxed);
        Ok(())
    }

    fn Reset(&self) -> Result<()> {
        self.cursor.store(0, Ordering::Relaxed);
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumExplorerCommand> {
        let cloned = DeskrEnumCommands {
            items: self.items.clone(),
            cursor: AtomicUsize::new(self.cursor.load(Ordering::Relaxed)),
            _guard: ObjectRefGuard::new(),
        };
        Ok(cloned.into())
    }
}
