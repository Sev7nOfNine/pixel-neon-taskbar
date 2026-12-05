//! Pixel Neon Taskbar's helper inside Explorer (Windows 11's XAML taskbar).
//!
//! The app asks Windows to load this library into Explorer as a XAML diagnostics helper
//! (InitializeXamlDiagnosticsEx). It watches Explorer's XAML tree for each taskbar (a
//! DesktopWindowXamlSource whose content is the TaskbarFrame), finds its two rectangles
//! "BackgroundFill" (the background) and "BackgroundStroke" (the thin line), and paints them as
//! the app asks through a small shared memory block (src/tap_protocol.rs).
//! When the app goes away, every taskbar is put back as Windows drew it.

#[path = "../../src/tap_protocol.rs"]
mod protocol;
mod xaml;

use protocol::*;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::{Mutex, Once};
use windows::core::{implement, IInspectable, IUnknown, Interface, Result, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Foundation::Numerics::Vector2;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::System::{DispatcherQueue, DispatcherQueueHandler};
use windows::UI::Composition::{CompositionBrush, CompositionEffectSourceParameter, Compositor, SpriteVisual, Visual};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::System::WinRT::Graphics::Direct2D::{IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl, GRAPHICS_EFFECT_PROPERTY_MAPPING};
use xaml::*;

const E_INVALIDARG: HRESULT = HRESULT(0x8007_0057u32 as i32);
const E_FAIL: HRESULT = HRESULT(0x8000_4005u32 as i32);
const E_POINTER: HRESULT = HRESULT(0x8000_4003u32 as i32);
const CLASS_E_NOAGGREGATION: HRESULT = HRESULT(0x8004_0110u32 as i32);
const CLASS_E_CLASSNOTAVAILABLE: HRESULT = HRESULT(0x8004_0111u32 as i32);

// ---------------------------------------------------------------- shared state

/// What the app wants, copied out of the shared memory.
static WANTED: Mutex<Vec<TapEntry>> = Mutex::new(Vec::new());
/// One dispatcher per XAML thread that owns a taskbar.
static DISPATCHERS: Mutex<Vec<(u32, DispatcherQueue)>> = Mutex::new(Vec::new());
/// The taskbars found (XAML handle, top-level window), to tell the app.
static FOUND: Mutex<Vec<(u64, isize)>> = Mutex::new(Vec::new());
static WORKER: Once = Once::new();
/// The shared block's name, given by the app (initialization data).
static BLOCK: std::sync::OnceLock<String> = std::sync::OnceLock::new();

// ---------------------------------------------------------------- the Start menu itself
//
// Loaded into StartMenuExperienceHost.exe (the Start menu's own process), the helper paints the
// menu's background ("AcrylicBorder"). The app passes the look as initialization data:
// "startmenu:<accent>:<RRGGBBAA>"; loading it again with new data changes the look.

/// (accent, colour) wanted for the Start menu.
static START_LOOK: Mutex<Option<(u32, [u8; 4])>> = Mutex::new(None);
const START_ELEMENT: &str = "AcrylicBorder";

struct StartElem {
    handle: u64,
    elem: IInspectable,
    original: Option<IInspectable>,
    painted: bool,
}

thread_local! {
    static START_ELEMS: RefCell<Vec<StartElem>> = const { RefCell::new(Vec::new()) };
    static START_LOGGED: RefCell<u32> = const { RefCell::new(0) };
}

fn parse_start_look(data: &str) -> Option<(u32, [u8; 4])> {
    let rest = data.strip_prefix("startmenu:")?;
    let (a, c) = rest.split_once(':')?;
    let accent: u32 = a.parse().ok()?;
    let h = c.trim_start_matches('#');
    if h.len() != 8 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((accent, [b(0)?, b(2)?, b(4)?, b(6)?]))
}

fn paint_start(e: &mut StartElem) -> Result<()> {
    let look = START_LOOK.lock().ok().and_then(|l| *l);
    match look {
        Some((accent, c)) if accent != ACCENT_NORMAL => {
            let brush = match accent {
                ACCENT_OPAQUE => solid_brush([c[0], c[1], c[2], 255])?,
                ACCENT_CLEAR => solid_brush(c)?,
                _ => acrylic_brush(c)?, // acrylic, and blur (the closest look here)
            };
            set_background(&e.elem, Some(&brush))?;
            e.painted = true;
        }
        _ => {
            if e.painted {
                set_background(&e.elem, e.original.as_ref())?;
                e.painted = false;
            }
        }
    }
    Ok(())
}

fn start_menu_element(handle: u64, name: &str, ty: &str, diag: &IXamlDiagnostics) {
    if name.contains("Acrylic") || name.contains("Background") {
        let n = START_LOGGED.with(|c| {
            let mut c = c.borrow_mut();
            *c += 1;
            *c
        });
        if n <= 40 {
            log(&format!("start menu element {name:?} ({ty})"));
        }
    }
    if name != START_ELEMENT {
        return;
    }
    let Ok(elem) = diag.inspectable_from_handle(handle) else { return };
    let original = background(&elem).ok().flatten();
    START_ELEMS.with(|s| {
        let mut s = s.borrow_mut();
        // Already known (a second load replays the tree): keep its first, true original.
        let mut e = match s.iter().position(|x| x.handle == handle) {
            Some(i) => s.remove(i),
            None => StartElem { handle, elem, original, painted: false },
        };
        match paint_start(&mut e) {
            Ok(()) => log(&format!("start menu painted: {:?}", START_LOOK.lock().ok().and_then(|l| *l))),
            Err(err) => log(&format!("start menu paint failed: {err:?}")),
        }
        s.push(e);
    });
}

fn is_start_host() -> bool {
    let mut buf = [0u16; 520];
    let n = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    String::from_utf16_lossy(&buf[..n]).to_ascii_lowercase().ends_with("startmenuexperiencehost.exe")
}

/// A short log of what the helper sees, beside the app's settings (kept under 256 KB).
fn log(line: &str) {
    use std::io::Write;
    let Ok(base) = std::env::var("LOCALAPPDATA") else { return };
    let dir = std::path::Path::new(&base).join("PixelNeonTaskbar");
    let path = dir.join("tap.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{t} [{}] {line}", thread_id());
    }
}

