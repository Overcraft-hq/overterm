//! The app's own pages ([`Own`]): their files served by a scheme of theirs,
//! what they post heard, and nothing kept.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use futures::channel::mpsc::{self, UnboundedSender};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    sel,
};
use objc2_app_kit::NSView;
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSJSONSerialization, NSJSONWritingOptions,
    NSMutableDictionary, NSNumber, NSObjectNSKeyValueCoding, NSOperationQueue, NSPoint, NSRect,
    NSSize, NSString,
};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKURLSchemeHandler, WKURLSchemeTask,
    WKUserContentController, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::{Delegate, Page};
use crate::{Asked, Own, Served, Serves};

/// Files read at a time: a note may show hundreds of pictures.
const AT_A_TIME: isize = 8;
/// NSURLErrorFileDoesNotExist.
const NO_FILE: isize = -1100;

type Task = Retained<ProtocolObject<dyn WKURLSchemeTask>>;

thread_local! {
    /// What WebKit waits for, by number: a file is read on another thread,
    /// which knows the number alone. One WebKit gave up on is not here, and
    /// must not be answered: it would raise.
    static WAITING: RefCell<HashMap<u64, Task>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// What must live as long as the view.
pub struct Held {
    pub hears: &'static str,
    files: Retained<Files>,
    _heard: Retained<Heard>,
}

impl Held {
    /// The view is going: what wasn't begun isn't read.
    pub fn end(&self) {
        self.files.ivars().reads.cancelAllOperations();
        let mine = self.files.ivars().mine.take();
        WAITING.with_borrow_mut(|all| mine.iter().for_each(|id| drop(all.remove(id))));
    }
}

struct Serving {
    serves: Serves,
    reads: Retained<NSOperationQueue>,
    /// This view's of those in `WAITING`.
    mine: RefCell<Vec<u64>>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Serving]
    struct Files;

    unsafe impl NSObjectProtocol for Files {}

    // WebKit calls them on the main thread, with the types its header gives.
    unsafe impl WKURLSchemeHandler for Files {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            // SAFETY: the task's request, read on the main thread.
            let request = unsafe { task.request() };
            let address = request.URL().and_then(|it| it.absoluteString());
            let range = request.valueForHTTPHeaderField(&NSString::from_str("Range"));
            let asked = Asked {
                address: address.map(|it| it.to_string()).unwrap_or_default(),
                range: range.map(|it| it.to_string()),
            };
            let id = NEXT.replace(NEXT.get() + 1);
            WAITING.with_borrow_mut(|all| all.insert(id, retained(task)));
            let serving = self.ivars();
            {
                let mut mine = serving.mine.borrow_mut();
                WAITING.with_borrow(|all| mine.retain(|it| all.contains_key(it)));
                mine.push(id);
            }
            let serves = serving.serves.clone();
            let read = block2::RcBlock::new(move || {
                let answer = Cell::new(serves(&asked));
                let give = block2::RcBlock::new(move || answered(id, answer.take()));
                // SAFETY: what the block holds is the main thread's alone from here on.
                unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&give) };
            });
            // SAFETY: the block holds what may go to another thread, and is run once.
            unsafe { serving.reads.addOperationWithBlock(&read) };
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            let stopped = WAITING.with_borrow_mut(|all| {
                let id =
                    *all.iter().find(|(_, it)| std::ptr::eq::<ProtocolObject<_>>(&***it, task))?.0;
                all.remove(&id);
                Some(id)
            });
            self.ivars().mine.borrow_mut().retain(|it| Some(*it) != stopped);
        }
    }
);

fn retained(task: &ProtocolObject<dyn WKURLSchemeTask>) -> Task {
    use objc2::Message as _;
    task.retain()
}

