//! The few XAML and XAML-diagnostics doors the helper uses, written by hand.
//! Interface ids and method order come from Windows' own metadata (tools/genbind/xaml-reference.rs);
//! each vtable lists only the methods up to the last one used.

use std::ffi::c_void;
use windows::core::{IInspectable, IInspectable_Vtbl, IUnknown, IUnknown_Vtbl, Interface, Result, Type, HRESULT, HSTRING, PCWSTR};

type Slot = usize; // a method we don't call: only its place matters

// ---------------------------------------------------------------- XAML diagnostics (Win32 COM)

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SourceInfo {
    pub file_name: *mut u16,
    pub line_number: u32,
    pub column_number: u32,
    pub char_position: u32,
    pub hash: *mut u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VisualElement {
    pub handle: u64,
    pub src_info: SourceInfo,
    pub type_name: *mut u16,
    pub name: *mut u16,
    pub num_children: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParentChildRelation {
    pub parent: u64,
    pub child: u64,
    pub child_index: u32,
}

/// A BSTR owned by the caller, read without taking it.
pub fn bstr_text(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let mut n = 0usize;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

windows::core::imp::define_interface!(IXamlDiagnostics, IXamlDiagnostics_Vtbl, 0x18c9e2b6_3f43_4116_9f2b_ff935d7770d2);
#[repr(C)]
pub struct IXamlDiagnostics_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetDispatcher: Slot,
    pub GetUiLayer: Slot,
    pub GetApplication: Slot,
    pub GetIInspectableFromHandle: unsafe extern "system" fn(*mut c_void, u64, *mut *mut c_void) -> HRESULT,
    pub GetHandleFromIInspectable: Slot,
    pub HitTest: Slot,
    pub RegisterInstance: Slot,
    pub GetInitializationData: unsafe extern "system" fn(*mut c_void, *mut windows::core::BSTR) -> HRESULT,
}
impl IXamlDiagnostics {
    /// The text the app passed to InitializeXamlDiagnosticsEx.
    pub fn initialization_data(&self) -> String {
        let mut b = windows::core::BSTR::new();
        unsafe {
            if (Interface::vtable(self).GetInitializationData)(self.as_raw(), &mut b).is_ok() {
                return b.to_string();
            }
        }
        String::new()
    }
    pub fn inspectable_from_handle(&self, handle: u64) -> Result<IInspectable> {
        let mut out = std::ptr::null_mut();
        unsafe { (Interface::vtable(self).GetIInspectableFromHandle)(self.as_raw(), handle, &mut out).and_then(|| Type::from_abi(out)) }
    }
}

windows::core::imp::define_interface!(IVisualTreeService, IVisualTreeService_Vtbl, 0xa593b11a_d17f_48bb_8f66_83910731c8a5);
#[repr(C)]
pub struct IVisualTreeService_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub AdviseVisualTreeChange: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}
impl IVisualTreeService {
    pub fn advise(&self, callback: &IUnknown) -> Result<()> {
        unsafe { (Interface::vtable(self).AdviseVisualTreeChange)(self.as_raw(), callback.as_raw()).ok() }
    }
}

#[windows::core::interface("aa7a8931-80e4-4fec-8f3b-553f87b4966e")]
pub unsafe trait IVisualTreeServiceCallback: IUnknown {
    fn OnVisualTreeChange(&self, relation: ParentChildRelation, element: VisualElement, mutation: i32) -> HRESULT;
}

#[windows::core::interface("bad9eb88-ae77-4397-b948-5fa2db0a19ea")]
pub unsafe trait IVisualTreeServiceCallback2: IVisualTreeServiceCallback {
    fn OnElementStateChanged(&self, element: u64, state: i32, context: PCWSTR) -> HRESULT;
}

windows::core::imp::define_interface!(IDesktopWindowXamlSourceNative, IDesktopWindowXamlSourceNative_Vtbl, 0x3cbcf1bf_2f76_4e9c_96ab_e84b37972554);
#[repr(C)]
pub struct IDesktopWindowXamlSourceNative_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub AttachToWindow: Slot,
    pub WindowHandle: unsafe extern "system" fn(*mut c_void, *mut isize) -> HRESULT,
}
impl IDesktopWindowXamlSourceNative {
    pub fn window(&self) -> Result<isize> {
        let mut h = 0isize;
        unsafe { (Interface::vtable(self).WindowHandle)(self.as_raw(), &mut h).map(|| h) }
    }
}