struct Bar {
    handle: u64,
    taskbar: isize,
    frame: IInspectable,
    fill: Option<IShape>,
    fill_obj: Option<IInspectable>,
    stroke: Option<IUIElement>,
    original: Option<Option<IInspectable>>,
    /// The brush we put on the background.
    ours: Option<IInspectable>,
    sprite: Option<SpriteVisual>,
    applied: Option<Option<TapEntry>>,
}

thread_local! {
    static BARS: RefCell<Vec<Bar>> = const { RefCell::new(Vec::new()) };
    static PENDING: RefCell<Vec<(u64, IInspectable, u32)>> = const { RefCell::new(Vec::new()) };
}

fn thread_id() -> u32 {
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

// ---------------------------------------------------------------- the blur effect (Direct2D effects)

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Blur,
    Flood,
    Composite,
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    kind: Kind,
    name: RefCell<HSTRING>,
    amount: f32,
    color: [f32; 4],
    sources: Vec<IGraphicsEffectSource>,
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.borrow().clone())
    }
    fn SetName(&self, name: &HSTRING) -> Result<()> {
        *self.name.borrow_mut() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(match self.kind {
            Kind::Blur => GUID::from_u128(0x1feb6d69_2fe6_4ac9_8c58_1d7f93e7a6a5),
            Kind::Flood => GUID::from_u128(0x61c23c20_ae69_4d8e_94cf_50078df638f2),
            Kind::Composite => GUID::from_u128(0x48fc9f51_f6ac_48f1_8b58_3b28ac46f76d),
        })
    }
    fn GetNamedPropertyMapping(&self, name: &PCWSTR, index: *mut u32, mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        let n = unsafe { name.to_string() }.unwrap_or_default();
        if self.kind == Kind::Blur && n == "BlurAmount" && !index.is_null() && !mapping.is_null() {
            unsafe {
                *index = 0;
                *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING(1); // direct
            }
            return Ok(());
        }
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(match self.kind {
            Kind::Blur => 3,
            Kind::Flood | Kind::Composite => 1,
        })
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        let v: IInspectable = match (self.kind, index) {
            (Kind::Blur, 0) => PropertyValue::CreateSingle(self.amount)?, // standard deviation
            (Kind::Blur, 1) => PropertyValue::CreateUInt32(1)?,          // balanced
            (Kind::Blur, 2) => PropertyValue::CreateUInt32(1)?,          // hard edges
            (Kind::Flood, 0) => PropertyValue::CreateSingleArray(&self.color)?,
            (Kind::Composite, 0) => PropertyValue::CreateUInt32(0)?, // source over
            _ => return Err(E_INVALIDARG.into()),
        };
        v.cast()
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        self.sources.get(index as usize).cloned().ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}

