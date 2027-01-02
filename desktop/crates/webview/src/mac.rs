//! WebKit's view, over GPUI's in the same window.
#![allow(unsafe_code, reason = "WebKit is Objective-C")]

use std::cell::{Cell, RefCell};

use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    sel,
};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSPrintInfo, NSPrintJobSavingURL,
    NSPrintSaveJob, NSPrintingPaginationMode, NSResponder, NSView,
};
use objc2_foundation::{
    NSArray, NSBundle, NSDate, NSDictionary, NSError, NSHTTPCookie, NSHTTPURLResponse, NSNumber,
    NSObjectNSKeyValueCoding, NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest,
    NSURLResponse, NSUUID,
};
use objc2_web_kit::{
    WKContentWorld, WKDownload, WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction,
    WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse,
    WKNavigationResponsePolicy, WKNavigationType, WKPermissionDecision, WKScriptMessage,
    WKScriptMessageHandler, WKScriptMessageHandlerWithReply, WKSecurityOrigin, WKUIDelegate,
    WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

mod downloads;
mod own;
pub mod rules;

use overterm_browser::agent_hosts::{is_personal, stops};
use overterm_browser::network::{self, Header, Kind};

use crate::{
    Answer, Config, Cookie, Dialog, DialogKind, Event, Guard, Permission, Place, State, Store,
    World,
};

/// How a device's request is answered: WebKit's handler, kept until then.
type Decides = block2::RcBlock<dyn Fn(WKPermissionDecision)>;

/// How the page's shim is answered: its promise's handler, kept until then.
type Replies = block2::RcBlock<dyn Fn(*mut AnyObject, *mut NSString)>;

/// A request waiting on the app, by what answers it.
enum Waits {
    /// The engine's own: a device, the location.
    Engine(Decides),
    /// The shim's `Notification.requestPermission`: answered with the state.
    Notifications(Replies),
    /// The shim's `getDisplayMedia` or a notification to show: yes or no.
    Script(Replies),
}

impl Waits {
    fn answer(self, grant: bool) {
        match self {
            Waits::Engine(done) => done.call((if grant {
                WKPermissionDecision::Grant
            } else {
                WKPermissionDecision::Deny
            },)),
            Waits::Notifications(reply) => {
                let state = NSString::from_str(if grant { "granted" } else { "denied" });
                reply.call((Retained::as_ptr(&state).cast_mut().cast(), std::ptr::null_mut()));
            }
            Waits::Script(reply) => {
                let said = NSNumber::new_bool(grant);
                reply.call((Retained::as_ptr(&said).cast_mut().cast(), std::ptr::null_mut()));
            }
        }
    }
}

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
    /// The devices' requests waiting on an answer, by number.
    asks: RefCell<Vec<(u64, Waits)>>,
    next_ask: Cell<u64>,
    /// The app's own pages: where they go, instead of all of the above.
    goes: Option<Goes>,
    /// What its navigations became downloads of; none for the app's own pages.
    downloads: Option<Retained<downloads::Downloads>>,
    /// Shields, and whether their lists are on the page now; its scripts'
    /// controller, which they are laid on.
    shields: RefCell<Option<crate::Shields>>,
    shields_on: Cell<bool>,
    /// The lists on the page now, to take off whatever came after.
    laid: RefCell<Option<rules::Lists>>,
    controller: RefCell<Option<Retained<WKUserContentController>>>,
}

type Goes = std::rc::Rc<dyn Fn(&crate::Going) -> bool>;

impl Told {
    /// A request kept until the app answers it by its number, and told.
    fn ask(
        &self,
        waits: Waits,
        kinds: Vec<overterm_browser::permissions::Kind>,
        site: String,
        host: String,
    ) {
        let id = self.number();
        self.asks.borrow_mut().push((id, waits));
        let _ = self.tell.unbounded_send(Event::Permission(Permission { id, kinds, site, host }));
    }

    fn number(&self) -> u64 {
        let id = self.next_ask.get() + 1;
        self.next_ask.set(id);
        id
    }
}

