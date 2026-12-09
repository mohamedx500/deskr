//! Exact Windows SDK `xamlOM.h` (10.0.26100.0) COM bindings for `InitializeXamlDiagnosticsEx`,
//! `IXamlDiagnostics`, `IVisualTreeService3`, and `IVisualTreeServiceCallback2`.
#![allow(non_snake_case, dead_code)]

use std::ffi::c_void;

use windows::Win32::Foundation::{RECT, SysAllocString, SysFreeString, SysStringLen};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, GUID, HRESULT, HSTRING, PCWSTR, s, w};

/// `IUnknown` IID.
pub const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
/// `IInspectable` IID (`inspectable.h`).
pub const IID_IINSPECTABLE: GUID = GUID::from_u128(0xaf86e2e0_b12d_4c6a_9c5a_d7aa65101e90);
/// `IClassFactory` IID.
pub const IID_ICLASSFACTORY: GUID = GUID::from_u128(0x00000001_0000_0000_c000_000000000046);
/// `IObjectWithSite` IID.
pub const IID_IOBJECTWITHSITE: GUID = GUID::from_u128(0xfc4801a3_2ba9_11cf_a229_00aa003d7352);
/// `IVisualTreeServiceCallback` IID (`xamlOM.h`).
pub const IID_IVISUALTREESERVICECALLBACK: GUID =
    GUID::from_u128(0xaa7a8931_80e4_4fec_8f3b_553f87b4966e);
/// `IVisualTreeServiceCallback2` IID (`xamlOM.h`).
pub const IID_IVISUALTREESERVICECALLBACK2: GUID =
    GUID::from_u128(0xbad9eb88_ae77_4397_b948_5fa2db0a19ea);
/// `IVisualTreeService` IID (`xamlOM.h`).
pub const IID_IVISUALTREESERVICE: GUID = GUID::from_u128(0xa593b11a_d17f_48bb_8f66_83910731c8a5);
/// `IXamlDiagnostics` IID (`xamlOM.h`).
pub const IID_IXAMLDIAGNOSTICS: GUID = GUID::from_u128(0x18c9e2b6_3f43_4116_9f2b_ff935d7770d2);
/// `IVisualTreeService2` IID (`xamlOM.h`).
pub const IID_IVISUALTREESERVICE2: GUID = GUID::from_u128(0x130f5136_ec43_4f61_89c7_9801a36d2e95);
/// `IVisualTreeService3` IID (`xamlOM.h`).
pub const IID_IVISUALTREESERVICE3: GUID = GUID::from_u128(0x0e79c6e0_85a0_4be8_b41a_655cf1fd19bd);
/// `Windows.UI.Xaml.IUIElement` IID (`windows.ui.xaml.h`).
pub const IID_IUIELEMENT: GUID = GUID::from_u128(0x676d0be9_b65c_41c6_ba40_58cf87f201c1);
/// `Windows.UI.Xaml.IUIElementStatics` IID (`windows.ui.xaml.h`).
pub const IID_IUIELEMENTSTATICS: GUID = GUID::from_u128(0x58d3573b_f52c_45be_988b_a5869564873c);
/// `Windows.UI.Xaml.IUIElement10` IID (`windows.ui.xaml.h`).
pub const IID_IUIELEMENT10: GUID = GUID::from_u128(0xd531c629_ad2c_5f6b_adcf_fb87287d18d7);
/// `Windows.UI.Xaml.Input.IPointerEventHandler` IID (`windows.ui.xaml.input.h`).
pub const IID_IPOINTEREVENTHANDLER: GUID = GUID::from_u128(0xe4385929_c004_4bcf_8970_359486e39f88);
/// WinRT parameterized IID for `Windows.Foundation.IReference<Windows.UI.Xaml.Input.PointerEventHandler>`.
pub const IID_IREFERENCE_POINTEREVENTHANDLER: GUID =
    GUID::from_u128(0xe33644c8_e0e0_5645_8722_60066c85873c);
/// `Windows.UI.Xaml.Input.IPointerRoutedEventArgs` IID (`windows.ui.xaml.input.h`).
pub const IID_IPOINTERROUTEDEVENTARGS: GUID =
    GUID::from_u128(0xda628f0a_9752_49e2_bde2_49eccab9194d);
/// `Windows.UI.Input.IPointerPoint` IID (`windows.ui.input.h`).
pub const IID_IPOINTERPOINT: GUID = GUID::from_u128(0xe995317d_7296_42d9_8233_c5be73b74a4a);
/// `Windows.UI.Xaml.Input.IFocusManagerStatics` IID (`windows.ui.xaml.input.h`).
pub const IID_IFOCUSMANAGERSTATICS: GUID = GUID::from_u128(0x1eccd326_8182_4482_826a_0918e9ed9af7);
/// `Windows.UI.Xaml.Input.IFocusManagerStatics7` IID (`windows.ui.xaml.input.h`).
pub const IID_IFOCUSMANAGERSTATICS7: GUID =
    GUID::from_u128(0x95d6fa97_f0fc_5c32_b29d_07c04ec966b0);
/// `Windows.UI.Xaml.Controls.ITextBlock` IID (`windows.ui.xaml.controls.h`).
pub const IID_ITEXTBLOCK: GUID = GUID::from_u128(0xae2d9271_3b4a_45fc_8468_f7949548f4d5);
/// `Windows.UI.Xaml.Controls.IGrid` IID (`windows.ui.xaml.controls.h`).
pub const IID_IGRID: GUID = GUID::from_u128(0xfd104460_2e15_4ba3_8b8f_fa693a4161e9);
/// `Windows.UI.Xaml.Controls.IGrid2` IID (`windows.ui.xaml.controls.h`).
pub const IID_IGRID2: GUID = GUID::from_u128(0xf76efa41_380e_45db_be87_9e1326ba4b57);
/// `Windows.UI.Xaml.Controls.IRowDefinition` IID (`windows.ui.xaml.controls.h`).
pub const IID_IROWDEFINITION: GUID = GUID::from_u128(0x4abae829_d80c_4a5e_a48c_f8b3d3b6533d);
/// `Windows.UI.Xaml.Controls.IColumnDefinition` IID (`windows.ui.xaml.controls.h`).
pub const IID_ICOLUMNDEFINITION: GUID = GUID::from_u128(0xf7f1b229_f024_467f_970a_7e705615db7b);
/// `Windows.UI.Xaml.Controls.IItemsWrapGrid` IID (`windows.ui.xaml.controls.h`).
pub const IID_IITEMSWRAPGRID: GUID = GUID::from_u128(0xddfe6b5f_ba88_4a7d_8a5b_e58caf0f4e2d);
/// `Windows.UI.Xaml.Controls.IScrollViewer` IID (`windows.ui.xaml.controls.h`).
pub const IID_ISCROLLVIEWER: GUID = GUID::from_u128(0x64e9be00_4dc1_493d_abe7_cbd3c577490d);
/// `Windows.UI.Xaml.Media.ICompositeTransform` IID (`windows.ui.xaml.media.h`).
pub const IID_ICOMPOSITETRANSFORM: GUID = GUID::from_u128(0xc8a4385b_f24a_4701_a265_a78846f142b9);
/// `Windows.UI.Xaml.Automation.Peers.IFrameworkElementAutomationPeerStatics` IID.
pub const IID_IFRAMEWORKELEMENTAUTOMATIONPEERSTATICS: GUID =
    GUID::from_u128(0xb9c0b997_2820_44a1_a5a8_9b801edc269e);
/// `Windows.UI.Xaml.Automation.Peers.IAutomationPeer` IID.
pub const IID_IAUTOMATIONPEER: GUID = GUID::from_u128(0x35aac87a_62ee_4d3e_a24c_2bc8432d68b7);
/// `Windows.UI.Xaml.Automation.Provider.IInvokeProvider` IID.
pub const IID_IINVOKEPROVIDER: GUID = GUID::from_u128(0xf7d1a187_b13c_4540_b09e_6778e2dc9ba5);
/// `Windows.UI.Xaml.IFrameworkElement` IID (`windows.ui.xaml.h`).
pub const IID_IFRAMEWORKELEMENT: GUID = GUID::from_u128(0xa391d09b_4a99_4b7c_9d8d_6fa5d01f6fbf);
/// `Windows.UI.Xaml.Media.IGeneralTransform` IID (`windows.ui.xaml.media.h`).
pub const IID_IGENERALTRANSFORM: GUID = GUID::from_u128(0xa06798b7_a2ec_415f_ade2_eade9333f2c7);
/// `Windows.UI.Xaml.ISizeChangedEventHandler` IID (`windows.ui.xaml.h`).
pub const IID_ISIZECHANGEDEVENTHANDLER: GUID =
    GUID::from_u128(0x1115b13c_25d2_480b_89dc_eb3dcbd6b7fa);
/// `Windows.Foundation.IEventHandler<IInspectable*>` IID (`windows.ui.xaml.h`).
pub const IID_IEVENTHANDLER_INSPECTABLE: GUID =
    GUID::from_u128(0xc50898f6_c536_5f47_8583_8b2c2438a13b);
/// `IAgileObject` IID (`objidlbase.h`).
pub const IID_IAGILEOBJECT: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
/// `Windows.UI.Xaml.Media.ICompositionTargetStatics` IID (`windows.ui.xaml.media.h`).
pub const IID_ICOMPOSITIONTARGETSTATICS: GUID =
    GUID::from_u128(0x2b1af03d_1ed2_4b59_bd00_7594ee92832b);