fn effect(kind: Kind, name: &str, amount: f32, color: [f32; 4], sources: Vec<IGraphicsEffectSource>) -> IGraphicsEffect {
    Effect { kind, name: RefCell::new(HSTRING::from(name)), amount, color, sources }.into()
}

/// The desktop behind the taskbar, blurred, with the colour laid over it.
fn blur_brush(comp: &Compositor, amount: f32, c: [u8; 4]) -> Result<CompositionBrush> {
    let backdrop: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(&HSTRING::from("backdrop"))?.cast()?;
    let blur = effect(Kind::Blur, "Blur", amount, [0.0; 4], vec![backdrop]);
    let col = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, c[3] as f32 / 255.0];
    let flood = effect(Kind::Flood, "Tint", 0.0, col, vec![]);
    let all = effect(Kind::Composite, "Composite", 0.0, [0.0; 4], vec![blur.cast()?, flood.cast()?]);
    let factory = comp.CreateEffectFactory(&all)?;
    let brush = factory.CreateBrush()?;
    let host: CompositionBrush = comp.CreateHostBackdropBrush()?.cast()?;
    brush.SetSourceParameter(&HSTRING::from("backdrop"), &host)?;
    brush.cast()
}

// ---------------------------------------------------------------- painting, on the taskbar's own thread

fn find_named(root: &IInspectable, name: &str, budget: &mut u32) -> Option<IInspectable> {
    for child in children(root).ok()? {
        if *budget == 0 {
            return None;
        }
        *budget -= 1;
        if let Ok(fe) = child.cast::<IFrameworkElement>() {
            if fe.name().map(|s| s == name).unwrap_or(false) {
                return Some(child);
            }
        }
        if let Some(found) = find_named(&child, name, budget) {
            return Some(found);
        }
    }
    None
}