/// An origin's site as decisions are kept, and its host.
fn site_of(origin: &WKSecurityOrigin) -> (String, String) {
    // SAFETY: the origin's properties, read on the main thread.
    let (scheme, host, port) =
        unsafe { (origin.protocol().to_string(), origin.host().to_string(), origin.port()) };
    (overterm_browser::permissions::site(&scheme, &host, port as i64), host)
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

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _: &WKWebView,
            response: &WKNavigationResponse,
            decision: &block2::DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            // A file the server says is one to keep, or one the page can't show.
            // SAFETY: the response's properties, read on the main thread.
            let (headers, shows, main_frame) = unsafe {
                (
                    http(Some(&response.response())).1,
                    response.canShowMIMEType(),
                    response.isForMainFrame(),
                )
            };
            let pairs = headers.iter().map(|it| (it.name.as_str(), it.value.as_str()));
            let keeps = overterm_browser::downloads::is_attachment(pairs) || !shows;
            let policy = if keeps && main_frame && self.ivars().downloads.is_some() {
                WKNavigationResponsePolicy::Download
            } else {
                WKNavigationResponsePolicy::Allow
            };
            decision.call((policy,));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_downloads(
            &self,
            view: &WKWebView,
            _: &WKNavigationAction,
            download: &WKDownload,
        ) {
            self.downloads(view, download);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_downloads(
            &self,
            view: &WKWebView,
            _: &WKNavigationResponse,
            download: &WKDownload,
        ) {
            self.downloads(view, download);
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

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media(
            &self,
            _: &WKWebView,
            origin: &WKSecurityOrigin,
            _: &WKFrameInfo,
            kind: WKMediaCaptureType,
            decision: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            use overterm_browser::permissions::{self, Kind};
            let kinds = match kind {
                WKMediaCaptureType::Camera => vec![Kind::Camera],
                WKMediaCaptureType::Microphone => vec![Kind::Microphone],
                _ => vec![Kind::Camera, Kind::Microphone],
            };
            // SAFETY: the origin's properties, read on the main thread.
            let (scheme, host, port) = unsafe {
                (origin.protocol().to_string(), origin.host().to_string(), origin.port())
            };
            let site = permissions::site(&scheme, &host, port as i64);
            self.ivars().ask(Waits::Engine(decision.copy()), kinds, site, host);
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

    // WebKit of macOS 27 and later asks it; earlier, a page's location is
    // refused without a question.
    impl Delegate {
        #[unsafe(method(webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        fn location(
            &self,
            _: &WKWebView,
            origin: &WKSecurityOrigin,
            _: &WKFrameInfo,
            decision: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            use overterm_browser::permissions::Kind;
            let (site, host) = site_of(origin);
            self.ivars().ask(Waits::Engine(decision.copy()), vec![Kind::Location], site, host);
        }
    }
);

/// What the page's console script posts.
pub struct Heard {
    tell: UnboundedSender<Event>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Heard]
    struct Console;

    unsafe impl NSObjectProtocol for Console {}

    // WebKit calls it on the main thread, with the message alive for the call.
    unsafe impl WKScriptMessageHandler for Console {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: the message's body, read on the main thread.
            let body = unsafe { message.body() };
            let Some(body) = body.downcast_ref::<NSDictionary>() else { return };
            let text = |key: &str| {
                let value = body.objectForKey(&NSString::from_str(key));
                value.and_then(|it| it.downcast_ref::<NSString>().map(NSString::to_string))
            };
            let uncaught = body
                .objectForKey(&NSString::from_str("uncaught"))
                .and_then(|it| it.downcast_ref::<NSNumber>().map(NSNumber::boolValue))
                .unwrap_or(false);
            let level = text("level").unwrap_or_else(|| "log".to_owned());
            let message = text("message").unwrap_or_default();
            let _ = self.ivars().tell.unbounded_send(Event::Console { level, message, uncaught });
        }
    }
);

impl Console {
    fn new(tell: UnboundedSender<Event>, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Heard { tell });
        // SAFETY: NSObject's own initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

/// What the page's permissions shim posts: the page's delegate, whose
/// requests it keeps. Weak: the delegate holds the scripts' controller, which
/// holds this.
pub struct Asking {
    delegate: objc2::rc::Weak<Delegate>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Asking]
    struct Notify;

    unsafe impl NSObjectProtocol for Notify {}