/// `Windows.UI.Xaml.Media.IBrush` IID (`windows.ui.xaml.media.h`).
pub const IID_IBRUSH: GUID = GUID::from_u128(0x8806a321_1e06_422c_a1cc_01696559e021);
/// `Windows.UI.Xaml.Media.ISolidColorBrush` IID (`windows.ui.xaml.media.h`).
pub const IID_ISOLIDCOLORBRUSH: GUID = GUID::from_u128(0x9d850850_66f3_48df_9a8f_824bd5e070af);
/// `Windows.UI.Xaml.Media.IAcrylicBrush` IID (`windows.ui.xaml.media.h`).
pub const IID_IACRYLICBRUSH: GUID = GUID::from_u128(0x79bbcf4e_cd66_4f1b_a8b6_cd6d2977c18d);
/// `Windows.UI.Xaml.Media.IAcrylicBrush2` IID (`windows.ui.xaml.media.h`).
pub const IID_IACRYLICBRUSH2: GUID = GUID::from_u128(0xc9645383_b19e_5ac0_86ff_3d90506dbcda);
/// `Windows.UI.Xaml.Media.IXamlCompositionBrushBase` IID (`windows.ui.xaml.media.h`).
pub const IID_IXAMLCOMPOSITIONBRUSHBASE: GUID =
    GUID::from_u128(0x03e432d9_b35c_4a79_811c_c5652004da0e);
/// `Windows.UI.Xaml.Media.IXamlCompositionBrushBaseProtected` IID (`windows.ui.xaml.media.h`).
pub const IID_IXAMLCOMPOSITIONBRUSHBASEPROTECTED: GUID =
    GUID::from_u128(0x1513f3d8_0457_4e1c_ad77_11c1d9879743);
/// `Windows.UI.Xaml.Media.IGradientBrush` IID (`windows.ui.xaml.media.h`).
pub const IID_IGRADIENTBRUSH: GUID = GUID::from_u128(0x2166e69f_935a_4191_8e3c_1c8dfdfcdc78);
/// `Windows.UI.Xaml.Media.IGradientStop` IID (`windows.ui.xaml.media.h`).
pub const IID_IGRADIENTSTOP: GUID = GUID::from_u128(0x665f44fe_2e59_4c4a_ab53_076a100ccd81);
/// `Windows.UI.Xaml.Media.ILinearGradientBrush` IID (`windows.ui.xaml.media.h`).
pub const IID_ILINEARGRADIENTBRUSH: GUID = GUID::from_u128(0x8e96d16b_bb84_4c6f_9dbf_9d6c5c6d9c39);
/// `Windows.UI.Xaml.Hosting.IElementCompositionPreviewStatics` IID (`windows.ui.xaml.hosting.h`).
pub const IID_IELEMENTCOMPOSITIONPREVIEWSTATICS: GUID =
    GUID::from_u128(0x08c92b38_ec99_4c55_bc85_a1c180b27646);
/// `Windows.UI.Xaml.Hosting.IElementCompositionPreviewStatics2` IID (`windows.ui.xaml.hosting.h`).
pub const IID_IELEMENTCOMPOSITIONPREVIEWSTATICS2: GUID =
    GUID::from_u128(0x24148fbb_23d6_4f37_ba0c_0733e799722d);
/// `Windows.UI.Xaml.IDependencyObject2` IID (`windows.ui.xaml.h` 10.0.26100.0).
pub const IID_IDEPENDENCYOBJECT2: GUID = GUID::from_u128(0x29fed85d_3d22_43a1_add0_17027c08b212);
/// `Windows.UI.Xaml.IDependencyPropertyChangedCallback` IID (`windows.ui.xaml.h` 10.0.26100.0).
pub const IID_IDEPENDENCYPROPERTYCHANGEDCALLBACK: GUID =
    GUID::from_u128(0x45883d16_27bf_4bc1_ac26_94c1601f3a49);

/// Deskr XAML Diagnostics TAP CLSID (`{D5E4C91A-7B2F-4F4E-9A1D-8E3B5C7F2041}`).
pub const CLSID_DESKR_XAML_TAP: GUID = GUID::from_u128(0xd5e4c91a_7b2f_4f4e_9a1d_8e3b5c7f2041);

/// `InstanceHandle` (`MIDL_uhyper` = `u64`).
pub type InstanceHandle = u64;
/// Raw Win32 `BSTR` pointer.
pub type RawBstr = *mut u16;

/// `VisualMutationType` from `xamlOM.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualMutationType {
    Add = 0,
    Remove = 1,
}

/// `BaseValueSource` from `xamlOM.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseValueSource {
    Unknown = 0,
    Default = 1,
    BuiltInStyle = 2,
    Style = 3,
    Local = 4,
    Inherited = 5,
    DefaultStyleTrigger = 6,
    TemplateTrigger = 7,
    StyleTrigger = 8,
    ImplicitStyleReference = 9,
    ParentTemplate = 10,
    ParentTemplateTrigger = 11,
    Animation = 12,
    Coercion = 13,
    VisualState = 14,
}

/// `SourceInfo` from `xamlOM.h` (32 bytes on x64).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SourceInfo {
    pub FileName: RawBstr,
    pub LineNumber: u32,
    pub ColumnNumber: u32,
    pub CharPosition: u32,
    pub Hash: RawBstr,
}

/// `ParentChildRelation` from `xamlOM.h` (24 bytes on x64).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParentChildRelation {
    pub Parent: InstanceHandle,
    pub Child: InstanceHandle,
    pub ChildIndex: u32,
}

/// `VisualElement` from `xamlOM.h` (64 bytes on x64).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VisualElement {
    pub Handle: InstanceHandle,
    pub SrcInfo: SourceInfo,
    pub Type: RawBstr,
    pub Name: RawBstr,
    pub NumChildren: u32,
}

/// `PropertyChainSource` from `xamlOM.h` (64 bytes on x64).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PropertyChainSource {
    pub Handle: InstanceHandle,
    pub TargetType: RawBstr,
    pub Name: RawBstr,
    pub Source: i32,
    pub SrcInfo: SourceInfo,
}

/// `PropertyChainValue` from `xamlOM.h` (80 bytes on x64).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PropertyChainValue {
    pub Index: u32,
    pub Type: RawBstr,
    pub DeclaringType: RawBstr,
    pub ValueType: RawBstr,
    pub ItemType: RawBstr,
    pub Value: RawBstr,
    pub Overridden: BOOL,
    pub MetadataBits: i64,
    pub PropertyName: RawBstr,
    pub PropertyChainIndex: u32,
}

/// Generic `IUnknown` vtable header.
#[repr(C)]
pub struct IUnknownVtbl {
    pub QueryInterface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    pub AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
    pub Release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// Generic `IInspectable` vtable (`inspectable.h`: 6 slots).
#[repr(C)]
pub struct IInspectableVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> HRESULT,
    pub GetRuntimeClassName: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetTrustLevel: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

/// `Windows.Foundation.IReference<PointerEventHandler>` vtable (7 slots: `IInspectable` + `get_Value`).
#[repr(C)]
pub struct IReferenceDelegateVtbl {
    pub base: IInspectableVtbl,
    /// Slot 6: `get_Value(IPointerEventHandler** value)`.
    pub get_Value: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

/// `Windows.Foundation.Numerics.Vector2` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct WinRtVector2 {
    pub x: f32,
    pub y: f32,
}

/// `Windows.Foundation.Numerics.Vector3` (12 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct WinRtVector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// `Windows.Foundation.Point` (8 bytes: `{ float X; float Y; }`).
pub type WinRtPoint = windows::Foundation::Point;

/// `Windows.UI.Xaml.Thickness` (32 bytes: 4 `f64`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct WinRtThickness {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// `Windows.UI.Xaml.GridLength` (16 bytes on x64: `DOUBLE Value; GridUnitType GridUnitType;`).
/// `unit_type`: `0 = Auto`, `1 = Pixel`, `2 = Star`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WinRtGridLength {
    pub value: f64,
    pub unit_type: i32,
}

/// `Windows.UI.Color` (4 bytes: `{ A, R, G, B }`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WinRtColor {
    pub a: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl WinRtColor {
    /// Parses `#AARRGGBB` or `#RRGGBB` into a WinRT `Windows.UI.Color`.
    pub fn parse_hex(s: &str) -> Option<Self> {
        let hex = s.trim().strip_prefix('#')?;
        match hex.len() {
            8 => {
                let v = u32::from_str_radix(hex, 16).ok()?;
                Some(Self {
                    a: ((v >> 24) & 0xFF) as u8,
                    r: ((v >> 16) & 0xFF) as u8,
                    g: ((v >> 8) & 0xFF) as u8,
                    b: (v & 0xFF) as u8,
                })
            }
            6 => {
                let v = u32::from_str_radix(hex, 16).ok()?;
                Some(Self {
                    a: 0xFF,
                    r: ((v >> 16) & 0xFF) as u8,
                    g: ((v >> 8) & 0xFF) as u8,
                    b: (v & 0xFF) as u8,
                })
            }
            _ => None,
        }
    }
}

