//! WebKit's view, over GPUI's in the same window.
#![allow(unsafe_code, reason = "WebKit is Objective-C")]

use std::cell::{Cell, RefCell};

use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSResponder, NSView};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSHTTPCookie, NSPoint, NSRect, NSSize, NSString, NSURL,
    NSURLRequest,
};
use objc2_web_kit::{
    WKContentWorld, WKFrameInfo, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKUIDelegate, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
    WKWindowFeatures,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use overterm_browser::agent_hosts::{is_personal, stops};

use crate::{Answer, Config, Cookie, Dialog, DialogKind, Event, Guard, Place, State, Store, World};

/// How a dialog is answered: WebKit's handler, kept until then.
enum Waiting {
    Alert(block2::RcBlock<dyn Fn()>),
    Confirm(block2::RcBlock<dyn Fn(objc2::runtime::Bool)>),
    Prompt(block2::RcBlock<dyn Fn(*mut NSString)>),
}

/// What the page's two delegates tell, and what its policy keeps.
pub struct Told {
    tell: UnboundedSender<Event>,
    /// While an agent's call runs: what the page's own navigations may go to.
    guard: RefCell<Option<Guard>>,
    /// The person's load (`load`), until its main-frame navigation is asked.
    person: RefCell<Option<String>>,
    /// The address the page last committed to, and one the guard stopped:
    /// WebKit leaves a cancelled redirect's target as its address, so a page
    /// that never loaded there would say it had. Until the next load
    /// starts, the page is where it committed.
    committed: RefCell<String>,
    stopped_at: RefCell<Option<String>>,
    /// The dialogs the page waits on, first first.
    dialogs: RefCell<Vec<(Dialog, Waiting)>>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Told]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    // WebKit calls them on the main thread, with the types its header gives.
    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            let _ = self.ivars().tell.unbounded_send(Event::Changed);
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, view: &WKWebView, _: Option<&WKNavigation>) {
            let told = self.ivars();
            told.committed.replace(address_of(view));
            told.stopped_at.replace(None);
        }

        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            decision: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let policy = self.policy(action);
            decision.call((policy,));
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            let _ = self.ivars().tell.unbounded_send(Event::Changed);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, view: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.fail(view, error);
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_early(&self, view: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.fail(view, error);
        }
    }

    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn opens(
            &self,
            _: &WKWebView,
            _: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            // SAFETY: the action's request and its address, read on the main thread.
            let url = unsafe { action.request().URL() };
            if let Some(address) = url.and_then(|it| it.absoluteString()) {
                let _ = self.ivars().tell.unbounded_send(Event::Opens(address.to_string()));
            }
            // The page is the browser's to open, through its own rule.
            None
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(
            &self,
            _: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            self.dialog(DialogKind::Alert, message, None, frame, Waiting::Alert(done.copy()));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(
            &self,
            _: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            done: &block2::DynBlock<dyn Fn(objc2::runtime::Bool)>,
        ) {
            self.dialog(DialogKind::Confirm, message, None, frame, Waiting::Confirm(done.copy()));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompt(
            &self,
            _: &WKWebView,
            message: &NSString,
            default_text: Option<&NSString>,
            frame: &WKFrameInfo,
            done: &block2::DynBlock<dyn Fn(*mut NSString)>,
        ) {
            let waiting = Waiting::Prompt(done.copy());
            self.dialog(DialogKind::Prompt, message, default_text, frame, waiting);
        }
    }
);

impl Delegate {
    fn new(tell: UnboundedSender<Event>, main: MainThreadMarker) -> Retained<Self> {
        let told = Told {
            tell,
            guard: RefCell::new(None),
            person: RefCell::new(None),
            committed: RefCell::new(String::new()),
            stopped_at: RefCell::new(None),
            dialogs: RefCell::new(Vec::new()),
        };
        let this = Self::alloc(main).set_ivars(told);
        // SAFETY: NSObject's own initialiser.
        unsafe { msg_send![super(this), init] }
    }

    fn dialog(
        &self,
        kind: DialogKind,
        message: &NSString,
        default_text: Option<&NSString>,
        frame: &WKFrameInfo,
        waiting: Waiting,
    ) {
        // SAFETY: the frame's origin, read on the main thread.
        let host = unsafe { frame.securityOrigin().host() }.to_string();
        let dialog = Dialog {
            kind,
            message: message.to_string(),
            default_text: default_text.map(NSString::to_string),
            host,
        };
        let told = self.ivars();
        told.dialogs.borrow_mut().push((dialog.clone(), waiting));
        let _ = told.tell.unbounded_send(Event::Dialog(dialog));
    }

    /// An agent's step sending the page to a host it may not use: stopped
    /// here, before the request leaves — a link, a form's POST, a script, a
    /// server's redirect alike. A frame inside the page isn't the page.
    fn policy(&self, action: &WKNavigationAction) -> WKNavigationActionPolicy {
        // SAFETY: the action's frame and request, read on the main thread.
        let (main_frame, address, method) = unsafe {
            let main_frame = action.targetFrame().is_none_or(|it| it.isMainFrame());
            let request = action.request();
            let address = request.URL().and_then(|it| it.absoluteString()).map(|it| it.to_string());
            let method = request.HTTPMethod().map_or_else(|| "GET".to_owned(), |it| it.to_string());
            (main_frame, address, method)
        };
        let told = self.ivars();
        // The person's load, its first main-frame navigation: theirs, never held.
        let asked = if main_frame { told.person.take() } else { told.person.borrow().clone() };
        let Some(address) = address else { return WKNavigationActionPolicy::Allow };
        let personal = main_frame && is_personal(asked.as_deref(), &address);
        let guard = told.guard.borrow().clone();
        let stopped = stops(guard.is_some(), main_frame, personal, || {
            guard.as_ref().is_some_and(|allows| allows(&address))
        });
        if !stopped {
            return WKNavigationActionPolicy::Allow;
        }
        told.stopped_at.replace(Some(address.clone()));
        let _ = told.tell.unbounded_send(Event::Stopped { address, method });
        WKNavigationActionPolicy::Cancel
    }

    fn fail(&self, view: &WKWebView, error: &NSError) {
        // NSURLErrorCancelled: another load took its place, or it was stopped.
        // WebKit's 102 is a load its policy stopped (the guard's): nothing to
        // show either.
        let policy = error.code() == 102 && error.domain().to_string() == "WebKitErrorDomain";
        if error.code() == -999 || policy {
            let _ = self.ivars().tell.unbounded_send(Event::Changed);
            return;
        }
        let address = address_of(view);
        let error = error.localizedDescription().to_string();
        let _ = self.ivars().tell.unbounded_send(Event::Failed { address, error });
    }
}

fn address_of(view: &WKWebView) -> String {
    // SAFETY: a property, read on the main thread.
    unsafe { view.URL() }
        .and_then(|it| it.absoluteString())
        .map(|it| it.to_string())
        .unwrap_or_default()
}

pub struct Page {
    view: Retained<WKWebView>,
    host: Retained<NSView>,
    delegate: Retained<Delegate>,
    main: MainThreadMarker,
}

impl Page {
    pub fn new(
        window: &impl HasWindowHandle,
        config: &Config,
        tell: UnboundedSender<Event>,
    ) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the window is alive, its view with it, and this is the main thread.
        let host = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }?;
        // SAFETY: WebKit's classes, made and set up on the main thread.
        let view = unsafe {
            let configuration = WKWebViewConfiguration::new(main);
            let store = match config.store {
                Store::Kept => WKWebsiteDataStore::defaultDataStore(main),
                Store::Memory => WKWebsiteDataStore::nonPersistentDataStore(main),
            };
            configuration.setWebsiteDataStore(&store);
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
            WKWebView::initWithFrame_configuration(WKWebView::alloc(main), frame, &configuration)
        };
        let delegate = Delegate::new(tell, main);
        // SAFETY: the delegates are held as long as the view, and taken off it first.
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            if let Some(agent) = &config.user_agent {
                view.setCustomUserAgent(Some(&NSString::from_str(agent)));
            }
            // macOS 13.3 and later.
            let can: bool = msg_send![&*view, respondsToSelector: sel!(setInspectable:)];
            if can {
                view.setInspectable(config.inspectable);
            }
        }
        view.setHidden(true);
        host.addSubview(&view);
        Some(Self { view, host, delegate, main })
    }

    pub fn load(&self, address: &str, personal: bool) {
        let told = self.delegate.ivars();
        told.person.replace(personal.then(|| address.to_owned()));
        told.stopped_at.replace(None);
        let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) else {
            let error = "The address can't be read.".to_owned();
            let event = Event::Failed { address: address.to_owned(), error };
            let _ = self.delegate.ivars().tell.unbounded_send(event);
            return;
        };
        let request = NSURLRequest::requestWithURL(&url);
        // SAFETY: on the main thread.
        let _ = unsafe { self.view.loadRequest(&request) };
    }

    pub fn dialog(&self) -> Option<Dialog> {
        self.delegate.ivars().dialogs.borrow().first().map(|it| it.0.clone())
    }

    pub fn answer_dialog(&self, accept: bool, text: Option<&str>) -> bool {
        let first = {
            let mut dialogs = self.delegate.ivars().dialogs.borrow_mut();
            if dialogs.is_empty() { None } else { Some(dialogs.remove(0)) }
        };
        let Some((dialog, waiting)) = first else { return false };
        answer(waiting, accept, text.or(dialog.default_text.as_deref()));
        let _ = self.delegate.ivars().tell.unbounded_send(Event::Changed);
        true
    }

    pub fn cookies(&self, tell: oneshot::Sender<Vec<Cookie>>) {
        let tell = Cell::new(Some(tell));
        let done = block2::RcBlock::new(move |all: std::ptr::NonNull<NSArray<NSHTTPCookie>>| {
            let Some(tell) = tell.take() else { return };
            // SAFETY: WebKit hands an array alive for the call.
            let all = unsafe { all.as_ref() };
            let _ = tell.send((0..all.count()).map(|at| cookie(&all.objectAtIndex(at))).collect());
        });
        // SAFETY: on the main thread; the store is the view's, the block copied by WebKit.
        unsafe {
            let store = self.view.configuration().websiteDataStore().httpCookieStore();
            store.getAllCookies(&done);
        }
    }

    pub fn guard(&self, guard: Option<Guard>) {
        self.delegate.ivars().guard.replace(guard);
    }

    pub fn load_html(&self, html: &str, base: Option<&str>) {
        let base = base.and_then(|it| NSURL::URLWithString(&NSString::from_str(it)));
        // SAFETY: on the main thread.
        let _ =
            unsafe { self.view.loadHTMLString_baseURL(&NSString::from_str(html), base.as_deref()) };
    }

    pub fn reload(&self, from_origin: bool) {
        // SAFETY: on the main thread.
        let _ =
            unsafe { if from_origin { self.view.reloadFromOrigin() } else { self.view.reload() } };
    }

    pub fn stop(&self) {
        // SAFETY: on the main thread.
        unsafe { self.view.stopLoading() };
    }

    pub fn back(&self) {
        // SAFETY: on the main thread.
        let _ = unsafe { self.view.goBack() };
    }

    pub fn forward(&self) {
        // SAFETY: on the main thread.
        let _ = unsafe { self.view.goForward() };
    }

    pub fn place(&self, place: Option<Place>) {
        let Some(place) = place.filter(|it| it.width > 0.0 && it.height > 0.0) else {
            self.give_keyboard_back();
            self.view.setHidden(true);
            return;
        };
        let height = self.host.bounds().size.height;
        let y = if self.host.isFlipped() { place.y } else { height - place.y - place.height };
        let frame = NSRect::new(NSPoint::new(place.x, y), NSSize::new(place.width, place.height));
        if self.view.frame() != frame {
            self.view.setFrame(frame);
        }
        if self.view.isHidden() {
            self.view.setHidden(false);
        }
    }

    pub fn focus(&self) {
        if let Some(window) = self.view.window() {
            window.makeFirstResponder(Some(&self.view));
        }
    }

    pub fn give_keyboard_back(&self) {
        if self.has_keyboard()
            && let Some(window) = self.host.window()
        {
            window.makeFirstResponder(Some(&self.host));
        }
    }

    fn has_keyboard(&self) -> bool {
        let Some(window) = self.view.window() else { return false };
        let Some(responder) = window.firstResponder() else { return false };
        let responder: &NSResponder = &responder;
        responder.downcast_ref::<NSView>().is_some_and(|it| it.isDescendantOf(&self.view))
    }

    pub fn state(&self) -> State {
        // SAFETY: properties, read on the main thread.
        unsafe {
            State {
                title: self.view.title().map(|it| it.to_string()).unwrap_or_default(),
                address: self.address(),
                is_loading: self.view.isLoading(),
                progress: self.view.estimatedProgress(),
                can_go_back: self.view.canGoBack(),
                can_go_forward: self.view.canGoForward(),
                has_keyboard: self.has_keyboard(),
            }
        }
    }

    /// Where the page is, but never where the guard stopped it.
    fn address(&self) -> String {
        let told = self.delegate.ivars();
        let now = address_of(&self.view);
        if told.stopped_at.borrow().as_deref() == Some(now.as_str()) {
            return told.committed.borrow().clone();
        }
        now
    }

    pub fn evaluate(&self, script: &str, tell: oneshot::Sender<Answer>) {
        let tell = Cell::new(Some(tell));
        let done = block2::RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            let Some(tell) = tell.take() else { return };
            // SAFETY: WebKit hands either a value or an error, alive for the call.
            let answer = match unsafe { (value.as_ref(), error.as_ref()) } {
                (_, Some(error)) => Err(exception(error)),
                (Some(value), None) => value
                    .downcast_ref::<NSString>()
                    .map(NSString::to_string)
                    .ok_or_else(|| "The page answered something that isn't text.".to_owned()),
                (None, None) => Ok("null".to_owned()),
            };
            let _ = tell.send(answer);
        });
        // SAFETY: on the main thread; the block is copied by WebKit.
        unsafe {
            self.view
                .evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&done));
        }
    }

    pub fn call(&self, body: &str, world: World, tell: oneshot::Sender<Answer>) {
        let tell = Cell::new(Some(tell));
        let done = block2::RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            let Some(tell) = tell.take() else { return };
            // SAFETY: WebKit hands either a value or an error, alive for the call.
            let answer = match unsafe { (value.as_ref(), error.as_ref()) } {
                (_, Some(error)) => Err(exception(error)),
                (Some(value), None) => value
                    .downcast_ref::<NSString>()
                    .map(NSString::to_string)
                    .ok_or_else(|| "The page answered something that isn't text.".to_owned()),
                (None, None) => Ok(String::new()),
            };
            let _ = tell.send(answer);
        });
        // SAFETY: on the main thread; the world is WebKit's, the block copied by it.
        unsafe {
            let world = match world {
                World::Page => WKContentWorld::pageWorld(self.main),
                World::Agent => {
                    WKContentWorld::worldWithName(&NSString::from_str("overterm-agent"), self.main)
                }
            };
            self.view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(body),
                None,
                None,
                &world,
                Some(&done),
            );
        }
    }

    pub fn snapshot(&self, tell: oneshot::Sender<Result<Vec<u8>, String>>) {
        let tell = Cell::new(Some(tell));
        let done = block2::RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
            let Some(tell) = tell.take() else { return };
            // SAFETY: WebKit hands either an image or an error, alive for the call.
            let answer = match unsafe { (image.as_ref(), error.as_ref()) } {
                (_, Some(error)) => Err(error.localizedDescription().to_string()),
                (Some(image), None) => png(image),
                (None, None) => Err("The page gave no picture.".to_owned()),
            };
            let _ = tell.send(answer);
        });
        // SAFETY: on the main thread; the block is copied by WebKit.
        unsafe { self.view.takeSnapshotWithConfiguration_completionHandler(None, &done) };
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.give_keyboard_back();
        // WebKit waits on every one: each is answered, as cancelled.
        let dialogs = std::mem::take(&mut *self.delegate.ivars().dialogs.borrow_mut());
        for (_, waiting) in dialogs {
            answer(waiting, false, None);
        }
        // SAFETY: on the main thread. WebKit may keep the view a while; it must
        // not call a delegate that is gone.
        unsafe {
            self.view.setNavigationDelegate(None);
            self.view.setUIDelegate(None);
            self.view.stopLoading();
        }
        self.view.removeFromSuperview();
    }
}