    // WebKit calls it on the main thread, with the message alive for the
    // call; the reply is copied, kept and called once.
    unsafe impl WKScriptMessageHandlerWithReply for Notify {
        #[unsafe(method(userContentController:didReceiveScriptMessage:replyHandler:))]
        fn received(
            &self,
            _: &WKUserContentController,
            message: &WKScriptMessage,
            reply: &block2::DynBlock<dyn Fn(*mut AnyObject, *mut NSString)>,
        ) {
            let refuse = || {
                let why = NSString::from_str("refused");
                reply.call((std::ptr::null_mut(), Retained::as_ptr(&why).cast_mut()));
            };
            let Some(delegate) = self.ivars().delegate.load() else { return refuse() };
            // SAFETY: the message's body and frame, read on the main thread.
            let (body, origin) = unsafe { (message.body(), message.frameInfo().securityOrigin()) };
            let Some(body) = body.downcast_ref::<NSDictionary>() else { return refuse() };
            let text = |key: &str| {
                let value = body.objectForKey(&NSString::from_str(key));
                value.and_then(|it| it.downcast_ref::<NSString>().map(NSString::to_string))
            };
            let (site, host) = site_of(&origin);
            let told = delegate.ivars();
            use overterm_browser::permissions::{Kind, PageNotice};
            match text("type").as_deref() {
                Some("request") => {
                    told.ask(
                        Waits::Notifications(reply.copy()),
                        vec![Kind::Notifications],
                        site,
                        host,
                    );
                }
                Some("screen") => {
                    told.ask(Waits::Script(reply.copy()), vec![Kind::Screen], site, host);
                }
                Some("show") => {
                    let (title, words, tag) = (text("title"), text("body"), text("tag"));
                    let notice = PageNotice::new(
                        &site,
                        title.as_deref().unwrap_or_default(),
                        words.as_deref().unwrap_or_default(),
                        tag.as_deref().unwrap_or_default(),
                    );
                    let id = told.number();
                    told.asks.borrow_mut().push((id, Waits::Script(reply.copy())));
                    let _ = told.tell.unbounded_send(Event::Notification { id, notice });
                }
                _ => refuse(),
            }
        }
    }
);

impl Notify {
    fn new(delegate: &Retained<Delegate>, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main)
            .set_ivars(Asking { delegate: objc2::rc::Weak::from_retained(delegate) });
        // SAFETY: NSObject's own initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

/// WebKit's private resource-load delegate (`_WKResourceLoadDelegate`, set
/// by `-[WKWebView _setResourceLoadDelegate:]`): each request's headers and
/// a POST's body, never a response's. Read where it answers, else there is
/// no log. It may be called off the main thread: it only reads values and
/// sends them on.
pub struct Loads {
    tell: UnboundedSender<Event>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = Loads]
    struct Network;

    unsafe impl NSObjectProtocol for Network {}

    impl Network {
        #[unsafe(method(webView:resourceLoad:didSendRequest:))]
        fn sent(&self, _: &AnyObject, load: &NSObject, request: &NSURLRequest) {
            let info = Info::of(load);
            let (url, method, headers, body) = {
                let url = request.URL().and_then(|it| it.absoluteString()).map(|it| it.to_string());
                let method = request.HTTPMethod().map(|it| it.to_string());
                let headers = request.allHTTPHeaderFields().map(|it| headers_of(&it)).unwrap_or_default();
                let body = request.HTTPBody().map(|it| it.to_vec());
                let stream = request.HTTPBodyStream().is_some();
                (url, method, headers, (body, stream))
            };
            let Some(url) = url.or_else(|| info.url.clone()) else { return };
            let (body, stream) = body;
            let body_size = body.as_ref().map_or(if stream { -1 } else { 0 }, |it| it.len() as i64);
            self.send(network::Event::Sent {
                load_id: info.id,
                url,
                method: method.or(info.method).unwrap_or_else(|| "GET".to_owned()),
                kind: info.kind,
                main_frame: info.main_frame,
                headers,
                body,
                body_size,
                from_cache: info.from_cache,
                at: info.time,
            });
        }

        #[unsafe(method(webView:resourceLoad:didPerformHTTPRedirection:newRequest:))]
        fn redirected(&self, _: &AnyObject, load: &NSObject, response: &NSURLResponse, next: &NSURLRequest) {
            let info = Info::of(load);
            let (status, headers) = http(Some(response));
            let to = next.URL().and_then(|it| it.absoluteString()).map(|it| it.to_string());
            let method = next.HTTPMethod().map_or_else(|| "GET".to_owned(), |it| it.to_string());
            let new_headers =
                next.allHTTPHeaderFields().map(|it| headers_of(&it)).unwrap_or_default();
            let Some(to) = to else { return };
            self.send(network::Event::Redirected {
                load_id: info.id,
                status: status.unwrap_or(0),
                headers,
                to,
                method,
                new_headers,
                at: info.time,
            });
        }

