//! A page's downloads (Swift's `BrowserDownloads`, `WKDownloadDelegate`):
//! each told as it begins, its place asked of whoever lays the page, its
//! progress read when asked, marked quarantined as Safari marks one when it
//! ends, and never opened.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use futures::channel::mpsc::UnboundedSender;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2::{
    DefinedClass as _, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send,
};
use objc2_foundation::{
    NSBundle, NSData, NSDate, NSDictionary, NSError, NSString, NSURL, NSURLResponse,
};
use objc2_web_kit::{WKDownload, WKDownloadDelegate};

use crate::{Download, Event};

type Decides = block2::RcBlock<dyn Fn(*mut NSURL)>;

struct Running {
    id: u64,
    download: Retained<WKDownload>,
    /// WebKit's question of its place, until it is answered.
    waiting: Option<Decides>,
    destination: Option<PathBuf>,
    source: Option<String>,
    page: Option<String>,
}

pub struct Kept {
    tell: UnboundedSender<Event>,
    running: RefCell<Vec<Running>>,
    next: Cell<u64>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Kept]
    pub struct Downloads;

    unsafe impl NSObjectProtocol for Downloads {}

    // WebKit calls them on the main thread, with the types its header gives.
    unsafe impl WKDownloadDelegate for Downloads {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn decide(
            &self,
            download: &WKDownload,
            response: &NSURLResponse,
            suggested: &NSString,
            done: &block2::DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let kept = self.ivars();
            let mut running = kept.running.borrow_mut();
            let Some(it) = running.iter_mut().find(|it| std::ptr::eq(&*it.download, download))
            else {
                done.call((std::ptr::null_mut(),));
                return;
            };
            it.waiting = Some(done.copy());
            let address =
                response.URL().and_then(|it| it.absoluteString()).map(|it| it.to_string());
            let id = it.id;
            drop(running);
            let named = Download::Named { id, suggested: suggested.to_string(), address };
            let _ = kept.tell.unbounded_send(Event::Download(named));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn finished(&self, download: &WKDownload) {
            let Some(it) = self.take(download) else { return };
            if let Some(destination) = &it.destination {
                quarantine(destination, it.source.as_deref(), it.page.as_deref());
            }
            let _ =
                self.ivars().tell.unbounded_send(Event::Download(Download::Finished { id: it.id }));
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn failed(&self, download: &WKDownload, error: &NSError, _: Option<&NSData>) {
            let Some(it) = self.take(download) else { return };
            // NSURLErrorCancelled: the person's, or a place refused.
            let error = (error.code() != -999).then(|| error.localizedDescription().to_string());
            let failed = Download::Failed { id: it.id, error };
            let _ = self.ivars().tell.unbounded_send(Event::Download(failed));
        }
    }
);

impl Downloads {
    pub fn new(tell: UnboundedSender<Event>, main: MainThreadMarker) -> Retained<Self> {
        let kept = Kept { tell, running: RefCell::new(Vec::new()), next: Cell::new(0) };
        let this = Self::alloc(main).set_ivars(kept);
        // SAFETY: NSObject's own initialiser.
        unsafe { msg_send![super(this), init] }
    }

    fn take(&self, download: &WKDownload) -> Option<Running> {
        let mut running = self.ivars().running.borrow_mut();
        let at = running.iter().position(|it| std::ptr::eq(&*it.download, download))?;
        Some(running.remove(at))
    }

    /// A navigation became a download, on the page at `page`.
    pub fn begin(&self, download: &WKDownload, page: Option<String>) {
        let kept = self.ivars();
        let id = kept.next.get() + 1;
        kept.next.set(id);
        // SAFETY: WebKit's properties and its delegate, on the main thread; the
        // download holds its delegate weakly, and the page holds this.
        let source = unsafe {
            download.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(self)));
            download.originalRequest().and_then(|it| it.URL()).and_then(|it| it.absoluteString())
        };
        let source = source.map(|it| it.to_string());
        kept.running.borrow_mut().push(Running {
            id,
            download: download.retain(),
            waiting: None,
            destination: None,
            source: source.clone(),
            page,
        });
        let _ = kept.tell.unbounded_send(Event::Download(Download::Began { id, source }));
    }

    /// Its place, or none to cancel it.
    pub fn place(&self, id: u64, to: Option<&Path>) {
        let mut running = self.ivars().running.borrow_mut();
        let Some(it) = running.iter_mut().find(|it| it.id == id) else { return };
        let Some(done) = it.waiting.take() else { return };
        match to {
            Some(to) => {
                it.destination = Some(to.to_owned());
                let url = NSURL::fileURLWithPath(&NSString::from_str(&to.to_string_lossy()));
                drop(running);
                done.call((Retained::as_ptr(&url).cast_mut(),));
            }
            None => {
                drop(running);
                done.call((std::ptr::null_mut(),));
            }
        }
    }

    pub fn cancel(&self, id: u64) {
        let running = self.ivars().running.borrow();
        let Some(it) = running.iter().find(|it| it.id == id) else { return };
        let download = it.download.clone();
        let waiting = it.waiting.is_some();
        drop(running);
        if waiting {
            self.place(id, None);
        } else {
            // SAFETY: on the main thread; no resume data is wanted.
            unsafe { download.cancel(None) };
        }
    }

    /// 0 to 1, while it runs.
    pub fn progress(&self, id: u64) -> Option<f64> {
        let running = self.ivars().running.borrow();
        let it = running.iter().find(|it| it.id == id)?;
        // SAFETY: WKDownload reports its progress (NSProgressReporting), read on the main thread.
        let fraction: f64 = unsafe {
            let progress: Retained<NSObject> = msg_send![&*it.download, progress];
            msg_send![&*progress, fractionCompleted]
        };
        Some(fraction)
    }

    /// The page goes: what it downloads ends with it, and nothing waits.
    pub fn end_all(&self) {
        let ids: Vec<u64> = self.ivars().running.borrow().iter().map(|it| it.id).collect();
        for id in ids {
            self.cancel(id);
        }
    }
}