/// `Windows.UI.Xaml.Media.ICompositionTargetStatics` vtable (`windows.ui.xaml.media.h`: 10 slots).
#[repr(C)]
pub struct ICompositionTargetStaticsVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `add_Rendering(__FIEventHandler_1_IInspectable*, EventRegistrationToken*)`.
    pub add_Rendering: unsafe extern "system" fn(
        this: *mut c_void,
        handler: *mut c_void,
        token: *mut EventRegistrationToken,
    ) -> HRESULT,
    /// Slot 7: `remove_Rendering(EventRegistrationToken)`.
    pub remove_Rendering:
        unsafe extern "system" fn(this: *mut c_void, token: EventRegistrationToken) -> HRESULT,
    pub add_SurfaceContentsLost: *const c_void,
    pub remove_SurfaceContentsLost: *const c_void,
}

/// `Windows.UI.Xaml.Media.IBrush` vtable (`windows.ui.xaml.media.h`: 12 slots).
#[repr(C)]
pub struct IBrushVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_Opacity: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    pub put_Opacity: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    pub get_Transform: *const c_void,
    pub put_Transform: *const c_void,
    pub get_RelativeTransform: *const c_void,
    pub put_RelativeTransform: *const c_void,
}

/// `Windows.UI.Xaml.Media.ISolidColorBrush` vtable (`windows.ui.xaml.media.h`: 8 slots).
#[repr(C)]
pub struct ISolidColorBrushVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_Color: unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtColor) -> HRESULT,
    pub put_Color: unsafe extern "system" fn(this: *mut c_void, value: WinRtColor) -> HRESULT,
}

/// `Windows.UI.Xaml.Media.IAcrylicBrush` vtable (`windows.ui.xaml.media.h`: 16 slots).
#[repr(C)]
pub struct IAcrylicBrushVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_BackgroundSource:
        unsafe extern "system" fn(this: *mut c_void, value: *mut i32) -> HRESULT,
    pub put_BackgroundSource: unsafe extern "system" fn(this: *mut c_void, value: i32) -> HRESULT,
    pub get_TintColor:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtColor) -> HRESULT,
    pub put_TintColor: unsafe extern "system" fn(this: *mut c_void, value: WinRtColor) -> HRESULT,
    pub get_TintOpacity: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    pub put_TintOpacity: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    pub get_TintTransitionDuration: *const c_void,
    pub put_TintTransitionDuration: *const c_void,
    pub get_AlwaysUseFallback:
        unsafe extern "system" fn(this: *mut c_void, value: *mut u8) -> HRESULT,
    pub put_AlwaysUseFallback: unsafe extern "system" fn(this: *mut c_void, value: u8) -> HRESULT,
}

/// `Windows.UI.Xaml.Media.IAcrylicBrush2` vtable (`windows.ui.xaml.media.h`: 8 slots).
#[repr(C)]
pub struct IAcrylicBrush2Vtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_TintLuminosityOpacity: *const c_void,
    /// Slot 7: `put_TintLuminosityOpacity(__FIReference_1_double*)`.
    pub put_TintLuminosityOpacity:
        unsafe extern "system" fn(this: *mut c_void, value: *mut c_void) -> HRESULT,
}

/// `Windows.UI.Xaml.Media.IXamlCompositionBrushBase` vtable (`windows.ui.xaml.media.h`: 8 slots).
#[repr(C)]
pub struct IXamlCompositionBrushBaseVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_FallbackColor:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtColor) -> HRESULT,
    pub put_FallbackColor:
        unsafe extern "system" fn(this: *mut c_void, value: WinRtColor) -> HRESULT,
}

/// `Windows.UI.Xaml.Media.IXamlCompositionBrushBaseProtected` vtable (`windows.ui.xaml.media.h`: 8 slots).
#[repr(C)]
pub struct IXamlCompositionBrushBaseProtectedVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `get_CompositionBrush(ICompositionBrush**)`.
    pub get_CompositionBrush:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    /// Slot 7: `put_CompositionBrush(ICompositionBrush*)`.
    pub put_CompositionBrush:
        unsafe extern "system" fn(this: *mut c_void, value: *mut c_void) -> HRESULT,
}

/// `Windows.UI.Xaml.Media.IGradientBrush` vtable (`windows.ui.xaml.media.h`: 14 slots).
#[repr(C)]
pub struct IGradientBrushVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_SpreadMethod: *const c_void,
    pub put_SpreadMethod: *const c_void,
    pub get_MappingMode: *const c_void,
    pub put_MappingMode: *const c_void,
    pub get_ColorInterpolationMode: *const c_void,
    pub put_ColorInterpolationMode: *const c_void,
    /// Slot 12: `get_GradientStops(__FIVector_1_..._GradientStop**)`.
    pub get_GradientStops:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    pub put_GradientStops: *const c_void,
}

/// `Windows.UI.Xaml.Media.IGradientStop` vtable (`windows.ui.xaml.media.h`: 10 slots).
#[repr(C)]
pub struct IGradientStopVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_Color: unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtColor) -> HRESULT,
    pub put_Color: unsafe extern "system" fn(this: *mut c_void, value: WinRtColor) -> HRESULT,
    pub get_Offset: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    pub put_Offset: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
}

/// `Windows.UI.Xaml.Media.ILinearGradientBrush` vtable (`windows.ui.xaml.media.h`: 10 slots).
#[repr(C)]
pub struct ILinearGradientBrushVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_StartPoint:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtPoint) -> HRESULT,
    pub put_StartPoint: unsafe extern "system" fn(this: *mut c_void, value: WinRtPoint) -> HRESULT,
    pub get_EndPoint:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtPoint) -> HRESULT,
    pub put_EndPoint: unsafe extern "system" fn(this: *mut c_void, value: WinRtPoint) -> HRESULT,
}

/// `IVector<GradientStop>` vtable (`windows.ui.xaml.media.h`: 18 slots).
#[repr(C)]
pub struct IVectorGradientStopVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub GetAt: *const c_void,
    pub get_Size: unsafe extern "system" fn(this: *mut c_void, value: *mut u32) -> HRESULT,
    pub GetView: *const c_void,
    pub IndexOf: *const c_void,
    pub SetAt: *const c_void,
    pub InsertAt: *const c_void,
    pub RemoveAt: *const c_void,
    /// Slot 13: `Append(IGradientStop*)`.
    pub Append: unsafe extern "system" fn(this: *mut c_void, value: *mut c_void) -> HRESULT,
    pub RemoveAtEnd: *const c_void,
    /// Slot 15: `Clear()`.
    pub Clear: unsafe extern "system" fn(this: *mut c_void) -> HRESULT,
    pub GetMany: *const c_void,
    pub ReplaceAll: *const c_void,
}

/// `Windows.UI.Xaml.Hosting.IElementCompositionPreviewStatics` vtable (`windows.ui.xaml.hosting.h`: 10 slots).
#[repr(C)]
pub struct IElementCompositionPreviewStaticsVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `GetElementVisual(IUIElement*, IVisual**)`.
    pub GetElementVisual: unsafe extern "system" fn(
        this: *mut c_void,
        element: *mut c_void,
        result: *mut *mut c_void,
    ) -> HRESULT,
    pub GetElementChildVisual: *const c_void,
    pub SetElementChildVisual: *const c_void,
    pub GetScrollViewerManipulationPropertySet: *const c_void,
}

/// `Windows.UI.Xaml.Hosting.IElementCompositionPreviewStatics2` vtable (`windows.ui.xaml.hosting.h`: 10 slots).
#[repr(C)]
pub struct IElementCompositionPreviewStatics2Vtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `SetImplicitShowAnimation(IUIElement*, ICompositionAnimationBase*)`.
    pub SetImplicitShowAnimation: unsafe extern "system" fn(
        this: *mut c_void,
        element: *mut c_void,
        animation: *mut c_void,
    ) -> HRESULT,
    /// Slot 7: `SetImplicitHideAnimation(IUIElement*, ICompositionAnimationBase*)`.
    pub SetImplicitHideAnimation: unsafe extern "system" fn(
        this: *mut c_void,
        element: *mut c_void,
        animation: *mut c_void,
    ) -> HRESULT,
    /// Slot 8: `SetIsTranslationEnabled(IUIElement*, boolean)`.
    pub SetIsTranslationEnabled:
        unsafe extern "system" fn(this: *mut c_void, element: *mut c_void, value: bool) -> HRESULT,
    pub GetPointerPositionPropertySet: *const c_void,
}

/// Obtains `IElementCompositionPreviewStatics` and `IElementCompositionPreviewStatics2` via `RoGetActivationFactory`.
pub fn get_element_composition_preview_statics() -> Option<(
    ComPtr<IElementCompositionPreviewStaticsVtbl>,
    ComPtr<IElementCompositionPreviewStatics2Vtbl>,
)> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Hosting.ElementCompositionPreview");
    // SAFETY: Queries documented WinRT static activation factory for `ElementCompositionPreview`.
    let res = unsafe {
        RoGetActivationFactory::<windows::core::IInspectable>(&class_name).ok()
    }?;
    let insp_raw = windows::core::Interface::as_raw(&res);
    // SAFETY: Standard COM `QueryInterface` for `IElementCompositionPreviewStatics` & `Statics2`.
    let s1 = unsafe {
        query_interface::<IElementCompositionPreviewStaticsVtbl>(
            insp_raw,
            &IID_IELEMENTCOMPOSITIONPREVIEWSTATICS,
        )
        .ok()
    }?;
    let s2 = unsafe {
        query_interface::<IElementCompositionPreviewStatics2Vtbl>(
            insp_raw,
            &IID_IELEMENTCOMPOSITIONPREVIEWSTATICS2,
        )
        .ok()
    }?;
    Some((s1, s2))
}

