//! CoreSimulator and SimulatorKit through the Objective-C runtime. Every
//! selector here was checked against the type encodings this Mac's Xcode
//! gives (the PR says which); a class or function that isn't there is a
//! `None`, never a call.
#![allow(unsafe_code, reason = "CoreSimulator and SimulatorKit are Objective-C, opened at runtime")]

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};

use block2::{Block, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, NSObjectProtocol, Sel};
use objc2::{ClassType as _, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSView;
use objc2_foundation::{NSArray, NSDictionary, NSPoint, NSRect, NSSize, NSString, NSUUID};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{Button, Direction, Drawn, Place, Touch};

const CORE_SIMULATOR: &str = "/Library/Developer/PrivateFrameworks/CoreSimulator.framework";

/// `SimDeviceState`'s booted.
const BOOTED: u64 = 3;

/// `QOS_CLASS_UTILITY`: where the HID client says it is done.
const UTILITY: isize = 0x11;

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceGetWidth(surface: *const c_void) -> usize;
    fn IOSurfaceGetHeight(surface: *const c_void) -> usize;
}

unsafe extern "C" {
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut AnyObject;
}

/// What opening both frameworks found, once for the process.
struct Opened {
    version: Option<String>,
}

static OPENED: OnceLock<Option<Opened>> = OnceLock::new();

pub struct Frameworks {
    developer: PathBuf,
    version: Option<String>,
}

impl Frameworks {
    pub fn load(developer: &Path) -> Option<Self> {
        let opened = OPENED.get_or_init(|| open(developer)).as_ref()?;
        Some(Self { developer: developer.to_owned(), version: opened.version.clone() })
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn device(&self, udid: &str) -> Option<Device> {
        let class = AnyClass::get(c"SimServiceContext")?;
        let developer = NSString::from_str(self.developer.to_str()?);
        let no_error: *mut *mut AnyObject = ptr::null_mut();
        // SAFETY: `@32@0:8@16^@24` — a developer folder and an error out
        // pointer, which may be null; a context back, or nil.
        let context: Option<Retained<AnyObject>> = unsafe {
            msg_send![class, sharedServiceContextForDeveloperDir: &*developer, error: no_error]
        };
        // SAFETY: `@24@0:8^@16` on the context just returned.
        let set: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*context?, defaultDeviceSetWithError: no_error] };
        // SAFETY: `@16@0:8`: the set's devices, an array of `SimDevice`.
        let devices: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![&*set?, devices] };
        let devices = devices?;
        let wanted = udid.to_ascii_lowercase();
        for index in 0..devices.count() {
            let device = devices.objectAtIndex(index);
            // SAFETY: `@16@0:8`, an `NSUUID`.
            let id: Option<Retained<NSUUID>> = unsafe { msg_send![&*device, UDID] };
            if id.is_some_and(|it| it.UUIDString().to_string().to_ascii_lowercase() == wanted) {
                return Some(Device { object: device });
            }
        }
        None
    }
}

/// `dlopen`s CoreSimulator, then SimulatorKit where this Xcode keeps it:
/// `Library/PrivateFrameworks` under the developer folder until Xcode 26,
/// `SharedFrameworks` beside it since.
fn open(developer: &Path) -> Option<Opened> {
    let core = format!("{CORE_SIMULATOR}/CoreSimulator");
    if !dlopen(Path::new(&core)) {
        return None;
    }
    let kit = "SimulatorKit.framework/SimulatorKit";
    let mut places = vec![developer.join("Library/PrivateFrameworks").join(kit)];
    if let Some(contents) = developer.parent() {
        places.push(contents.join("SharedFrameworks").join(kit));
    }
    if !places.iter().any(|it| dlopen(it)) {
        return None;
    }
    AnyClass::get(c"SimServiceContext")?;
    Some(Opened { version: version() })
}

fn dlopen(path: &Path) -> bool {
    let Some(path) = path.to_str().and_then(|it| CString::new(it).ok()) else { return false };
    if !Path::new(path.to_str().unwrap_or_default()).is_file() {
        return false;
    }
    // SAFETY: a nul-terminated path; the handle is kept for the process, as
    // the classes it registers are.
    !unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW) }.is_null()
}