/// The mark Gatekeeper asks by before anything in the file runs, as Safari
/// puts it on a web download. A `data:` or `blob:` address can be the whole
/// file: never kept in the mark.
fn quarantine(file: &Path, source: Option<&str>, page: Option<&str>) {
    let web = |it: Option<&str>| {
        it.filter(|it| {
            let lower = it.to_ascii_lowercase();
            lower.starts_with("http://") || lower.starts_with("https://")
        })
        .and_then(|it| NSURL::URLWithString(&NSString::from_str(it)))
    };
    let mut keys: Vec<Retained<NSString>> = Vec::new();
    let mut values: Vec<Retained<NSObject>> = Vec::new();
    let mut put = |key: &str, value: Retained<NSObject>| {
        keys.push(NSString::from_str(key));
        values.push(value);
    };
    put("LSQuarantineAgentName", Retained::into_super(NSString::from_str("Overterm")));
    if let Some(id) = NSBundle::mainBundle().bundleIdentifier() {
        put("LSQuarantineAgentBundleIdentifier", Retained::into_super(id));
    }
    put(
        "LSQuarantineType",
        Retained::into_super(NSString::from_str("LSQuarantineTypeWebDownload")),
    );
    put("LSQuarantineTimeStamp", Retained::into_super(NSDate::now()));
    if let Some(source) = web(source) {
        put("LSQuarantineDataURL", Retained::into_super(source));
    }
    if let Some(page) = web(page) {
        put("LSQuarantineOriginURL", Retained::into_super(page));
    }
    let keys: Vec<&NSString> = keys.iter().map(|it| &**it).collect();
    let properties = NSDictionary::<NSString, NSObject>::from_retained_objects(&keys, &values);
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    let key = NSString::from_str("NSURLQuarantinePropertiesKey");
    // SAFETY: the quarantine's properties are a dictionary, as the key wants.
    let _ = unsafe { url.setResourceValue_forKey_error(Some(&properties), &key) };
}