/// Obtains `Windows.UI.Xaml.Media.ICompositionTargetStatics` via `RoGetActivationFactory`.
pub fn get_composition_target_statics() -> Option<ComPtr<ICompositionTargetStaticsVtbl>> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Media.CompositionTarget");
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries documented WinRT static activation factory for `CompositionTarget`.
    let res = unsafe {
        RoGetActivationFactory::<windows::core::IInspectable>(&class_name).ok()
    }?;
    let insp_raw = windows::core::Interface::as_raw(&res);
    let iid = IID_ICOMPOSITIONTARGETSTATICS;
    // SAFETY: Standard COM `QueryInterface` for `ICompositionTargetStatics`.
    let qhr = unsafe {
        let vtbl = *(insp_raw.cast::<*const IUnknownVtbl>());
        ((*vtbl).QueryInterface)(insp_raw, &raw const iid, &raw mut raw)
    };
    if qhr.is_ok() && !raw.is_null() {
        // SAFETY: Adopts AddRef'd `ICompositionTargetStatics` COM pointer.
        unsafe { ComPtr::from_raw(raw) }
    } else {
        None
    }
}

/// Returns `true` when OS client-area animations are enabled (`SPI_GETCLIENTAREAANIMATION`),
/// honoring Windows `prefers-reduced-motion` ("Animation effects" off -> instant snap).
pub fn os_animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    // SAFETY: Standard Win32 `SystemParametersInfoW` query writing a `BOOL` into `enabled`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    !ok || enabled != 0
}

/// WinRT `EventRegistrationToken` (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EventRegistrationToken {
    pub value: i64,
}

/// Generic WinRT 2-arg event delegate vtable (`ISizeChangedEventHandler` and
/// `IEventHandler<IInspectable*>` share identical `IUnknown` + `Invoke(sender, args)` ABI).
#[repr(C)]
pub struct WinRtDelegateVtbl {
    pub base: IUnknownVtbl,
    pub Invoke: unsafe extern "system" fn(
        this: *mut c_void,
        sender: *mut c_void,
        args: *mut c_void,
    ) -> HRESULT,
}

/// `Windows.UI.Xaml.Media.IGeneralTransform` vtable (`windows.ui.xaml.media.h` 10.0.26100.0).
#[repr(C)]
pub struct IGeneralTransformVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    pub get_Inverse: unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    pub TransformPoint: unsafe extern "system" fn(
        this: *mut c_void,
        point: WinRtPoint,
        result: *mut WinRtPoint,
    ) -> HRESULT,
    pub TryTransform: *const c_void,
    pub TransformBounds: *const c_void,
}

/// `Windows.UI.Xaml.IUIElement10` vtable (`windows.ui.xaml.h` 10.0.26100.0: 13 slots total).
#[repr(C)]
pub struct IUIElement10Vtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `get_ActualOffset(Vector3*)`.
    pub get_ActualOffset:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtVector3) -> HRESULT,
    /// Slot 7: `get_ActualSize(Vector2*)`.
    pub get_ActualSize:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtVector2) -> HRESULT,
    /// Slot 8: `get_XamlRoot(IXamlRoot**)`.
    pub get_XamlRoot:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    /// Slots 9..=12 (`put_XamlRoot`, `get_UIContext`, `get_Shadow`, `put_Shadow`).
    pub _pad_tail: [*const c_void; 4],
}

/// `Windows.UI.Xaml.IUIElement` vtable (`windows.ui.xaml.h` 10.0.26100.0: 102 slots total).
#[repr(C)]
pub struct IUIElementVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=8 (`IInspectable` + `get_DesiredSize`..`put_AllowDrop`).
    pub _pad_0: [*const c_void; 6],
    /// Slot 9: `get_Opacity(DOUBLE*)`.
    pub get_Opacity: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 10: `put_Opacity(DOUBLE)`.
    pub put_Opacity: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slots 11..=12 (`get_Clip`, `put_Clip`).
    pub _pad_clip: [*const c_void; 2],
    /// Slot 13: `get_RenderTransform(ITransform**)`.
    pub get_RenderTransform:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    /// Slot 14: `put_RenderTransform(ITransform*)`.
    pub put_RenderTransform:
        unsafe extern "system" fn(this: *mut c_void, value: *mut c_void) -> HRESULT,
    /// Slots 15..=18 (`get_Projection`..`put_RenderTransformOrigin`).
    pub _pad_1: [*const c_void; 4],
    /// Slot 19: `get_IsHitTestVisible(boolean*)`.
    pub get_IsHitTestVisible:
        unsafe extern "system" fn(this: *mut c_void, value: *mut u8) -> HRESULT,
    /// Slot 20: `put_IsHitTestVisible(boolean)`.
    pub put_IsHitTestVisible: unsafe extern "system" fn(this: *mut c_void, value: u8) -> HRESULT,
    /// Slot 21: `get_Visibility(Visibility*)` (`0 = Visible`, `1 = Collapsed`).
    pub get_Visibility: unsafe extern "system" fn(this: *mut c_void, value: *mut i32) -> HRESULT,
    /// Slot 22: `put_Visibility(Visibility)`.
    pub put_Visibility: unsafe extern "system" fn(this: *mut c_void, value: i32) -> HRESULT,
    /// Slots 23..=95.
    pub _pad_2: [*const c_void; 73],
    /// Slot 96: `AddHandler(IRoutedEvent*, IInspectable*, boolean)`.
    pub AddHandler: unsafe extern "system" fn(
        this: *mut c_void,
        routed_event: *mut c_void,
        handler: *mut c_void,
        handled_events_too: u8,
    ) -> HRESULT,
    /// Slot 97: `RemoveHandler(IRoutedEvent*, IInspectable*)`.
    pub RemoveHandler: unsafe extern "system" fn(
        this: *mut c_void,
        routed_event: *mut c_void,
        handler: *mut c_void,
    ) -> HRESULT,
    /// Slot 98: `TransformToVisual(IUIElement*, IGeneralTransform**)`.
    pub TransformToVisual: unsafe extern "system" fn(
        this: *mut c_void,
        visual: *mut c_void,
        result: *mut *mut c_void,
    ) -> HRESULT,
    /// Slot 99: `InvalidateMeasure()`.
    pub InvalidateMeasure: unsafe extern "system" fn(this: *mut c_void) -> HRESULT,
    /// Slot 100: `InvalidateArrange()`.
    pub InvalidateArrange: unsafe extern "system" fn(this: *mut c_void) -> HRESULT,
    /// Slot 101: `UpdateLayout()`.
    pub UpdateLayout: unsafe extern "system" fn(this: *mut c_void) -> HRESULT,
}

/// `Windows.UI.Xaml.IDependencyObject2` vtable (`windows.ui.xaml.h` 10.0.26100.0: 8 slots).
#[repr(C)]
pub struct IDependencyObject2Vtbl {
    pub base: IInspectableVtbl,
    /// Slot 6: `RegisterPropertyChangedCallback(IDependencyProperty*, IDependencyPropertyChangedCallback*, INT64*)`.
    pub RegisterPropertyChangedCallback: unsafe extern "system" fn(
        this: *mut c_void,
        dp: *mut c_void,
        callback: *mut c_void,
        result: *mut i64,
    ) -> HRESULT,
    /// Slot 7: `UnregisterPropertyChangedCallback(IDependencyProperty*, INT64)`.
    pub UnregisterPropertyChangedCallback:
        unsafe extern "system" fn(this: *mut c_void, dp: *mut c_void, token: i64) -> HRESULT,
}

/// `Windows.UI.Xaml.IUIElementStatics` vtable (`windows.ui.xaml.h` 10.0.26100.0: 46 slots total).
#[repr(C)]
pub struct IUIElementStaticsVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=8 (`IInspectable`, `get_KeyDownEvent`, `get_KeyUpEvent`, `get_PointerEnteredEvent`).
    pub _pad_0: [*const c_void; 6],
    /// Slot 9: `get_PointerPressedEvent(IRoutedEvent**)`.
    pub get_PointerPressedEvent:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    /// Slots 10..=34 (`get_PointerMovedEvent`..`get_RenderTransformOriginProperty`).
    pub _pad_1: [*const c_void; 25],
    /// Slot 35: `get_IsHitTestVisibleProperty(IDependencyProperty**)`.
    pub get_IsHitTestVisibleProperty:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    /// Slot 36: `get_VisibilityProperty(IDependencyProperty**)`.
    pub get_VisibilityProperty:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    /// Slots 37..=45.
    pub _pad_2: [*const c_void; 9],
}

/// `Windows.UI.Xaml.Input.IPointerRoutedEventArgs` vtable (`windows.ui.xaml.input.h`: 12 slots).
#[repr(C)]
pub struct IPointerRoutedEventArgsVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=9 (`IInspectable` + `get_Pointer`..`put_Handled`).
    pub _pad_0: [*const c_void; 7],
    /// Slot 10: `GetCurrentPoint(IUIElement* relativeTo, IPointerPoint** result)`.
    pub GetCurrentPoint: unsafe extern "system" fn(
        this: *mut c_void,
        relative_to: *mut c_void,
        result: *mut *mut c_void,
    ) -> HRESULT,
    /// Slot 11: `GetIntermediatePoints`.
    pub _pad_1: *const c_void,
}