// ---------------------------------------------------------------- XAML (WinRT)

windows::core::imp::define_interface!(IDesktopWindowXamlSource, IDesktopWindowXamlSource_Vtbl, 0xd585bfe1_00ff_51be_ba1d_a1329956ea0a);
#[repr(C)]
pub struct IDesktopWindowXamlSource_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Content: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
impl IDesktopWindowXamlSource {
    pub fn content(&self) -> Result<IInspectable> {
        let mut out = std::ptr::null_mut();
        unsafe { (Interface::vtable(self).Content)(self.as_raw(), &mut out).and_then(|| Type::from_abi(out)) }
    }
}

windows::core::imp::define_interface!(IFrameworkElement, IFrameworkElement_Vtbl, 0xa391d09b_4a99_4b7c_9d8d_6fa5d01f6fbf);
#[repr(C)]
pub struct IFrameworkElement_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub skip: [Slot; 27], // Triggers .. SetMargin
    pub Name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
impl IFrameworkElement {
    pub fn name(&self) -> Result<String> {
        // HSTRING is one pointer wide; Windows writes the string it hands over into it.
        let mut h = HSTRING::new();
        unsafe { (Interface::vtable(self).Name)(self.as_raw(), &mut h as *mut HSTRING as *mut *mut c_void).ok()? };
        Ok(h.to_string())
    }
}

windows::core::imp::define_interface!(IUIElement, IUIElement_Vtbl, 0x676d0be9_b65c_41c6_ba40_58cf87f201c1);
#[repr(C)]
pub struct IUIElement_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub DesiredSize: Slot,
    pub AllowDrop: Slot,
    pub SetAllowDrop: Slot,
    pub Opacity: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub SetOpacity: unsafe extern "system" fn(*mut c_void, f64) -> HRESULT,
    pub skip: [Slot; 10], // Clip .. SetIsHitTestVisible
    pub Visibility: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub SetVisibility: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
}
impl IUIElement {
    pub fn opacity(&self) -> Result<f64> {
        let mut v = 0.0f64;
        unsafe { (Interface::vtable(self).Opacity)(self.as_raw(), &mut v).map(|| v) }
    }
    pub fn set_opacity(&self, v: f64) -> Result<()> {
        unsafe { (Interface::vtable(self).SetOpacity)(self.as_raw(), v).ok() }
    }
    pub fn visible(&self) -> Result<bool> {
        let mut v = 0i32;
        unsafe { (Interface::vtable(self).Visibility)(self.as_raw(), &mut v).map(|| v == 0) }
    }
    pub fn set_visible(&self, visible: bool) -> Result<()> {
        unsafe { (Interface::vtable(self).SetVisibility)(self.as_raw(), if visible { 0 } else { 1 }).ok() }
    }
}

windows::core::imp::define_interface!(IShape, IShape_Vtbl, 0x786f2b75_9aa0_454d_ae06_a2466e37c832);
#[repr(C)]
pub struct IShape_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Fill: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetFill: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}
impl IShape {
    pub fn fill(&self) -> Result<Option<IInspectable>> {
        let mut out = std::ptr::null_mut();
        unsafe {
            (Interface::vtable(self).Fill)(self.as_raw(), &mut out).ok()?;
            Ok(if out.is_null() { None } else { Some(IInspectable::from_raw(out)) })
        }
    }
    /// The brush must be a Windows.UI.Xaml.Media.Brush (passed as its IBrush), or None.
    pub fn set_fill(&self, brush: Option<&IInspectable>) -> Result<()> {
        let raw = match brush {
            Some(b) => {
                let ib: IBrush = b.cast()?;
                let p = ib.as_raw();
                let r = unsafe { (Interface::vtable(self).SetFill)(self.as_raw(), p).ok() };
                drop(ib);
                return r;
            }
            None => std::ptr::null_mut(),
        };
        unsafe { (Interface::vtable(self).SetFill)(self.as_raw(), raw).ok() }
    }
}

