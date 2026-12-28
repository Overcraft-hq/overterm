//! A Mac's own preview of a file, that Space opens in the Finder. The system has one
//! panel for each app, and asks whoever is behind the window with the keyboard what
//! to show in it; that is here, once for all windows.
//!
//! What is pressed in the panel comes back to the list that it was opened from: its
//! arrows go on moving the list. No other system has such a thing that would be asked
//! for, so there is nothing here for them.
//!
//! None of it may be called while GPUI's `App` is held: a panel that comes to the
//! front has the system call the window back at once.
#![cfg(target_os = "macos")]
#![allow(unsafe_code, reason = "the panel asks back, and that is Objective-C")]

use std::cell::{Cell, OnceCell, RefCell};
use std::mem::ManuallyDrop;
use std::path::Path;

use futures::channel::mpsc::UnboundedSender;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSEvent, NSEventModifierFlags, NSEventType, NSPanel, NSResponder, NSView, NSWindow,
};
use objc2_foundation::{NSBundle, NSInteger, NSString, NSURL};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Pressed in the panel, and the list's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

/// Where the panel is asked for: the window whose list has the keyboard.
pub struct Place(Retained<NSWindow>);

impl Place {
    /// None on another thread than the interface's, and without a window on a screen.
    pub fn of(window: &impl HasWindowHandle) -> Option<Self> {
        MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the window is alive, its view with it, and this is the main thread,
        // where windows are.
        let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        view.window().map(Self)
    }
}

/// Shows a file in the panel, which has the keyboard from then on, and tells what is
/// pressed in it. Whether it could.
pub fn show(path: &Path, place: &Place, tell: UnboundedSender<Arrow>) -> bool {
    let (Some(main), Some(url)) = (MainThreadMarker::new(), url(path)) else { return false };
    let Some(panel) = shared(true) else { return false };
    let asked = asked(main);
    asked.ivars().url.replace(Some(url));
    asked.ivars().tell.replace(Some(tell));
    // SAFETY: the one that is asked is never freed.
    unsafe { place.0.setNextResponder(Some(&asked)) };
    // SAFETY: the panel's own method, on the main thread.
    let () = unsafe { msg_send![&panel, updateController] };
    // It looks for whom to ask behind the window with the keyboard. With the app
    // behind another there is none, and this list asked for it all the same.
    if !is_asked(&panel, &asked) {
        asked.begin(&panel);
    }
    panel.makeKeyAndOrderFront(None);
    reload(&panel);
    true
}

/// Shows another in it, while it is up.
pub fn change(path: &Path) {
    let (Some(main), Some(panel)) = (MainThreadMarker::new(), shown()) else { return };
    asked(main).ivars().url.replace(url(path));
    reload(&panel);
}

/// Whether it is up and shows what it was given here.
pub fn is_shown() -> bool {
    shown().is_some()
}

pub fn close() {
    if let Some(panel) = shown() {
        panel.orderOut(None);
    }
}

fn shown() -> Option<Retained<NSPanel>> {
    let main = MainThreadMarker::new()?;
    shared(false).filter(|it| it.isVisible() && is_asked(it, &asked(main)))
}

/// The app's panel; made if there is none yet and `makes`.
fn shared(makes: bool) -> Option<Retained<NSPanel>> {
    MainThreadMarker::new()?;
    let class = panel_class(makes)?;
    // SAFETY: two methods of the class, on the main thread; the panel is an `NSPanel`.
    unsafe {
        let is_there: bool = msg_send![class, sharedPreviewPanelExists];
        if is_there || makes { msg_send![class, sharedPreviewPanel] } else { None }
    }
}

/// Of a framework that nothing needs before somebody asks for a preview: it is loaded
/// then, not with the app.
fn panel_class(loads: bool) -> Option<&'static AnyClass> {
    const PLACES: [&str; 2] = [
        "/System/Library/Frameworks/QuickLookUI.framework",
        "/System/Library/Frameworks/Quartz.framework/Frameworks/QuickLookUI.framework",
    ];
    let found = || AnyClass::get(c"QLPreviewPanel");
    let load = |place: &&str| {
        let bundle = NSBundle::bundleWithPath(&NSString::from_str(place));
        // SAFETY: a framework of the system's.
        bundle.is_some_and(|it| unsafe { it.load() })
    };
    found().or_else(|| (loads && PLACES.iter().any(load)).then(found).flatten())
}

fn is_asked(panel: &NSPanel, asked: &Asked) -> bool {
    // SAFETY: the panel's own property, any object or none.
    let source: Option<Retained<AnyObject>> = unsafe { msg_send![panel, dataSource] };
    source.is_some_and(|it| std::ptr::eq(Retained::as_ptr(&it).cast(), asked))
}

fn reload(panel: &NSPanel) {
    // SAFETY: the panel's own method, on the main thread.
    let () = unsafe { msg_send![panel, reloadData] };
}