/// `Windows.UI.Input.IPointerPoint` vtable (`windows.ui.input.h`: 14 slots).
#[repr(C)]
pub struct IPointerPointVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=6 (`IInspectable` + `get_PointerDevice`).
    pub _pad_0: [*const c_void; 4],
    /// Slot 7: `get_Position(Point*)`.
    pub get_Position:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtPoint) -> HRESULT,
    /// Slots 8..=13.
    pub _pad_1: [*const c_void; 6],
}

/// `Windows.UI.Xaml.Input.IFocusManagerStatics` vtable (`windows.ui.xaml.input.h`: 7 slots).
#[repr(C)]
pub struct IFocusManagerStaticsVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `GetFocusedElement(IInspectable**)`.
    pub GetFocusedElement:
        unsafe extern "system" fn(this: *mut c_void, result: *mut *mut c_void) -> HRESULT,
}

/// `Windows.UI.Xaml.Input.IFocusManagerStatics7` vtable (`windows.ui.xaml.input.h`: 7 slots).
#[repr(C)]
pub struct IFocusManagerStatics7Vtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `GetFocusedElement(IXamlRoot*, IInspectable**)`.
    pub GetFocusedElement: unsafe extern "system" fn(
        this: *mut c_void,
        xaml_root: *mut c_void,
        result: *mut *mut c_void,
    ) -> HRESULT,
}

/// `Windows.UI.Xaml.Controls.ITextBlock` vtable (`windows.ui.xaml.controls.h`: 50 slots).
#[repr(C)]
pub struct ITextBlockVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=5 (`IInspectable`).
    pub _pad_insp: [*const c_void; 3],
    /// Slot 6: `get_FontSize(DOUBLE*)`.
    pub get_FontSize: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 7: `put_FontSize(DOUBLE)`.
    pub put_FontSize: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slots 8..=25.
    pub _pad_0: [*const c_void; 18],
    /// Slot 26: `get_Text(HSTRING*)`.
    pub get_Text: unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    /// Slots 27..=49.
    pub _pad_1: [*const c_void; 23],
}

/// Generic `IVector<T>` COM pointer collection vtable (`RowDefinitions` / `ColumnDefinitions`: 18 slots).
#[repr(C)]
pub struct IVectorComPtrVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `GetAt(UINT32 index, T** result)`.
    pub GetAt: unsafe extern "system" fn(
        this: *mut c_void,
        index: u32,
        result: *mut *mut c_void,
    ) -> HRESULT,
    /// Slot 7: `get_Size(UINT32* result)`.
    pub get_Size: unsafe extern "system" fn(this: *mut c_void, result: *mut u32) -> HRESULT,
    /// Slots 8..=17.
    pub _pad_tail: [*const c_void; 10],
}

/// `Windows.UI.Xaml.Controls.IGrid` vtable (`windows.ui.xaml.controls.h`: 8 slots).
#[repr(C)]
pub struct IGridVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `get_RowDefinitions(IVector<RowDefinition>**)`.
    pub get_RowDefinitions:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
    /// Slot 7: `get_ColumnDefinitions(IVector<ColumnDefinition>**)`.
    pub get_ColumnDefinitions:
        unsafe extern "system" fn(this: *mut c_void, value: *mut *mut c_void) -> HRESULT,
}

/// `Windows.UI.Xaml.Controls.IGrid2` vtable (`windows.ui.xaml.controls.h`: 14 slots).
#[repr(C)]
pub struct IGrid2Vtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=11 (`IInspectable`, `BorderBrush`, `BorderThickness`, `CornerRadius`).
    pub _pad_0: [*const c_void; 9],
    /// Slot 12: `get_Padding(Thickness*)`.
    pub get_Padding:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtThickness) -> HRESULT,
    /// Slot 13: `put_Padding(Thickness)`.
    pub put_Padding:
        unsafe extern "system" fn(this: *mut c_void, value: WinRtThickness) -> HRESULT,
}

/// `Windows.UI.Xaml.Controls.IRowDefinition` vtable (`windows.ui.xaml.controls.h`: 13 slots).
#[repr(C)]
pub struct IRowDefinitionVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `get_Height(GridLength*)`.
    pub get_Height:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtGridLength) -> HRESULT,
    /// Slot 7: `put_Height(GridLength)`.
    pub put_Height:
        unsafe extern "system" fn(this: *mut c_void, value: WinRtGridLength) -> HRESULT,
    /// Slot 8: `get_MaxHeight(DOUBLE*)`.
    pub get_MaxHeight: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 9: `put_MaxHeight(DOUBLE)`.
    pub put_MaxHeight: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slots 10..=12 (`MinHeight`, `ActualHeight`).
    pub _pad_tail: [*const c_void; 3],
}

/// `Windows.UI.Xaml.Controls.IColumnDefinition` vtable (`windows.ui.xaml.controls.h`: 13 slots).
#[repr(C)]
pub struct IColumnDefinitionVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `get_Width(GridLength*)`.
    pub get_Width:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtGridLength) -> HRESULT,
    /// Slot 7: `put_Width(GridLength)`.
    pub put_Width:
        unsafe extern "system" fn(this: *mut c_void, value: WinRtGridLength) -> HRESULT,
    /// Slots 8..=12 (`MaxWidth`, `MinWidth`, `ActualWidth`).
    pub _pad_tail: [*const c_void; 5],
}

/// `Windows.UI.Xaml.Controls.IItemsWrapGrid` vtable (`windows.ui.xaml.controls.h`: 25 slots).
#[repr(C)]
pub struct IItemsWrapGridVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=9 (`IInspectable`, `GroupPadding`, `Orientation`).
    pub _pad_0: [*const c_void; 7],
    /// Slot 10: `get_MaximumRowsOrColumns(INT32*)`.
    pub get_MaximumRowsOrColumns:
        unsafe extern "system" fn(this: *mut c_void, value: *mut i32) -> HRESULT,
    /// Slot 11: `put_MaximumRowsOrColumns(INT32)`.
    pub put_MaximumRowsOrColumns:
        unsafe extern "system" fn(this: *mut c_void, value: i32) -> HRESULT,
    /// Slot 12: `get_ItemWidth(DOUBLE*)`.
    pub get_ItemWidth: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 13: `put_ItemWidth(DOUBLE)`.
    pub put_ItemWidth: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 14: `get_ItemHeight(DOUBLE*)`.
    pub get_ItemHeight: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 15: `put_ItemHeight(DOUBLE)`.
    pub put_ItemHeight: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slots 16..=24.
    pub _pad_tail: [*const c_void; 9],
}

/// `Windows.UI.Xaml.Controls.IScrollViewer` vtable (`windows.ui.xaml.controls.h`: 66 slots).
#[repr(C)]
pub struct IScrollViewerVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=7 (`IInspectable`, `HorizontalScrollBarVisibility`).
    pub _pad_0: [*const c_void; 5],
    /// Slot 8: `get_VerticalScrollBarVisibility(ScrollBarVisibility*)`.
    pub get_VerticalScrollBarVisibility:
        unsafe extern "system" fn(this: *mut c_void, value: *mut i32) -> HRESULT,
    /// Slot 9: `put_VerticalScrollBarVisibility(ScrollBarVisibility)` (`0=Disabled, 1=Auto, 2=Hidden, 3=Visible`).
    pub put_VerticalScrollBarVisibility:
        unsafe extern "system" fn(this: *mut c_void, value: i32) -> HRESULT,
    /// Slots 10..=23.
    pub _pad_1: [*const c_void; 14],
    /// Slot 24: `get_HorizontalScrollMode(ScrollMode*)`.
    pub get_HorizontalScrollMode:
        unsafe extern "system" fn(this: *mut c_void, value: *mut i32) -> HRESULT,
    /// Slot 25: `put_HorizontalScrollMode(ScrollMode)` (`0=Disabled, 1=Enabled, 2=Auto`).
    pub put_HorizontalScrollMode:
        unsafe extern "system" fn(this: *mut c_void, value: i32) -> HRESULT,
    /// Slot 26: `get_VerticalScrollMode(ScrollMode*)`.
    pub get_VerticalScrollMode:
        unsafe extern "system" fn(this: *mut c_void, value: *mut i32) -> HRESULT,
    /// Slot 27: `put_VerticalScrollMode(ScrollMode)` (`0=Disabled, 1=Enabled, 2=Auto`).
    pub put_VerticalScrollMode:
        unsafe extern "system" fn(this: *mut c_void, value: i32) -> HRESULT,
    /// Slots 28..=65.
    pub _pad_2: [*const c_void; 38],
}

/// `Windows.UI.Xaml.Media.ICompositeTransform` vtable (`windows.ui.xaml.media.h`: 24 slots).
#[repr(C)]
pub struct ICompositeTransformVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=9 (`IInspectable`, `CenterX`, `CenterY`).
    pub _pad_0: [*const c_void; 7],
    /// Slot 10: `get_ScaleX(DOUBLE*)`.
    pub get_ScaleX: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 11: `put_ScaleX(DOUBLE)`.
    pub put_ScaleX: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 12: `get_ScaleY(DOUBLE*)`.
    pub get_ScaleY: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 13: `put_ScaleY(DOUBLE)`.
    pub put_ScaleY: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slots 14..=19 (`SkewX`, `SkewY`, `Rotation`).
    pub _pad_1: [*const c_void; 6],
    /// Slot 20: `get_TranslateX(DOUBLE*)`.
    pub get_TranslateX: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 21: `put_TranslateX(DOUBLE)`.
    pub put_TranslateX: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 22: `get_TranslateY(DOUBLE*)`.
    pub get_TranslateY: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 23: `put_TranslateY(DOUBLE)`.
    pub put_TranslateY: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
}