windows::core::imp::define_interface!(IBorder, IBorder_Vtbl, 0x797c4539_45bd_4633_a044_bfb02ef5170f);
#[repr(C)]
pub struct IBorder_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub skip: [Slot; 4], // BorderBrush .. SetBorderThickness
    pub Background: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetBackground: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

windows::core::imp::define_interface!(IPanel, IPanel_Vtbl, 0xa50a4bbd_8361_469c_90da_e9a40c7474df);
#[repr(C)]
pub struct IPanel_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Children: Slot,
    pub Background: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetBackground: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

/// The background brush of a Border or a Panel (Grid...).
pub fn background(e: &IInspectable) -> Result<Option<IInspectable>> {
    let mut out = std::ptr::null_mut();
    unsafe {
        if let Ok(b) = e.cast::<IBorder>() {
            (Interface::vtable(&b).Background)(b.as_raw(), &mut out).ok()?;
        } else {
            let p: IPanel = e.cast()?;
            (Interface::vtable(&p).Background)(p.as_raw(), &mut out).ok()?;
        }
        Ok(if out.is_null() { None } else { Some(IInspectable::from_raw(out)) })
    }
}

pub fn set_background(e: &IInspectable, brush: Option<&IInspectable>) -> Result<()> {
    let ib: Option<IBrush> = match brush {
        Some(b) => Some(b.cast()?),
        None => None,
    };
    let raw = ib.as_ref().map(|b| b.as_raw()).unwrap_or(std::ptr::null_mut());
    unsafe {
        if let Ok(b) = e.cast::<IBorder>() {
            (Interface::vtable(&b).SetBackground)(b.as_raw(), raw).ok()
        } else {
            let p: IPanel = e.cast()?;
            (Interface::vtable(&p).SetBackground)(p.as_raw(), raw).ok()
        }
    }
}

windows::core::imp::define_interface!(IBrush, IBrush_Vtbl, 0x8806a321_1e06_422c_a1cc_01696559e021);
#[repr(C)]
pub struct IBrush_Vtbl {
    pub base__: IInspectable_Vtbl,
}

windows::core::imp::define_interface!(ISolidColorBrush, ISolidColorBrush_Vtbl, 0x9d850850_66f3_48df_9a8f_824bd5e070af);
#[repr(C)]
pub struct ISolidColorBrush_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Color: Slot,
    pub SetColor: unsafe extern "system" fn(*mut c_void, windows::UI::Color) -> HRESULT,
}

windows::core::imp::define_interface!(IAcrylicBrush, IAcrylicBrush_Vtbl, 0x79bbcf4e_cd66_4f1b_a8b6_cd6d2977c18d);
#[repr(C)]
pub struct IAcrylicBrush_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub BackgroundSource: Slot,
    pub SetBackgroundSource: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    pub TintColor: Slot,
    pub SetTintColor: unsafe extern "system" fn(*mut c_void, windows::UI::Color) -> HRESULT,
    pub TintOpacity: Slot,
    pub SetTintOpacity: unsafe extern "system" fn(*mut c_void, f64) -> HRESULT,
}

windows::core::imp::define_interface!(IAcrylicBrushFactory, IAcrylicBrushFactory_Vtbl, 0x81a32568_f6cc_4013_8363_928ae23b7a61);
#[repr(C)]
pub struct IAcrylicBrushFactory_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub CreateInstance: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void, *mut *mut c_void) -> HRESULT,
}

windows::core::imp::define_interface!(IVisualTreeHelperStatics, IVisualTreeHelperStatics_Vtbl, 0xe75758c4_d25d_4b1d_971f_596f17f12baa);
#[repr(C)]
pub struct IVisualTreeHelperStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub skip: [Slot; 4], // FindElementsInHostCoordinates* x4
    pub GetChild: unsafe extern "system" fn(*mut c_void, *mut c_void, i32, *mut *mut c_void) -> HRESULT,
    pub GetChildrenCount: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> HRESULT,
}

windows::core::imp::define_interface!(IElementCompositionPreviewStatics, IElementCompositionPreviewStatics_Vtbl, 0x08c92b38_ec99_4c55_bc85_a1c180b27646);
#[repr(C)]
pub struct IElementCompositionPreviewStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetElementVisual: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetElementChildVisual: Slot,
    pub SetElementChildVisual: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
}

// ---------------------------------------------------------------- activation