/// A function of a framework already opened, by name.
fn symbol(name: &CStr) -> Option<*mut c_void> {
    // SAFETY: a nul-terminated name, looked up among what is loaded.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

fn version() -> Option<String> {
    let path = NSString::from_str(&format!("{CORE_SIMULATOR}/Resources/Info.plist"));
    // SAFETY: a class method taking a path, a dictionary or nil back.
    let plist: Option<Retained<NSDictionary<AnyObject, AnyObject>>> = unsafe {
        msg_send![NSDictionary::<AnyObject, AnyObject>::class(), dictionaryWithContentsOfFile: &*path]
    };
    let key = NSString::from_str("CFBundleShortVersionString");
    // SAFETY: a key of the dictionary just read; any object back, or nil.
    let value: Option<Retained<AnyObject>> = unsafe { msg_send![&*plist?, objectForKey: &*key] };
    Some(value?.downcast::<NSString>().ok()?.to_string())
}

pub struct Device {
    object: Retained<AnyObject>,
}

impl Device {
    pub fn is_booted(&self) -> bool {
        // SAFETY: `Q16@0:8`, the device's state.
        let state: u64 = unsafe { msg_send![&*self.object, state] };
        state == BOOTED
    }

    pub fn screen(&self, drawn: Drawn) -> Option<Screen> {
        let renderable = AnyProtocol::get(c"SimDisplayIOSurfaceRenderable")?;
        // SAFETY: `@16@0:8` each: the device's IO client, then its ports.
        let io: Option<Retained<AnyObject>> = unsafe { msg_send![&*self.object, io] };
        // SAFETY: as above.
        let ports: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![&*io?, ioPorts] };
        let ports = ports?;
        let descriptor = (0..ports.count()).find_map(|index| {
            let port = ports.objectAtIndex(index);
            // SAFETY: NSObject's own question.
            let answers: bool = unsafe { msg_send![&*port, respondsToSelector: sel!(descriptor)] };
            if !answers {
                return None;
            }
            // SAFETY: asked whether it answers first; an object or nil back.
            let descriptor: Option<Retained<AnyObject>> = unsafe { msg_send![&*port, descriptor] };
            // SAFETY: NSObject's own question, of a protocol that exists.
            descriptor.filter(|it| unsafe { msg_send![&**it, conformsToProtocol: renderable] })
        })?;
        surface(&descriptor)?;
        Some(Screen::register(descriptor, drawn))
    }

    pub fn input(&self) -> Option<Input> {
        if !self.is_booted() {
            return None;
        }
        let class = AnyClass::get(c"SimulatorKit.SimDeviceLegacyHIDClient")?;
        let mouse = symbol(c"IndigoHIDMessageForMouseNSEvent")?;
        let keyboard = symbol(c"IndigoHIDMessageForKeyboardArbitrary")?;
        let button = symbol(c"IndigoHIDMessageForButton");
        let no_error: *mut *mut AnyObject = ptr::null_mut();
        // SAFETY: `alloc` then `@32@0:8@16^@24`: the device, an error out
        // pointer that may be null; the client, or nil.
        let client: Option<Retained<AnyObject>> = unsafe {
            let allocated: objc2::rc::Allocated<AnyObject> = msg_send![class, alloc];
            msg_send![allocated, initWithDevice: &*self.object, error: no_error]
        };
        let client = client?;
        // SAFETY: the C signatures idb documented, the same functions
        // Simulator.app's window calls: looked up by these exact names.
        let (mouse, keyboard, button) = unsafe {
            (
                std::mem::transmute::<*mut c_void, MouseBuilder>(mouse),
                std::mem::transmute::<*mut c_void, KeyboardBuilder>(keyboard),
                button.map(|it| std::mem::transmute::<*mut c_void, ButtonBuilder>(it)),
            )
        };
        Some(Input {
            device: self.object.clone(),
            mouse,
            keyboard,
            button,
            wire: Wire::start(client),
        })
    }
}

fn surface(descriptor: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: `@16@0:8` of `SimDisplayIOSurfaceRenderable`, which the
    // descriptor conforms to: an IOSurface, or nil.
    unsafe { msg_send![descriptor, framebufferSurface] }
}

pub struct Screen {
    descriptor: Retained<AnyObject>,
    uuid: Retained<NSUUID>,
}

impl Screen {
    fn register(descriptor: Retained<AnyObject>, drawn: Drawn) -> Self {
        let uuid = NSUUID::new();
        let drawn = Arc::new(drawn);
        let told = drawn.clone();
        // Called on CoreSimulator's own queue: nothing but a word crosses.
        let damage = RcBlock::new(move |_: *mut AnyObject| told());
        let changed = RcBlock::new(move |_: *mut AnyObject| drawn());
        // SAFETY: `v32@0:8@16@?24` each: an id the callbacks are taken back
        // by, and a block of one object argument, which CoreSimulator copies.
        unsafe {
            let _: () = msg_send![
                &*descriptor,
                registerCallbackWithUUID: &*uuid,
                damageRectanglesCallback: &*damage
            ];
            let _: () = msg_send![
                &*descriptor,
                registerCallbackWithUUID: &*uuid,
                ioSurfacesChangeCallback: &*changed
            ];
        }
        Self { descriptor, uuid }
    }