/// `Windows.UI.Xaml.Controls.IControl` (`windows.ui.xaml.controls.h` 10.0.26100.0).
pub const IID_ICONTROL: GUID = GUID::from_u128(0xa8912263_2951_4f58_a9c5_5a134eaa7f07);

/// `Windows.UI.Xaml.IVisualStateManagerStatics` (`windows.ui.xaml.h` 10.0.26100.0).
pub const IID_IVISUALSTATEMANAGERSTATICS: GUID =
    GUID::from_u128(0x01d0e9e0_d713_414e_a74e_e63ec7ac8c3d);

/// `Windows.UI.Xaml.IVisualStateManagerStatics` vtable (`windows.ui.xaml.h`: 11 slots).
#[repr(C)]
pub struct IVisualStateManagerStaticsVtbl {
    pub base: IInspectableVtbl,
    /// Slots 6..=9 (`GetVisualStateGroups`, `CustomVisualStateManagerProperty`, `Get/SetCustomVisualStateManager`).
    pub _pad_0: [*const c_void; 4],
    /// Slot 10: `GoToState(IControl* control, HSTRING stateName, boolean useTransitions, boolean* result)`.
    pub GoToState: unsafe extern "system" fn(
        this: *mut c_void,
        control: *mut c_void,
        state_name: *mut c_void,
        use_transitions: u8,
        result: *mut u8,
    ) -> HRESULT,
}

/// `Windows.UI.Xaml.Automation.Peers.IFrameworkElementAutomationPeerStatics` vtable (8 slots).
#[repr(C)]
pub struct IFrameworkElementAutomationPeerStaticsVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `FromElement(IUIElement*, IAutomationPeer**)`.
    pub FromElement: unsafe extern "system" fn(
        this: *mut c_void,
        element: *mut c_void,
        result: *mut *mut c_void,
    ) -> HRESULT,
    /// Slot 7: `CreatePeerForElement(IUIElement*, IAutomationPeer**)`.
    pub CreatePeerForElement: unsafe extern "system" fn(
        this: *mut c_void,
        element: *mut c_void,
        result: *mut *mut c_void,
    ) -> HRESULT,
}

/// `Windows.UI.Xaml.Automation.Peers.IAutomationPeer` vtable (39 slots).
#[repr(C)]
pub struct IAutomationPeerVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=7 (`IInspectable`, `get_EventsSource`, `put_EventsSource`).
    pub _pad_0: [*const c_void; 5],
    /// Slot 8: `GetPattern(PatternInterface, IInspectable**)`.
    pub GetPattern: unsafe extern "system" fn(
        this: *mut c_void,
        pattern_interface: i32,
        result: *mut *mut c_void,
    ) -> HRESULT,
    /// Slots 9..=38.
    pub _pad_1: [*const c_void; 30],
}

/// `Windows.UI.Xaml.Automation.Provider.IInvokeProvider` vtable (7 slots).
#[repr(C)]
pub struct IInvokeProviderVtbl {
    pub base: IUnknownVtbl,
    pub GetIids: *const c_void,
    pub GetRuntimeClassName: *const c_void,
    pub GetTrustLevel: *const c_void,
    /// Slot 6: `Invoke()`.
    pub Invoke: unsafe extern "system" fn(this: *mut c_void) -> HRESULT,
}

/// Obtains `Windows.UI.Xaml.IUIElementStatics` via `RoGetActivationFactory`.
pub fn get_ui_element_statics() -> Option<ComPtr<IUIElementStaticsVtbl>> {
    let class_name = HSTRING::from("Windows.UI.Xaml.UIElement");
    // SAFETY: Queries documented WinRT activation factory for `Windows.UI.Xaml.UIElement`.
    let res = unsafe { RoGetActivationFactory::<windows::core::IInspectable>(&class_name).ok() }?;
    let raw = windows::core::Interface::as_raw(&res);
    // SAFETY: Standard COM `QueryInterface` for `IUIElementStatics`.
    unsafe { query_interface::<IUIElementStaticsVtbl>(raw, &IID_IUIELEMENTSTATICS) }.ok()
}

/// Obtains `Windows.UI.Xaml.Input.IFocusManagerStatics` via `RoGetActivationFactory`.
pub fn get_focus_manager_statics() -> Option<ComPtr<IFocusManagerStaticsVtbl>> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Input.FocusManager");
    // SAFETY: Queries documented WinRT activation factory for `FocusManager`.
    let res = unsafe { RoGetActivationFactory::<windows::core::IInspectable>(&class_name).ok() }?;
    let raw = windows::core::Interface::as_raw(&res);
    // SAFETY: Standard COM `QueryInterface` for `IFocusManagerStatics`.
    unsafe { query_interface::<IFocusManagerStaticsVtbl>(raw, &IID_IFOCUSMANAGERSTATICS) }.ok()
}

/// Obtains `Windows.UI.Xaml.Input.IFocusManagerStatics7` (XamlRoot-aware) via `RoGetActivationFactory`.
pub fn get_focus_manager_statics7() -> Option<ComPtr<IFocusManagerStatics7Vtbl>> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Input.FocusManager");
    // SAFETY: Queries documented WinRT activation factory for `FocusManager`.
    let res = unsafe { RoGetActivationFactory::<windows::core::IInspectable>(&class_name).ok() }?;
    let raw = windows::core::Interface::as_raw(&res);
    // SAFETY: Standard COM `QueryInterface` for `IFocusManagerStatics7`.
    unsafe { query_interface::<IFocusManagerStatics7Vtbl>(raw, &IID_IFOCUSMANAGERSTATICS7) }.ok()
}

/// Obtains `Windows.UI.Xaml.IVisualStateManagerStatics` via `RoGetActivationFactory`.
pub fn get_visual_state_manager_statics() -> Option<ComPtr<IVisualStateManagerStaticsVtbl>> {
    let class_name = HSTRING::from("Windows.UI.Xaml.VisualStateManager");
    // SAFETY: Queries documented WinRT activation factory for `VisualStateManager`.
    let res = unsafe { RoGetActivationFactory::<windows::core::IInspectable>(&class_name).ok() }?;
    let raw = windows::core::Interface::as_raw(&res);
    // SAFETY: Standard COM `QueryInterface` for `IVisualStateManagerStatics`.
    unsafe { query_interface::<IVisualStateManagerStaticsVtbl>(raw, &IID_IVISUALSTATEMANAGERSTATICS) }
        .ok()
}

/// Obtains `Windows.UI.Xaml.Automation.Peers.IFrameworkElementAutomationPeerStatics`.
pub fn get_fe_automation_peer_statics()
-> Option<ComPtr<IFrameworkElementAutomationPeerStaticsVtbl>> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer");
    // SAFETY: Queries documented WinRT activation factory for `FrameworkElementAutomationPeer`.
    let res = unsafe { RoGetActivationFactory::<windows::core::IInspectable>(&class_name).ok() }?;
    let raw = windows::core::Interface::as_raw(&res);
    // SAFETY: Standard COM `QueryInterface` for `IFrameworkElementAutomationPeerStatics`.
    unsafe {
        query_interface::<IFrameworkElementAutomationPeerStaticsVtbl>(
            raw,
            &IID_IFRAMEWORKELEMENTAUTOMATIONPEERSTATICS,
        )
    }
    .ok()
}