fn factory<I: Interface>(class: &str) -> Result<I> {
    unsafe { windows::Win32::System::WinRT::RoGetActivationFactory::<I>(&HSTRING::from(class)) }
}

fn activate(class: &str) -> Result<IInspectable> {
    unsafe { windows::Win32::System::WinRT::RoActivateInstance(&HSTRING::from(class)) }
}

windows::core::imp::define_interface!(IDependencyObject, IDependencyObject_Vtbl, 0x5c526665_f60e_4912_af59_5fe0680f089d);
#[repr(C)]
pub struct IDependencyObject_Vtbl {
    pub base__: IInspectable_Vtbl,
}

pub fn children(of: &IInspectable) -> Result<Vec<IInspectable>> {
    let f: IVisualTreeHelperStatics = factory("Windows.UI.Xaml.Media.VisualTreeHelper")?;
    let dep: IDependencyObject = of.cast()?;
    let of = &dep;
    let mut n = 0i32;
    unsafe { (Interface::vtable(&f).GetChildrenCount)(f.as_raw(), of.as_raw(), &mut n).ok()? };
    let mut v = Vec::with_capacity(n.max(0) as usize);
    for i in 0..n {
        let mut out = std::ptr::null_mut();
        unsafe {
            if (Interface::vtable(&f).GetChild)(f.as_raw(), of.as_raw(), i, &mut out).is_ok() && !out.is_null() {
                v.push(IInspectable::from_raw(out));
            }
        }
    }
    Ok(v)
}

fn color(c: [u8; 4]) -> windows::UI::Color {
    windows::UI::Color { A: c[3], R: c[0], G: c[1], B: c[2] }
}

pub fn solid_brush(c: [u8; 4]) -> Result<IInspectable> {
    let b = activate("Windows.UI.Xaml.Media.SolidColorBrush")?;
    let s: ISolidColorBrush = b.cast()?;
    unsafe { (Interface::vtable(&s).SetColor)(s.as_raw(), color(c)).ok()? };
    Ok(b)
}

/// The frosted glass of Windows, behind the window (host backdrop), tinted.
pub fn acrylic_brush(c: [u8; 4]) -> Result<IInspectable> {
    let f: IAcrylicBrushFactory = factory("Windows.UI.Xaml.Media.AcrylicBrush")?;
    let mut inner = std::ptr::null_mut();
    let mut out = std::ptr::null_mut();
    unsafe {
        (Interface::vtable(&f).CreateInstance)(f.as_raw(), std::ptr::null_mut(), &mut inner, &mut out).ok()?;
        if !inner.is_null() {
            drop(IInspectable::from_raw(inner));
        }
        if out.is_null() {
            return Err(windows::core::Error::from(HRESULT(0x8000_4005u32 as i32)));
        }
        let b = IInspectable::from_raw(out);
        let a: IAcrylicBrush = b.cast()?;
        (Interface::vtable(&a).SetBackgroundSource)(a.as_raw(), 0).ok()?; // HostBackdrop
        (Interface::vtable(&a).SetTintColor)(a.as_raw(), color([c[0], c[1], c[2], 255])).ok()?;
        (Interface::vtable(&a).SetTintOpacity)(a.as_raw(), c[3] as f64 / 255.0).ok()?;
        Ok(b)
    }
}

pub fn element_visual(element: &IInspectable) -> Result<windows::UI::Composition::Visual> {
    let f: IElementCompositionPreviewStatics = factory("Windows.UI.Xaml.Hosting.ElementCompositionPreview")?;
    let ui: IUIElement = element.cast()?;
    let mut out = std::ptr::null_mut();
    unsafe { (Interface::vtable(&f).GetElementVisual)(f.as_raw(), ui.as_raw(), &mut out).and_then(|| Type::from_abi(out)) }
}

pub fn set_child_visual(element: &IInspectable, visual: &windows::UI::Composition::Visual) -> Result<()> {
    let f: IElementCompositionPreviewStatics = factory("Windows.UI.Xaml.Hosting.ElementCompositionPreview")?;
    let ui: IUIElement = element.cast()?;
    unsafe { (Interface::vtable(&f).SetElementChildVisual)(f.as_raw(), ui.as_raw(), visual.as_raw()).ok() }
}