/// A dialog's answer, as its OK (`accept`) or Cancel; a prompt's OK with `text`.
fn answer(waiting: Waiting, accept: bool, text: Option<&str>) {
    match waiting {
        Waiting::Alert(done) => done.call(()),
        Waiting::Confirm(done) => done.call((objc2::runtime::Bool::new(accept),)),
        Waiting::Prompt(done) => {
            let text = accept.then(|| NSString::from_str(text.unwrap_or_default()));
            let pointer = text
                .as_ref()
                .map_or(std::ptr::null_mut(), |it| std::ptr::from_ref::<NSString>(it).cast_mut());
            done.call((pointer,));
        }
    }
}

fn cookie(it: &NSHTTPCookie) -> Cookie {
    Cookie {
        name: it.name().to_string(),
        value: it.value().to_string(),
        domain: it.domain().to_string(),
        path: it.path().to_string(),
        secure: it.isSecure(),
        http_only: it.isHTTPOnly(),
        same_site: it.sameSitePolicy().map(|it| it.to_string()),
        expires: it.expiresDate().map(|it| it.timeIntervalSince1970()),
    }
}

/// A script's error, with the page's own message where WebKit gives one.
fn exception(error: &NSError) -> String {
    let info = error.userInfo();
    let key = NSString::from_str("WKJavaScriptExceptionMessage");
    let message = info.objectForKey(&key);
    message
        .as_deref()
        .and_then(|it| it.downcast_ref::<NSString>().map(NSString::to_string))
        .unwrap_or_else(|| error.localizedDescription().to_string())
}

fn png(image: &NSImage) -> Result<Vec<u8>, String> {
    let tiff = image.TIFFRepresentation().ok_or("The picture can't be read.")?;
    let bitmap = NSBitmapImageRep::imageRepWithData(&tiff).ok_or("The picture can't be read.")?;
    // SAFETY: an empty dictionary of properties, on the main thread.
    let data = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    };
    data.map(|it| it.to_vec()).ok_or_else(|| "The picture can't be written.".to_owned())
}