/// `Windows.UI.Xaml.IFrameworkElement` vtable (`windows.ui.xaml.h` 10.0.26100.0: 53 slots total).
#[repr(C)]
pub struct IFrameworkElementVtbl {
    pub base: IUnknownVtbl,
    /// Slots 3..=12 (`IInspectable` + `get_Triggers`..`put_Language`).
    pub _pad_0: [*const c_void; 10],
    /// Slot 13: `get_ActualWidth(DOUBLE*)`.
    pub get_ActualWidth: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 14: `get_ActualHeight(DOUBLE*)`.
    pub get_ActualHeight: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 15: `get_Width(DOUBLE*)`.
    pub get_Width: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 16: `put_Width(DOUBLE)`.
    pub put_Width: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 17: `get_Height(DOUBLE*)`.
    pub get_Height: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 18: `put_Height(DOUBLE)`.
    pub put_Height: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 19: `get_MinWidth(DOUBLE*)`.
    pub _get_MinWidth: *const c_void,
    /// Slot 20: `put_MinWidth(DOUBLE)`.
    pub put_MinWidth: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 21: `get_MaxWidth(DOUBLE*)`.
    pub get_MaxWidth: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 22: `put_MaxWidth(DOUBLE)`.
    pub put_MaxWidth: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 23: `get_MinHeight(DOUBLE*)`.
    pub _get_MinHeight: *const c_void,
    /// Slot 24: `put_MinHeight(DOUBLE)`.
    pub put_MinHeight: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 25: `get_MaxHeight(DOUBLE*)`.
    pub get_MaxHeight: unsafe extern "system" fn(this: *mut c_void, value: *mut f64) -> HRESULT,
    /// Slot 26: `put_MaxHeight(DOUBLE)`.
    pub put_MaxHeight: unsafe extern "system" fn(this: *mut c_void, value: f64) -> HRESULT,
    /// Slot 27: `get_HorizontalAlignment(HorizontalAlignment*)`.
    pub get_HorizontalAlignment:
        unsafe extern "system" fn(this: *mut c_void, value: *mut i32) -> HRESULT,
    /// Slot 28: `put_HorizontalAlignment(HorizontalAlignment)`.
    pub put_HorizontalAlignment:
        unsafe extern "system" fn(this: *mut c_void, value: i32) -> HRESULT,
    /// Slot 29: `get_VerticalAlignment(VerticalAlignment*)`.
    pub get_VerticalAlignment:
        unsafe extern "system" fn(this: *mut c_void, value: *mut i32) -> HRESULT,
    /// Slot 30: `put_VerticalAlignment(VerticalAlignment)`.
    pub put_VerticalAlignment:
        unsafe extern "system" fn(this: *mut c_void, value: i32) -> HRESULT,
    /// Slot 31: `get_Margin(Thickness*)`.
    pub get_Margin:
        unsafe extern "system" fn(this: *mut c_void, value: *mut WinRtThickness) -> HRESULT,
    /// Slot 32: `put_Margin(Thickness)`.
    pub put_Margin: unsafe extern "system" fn(this: *mut c_void, value: WinRtThickness) -> HRESULT,
    /// Slots 33..=46 (`get_Name`..`remove_Unloaded`).
    pub _pad_3: [*const c_void; 14],
    /// Slot 47: `add_SizeChanged(ISizeChangedEventHandler*, EventRegistrationToken*)`.
    pub add_SizeChanged: unsafe extern "system" fn(
        this: *mut c_void,
        handler: *mut c_void,
        token: *mut EventRegistrationToken,
    ) -> HRESULT,
    /// Slot 48: `remove_SizeChanged(EventRegistrationToken)`.
    pub remove_SizeChanged:
        unsafe extern "system" fn(this: *mut c_void, token: EventRegistrationToken) -> HRESULT,
    /// Slot 49: `add_LayoutUpdated(IEventHandler<IInspectable*>*, EventRegistrationToken*)`.
    pub add_LayoutUpdated: unsafe extern "system" fn(
        this: *mut c_void,
        handler: *mut c_void,
        token: *mut EventRegistrationToken,
    ) -> HRESULT,
    /// Slot 50: `remove_LayoutUpdated(EventRegistrationToken)`.
    pub remove_LayoutUpdated:
        unsafe extern "system" fn(this: *mut c_void, token: EventRegistrationToken) -> HRESULT,
    /// Slots 51..=52 (`FindName`, `SetBinding`).
    pub _pad_4: [*const c_void; 2],
}

/// `IClassFactory` vtable.
#[repr(C)]
pub struct IClassFactoryVtbl {
    pub base: IUnknownVtbl,
    pub CreateInstance: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT,
    pub LockServer: unsafe extern "system" fn(*mut c_void, BOOL) -> HRESULT,
}

/// `IObjectWithSite` vtable.
#[repr(C)]
pub struct IObjectWithSiteVtbl {
    pub base: IUnknownVtbl,
    pub SetSite: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub GetSite: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

/// `IVisualTreeServiceCallback2` vtable (`xamlOM.h`).
#[repr(C)]
pub struct IVisualTreeServiceCallback2Vtbl {
    pub base: IUnknownVtbl,
    pub OnVisualTreeChange: unsafe extern "system" fn(
        *mut c_void,
        ParentChildRelation,
        VisualElement,
        i32,
    ) -> HRESULT,
    pub OnElementStateChanged:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, i32, *const u16) -> HRESULT,
}

/// `IXamlDiagnostics` vtable (`xamlOM.h`).
#[repr(C)]
pub struct IXamlDiagnosticsVtbl {
    pub base: IUnknownVtbl,
    pub GetDispatcher: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetUiLayer: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetApplication: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetIInspectableFromHandle:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, *mut *mut c_void) -> HRESULT,
    pub GetHandleFromIInspectable:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut InstanceHandle) -> HRESULT,
    pub HitTest:
        unsafe extern "system" fn(*mut c_void, RECT, *mut u32, *mut *mut InstanceHandle) -> HRESULT,
    pub RegisterInstance:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut InstanceHandle) -> HRESULT,
    pub GetInitializationData: unsafe extern "system" fn(*mut c_void, *mut RawBstr) -> HRESULT,
}

/// `IVisualTreeService3` vtable (`xamlOM.h`).
#[repr(C)]
pub struct IVisualTreeService3Vtbl {
    pub base: IUnknownVtbl,
    pub AdviseVisualTreeChange: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub UnadviseVisualTreeChange: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub GetEnums: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut c_void) -> HRESULT,
    pub CreateInstance: unsafe extern "system" fn(
        *mut c_void,
        RawBstr,
        RawBstr,
        *mut InstanceHandle,
    ) -> HRESULT,
    pub GetPropertyValuesChain: unsafe extern "system" fn(
        *mut c_void,
        InstanceHandle,
        *mut u32,
        *mut *mut PropertyChainSource,
        *mut u32,
        *mut *mut PropertyChainValue,
    ) -> HRESULT,
    pub SetProperty:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, InstanceHandle, u32) -> HRESULT,
    pub ClearProperty: unsafe extern "system" fn(*mut c_void, InstanceHandle, u32) -> HRESULT,
    pub GetCollectionCount:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, *mut u32) -> HRESULT,
    pub GetCollectionElements: unsafe extern "system" fn(
        *mut c_void,
        InstanceHandle,
        u32,
        *mut u32,
        *mut *mut c_void,
    ) -> HRESULT,
    pub AddChild:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, InstanceHandle, u32) -> HRESULT,
    pub RemoveChild: unsafe extern "system" fn(*mut c_void, InstanceHandle, u32) -> HRESULT,
    pub ClearChildren: unsafe extern "system" fn(*mut c_void, InstanceHandle) -> HRESULT,
    pub GetPropertyIndex:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, *const u16, *mut u32) -> HRESULT,
    pub GetProperty:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, u32, *mut InstanceHandle) -> HRESULT,
    pub ReplaceResource: unsafe extern "system" fn(
        *mut c_void,
        InstanceHandle,
        InstanceHandle,
        InstanceHandle,
    ) -> HRESULT,
    pub RenderTargetBitmap: unsafe extern "system" fn(
        *mut c_void,
        InstanceHandle,
        i32,
        u32,
        u32,
        *mut *mut c_void,
    ) -> HRESULT,
    pub ResolveResource:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, *const u16, i32, u32) -> HRESULT,
    pub GetDictionaryItem: unsafe extern "system" fn(
        *mut c_void,
        InstanceHandle,
        *const u16,
        BOOL,
        *mut InstanceHandle,
    ) -> HRESULT,
    pub AddDictionaryItem: unsafe extern "system" fn(
        *mut c_void,
        InstanceHandle,
        InstanceHandle,
        InstanceHandle,
    ) -> HRESULT,
    pub RemoveDictionaryItem:
        unsafe extern "system" fn(*mut c_void, InstanceHandle, InstanceHandle) -> HRESULT,
}

/// Owned raw COM interface pointer that calls `Release()` on drop.
pub struct ComPtr<V> {
    ptr: *mut *const V,
}

// SAFETY: `IXamlDiagnostics` and `IVisualTreeService3` are free-threaded / MTA-marshaled COM proxies.
unsafe impl<V> Send for ComPtr<V> {}
// SAFETY: Shared access is synchronized behind our internal mutex.
unsafe impl<V> Sync for ComPtr<V> {}

impl<V> ComPtr<V> {
    /// Adopts an already AddRef'd COM pointer.
    ///
    /// # Safety
    /// `ptr` must be a valid non-null COM interface pointer matching vtable `V`.
    pub unsafe fn from_raw(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self {
                ptr: ptr.cast::<*const V>(),
            })
        }
    }

    pub fn as_raw(&self) -> *mut c_void {
        self.ptr.cast::<c_void>()
    }

    /// Returns a reference to the COM vtable.
    ///
    /// # Safety
    /// The underlying COM object must still be alive.
    pub unsafe fn vtbl(&self) -> &V {
        // SAFETY: Valid COM interface pointer's first word points to its static vtable.
        unsafe { &**self.ptr }
    }
}

impl<V> Drop for ComPtr<V> {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: Every COM vtable starts with `IUnknownVtbl` (`Release` at slot 2).
            unsafe {
                let unk = self.ptr.cast::<*const IUnknownVtbl>();
                ((**unk).Release)(self.ptr.cast::<c_void>());
            }
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// Calls `IUnknown::QueryInterface` on a raw COM pointer and wraps the result in [`ComPtr`].
///
/// # Safety
/// `unk` must be a valid non-null COM interface pointer.
pub unsafe fn query_interface<V>(unk: *mut c_void, iid: &GUID) -> Result<ComPtr<V>, HRESULT> {
    if unk.is_null() {
        return Err(HRESULT(-2147467261)); // E_POINTER
    }
    let mut out: *mut c_void = std::ptr::null_mut();
    // SAFETY: Valid COM interface pointer has `IUnknownVtbl` as its prefix.
    let hr = unsafe {
        let vtbl = *(unk.cast::<*const IUnknownVtbl>());
        ((*vtbl).QueryInterface)(unk, iid, &raw mut out)
    };
    if hr.is_ok() {
        // SAFETY: `QueryInterface` returned `S_OK` and AddRef'd `out`.
        unsafe { ComPtr::from_raw(out) }.ok_or(HRESULT(-2147467261))
    } else {
        Err(hr)
    }
}

/// Owned Win32 `BSTR` freed via `SysFreeString` on drop.
pub struct OwnedBstr(RawBstr);

impl OwnedBstr {
    pub fn new(s: &str) -> Self {
        let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is NUL-terminated UTF-16.
        let bstr = unsafe { SysAllocString(PCWSTR(wide.as_ptr())) };
        Self(bstr.into_raw().cast_mut())
    }