fn paint(bar: &mut Bar, want: Option<TapEntry>) -> Result<()> {
    if bar.applied == Some(want) {
        return Ok(());
    }
    if bar.fill.is_none() {
        let mut budget = 4000;
        if let Some(f) = find_named(&bar.frame, "BackgroundFill", &mut budget) {
            bar.fill = f.cast::<IShape>().ok();
            bar.fill_obj = Some(f);
        }
    }
    if bar.stroke.is_none() {
        let mut budget = 4000;
        bar.stroke = find_named(&bar.frame, "BackgroundStroke", &mut budget).and_then(|f| f.cast::<IUIElement>().ok());
    }
    let (Some(fill), Some(fill_obj)) = (bar.fill.clone(), bar.fill_obj.clone()) else {
        log(&format!("taskbar {:#x}: BackgroundFill not found yet", bar.taskbar));
        return Ok(()); // not built yet: tried again at the next change
    };
    let normal = want.map(|w| w.accent == ACCENT_NORMAL).unwrap_or(true);
    if normal {
        bar.ours = None;
        if let Some(orig) = bar.original.take() {
            fill.set_fill(orig.as_ref())?;
        }
        if let Some(s) = &bar.sprite {
            s.SetOpacity(0.0)?;
        }
        if let Some(st) = &bar.stroke {
            st.set_visible(true)?;
        }
        bar.applied = Some(want);
        return Ok(());
    }
    let w = want.unwrap();
    if bar.original.is_none() {
        bar.original = Some(fill.fill().ok().flatten());
    }
    let mut sprite_on = false;
    let brush = match w.accent {
        ACCENT_OPAQUE => solid_brush([w.color[0], w.color[1], w.color[2], 255])?,
        ACCENT_CLEAR => solid_brush(w.color)?,
        ACCENT_ACRYLIC => acrylic_brush(w.color)?,
        _ => {
            // Blur: the rectangle goes clear and a composition layer draws the blurred desktop.
            let made = (|| -> Result<()> {
                if bar.sprite.is_none() {
                    let comp = element_visual(&fill_obj)?.Compositor()?;
                    let sprite = comp.CreateSpriteVisual()?;
                    sprite.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
                    let v: Visual = sprite.cast()?;
                    set_child_visual(&fill_obj, &v)?;
                    bar.sprite = Some(sprite);
                }
                let sprite = bar.sprite.clone().unwrap();
                let comp = sprite.Compositor()?;
                sprite.SetBrush(&blur_brush(&comp, w.blur, w.color)?)?;
                sprite.SetOpacity(1.0)?;
                Ok(())
            })();
            if let Err(e) = &made {
                log(&format!("blur layer failed, frosted glass instead: {e:?}"));
            }
            if made.is_ok() {
                sprite_on = true;
                solid_brush([0, 0, 0, 0])?
            } else {
                // No custom effect here: the frosted glass is the closest look.
                acrylic_brush(w.color)?
            }
        }
    };
    fill.set_fill(Some(&brush))?;
    bar.ours = Some(brush);
    if let Ok(ui) = fill_obj.cast::<IUIElement>() {
        let _ = ui.set_opacity(1.0);
    }
    if !sprite_on {
        if let Some(s) = &bar.sprite {
            s.SetOpacity(0.0)?;
        }
    }
    if let Some(st) = &bar.stroke {
        st.set_visible(w.show_line != 0)?;
    }
    bar.applied = Some(want);
    Ok(())
}

fn apply_here() {
    retry_pending();
    let wanted = WANTED.lock().map(|w| w.clone()).unwrap_or_default();
    BARS.with(|b| {
        for bar in b.borrow_mut().iter_mut() {
            let want = wanted.iter().find(|e| e.taskbar as isize == bar.taskbar).copied();
            match paint(bar, want) {
                Ok(()) => {}
                Err(e) => log(&format!("taskbar {:#x}: paint failed: {e:?}", bar.taskbar)),
            }
        }
    });
}

fn same_object(a: &IInspectable, b: &IInspectable) -> bool {
    match (a.cast::<IUnknown>(), b.cast::<IUnknown>()) {
        (Ok(x), Ok(y)) => x.as_raw() == y.as_raw(),
        _ => false,
    }
}

/// Explorer repaints its own background in some moments (opening Start, for one): when the
/// background isn't ours any more, it's put back at once. The line and the opacity too.
fn verify_here() {
    BARS.with(|b| {
        for bar in b.borrow_mut().iter_mut() {
            let (Some(fill), Some(ours), Some(Some(w))) = (bar.fill.clone(), bar.ours.clone(), bar.applied) else {
                continue;
            };
            let current = fill.fill().ok().flatten();
            if !current.as_ref().map(|c| same_object(c, &ours)).unwrap_or(false) {
                if fill.set_fill(Some(&ours)).is_ok() {
                    log(&format!("taskbar {:#x}: Explorer changed the background, painted again", bar.taskbar));
                }
            }
            if let Some(ui) = bar.fill_obj.as_ref().and_then(|f| f.cast::<IUIElement>().ok()) {
                if ui.opacity().map(|o| o < 0.999).unwrap_or(false) {
                    let _ = ui.set_opacity(1.0);
                    log(&format!("taskbar {:#x}: background opacity put back", bar.taskbar));
                }
            }
            if let Some(st) = &bar.stroke {
                let want = w.show_line != 0;
                if st.visible().map(|v| v != want).unwrap_or(false) {
                    let _ = st.set_visible(want);
                }
            }
        }
    });
}