        #[unsafe(method(webView:resourceLoad:didReceiveResponse:))]
        fn responded(&self, _: &AnyObject, load: &NSObject, response: &NSURLResponse) {
            let info = Info::of(load);
            let (status, headers) = http(Some(response));
            let mime_type = response.MIMEType().map(|it| it.to_string());
            self.send(network::Event::Responded {
                load_id: info.id,
                status,
                headers,
                mime_type,
                from_cache: info.from_cache,
                at: info.time,
            });
        }

        #[unsafe(method(webView:resourceLoad:didCompleteWithError:response:))]
        fn completed(&self, _: &AnyObject, load: &NSObject, error: Option<&NSError>, response: Option<&NSURLResponse>) {
            let info = Info::of(load);
            let (status, headers) = http(response);
            let mime_type = response.and_then(|it| it.MIMEType()).map(|it| it.to_string());
            self.send(network::Event::Completed {
                load_id: info.id,
                error: error.map(|it| it.localizedDescription().to_string()),
                status,
                headers,
                mime_type,
                at: info.time,
            });
        }
    }
);

impl Network {
    fn new(tell: UnboundedSender<Event>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Loads { tell });
        // SAFETY: NSObject's own initialiser.
        unsafe { msg_send![super(this), init] }
    }

    fn send(&self, event: network::Event) {
        let _ = self.ivars().tell.unbounded_send(Event::Network(event));
    }
}

/// What a `_WKResourceLoadInfo` says, each property read only where it answers.
struct Info {
    id: u64,
    kind: Kind,
    main_frame: bool,
    from_cache: bool,
    time: f64,
    url: Option<String>,
    method: Option<String>,
}

impl Info {
    fn of(load: &NSObject) -> Info {
        let read = |key: &str| -> Option<Retained<AnyObject>> {
            let selector = objc2::runtime::Sel::register(&std::ffi::CString::new(key).ok()?);
            if !load.respondsToSelector(selector) {
                return None;
            }
            load.valueForKey(&NSString::from_str(key))
        };
        let number = |key: &str| read(key).and_then(|it| it.downcast::<NSNumber>().ok());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |it| it.as_secs_f64());
        // The main frame's own loads have no parent frame.
        let parent = objc2::runtime::Sel::register(c"parentFrame");
        Info {
            id: number("resourceLoadID").map_or(0, |it| it.unsignedLongLongValue()),
            kind: number("resourceType")
                .map_or(Kind::Other, |it| Kind::from_raw(it.integerValue() as i64)),
            main_frame: load.respondsToSelector(parent) && read("parentFrame").is_none(),
            from_cache: number("loadedFromCache").is_some_and(|it| it.boolValue()),
            time: read("eventTimestamp")
                .and_then(|it| it.downcast::<NSDate>().ok())
                .map_or(now, |it| it.timeIntervalSince1970()),
            url: read("originalURL")
                .and_then(|it| it.downcast::<NSURL>().ok())
                .and_then(|it| it.absoluteString())
                .map(|it| it.to_string()),
            method: read("originalHTTPMethod")
                .and_then(|it| it.downcast::<NSString>().ok())
                .map(|it| it.to_string()),
        }
    }
}

fn headers_of(fields: &NSDictionary<NSString, NSString>) -> Vec<Header> {
    let keys = fields.allKeys();
    let mut out: Vec<Header> = (0..keys.count())
        .map(|at| {
            let key = keys.objectAtIndex(at);
            let value = fields.objectForKey(&key).map(|it| it.to_string()).unwrap_or_default();
            Header::new(&key.to_string(), &value)
        })
        .collect();
    out.sort_by_key(|it| it.name.to_lowercase());
    out
}