    pub fn as_raw(&self) -> RawBstr {
        self.0
    }
}

impl Drop for OwnedBstr {
    fn drop(&mut self) {
        // SAFETY: `self.0` was allocated by `SysAllocString`.
        unsafe { free_raw_bstr(self.0) };
        self.0 = std::ptr::null_mut();
    }
}

/// Converts a borrowed `BSTR` (WITHOUT freeing it) into a Rust `String`.
///
/// # Safety
/// `bstr` must be null or a valid Win32 `BSTR`.
pub unsafe fn bstr_to_string(bstr: RawBstr) -> String {
    if bstr.is_null() {
        return String::new();
    }
    // SAFETY: `bstr` is a valid non-null Win32 BSTR.
    let len = unsafe {
        let b = windows::core::BSTR::from_raw(bstr);
        let l = SysStringLen(&b) as usize;
        std::mem::forget(b);
        l
    };
    if len == 0 {
        return String::new();
    }
    // SAFETY: `SysStringLen` reports the exact UTF-16 code-unit length of `bstr`.
    let slice = unsafe { std::slice::from_raw_parts(bstr, len) };
    String::from_utf16_lossy(slice)
}

/// Safely frees an owned `BSTR` allocated by COM.
///
/// # Safety
/// `bstr` must be null or a valid COM-owned `BSTR` not previously freed.
pub unsafe fn free_raw_bstr(bstr: RawBstr) {
    if !bstr.is_null() {
        // SAFETY: Transfers ownership to `BSTR` wrapper and calls `SysFreeString`.
        unsafe {
            let b = windows::core::BSTR::from_raw(bstr);
            SysFreeString(&b);
            std::mem::forget(b);
        }
    }
}

/// Safely frees a `PropertyChainSource` + `PropertyChainValue` pair returned by `GetPropertyValuesChain`.
///
/// # Safety
/// Pointers and counts must come directly from `IVisualTreeService::GetPropertyValuesChain`.
pub unsafe fn free_property_chain(
    sources: *mut PropertyChainSource,
    source_count: u32,
    values: *mut PropertyChainValue,
    value_count: u32,
) {
    if !sources.is_null() {
        // SAFETY: Valid array of `source_count` elements allocated by `CoTaskMemAlloc`.
        let slice = unsafe { std::slice::from_raw_parts(sources, source_count as usize) };
        for s in slice {
            // SAFETY: COM-owned BSTR fields returned by `GetPropertyValuesChain`.
            unsafe {
                free_raw_bstr(s.TargetType);
                free_raw_bstr(s.Name);
                free_raw_bstr(s.SrcInfo.FileName);
                free_raw_bstr(s.SrcInfo.Hash);
            }
        }
        // SAFETY: Array allocated by COM `CoTaskMemAlloc`.
        unsafe { CoTaskMemFree(Some(sources.cast::<c_void>())) };
    }
    if !values.is_null() {
        // SAFETY: Valid array of `value_count` elements allocated by `CoTaskMemAlloc`.
        let slice = unsafe { std::slice::from_raw_parts(values, value_count as usize) };
        for v in slice {
            // SAFETY: COM-owned BSTR fields returned by `GetPropertyValuesChain`.
            unsafe {
                free_raw_bstr(v.Type);
                free_raw_bstr(v.DeclaringType);
                free_raw_bstr(v.ValueType);
                free_raw_bstr(v.ItemType);
                free_raw_bstr(v.Value);
                free_raw_bstr(v.PropertyName);
            }
        }
        // SAFETY: Array allocated by COM `CoTaskMemAlloc`.
        unsafe { CoTaskMemFree(Some(values.cast::<c_void>())) };
    }
}

/// Encodes a UTF-16 NUL-terminated vector for Win32 `LPCWSTR` parameters.
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

type FnInitializeXamlDiagnosticsEx = unsafe extern "system" fn(
    end_point_name: *const u16,
    pid: u32,
    dll_xaml_diagnostics: *const u16,
    tap_dll_name: *const u16,
    tap_clsid: GUID,
    initialization_data: *const u16,
) -> HRESULT;

/// Dynamically loads `Windows.UI.Xaml.dll` and invokes documented `InitializeXamlDiagnosticsEx`.
pub fn call_initialize_xaml_diagnostics_ex(
    endpoint_name: &str,
    pid: u32,
    tap_dll_path: &str,
    tap_clsid: GUID,
    init_data: &str,
) -> Result<(), HRESULT> {
    // SAFETY: Loads documented system DLL `Windows.UI.Xaml.dll`.
    let module = unsafe { LoadLibraryW(w!("Windows.UI.Xaml.dll")) }.map_err(|e| e.code())?;
    // SAFETY: Resolves documented `InitializeXamlDiagnosticsEx` export.
    let proc_addr = unsafe { GetProcAddress(module, s!("InitializeXamlDiagnosticsEx")) }
        .ok_or(HRESULT(-2147024769))?; // ERROR_PROC_NOT_FOUND
    // SAFETY: Signature matches `xamlOM.h` line 124 (`InitializeXamlDiagnosticsEx`).
    let func: FnInitializeXamlDiagnosticsEx = unsafe { std::mem::transmute(proc_addr) };

    let ep_w = to_wide(endpoint_name);
    let empty_w = to_wide("");
    let dll_w = to_wide(tap_dll_path);
    let data_w = to_wide(init_data);

    // SAFETY: All wide string pointers are NUL-terminated and live across the synchronous call.
    let hr = unsafe {
        func(
            ep_w.as_ptr(),
            pid,
            empty_w.as_ptr(),
            dll_w.as_ptr(),
            tap_clsid,
            data_w.as_ptr(),
        )
    };
    if hr.is_ok() { Ok(()) } else { Err(hr) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xaml_om_struct_sizes_match_windows_sdk_x64_abi() {
        assert_eq!(std::mem::size_of::<SourceInfo>(), 32);
        assert_eq!(std::mem::size_of::<ParentChildRelation>(), 24);
        assert_eq!(std::mem::size_of::<VisualElement>(), 64);
        assert_eq!(std::mem::size_of::<PropertyChainSource>(), 64);
        assert_eq!(std::mem::size_of::<PropertyChainValue>(), 80);
        assert_eq!(std::mem::size_of::<WinRtVector2>(), 8);
        assert_eq!(std::mem::size_of::<WinRtVector3>(), 12);
        assert_eq!(std::mem::size_of::<WinRtPoint>(), 8);
        assert_eq!(std::mem::size_of::<WinRtThickness>(), 32);
        assert_eq!(std::mem::size_of::<WinRtGridLength>(), 16);
        assert_eq!(std::mem::size_of::<WinRtColor>(), 4);
        assert_eq!(std::mem::size_of::<EventRegistrationToken>(), 8);
        assert_eq!(
            std::mem::size_of::<IUIElementVtbl>(),
            102 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IUIElement10Vtbl>(),
            13 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IUIElementStaticsVtbl>(),
            46 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IInspectableVtbl>(),
            6 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IPointerRoutedEventArgsVtbl>(),
            12 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IPointerPointVtbl>(),
            14 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IFocusManagerStaticsVtbl>(),
            7 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IFocusManagerStatics7Vtbl>(),
            7 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<ITextBlockVtbl>(),
            50 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IVectorComPtrVtbl>(),
            18 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IGridVtbl>(),
            8 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IGrid2Vtbl>(),
            14 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IRowDefinitionVtbl>(),
            13 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IColumnDefinitionVtbl>(),
            13 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IItemsWrapGridVtbl>(),
            25 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IScrollViewerVtbl>(),
            66 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<ICompositeTransformVtbl>(),
            24 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IFrameworkElementAutomationPeerStaticsVtbl>(),
            8 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IAutomationPeerVtbl>(),
            39 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IInvokeProviderVtbl>(),
            7 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IFrameworkElementVtbl>(),
            53 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IGeneralTransformVtbl>(),
            10 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<ICompositionTargetStaticsVtbl>(),
            10 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IBrushVtbl>(),
            12 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<ISolidColorBrushVtbl>(),
            8 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IAcrylicBrushVtbl>(),
            16 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IAcrylicBrush2Vtbl>(),
            8 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IXamlCompositionBrushBaseVtbl>(),
            8 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IGradientBrushVtbl>(),
            14 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IGradientStopVtbl>(),
            10 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<ILinearGradientBrushVtbl>(),
            10 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IVectorGradientStopVtbl>(),
            18 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IElementCompositionPreviewStaticsVtbl>(),
            10 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            std::mem::size_of::<IElementCompositionPreviewStatics2Vtbl>(),
            10 * std::mem::size_of::<*const c_void>()
        );
        assert_eq!(
            WinRtColor::parse_hex("#CC141925"),
            Some(WinRtColor { a: 0xCC, r: 0x14, g: 0x19, b: 0x25 })
        );
    }
}