    pub fn pixels(&self) -> Option<(u32, u32)> {
        let surface = surface(&self.descriptor)?;
        let pointer = Retained::as_ptr(&surface).cast::<c_void>();
        // SAFETY: an IOSurface, alive while `surface` is held.
        let (width, height) = unsafe { (IOSurfaceGetWidth(pointer), IOSurfaceGetHeight(pointer)) };
        let width = u32::try_from(width).ok().filter(|it| *it > 0)?;
        let height = u32::try_from(height).ok().filter(|it| *it > 0)?;
        Some((width, height))
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // SAFETY: `v24@0:8@16` each, with the id both were registered by:
        // CoreSimulator keeps the blocks until they are taken back.
        unsafe {
            let _: () = msg_send![&*self.descriptor, unregisterDamageRectanglesCallbackWithUUID: &*self.uuid];
            let _: () = msg_send![&*self.descriptor, unregisterIOSurfacesChangeCallbackWithUUID: &*self.uuid];
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

type MouseBuilder =
    unsafe extern "C" fn(*mut CGPoint, *mut CGPoint, u32, usize, CGSize, u32) -> *mut c_void;
type KeyboardBuilder = unsafe extern "C" fn(i32, i32) -> *mut c_void;
type ButtonBuilder = unsafe extern "C" fn(i32, i32, i32) -> *mut c_void;

/// `sendWithMessage:freeWhenDone:completionQueue:completion:` — its first
/// argument a C struct whose encoding objc2 can't spell, so sent through
/// `objc_msgSend` cast to it.
type SendMessage = unsafe extern "C-unwind" fn(
    *mut AnyObject,
    Sel,
    *mut c_void,
    Bool,
    *mut AnyObject,
    *const Block<dyn Fn(*mut AnyObject)>,
);

pub struct Input {
    /// Asked whether it is still up: CoreSimulator raises an Objective-C
    /// exception when sent to after a shutdown.
    device: Retained<AnyObject>,
    mouse: MouseBuilder,
    keyboard: KeyboardBuilder,
    button: Option<ButtonBuilder>,
    wire: Wire,
}

impl Input {
    pub fn is_usable(&self) -> bool {
        // SAFETY: `Q16@0:8`, the device's state.
        let state: u64 = unsafe { msg_send![&*self.device, state] };
        state == BOOTED
    }

    pub fn touch(&self, touch: Touch, x: f64, y: f64) {
        if touch == Touch::Down && !self.is_usable() {
            return;
        }
        let mut point = CGPoint { x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0) };
        let unit = CGSize { width: 1.0, height: 1.0 };
        let digitizer = overterm_simulator::hid::DIGITIZER;
        let edge = overterm_simulator::hid::NO_EDGE;
        // SAFETY: the builder reads the point and allocates a message the
        // client frees; a null second point is "none".
        let message = unsafe {
            (self.mouse)(&mut point, ptr::null_mut(), digitizer, touch as usize, unit, edge)
        };
        self.wire.send(message);
    }

    pub fn key(&self, direction: Direction, code: u16) {
        if direction == Direction::Down && !self.is_usable() {
            return;
        }
        // SAFETY: a key code and a direction; a message back, or null.
        let message = unsafe { (self.keyboard)(i32::from(code), direction as i32) };
        self.wire.send(message);
    }

    pub fn has_buttons(&self) -> bool {
        self.button.is_some()
    }

    pub fn button(&self, direction: Direction, button: Button) {
        let Some(build) = self.button else { return };
        if direction == Direction::Down && !self.is_usable() {
            return;
        }
        let hardware = overterm_simulator::hid::HARDWARE;
        // SAFETY: a button, a direction and its target; a message, or null.
        let message = unsafe { build(button as i32, direction as i32, hardware) };
        self.wire.send(message);
    }
}

/// A message built, on its way to the client's thread.
struct Message(*mut c_void);

// SAFETY: a malloc'd buffer nobody else holds; the client frees it.
unsafe impl Send for Message {}

/// The HID client, messaged from one thread of its own only.
struct Client(Retained<AnyObject>);

// SAFETY: moved once, at the start, to the thread that alone messages it.
unsafe impl Send for Client {}

/// The thread the client is messaged from, ended when the input is dropped.
struct Wire(mpsc::Sender<Message>);

impl Wire {
    fn start(client: Retained<AnyObject>) -> Self {
        let (sender, receiver) = mpsc::channel::<Message>();
        let client = Client(client);
        // Unstarted, every send fails and its message is freed there.
        let _ = std::thread::Builder::new().name("simulator-input".to_owned()).spawn(move || {
            let client = client;
            // SAFETY: `objc_msgSend` cast to the selector's own signature.
            let send: SendMessage = unsafe {
                std::mem::transmute::<unsafe extern "C-unwind" fn(), SendMessage>(
                    objc2::ffi::objc_msgSend,
                )
            };
            let done = RcBlock::new(|_: *mut AnyObject| {});
            let selector = sel!(sendWithMessage:freeWhenDone:completionQueue:completion:);
            for Message(message) in receiver {
                // SAFETY: a global queue, never released.
                let queue = unsafe { dispatch_get_global_queue(UTILITY, 0) };
                let object = Retained::as_ptr(&client.0).cast_mut();
                // SAFETY: the client, the message it frees when done, a
                // queue and a block it copies.
                unsafe { send(object, selector, message, Bool::YES, queue, &*done) };
            }
        });
        Self(sender)
    }

    fn send(&self, message: *mut c_void) {
        if message.is_null() {
            return;
        }
        if let Err(mpsc::SendError(Message(message))) = self.0.send(Message(message)) {
            // SAFETY: built with malloc, handed to nobody.
            unsafe { libc::free(message) };
        }
    }
}

define_class!(
    // SAFETY: NSView asks nothing of a subclass that only answers hitTest:,
    // and this has no `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "OvertermSimulatorScreen"]
    struct Shown;

    unsafe impl NSObjectProtocol for Shown {}

    impl Shown {
        /// Never the view a press lands on: GPUI's, under it, takes it.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            ptr::null_mut()
        }
    }
);

pub struct ScreenView {
    view: Retained<Shown>,
    host: Retained<NSView>,
    layer: Retained<AnyObject>,
    shown: RefCell<Option<Retained<AnyObject>>>,
}

impl ScreenView {
    pub fn new(window: &impl HasWindowHandle) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the window is alive, its view with it, and this is the main thread.
        let host = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }?;
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        // SAFETY: NSView's initialiser, on the main thread.
        let view: Retained<Shown> = unsafe { msg_send![Shown::alloc(main), initWithFrame: frame] };
        view.setWantsLayer(true);
        // SAFETY: the layer a layer-backed view has; `CALayer`'s setters.
        let layer = unsafe {
            let layer: Option<Retained<AnyObject>> = msg_send![&*view, layer];
            let layer = layer?;
            let gravity = NSString::from_str("resizeAspect");
            let _: () = msg_send![&*layer, setContentsGravity: &*gravity];
            let _: () = msg_send![&*layer, setMasksToBounds: true];
            layer
        };
        view.setHidden(true);
        host.addSubview(&view);
        Some(Self { view, host, layer, shown: RefCell::new(None) })
    }

    pub fn place(&self, place: Option<Place>, radius: f64) {
        let Some(place) = place.filter(|it| it.width > 0.0 && it.height > 0.0) else {
            self.view.setHidden(true);
            return;
        };
        let height = self.host.bounds().size.height;
        let y = if self.host.isFlipped() { place.y } else { height - place.y - place.height };
        let frame = NSRect::new(NSPoint::new(place.x, y), NSSize::new(place.width, place.height));
        if self.view.frame() != frame {
            self.view.setFrame(frame);
        }
        // SAFETY: `CALayer`'s setter, on the main thread.
        let _: () = unsafe { msg_send![&*self.layer, setCornerRadius: radius] };
        if self.view.isHidden() {
            self.view.setHidden(false);
        }
    }

    pub fn show(&self, screen: &Screen) {
        let Some(surface) = surface(&screen.descriptor) else { return self.clear() };
        let mut shown = self.shown.borrow_mut();
        let same = shown.as_ref().is_some_and(|it| ptr::eq(&**it, &*surface));
        let changed = sel!(setContentsChanged);
        // SAFETY: NSObject's own question.
        let answers: bool = unsafe { msg_send![&*self.layer, respondsToSelector: changed] };
        if same && answers {
            // SAFETY: asked whether the layer answers it first: the surface
            // it shows was drawn into again.
            let _: () = unsafe { msg_send![&*self.layer, setContentsChanged] };
            return;
        }
        // SAFETY: a layer's contents may be an IOSurface; set again, it is
        // read again.
        unsafe {
            let none: *const AnyObject = ptr::null();
            let _: () = msg_send![&*self.layer, setContents: none];
            let _: () = msg_send![&*self.layer, setContents: &*surface];
        }
        *shown = Some(surface);
    }

    pub fn clear(&self) {
        let none: *const AnyObject = ptr::null();
        // SAFETY: `CALayer`'s setter, on the main thread.
        let _: () = unsafe { msg_send![&*self.layer, setContents: none] };
        self.shown.borrow_mut().take();
    }
}

impl Drop for ScreenView {
    fn drop(&mut self) {
        self.view.removeFromSuperview();
    }
}