/// A response's status and headers, where it is HTTP's.
fn http(response: Option<&NSURLResponse>) -> (Option<i64>, Vec<Header>) {
    let Some(http) = response.and_then(|it| it.downcast_ref::<NSHTTPURLResponse>()) else {
        return (None, Vec::new());
    };
    let fields = http.allHeaderFields();
    let keys = fields.allKeys();
    let mut headers: Vec<Header> = (0..keys.count())
        .filter_map(|at| {
            let key = keys.objectAtIndex(at);
            let name = key.downcast_ref::<NSString>()?.to_string();
            let value = fields.objectForKey(&key)?;
            let value = value.downcast_ref::<NSString>().map(NSString::to_string)?;
            Some(Header::new(&name, &value))
        })
        .collect();
    headers.sort_by_key(|it| it.name.to_lowercase());
    (Some(http.statusCode() as i64), headers)
}

impl Delegate {
    fn new(
        tell: UnboundedSender<Event>,
        goes: Option<Goes>,
        main: MainThreadMarker,
    ) -> Retained<Self> {
        let downloads = goes.is_none().then(|| downloads::Downloads::new(tell.clone(), main));
        let told = Told {
            tell,
            guard: RefCell::new(None),
            person: RefCell::new(None),
            committed: RefCell::new(String::new()),
            stopped_at: RefCell::new(None),
            dialogs: RefCell::new(Vec::new()),
            asks: RefCell::new(Vec::new()),
            next_ask: Cell::new(0),
            goes,
            downloads,
            shields: RefCell::new(None),
            shields_on: Cell::new(false),
            laid: RefCell::new(None),
            controller: RefCell::new(None),
        };
        let this = Self::alloc(main).set_ivars(told);
        // SAFETY: NSObject's own initialiser.
        unsafe { msg_send![super(this), init] }
    }

    /// Shields' lists laid on the page for a main-frame navigation to
    /// `address`, or taken off, as their rule says.
    fn lay_shields(&self, address: &str) {
        let told = self.ivars();
        let shields = told.shields.borrow().clone();
        let wanted = shields.as_ref().is_some_and(|it| (it.applies)(address));
        if wanted == told.shields_on.get() {
            return;
        }
        let Some(controller) = told.controller.borrow().clone() else { return };
        let lists = shields.map(|it| it.rules.lists).or_else(|| told.laid.borrow().clone());
        let Some(lists) = lists else { return };
        // SAFETY: on the main thread; each list is WebKit's own.
        unsafe {
            for list in lists.iter() {
                if wanted {
                    controller.addContentRuleList(list);
                } else {
                    controller.removeContentRuleList(list);
                }
            }
        }
        told.laid.replace(wanted.then_some(lists));
        told.shields_on.set(wanted);
    }