fn dispatch_all() {
    dispatch(false);
}

fn dispatch(verify_only: bool) {
    let list: Vec<DispatcherQueue> = DISPATCHERS.lock().map(|d| d.iter().map(|(_, q)| q.clone()).collect()).unwrap_or_default();
    for q in list {
        let _ = q.TryEnqueue(&DispatcherQueueHandler::new(move || {
            if verify_only {
                verify_here();
            } else {
                apply_here();
                verify_here();
            }
            Ok(())
        }));
    }
}

// ---------------------------------------------------------------- finding the taskbars

fn is_frame(e: &IInspectable) -> bool {
    let class = e.GetRuntimeClassName().map(|s| s.to_string()).unwrap_or_default();
    class == "Taskbar.TaskbarFrame" || e.cast::<IFrameworkElement>().and_then(|f| f.name()).map(|n| n == "TaskbarFrame").unwrap_or(false)
}

/// The TaskbarFrame: the content itself, or a few levels inside it.
fn find_frame(content: &IInspectable) -> Option<IInspectable> {
    if is_frame(content) {
        return Some(content.clone());
    }
    fn walk(e: &IInspectable, depth: u32, budget: &mut u32) -> Option<IInspectable> {
        if depth == 0 {
            return None;
        }
        for c in children(e).ok()? {
            if *budget == 0 {
                return None;
            }
            *budget -= 1;
            if is_frame(&c) {
                return Some(c);
            }
            if let Some(f) = walk(&c, depth - 1, budget) {
                return Some(f);
            }
        }
        None
    }
    let mut budget = 200;
    walk(content, 4, &mut budget)
}

/// Ok(true): handled (a taskbar, or something else). Ok(false): not ready yet, try later.
fn register_source(handle: u64, src: &IInspectable) -> Result<bool> {
    let source: IDesktopWindowXamlSource = src.cast()?;
    let content = match source.content() {
        Ok(c) => c,
        Err(_) => return Ok(false),
    };
    // On Windows 11 the source holds a Grid, and the TaskbarFrame sits inside it.
    let Some(frame) = find_frame(&content) else {
        let class = content.GetRuntimeClassName().map(|s| s.to_string()).unwrap_or_default();
        // A Grid may get its frame a moment later: look again; anything else isn't a taskbar.
        return Ok(class != "Windows.UI.Xaml.Controls.Grid");
    };
    let content = frame;
    let native: IDesktopWindowXamlSourceNative = src.cast()?;
    let island = native.window()?;
    let top = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetAncestor(island as _, windows_sys::Win32::UI::WindowsAndMessaging::GA_ROOT) } as isize;
    log(&format!("taskbar found: island {island:#x}, window {top:#x}"));
    BARS.with(|b| {
        let mut b = b.borrow_mut();
        b.retain(|x| x.handle != handle);
        b.push(Bar { handle, taskbar: top, frame: content, fill: None, fill_obj: None, stroke: None, original: None, ours: None, sprite: None, applied: None });
    });
    if let Ok(mut f) = FOUND.lock() {
        f.retain(|x| x.0 != handle);
        f.push((handle, top));
    }
    if let Ok(q) = DispatcherQueue::GetForCurrentThread() {
        if let Ok(mut d) = DISPATCHERS.lock() {
            let id = thread_id();
            if !d.iter().any(|(t, _)| *t == id) {
                d.push((id, q));
            }
        }
    }
    Ok(true)
}

fn retry_pending() {
    let pending: Vec<(u64, IInspectable, u32)> = PENDING.with(|p| p.borrow_mut().drain(..).collect());
    let mut left = Vec::new();
    for (h, src, tries) in pending {
        // A source that never shows a taskbar is let go after a few hundred looks.
        if tries < 300 && !register_source(h, &src).unwrap_or(false) {
            left.push((h, src, tries + 1));
        }
    }
    PENDING.with(|p| p.borrow_mut().extend(left));
}