/// On the main thread: WebKit has the file, or that there is none.
fn answered(id: u64, served: Option<Served>) {
    let Some(task) = WAITING.with_borrow_mut(|all| all.remove(&id)) else { return };
    // SAFETY: the task is one WebKit waits on still, on the main thread.
    unsafe {
        let response = served.as_ref().and_then(|served| {
            let url = task.request().URL()?;
            let headers = NSMutableDictionary::<NSString, NSString>::new();
            for (name, value) in &served.headers {
                headers.insert(&*NSString::from_str(name), &*NSString::from_str(value));
            }
            NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
                NSHTTPURLResponse::alloc(),
                &url,
                served.status as isize,
                Some(&NSString::from_str("HTTP/1.1")),
                Some(&headers),
            )
        });
        match (served, response) {
            (Some(served), Some(response)) => {
                task.didReceiveResponse(&response);
                task.didReceiveData(&NSData::with_bytes(&served.body));
                task.didFinish();
            }
            _ => {
                let domain = NSString::from_str("NSURLErrorDomain");
                task.didFailWithError(&NSError::new(NO_FILE, &domain));
            }
        }
    }
}

struct Hears {
    said: UnboundedSender<String>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Hears]
    struct Heard;

    unsafe impl NSObjectProtocol for Heard {}

    // WebKit calls it on the main thread, with the message alive for the call.
    unsafe impl WKScriptMessageHandler for Heard {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: the message's frame and body, read on the main thread;
            // the body is asked whether it can be written before it is.
            let written = unsafe {
                if !message.frameInfo().isMainFrame() {
                    return;
                }
                let body = message.body();
                if !NSJSONSerialization::isValidJSONObject(&body) {
                    return;
                }
                let options = NSJSONWritingOptions::empty();
                NSJSONSerialization::dataWithJSONObject_options_error(&body, options)
            };
            let Ok(written) = written else { return };
            if let Ok(text) = String::from_utf8(written.to_vec()) {
                let _ = self.ivars().said.unbounded_send(text);
            }
        }
    }
);

impl Page {
    pub fn own(window: &impl HasWindowHandle, own: Own) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the window is alive, its view with it, and this is the main thread.
        let host = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }?;
        let Own { scheme, serves, hears, said, goes, is_enlarged } = own;
        let reads = NSOperationQueue::new();
        reads.setMaxConcurrentOperationCount(AT_A_TIME);
        let serving = Serving { serves, reads, mine: RefCell::default() };
        let files = Files::alloc(main).set_ivars(serving);
        // SAFETY: NSObject's own initialiser.
        let files: Retained<Files> = unsafe { msg_send![super(files), init] };
        let heard = Heard::alloc(main).set_ivars(Hears { said });
        // SAFETY: NSObject's own initialiser.
        let heard: Retained<Heard> = unsafe { msg_send![super(heard), init] };
        // Its loads and failures are nobody's to hear.
        let delegate = Delegate::new(mpsc::unbounded().0, Some(goes), main);
        // SAFETY: WebKit's classes, made and set up on the main thread; the
        // scheme is none of WebKit's own, for which it would raise.
        let (view, scripts) = unsafe {
            let scripts = WKUserContentController::new(main);
            scripts.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*heard),
                &WKContentWorld::pageWorld(main),
                &NSString::from_str(hears),
            );
            let configuration = WKWebViewConfiguration::new(main);
            configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
            configuration.setUserContentController(&scripts);
            configuration.setURLSchemeHandler_forURLScheme(
                Some(ProtocolObject::from_ref(&*files)),
                &NSString::from_str(scheme),
            );
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
            let view = WKWebView::initWithFrame_configuration(
                WKWebView::alloc(main),
                frame,
                &configuration,
            );
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            // White until the page has drawn itself, without this: a key of
            // WebKit's own, asked for before it is set.
            let can: bool = msg_send![&*view, respondsToSelector: sel!(_setDrawsBackground:)];
            if can {
                let no = NSNumber::new_bool(false);
                view.setValue_forKey(Some(&no), &NSString::from_str("drawsBackground"));
            }
            view.setAllowsMagnification(is_enlarged);
            (view, scripts)
        };
        view.setHidden(true);
        host.addSubview(&view);
        let own = Some(Held { hears, files, _heard: heard });
        Some(Self {
            view,
            host,
            delegate,
            console: None,
            own,
            scripts,
            network: None,
            asking: false,
            main,
        })
    }
}