    /// A navigation that became a download: told, its place asked next.
    fn downloads(&self, view: &WKWebView, download: &WKDownload) {
        match &self.ivars().downloads {
            Some(downloads) => {
                let page = Some(address_of(view)).filter(|it| !it.is_empty());
                downloads.begin(download, page);
            }
            // SAFETY: on the main thread.
            None => unsafe { download.cancel(None) },
        }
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
        if let Some(goes) = &told.goes {
            // SAFETY: a property, read on the main thread.
            let is_link = unsafe { action.navigationType() } == WKNavigationType::LinkActivated;
            let going = crate::Going {
                address: address.unwrap_or_default(),
                // No frame is a window of its own, which is no page here.
                is_page: main_frame,
                is_link,
            };
            return match goes(&going) {
                true => WKNavigationActionPolicy::Allow,
                false => WKNavigationActionPolicy::Cancel,
            };
        }
        // The person's load, its first main-frame navigation: theirs, never held.
        let asked = if main_frame { told.person.take() } else { told.person.borrow().clone() };
        let Some(address) = address else { return WKNavigationActionPolicy::Allow };
        let personal = main_frame && is_personal(asked.as_deref(), &address);
        let guard = told.guard.borrow().clone();
        let stopped = stops(guard.is_some(), main_frame, personal, || {
            guard.as_ref().is_some_and(|allows| allows(&address))
        });
        if !stopped {
            if main_frame {
                self.lay_shields(&address);
            }
            // `<a download>`: a file to keep, not a page.
            // SAFETY: a property, read on the main thread.
            let keeps = unsafe { action.shouldPerformDownload() };
            return match keeps {
                true => WKNavigationActionPolicy::Download,
                false => WKNavigationActionPolicy::Allow,
            };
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

/// A profile's own store (macOS 14 and later), by its UUID. Where there is
/// no such call, or the UUID can't be read, one in memory: never the app's,
/// which would mix the profile's data with Default's.
///
/// # Safety
/// On the main thread.
unsafe fn profile_store(profile: &str, main: MainThreadMarker) -> Retained<WKWebsiteDataStore> {
    let class = <WKWebsiteDataStore as objc2::ClassType>::class();
    // SAFETY: only asked whether the class answers it.
    let can: bool = unsafe { msg_send![class, respondsToSelector: sel!(dataStoreForIdentifier:)] };
    // SAFETY: NSUUID's initialiser, which answers nil for text that isn't one.
    let uuid: Option<Retained<NSUUID>> =
        unsafe { msg_send![NSUUID::alloc(), initWithUUIDString: &*NSString::from_str(profile)] };
    match uuid {
        // SAFETY: asked for above; the UUID is not zero, as WebKit wants.
        Some(uuid) if can => unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&uuid, main) },
        // SAFETY: on the main thread, as the caller promises.
        _ => unsafe { WKWebsiteDataStore::nonPersistentDataStore(main) },
    }
}

/// The installed Safari's version, read from its bundle once.
pub fn safari_version() -> String {
    use std::sync::OnceLock;
    static READ: OnceLock<String> = OnceLock::new();
    READ.get_or_init(|| {
        let bundle = NSBundle::bundleWithPath(&NSString::from_str("/Applications/Safari.app"));
        let version = bundle
            .and_then(|it| {
                it.objectForInfoDictionaryKey(&NSString::from_str("CFBundleShortVersionString"))
            })
            .and_then(|it| it.downcast::<NSString>().ok())
            .map(|it| it.to_string())
            .filter(|it| !it.is_empty());
        version.unwrap_or_else(|| overterm_browser::device::FALLBACK_SAFARI_VERSION.to_owned())
    })
    .clone()
}

/// WebKit's private Device Mode calls, each asked for first: the page drawn
/// at a scale, and the pixel ratio it reads. A view scale multiplies the
/// ratio the page reads, so the override is the ratio over the scale.
fn can_emulate(view: &WKWebView) -> crate::CanEmulate {
    // SAFETY: only asked whether the view answers them.
    unsafe {
        crate::CanEmulate {
            scale: msg_send![view, respondsToSelector: sel!(_setViewScale:)],
            pixel_ratio: msg_send![view, respondsToSelector: sel!(_setOverrideDeviceScaleFactor:)],
        }
    }
}

/// Set only when it differs: each set lays the page out again.
fn emulate(view: &WKWebView, scale: f64, ratio: f64) {
    let can = can_emulate(view);
    // SAFETY: each asked for above; the getters answer and the setters take
    // one CGFloat, as WebKit's private header says.
    unsafe {
        if can.scale {
            let now: f64 = msg_send![view, _viewScale];
            if (now - scale).abs() > 0.0001 {
                let _: () = msg_send![view, _setViewScale: scale];
            }
        }
        if can.pixel_ratio {
            let now: f64 = msg_send![view, _overrideDeviceScaleFactor];
            if (now - ratio).abs() > 0.0001 {
                let _: () = msg_send![view, _setOverrideDeviceScaleFactor: ratio];
            }
        }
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
    /// The page's console; none for the app's own pages.
    console: Option<Retained<Console>>,
    /// What the app's own pages load from and post to; WebKit holds both.
    own: Option<own::Held>,
    scripts: Retained<WKUserContentController>,
    /// WebKit holds it weakly: this keeps it; none where WebKit has no such delegate.
    network: Option<Retained<Network>>,
    /// Its sites' notifications and screen sharing ask the app.
    asking: bool,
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
        let console = Console::new(tell.clone(), main);
        // SAFETY: WebKit's classes, made on the main thread; the console's
        // script in the page's own world, its handler there.
        let scripts = unsafe {
            let scripts = WKUserContentController::new(main);
            let source = NSString::from_str(network::CONSOLE_SCRIPT);
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(main),
                &source,
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
                &WKContentWorld::pageWorld(main),
            );
            scripts.addUserScript(&script);
            scripts.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*console),
                &WKContentWorld::pageWorld(main),
                &NSString::from_str("overterm"),
            );
            scripts
        };
        // SAFETY: WebKit's classes, made and set up on the main thread.
        let view = unsafe {
            let configuration = WKWebViewConfiguration::new(main);
            let store = match (config.store, config.profile.as_deref()) {
                (Store::Kept, None) => WKWebsiteDataStore::defaultDataStore(main),
                (Store::Kept, Some(profile)) => profile_store(profile, main),
                (Store::Memory, _) => WKWebsiteDataStore::nonPersistentDataStore(main),
            };
            configuration.setWebsiteDataStore(&store);
            if let Some(name) = &config.application_name {
                configuration.setApplicationNameForUserAgent(Some(&NSString::from_str(name)));
            }
            configuration.setUserContentController(&scripts);
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
            WKWebView::initWithFrame_configuration(WKWebView::alloc(main), frame, &configuration)
        };
        let setter = sel!(_setResourceLoadDelegate:);
        // SAFETY: asked whether the view answers WebKit's private setter first.
        let network = unsafe {
            let can: bool = msg_send![&*view, respondsToSelector: setter];
            can.then(|| {
                let network = Network::new(tell.clone());
                let _: () = msg_send![&*view, _setResourceLoadDelegate: &*network];
                network
            })
        };
        let delegate = Delegate::new(tell, None, main);
        delegate.ivars().controller.replace(Some(scripts.clone()));
        let asking = config.permissions.as_ref().map(|it| {
            let source = overterm_browser::permissions::page_script(&it.notifications);
            let notify = Notify::new(&delegate, main);
            // SAFETY: WebKit's classes, on the main thread: the shim in the
            // page's own world, every frame, its handler there.
            unsafe {
                let script =
                    WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                        WKUserScript::alloc(main),
                        &NSString::from_str(&source),
                        WKUserScriptInjectionTime::AtDocumentStart,
                        false,
                        &WKContentWorld::pageWorld(main),
                    );
                scripts.addUserScript(&script);
                scripts.addScriptMessageHandlerWithReply_contentWorld_name(
                    ProtocolObject::from_ref(&*notify),
                    &WKContentWorld::pageWorld(main),
                    &NSString::from_str(overterm_browser::permissions::NOTIFY_HANDLER),
                );
            }
        });
        let asking = asking.is_some();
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
        let console = Some(console);
        Some(Self { view, host, delegate, console, own: None, scripts, network, asking, main })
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

    pub fn emulate(&self, emulation: Option<crate::Emulation>) {
        let (scale, ratio, print) = match emulation {
            Some(it) => {
                let scale = if it.scale > 0.0 { it.scale } else { 1.0 };
                (scale, it.pixel_ratio.map_or(0.0, |ratio| ratio / scale), it.print_media)
            }
            None => (1.0, 0.0, false),
        };
        emulate(&self.view, scale, ratio);
        let media = print.then(|| NSString::from_str("print"));
        // SAFETY: on the main thread.
        unsafe { self.view.setMediaType(media.as_deref()) };
    }

    pub fn can_emulate(&self) -> crate::CanEmulate {
        can_emulate(&self.view)
    }

    pub fn set_appearance(&self, appearance: Option<crate::Appearance>) {
        use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
        // SAFETY: AppKit's names, read on the main thread.
        let named = unsafe {
            match appearance {
                None => None,
                Some(crate::Appearance::Light) => {
                    NSAppearance::appearanceNamed(NSAppearanceNameAqua)
                }
                Some(crate::Appearance::Dark) => {
                    NSAppearance::appearanceNamed(NSAppearanceNameDarkAqua)
                }
            }
        };
        use objc2_app_kit::NSAppearanceCustomization as _;
        self.view.setAppearance(named.as_deref());
    }

    pub fn set_user_agent(&self, agent: Option<&str>) -> bool {
        // SAFETY: on the main thread.
        let now =
            unsafe { self.view.customUserAgent() }.map(|it| it.to_string()).unwrap_or_default();
        if now == agent.unwrap_or_default() {
            return false;
        }
        let agent = agent.map(NSString::from_str);
        // SAFETY: on the main thread.
        unsafe { self.view.setCustomUserAgent(agent.as_deref()) };
        true
    }

    pub fn shields(&self, shields: Option<crate::Shields>) {
        self.delegate.ivars().shields.replace(shields);
        self.delegate.lay_shields(&self.address());
    }

    pub fn shields_on(&self) -> bool {
        self.delegate.ivars().shields_on.get()
    }

    /// A download's place, or none to cancel it.
    pub fn place_download(&self, id: u64, to: Option<&std::path::Path>) {
        if let Some(downloads) = &self.delegate.ivars().downloads {
            downloads.place(id, to);
        }
    }

    pub fn cancel_download(&self, id: u64) {
        if let Some(downloads) = &self.delegate.ivars().downloads {
            downloads.cancel(id);
        }
    }

    pub fn download_progress(&self, id: u64) -> Option<f64> {
        self.delegate.ivars().downloads.as_ref()?.progress(id)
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

    pub fn answer_permission(&self, id: u64, grant: bool) {
        let waiting = {
            let mut asks = self.delegate.ivars().asks.borrow_mut();
            let at = asks.iter().position(|it| it.0 == id);
            at.map(|at| asks.remove(at).1)
        };
        if let Some(waits) = waiting {
            waits.answer(grant);
        }
    }

    pub fn records_network(&self) -> bool {
        self.network.is_some()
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
                World::Mask => WKContentWorld::worldWithName(
                    &NSString::from_str("overterm-screenshot-mask"),
                    self.main,
                ),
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

    pub fn print(&self, name: &str, to: Option<&std::path::Path>) -> bool {
        /// Around a page, in points.
        const MARGIN: f64 = 48.0;
        let Some(window) = self.view.window() else { return false };
        let file = to.map(|it| NSURL::fileURLWithPath(&NSString::from_str(&it.to_string_lossy())));
        // SAFETY: both are constants of AppKit's.
        let (saving, save) = unsafe { (NSPrintJobSavingURL, NSPrintSaveJob) };
        let keys: Vec<_> = file.iter().map(|_| saving).collect();
        let values: Vec<&AnyObject> = file.iter().map(|it| it.as_ref()).collect();
        let attributes = NSDictionary::from_slices(&keys, &values);
        // SAFETY: the one attribute is an address, as its key has it.
        let info = unsafe { NSPrintInfo::initWithDictionary(NSPrintInfo::alloc(), &attributes) };
        if file.is_some() {
            info.setJobDisposition(save);
        }
        info.setHorizontalPagination(NSPrintingPaginationMode::Fit);
        info.setVerticalPagination(NSPrintingPaginationMode::Automatic);
        info.setHorizontallyCentered(false);
        info.setVerticallyCentered(false);
        info.setTopMargin(MARGIN);
        info.setBottomMargin(MARGIN);
        info.setLeftMargin(MARGIN);
        info.setRightMargin(MARGIN);
        // SAFETY: on the main thread, as the view is.
        let job = unsafe { self.view.printOperationWithPrintInfo(&info) };
        job.setJobTitle(Some(&NSString::from_str(name)));
        job.setShowsPrintPanel(file.is_none());
        job.setShowsProgressPanel(file.is_none());
        // WebKit prints blank pages from a view without a size.
        if let Some(view) = job.view() {
            view.setFrame(self.view.bounds());
        }
        // SAFETY: nobody is told of its end, so there is no selector and no context.
        unsafe {
            job.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                &window,
                None,
                None,
                std::ptr::null_mut(),
            );
        }
        true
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
        if let Some(downloads) = &self.delegate.ivars().downloads {
            downloads.end_all();
        }
        let asks = std::mem::take(&mut *self.delegate.ivars().asks.borrow_mut());
        for (_, waits) in asks {
            waits.answer(false);
        }
        // SAFETY: on the main thread. WebKit may keep the view a while; it must
        // not call a delegate that is gone.
        unsafe {
            self.view.setNavigationDelegate(None);
            self.view.setUIDelegate(None);
            self.view.stopLoading();
            if self.network.is_some() {
                let none: Option<&NSObject> = None;
                let _: () = msg_send![&*self.view, _setResourceLoadDelegate: none];
            }
            let hears = self.own.as_ref().map_or("overterm", |it| it.hears);
            self.scripts.removeScriptMessageHandlerForName_contentWorld(
                &NSString::from_str(hears),
                &WKContentWorld::pageWorld(self.main),
            );
            if self.asking {
                self.scripts.removeScriptMessageHandlerForName_contentWorld(
                    &NSString::from_str(overterm_browser::permissions::NOTIFY_HANDLER),
                    &WKContentWorld::pageWorld(self.main),
                );
            }
        }
        let _ = &self.console;
        if let Some(own) = &self.own {
            own.end();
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