#[implement(IVisualTreeServiceCallback2, IVisualTreeServiceCallback)]
struct Watcher {
    diag: IXamlDiagnostics,
    start_menu: bool,
}

impl IVisualTreeServiceCallback_Impl for Watcher_Impl {
    unsafe fn OnVisualTreeChange(&self, _relation: ParentChildRelation, element: VisualElement, mutation: i32) -> HRESULT {
        let ty = bstr_text(element.type_name);
        if self.start_menu {
            if mutation == 0 {
                start_menu_element(element.handle, &bstr_text(element.name), &ty, &self.diag);
            } else if mutation == 1 {
                START_ELEMS.with(|s| s.borrow_mut().retain(|x| x.handle != element.handle));
            }
            return HRESULT(0);
        }
        if mutation == 0 && (ty.contains("XamlSource") || ty.contains("TaskbarFrame")) {
            log(&format!("seen {ty} ({})", element.handle));
        }
        if mutation == 0 && ty == "Windows.UI.Xaml.Hosting.DesktopWindowXamlSource" {
            if let Ok(src) = self.diag.inspectable_from_handle(element.handle) {
                match register_source(element.handle, &src) {
                    Ok(true) => apply_here(),
                    _ => PENDING.with(|p| p.borrow_mut().push((element.handle, src, 0))),
                }
            }
        } else if mutation == 1 {
            BARS.with(|b| b.borrow_mut().retain(|x| x.handle != element.handle));
            PENDING.with(|p| p.borrow_mut().retain(|x| x.0 != element.handle));
            if let Ok(mut f) = FOUND.lock() {
                f.retain(|x| x.0 != element.handle);
            }
        } else if PENDING.with(|p| !p.borrow().is_empty()) {
            apply_here();
        }
        HRESULT(0)
    }
}

impl IVisualTreeServiceCallback2_Impl for Watcher_Impl {
    unsafe fn OnElementStateChanged(&self, _element: u64, _state: i32, _context: PCWSTR) -> HRESULT {
        HRESULT(0)
    }
}

// ---------------------------------------------------------------- talking with the app

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn worker() {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, FILE_MAP_ALL_ACCESS, PAGE_READWRITE};
    use windows_sys::Win32::System::Threading::{CreateEventW, OpenProcess, WaitForMultipleObjects, PROCESS_SYNCHRONIZE};
    let size = std::mem::size_of::<TapShared>();
    let block = BLOCK.get().cloned().unwrap_or_else(|| MAPPING_NAME.to_string());
    let name = wide(&block);
    let ev_name = wide(&event_name(&block));
    log(&format!("worker: block {block}"));
    unsafe {
        let map = CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, 0, size as u32, name.as_ptr());
        if map.is_null() {
            return;
        }
        let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, size).Value as *mut TapShared;
        if view.is_null() {
            return;
        }
        let ev = CreateEventW(std::ptr::null(), 0, 0, ev_name.as_ptr());
        if (*view).magic != MAGIC {
            std::ptr::write_bytes(view as *mut u8, 0, size);
            (*view).magic = MAGIC;
            (*view).version = VERSION;
        }
        let mut owner_pid = 0u32;
        let mut owner: HANDLE = std::ptr::null_mut();
        loop {
            let handles = [ev, owner];
            let n = if owner.is_null() { 1 } else { 2 };
            // Woken by the app, or every 100 ms to check Explorer hasn't painted over us.
            let r = WaitForMultipleObjects(n, handles.as_ptr(), 0, 100);
            let sh = &mut *view;
            sh.heartbeat = sh.heartbeat.wrapping_add(1);
            if r == windows_sys::Win32::Foundation::WAIT_TIMEOUT && sh.seq == sh.done_seq && sh.owner_pid == owner_pid {
                dispatch(true);
                continue;
            }
            if n == 2 && r == WAIT_OBJECT_0 + 1 {
                // The app is gone: every taskbar goes back to how Windows draws it.
                CloseHandle(owner);
                owner = std::ptr::null_mut();
                owner_pid = 0;
                sh.owner_pid = 0;
                sh.entry_count = 0;
                if let Ok(mut w) = WANTED.lock() {
                    w.clear();
                }
                dispatch_all();
                continue;
            }
            if sh.owner_pid != owner_pid {
                if !owner.is_null() {
                    CloseHandle(owner);
                }
                owner_pid = sh.owner_pid;
                owner = if owner_pid != 0 { OpenProcess(PROCESS_SYNCHRONIZE, 0, owner_pid) } else { std::ptr::null_mut() };
            }
            if let Ok(found) = FOUND.lock() {
                let k = found.len().min(MAX);
                for (i, (_, h)) in found.iter().take(k).enumerate() {
                    sh.bars[i] = *h as u64;
                }
                sh.bar_count = k as u32;
            }
            if r == WAIT_OBJECT_0 || sh.seq != sh.done_seq {
                let k = (sh.entry_count as usize).min(MAX);
                let list: Vec<TapEntry> = sh.entries[..k].to_vec();
                if let Ok(mut w) = WANTED.lock() {
                    *w = list;
                }
                sh.done_seq = sh.seq;
                dispatch_all();
            }
        }
    }
}

struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}
impl SendPtr {
    fn get(&self) -> *mut c_void {
        self.0
    }
}

fn start(site: &IUnknown) -> Result<()> {
    let diag: IXamlDiagnostics = site.cast()?;
    let vts: IVisualTreeService = site.cast()?;
    let data = diag.initialization_data();
    let start_menu = is_start_host();
    if start_menu {
        let look = parse_start_look(&data);
        if let Ok(mut l) = START_LOOK.lock() {
            *l = look;
        }
        log(&format!("start: loaded into the Start menu, look {look:?}"));
    } else {
        if !data.is_empty() {
            let _ = BLOCK.set(data);
        }
        log(&format!("start: loaded into Explorer, block {:?}", BLOCK.get()));
    }
    let cb: IVisualTreeServiceCallback2 = Watcher { diag, start_menu }.into();
    if !start_menu {
        WORKER.call_once(|| {
            let _ = std::thread::Builder::new().name("pnt-tap".into()).spawn(worker);
        });
    }
    // Asking for the tree from the XAML thread itself would wait forever: it's done from another one.
    let v = SendPtr(vts.into_raw());
    let c = SendPtr(cb.into_raw());
    std::thread::spawn(move || unsafe {
        let vts = IVisualTreeService::from_raw(v.get());
        let cb = IUnknown::from_raw(c.get());
        let r = vts.advise(&cb);
        log(&format!("advise: {r:?}"));
        std::mem::forget(cb);
        std::mem::forget(vts);
    });
    Ok(())
}

#[implement(IObjectWithSite)]
struct Tap {
    site: RefCell<Option<IUnknown>>,
}

impl IObjectWithSite_Impl for Tap_Impl {
    fn SetSite(&self, site: Option<&IUnknown>) -> Result<()> {
        *self.site.borrow_mut() = site.cloned();
        if let Some(s) = site {
            start(s)?;
        }
        Ok(())
    }
    fn GetSite(&self, riid: *const GUID, ppvsite: *mut *mut c_void) -> Result<()> {
        match self.site.borrow().as_ref() {
            Some(s) => unsafe { s.query(riid, ppvsite).ok() },
            None => Err(E_FAIL.into()),
        }
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Option<&IUnknown>, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let tap: IObjectWithSite = Tap { site: RefCell::new(None) }.into();
        unsafe { tap.query(riid, ppv).ok() }
    }
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Called by COM with valid pointers.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(clsid: *const GUID, iid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    if ppv.is_null() || clsid.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if *clsid != GUID::from_u128(TAP_CLSID) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let f: IClassFactory = Factory.into();
    f.query(iid, ppv)
}

/// Explorer keeps the helper: XAML holds objects made here.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    HRESULT(1)
}