fn url(path: &Path) -> Option<Retained<NSURL>> {
    Some(NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?)))
}

/// The one that is asked, made once and kept for good: neither the panel nor a window
/// keeps whom it asks.
fn asked(main: MainThreadMarker) -> Retained<Asked> {
    thread_local! {
        static ASKED: OnceCell<ManuallyDrop<Retained<Asked>>> = const { OnceCell::new() };
    }
    ASKED.with(|it| (**it.get_or_init(|| ManuallyDrop::new(Asked::new(main)))).clone())
}

/// It, for a test to ask as the system does.
#[doc(hidden)]
pub fn responder(main: MainThreadMarker) -> Retained<NSResponder> {
    Retained::into_super(asked(main))
}

/// What it is to show, without the panel.
#[doc(hidden)]
pub fn give(main: MainThreadMarker, path: Option<&Path>, tell: UnboundedSender<Arrow>) {
    let asked = asked(main);
    asked.ivars().url.replace(path.and_then(url));
    asked.ivars().tell.replace(Some(tell));
}

/// How often the panel asked what to show, for a test.
#[doc(hidden)]
pub fn questions(main: MainThreadMarker) -> usize {
    asked(main).ivars().questions.get()
}

#[derive(Default)]
struct Shows {
    url: RefCell<Option<Retained<NSURL>>>,
    tell: RefCell<Option<UnboundedSender<Arrow>>>,
    /// How often the panel asked what to show.
    questions: Cell<usize>,
}

define_class!(
    // SAFETY: NSResponder asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Shows]
    struct Asked;

    // The panel's two protocols and what it asks of a responder, with the types that
    // its header gives them. All of it is asked on the main thread.
    impl Asked {
        #[unsafe(method(acceptsPreviewPanelControl:))]
        fn accepts(&self, _: Option<&AnyObject>) -> bool {
            let has_file = self.ivars().url.borrow().is_some();
            // The list may have gone with its window.
            has_file && self.ivars().tell.borrow().as_ref().is_some_and(|it| !it.is_closed())
        }

        #[unsafe(method(beginPreviewPanelControl:))]
        fn begins(&self, panel: Option<&NSPanel>) {
            if let Some(panel) = panel {
                self.begin(panel);
            }
        }

        #[unsafe(method(endPreviewPanelControl:))]
        fn ends(&self, panel: Option<&NSPanel>) {
            // Another window has the keyboard. The file is kept: with this one in front
            // again, it is asked again.
            if let Some(panel) = panel.filter(|it| is_asked(it, self)) {
                self.set(panel, false);
            }
        }

        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn number(&self, _: Option<&AnyObject>) -> NSInteger {
            self.ivars().questions.update(|it| it + 1);
            NSInteger::from(self.ivars().url.borrow().is_some())
        }

        // An address of a file is an item, by the framework's own word.
        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn item(&self, _: Option<&AnyObject>, _: NSInteger) -> Option<Retained<NSURL>> {
            self.ivars().url.borrow().clone()
        }

        #[unsafe(method(previewPanel:handleEvent:))]
        fn handles(&self, _: Option<&AnyObject>, event: Option<&NSEvent>) -> bool {
            event.is_some_and(|it| self.pressed(it))
        }
    }
);

impl Asked {
    fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Shows::default());
        // SAFETY: NSResponder's own beginning.
        unsafe { msg_send![super(this), init] }
    }

    fn begin(&self, panel: &NSPanel) {
        self.set(panel, true);
    }

    fn set(&self, panel: &NSPanel, asks: bool) {
        let this = asks.then_some(self);
        // SAFETY: this answers what both are asked, and is never freed.
        unsafe {
            let () = msg_send![panel, setDataSource: this];
            let () = msg_send![panel, setDelegate: this];
        }
    }

    /// A key pressed in the panel. Whether it was the list's.
    fn pressed(&self, event: &NSEvent) -> bool {
        const HELD: NSEventModifierFlags = NSEventModifierFlags::Command
            .union(NSEventModifierFlags::Control)
            .union(NSEventModifierFlags::Option);
        if event.r#type() != NSEventType::KeyDown || event.modifierFlags().intersects(HELD) {
            return false;
        }
        // By their places on the keyboard, which these have on all of them; the letters
        // move the list too.
        let letter = || event.charactersIgnoringModifiers().map(|it| it.to_string());
        let arrow = match event.keyCode() {
            49 => {
                close();
                return true;
            }
            123 => Arrow::Left,
            124 => Arrow::Right,
            125 => Arrow::Down,
            126 => Arrow::Up,
            _ => match letter().as_deref() {
                Some("h") => Arrow::Left,
                Some("l") => Arrow::Right,
                Some("j") => Arrow::Down,
                Some("k") => Arrow::Up,
                _ => return false,
            },
        };
        let tell = self.ivars().tell.borrow();
        tell.as_ref().is_some_and(|it| it.unbounded_send(arrow).is_ok())
    }
}
