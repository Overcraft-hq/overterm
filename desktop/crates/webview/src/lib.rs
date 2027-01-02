//! A web page in a window of the app (Swift's `WKWebView` in
//! `BrowserSession`): the system's own engine, laid over the place GPUI keeps
//! for it, its state read when asked, a script run in it, a picture taken.
//!
//! On a Mac the engine is WebKit, a view of its own over GPUI's. Elsewhere
//! there is none in a window yet ([`WebView::is_supported`]): WebView2 and
//! WebKitGTK are to come, and until then the browser says so and opens pages
//! in the system's browser.
//!
//! Nothing here is drawn by GPUI. The view lies over everything in its
//! place, sheets too, so whoever lays it hides it while something is over it
//! ([`WebView::place`] with `None`).
//!
//! A page's data stays where it was asked to be ([`Store`]): a test or an
//! isolated run keeps it in memory and never reaches the person's.

#[cfg(target_os = "macos")]
mod mac;

use std::borrow::Cow;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use raw_window_handle::HasWindowHandle;

/// Where a page's cookies, storage and caches are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// The app's own, kept between launches.
    Kept,
    /// In memory only, gone with the last page that has it: a private page,
    /// a test, an isolated run.
    Memory,
}

/// How a page is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub store: Store,
    /// Its Web Inspector may be opened, as Safari's Develop menu does.
    pub inspectable: bool,
    /// What it says it is, where not the engine's own.
    pub user_agent: Option<String>,
    /// What it adds to the engine's own agent: Safari's version, so sites
    /// that refuse a web view in an app see the browser they know.
    pub application_name: Option<String>,
    /// A profile's store, by its UUID, where `store` is [`Store::Kept`]: its
    /// own cookies and storage. None is the app's.
    pub profile: Option<String>,
    /// What its sites may use beyond the engine's own questions: with some,
    /// its `Notification` and `getDisplayMedia` ask the app
    /// ([`Event::Permission`], [`Event::Notification`]); none leaves both the
    /// engine's.
    pub permissions: Option<Permissions>,
}

/// The page's start for what its sites may use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    /// Its profile's decided sites' notifications: "granted" or "denied".
    pub notifications: std::collections::BTreeMap<String, &'static str>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            store: Store::Memory,
            inspectable: true,
            user_agent: None,
            application_name: None,
            profile: None,
            permissions: None,
        }
    }
}

/// Light or dark for the page's `prefers-color-scheme`; none, the window's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

/// What Device Mode does to a page beyond its size, which is its place's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Emulation {
    /// The page drawn at this scale, to fit: 1 lays it out at its place's size.
    pub scale: f64,
    /// The device's pixel ratio the page reads; none, the screen's.
    pub pixel_ratio: Option<f64>,
    /// CSS print media.
    pub print_media: bool,
}

/// What this system's engine can do of Device Mode: each of its private
/// calls asked for first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CanEmulate {
    pub scale: bool,
    pub pixel_ratio: bool,
}

/// A place in the window, in points from its top left corner: GPUI's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What a page is at, read when asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub title: String,
    /// The address it shows, empty before the first.
    pub address: String,
    pub is_loading: bool,
    /// 0 to 1.
    pub progress: f64,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The keyboard is the page's: a press in it took it.
    pub has_keyboard: bool,
}

/// What a page says of itself, as it comes.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// It asked for a page of its own (a link with a target, `window.open`):
    /// the address, which is not loaded here.
    Opens(String),
    /// A load ended in an error: the address and the engine's words.
    Failed { address: String, error: String },
    /// A load started, or one ended.
    Changed,
    /// A navigation of the page's own (a link, a form, a script, a server's
    /// redirect) that its guard said no to, stopped before it was sent: the
    /// address and the request's method.
    Stopped { address: String, method: String },
    /// The page opened an alert, a confirm or a prompt and waits on its
    /// answer ([`WebView::answer_dialog`]); its script is paused till then.
    Dialog(Dialog),
    /// A console call, an uncaught error or an unhandled rejection.
    Console { level: String, message: String, uncaught: bool },
    /// What the engine said of one of the page's requests.
    Network(overterm_browser::network::Event),
    /// The page asks for the camera, the microphone or both, the location
    /// (WebKit of macOS 27 and later), to send notifications or to share the
    /// screen (with [`Config::permissions`]): answered with
    /// [`WebView::answer_permission`] by its number.
    Permission(Permission),
    /// With [`Config::permissions`], the page posts a notification: shown or
    /// not, answered with [`WebView::answer_permission`] by its number.
    /// Whatever its script says, the app decides.
    Notification { id: u64, notice: overterm_browser::permissions::PageNotice },
    /// One of its navigations is a file to keep: an attachment, what it can't
    /// show, `<a download>`.
    Download(Download),
}

/// What a page's download says of itself, by its number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Download {
    /// It began: where from. Its place is asked next.
    Began { id: u64, source: Option<String> },
    /// Where does it go? Answered with [`WebView::place_download`]: nothing is
    /// written till then. The server's name for it, and the response's address.
    Named { id: u64, suggested: String, address: Option<String> },
    /// It is all there, marked as from the internet.
    Finished { id: u64 },
    /// It failed — the engine's words — or, with none, was cancelled.
    Failed { id: u64, error: Option<String> },
}

/// A page's request to use a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub id: u64,
    pub kinds: Vec<overterm_browser::permissions::Kind>,
    /// `scheme://host[:port]`, as decisions are kept.
    pub site: String,
    pub host: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
}

/// A JavaScript dialog the page waits on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub kind: DialogKind,
    pub message: String,
    /// A prompt's text to begin with.
    pub default_text: Option<String>,
    /// The asking frame's host.
    pub host: String,
}

/// A cookie of the page's store.
#[derive(Clone, Debug, PartialEq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<String>,
    /// Seconds since 1970; none for a session cookie.
    pub expires: Option<f64>,
}

/// What a page's own main-frame navigations may go to while an agent's call
/// runs: asked of each before its request leaves. A load asked for with
/// [`WebView::load`] is the person's and never asked.
pub type Guard = Rc<dyn Fn(&str) -> bool>;

/// A script's answer: its value as JSON, or the page's error.
pub type Answer = Result<String, String>;

/// What an address is, for [`Own`].
pub type Serves = Arc<dyn Fn(&Asked) -> Option<Served> + Send + Sync>;

/// Pages of the app's own: read from the program and the folder it says, by a
/// scheme no other view knows, and nothing else. The view keeps nothing,
/// records nothing and has no dialogs.
pub struct Own {
    /// Such as `overterm-note`.
    pub scheme: &'static str,
    /// What an address of the scheme is, asked off the interface's thread and
    /// of several threads at a time. None is no such file.
    pub serves: Serves,
    /// The name its scripts post under: `webkit.messageHandlers.<name>`.
    pub hears: &'static str,
    /// What they post, as JSON: only the page's own, never a frame's in it.
    pub said: UnboundedSender<String>,
    /// Whether the page goes there. Asked of every navigation, the first too.
    pub goes: Rc<dyn Fn(&Going) -> bool>,
    /// The system enlarges it by a pinch. Not one that has its own way to.
    pub is_enlarged: bool,
}

/// A file a page of [`Own`] asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub address: String,
    /// The request's `Range`, as a player of sound or film asks.
    pub range: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Cow<'static, [u8]>,
}

/// Where a page of [`Own`] is about to go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Going {
    pub address: String,
    /// The page itself, not a frame in it.
    pub is_page: bool,
    /// Somebody pressed a link.
    pub is_link: bool,
}

/// Where a script runs: among the page's own scripts, or in a world of the
/// app's that the page can't see (an agent's snapshot and clicks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum World {
    Page,
    Agent,
    /// A screenshot's mask: where its secret places are read, seen by no
    /// page and no agent's script.
    Mask,
}

/// Content rule lists compiled once (Shields' EasyList and EasyPrivacy), laid
/// on the pages that want them. Clones are the same lists.
#[derive(Clone)]
pub struct Rules {
    #[cfg(target_os = "macos")]
    lists: mac::rules::Lists,
}

impl Rules {
    /// Each of `lists` — its name and the rules' JSON — compiled in a store at
    /// `folder` as `<prefix>.<name>`, or found there compiled: those that
    /// compiled. None where there is no engine, the store can't be made or
    /// nothing compiled. On the interface's thread.
    pub fn compile(
        folder: &Path,
        prefix: &str,
        lists: Vec<(String, String)>,
    ) -> oneshot::Receiver<Option<Rules>> {
        let (tell, answer) = oneshot::channel();
        #[cfg(target_os = "macos")]
        mac::rules::compile(folder, prefix, lists, tell);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (folder, prefix, lists, tell.send(None));
        }
        answer
    }

    /// How many lists compiled.
    pub fn len(&self) -> usize {
        #[cfg(target_os = "macos")]
        return self.lists.len();
        #[cfg(not(target_os = "macos"))]
        0
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Shields on a page: the lists, laid for each of its own main-frame
/// navigations that `applies` says yes to, and taken off for the rest.
#[derive(Clone)]
pub struct Shields {
    pub rules: Rules,
    pub applies: Guard,
}

/// One page in one window.
pub struct WebView {
    #[cfg(target_os = "macos")]
    inner: mac::Page,
}

impl WebView {
    /// Whether a page can be laid in a window on this system.
    pub const fn is_supported() -> bool {
        cfg!(target_os = "macos")
    }

    /// A page in `window`, not yet on screen. None where there is no engine,
    /// off the interface's thread, or the window has none of the system's.
    pub fn new(
        window: &impl HasWindowHandle,
        config: &Config,
        tell: UnboundedSender<Event>,
    ) -> Option<Self> {
        #[cfg(target_os = "macos")]
        return mac::Page::new(window, config, tell).map(|inner| Self { inner });
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (window, config, tell);
            None
        }
    }

    /// A view of the app's own pages in `window` ([`Own`]), not yet on screen.
    /// None where [`WebView::new`] says none.
    pub fn own(window: &impl HasWindowHandle, own: Own) -> Option<Self> {
        #[cfg(target_os = "macos")]
        return mac::Page::own(window, own).map(|inner| Self { inner });
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (window, own);
            None
        }
    }

    /// Goes to an address, which is taken as it is: the person's load (or
    /// one checked for them), which a guard never holds.
    pub fn load(&self, address: &str) {
        #[cfg(target_os = "macos")]
        self.inner.load(address, true);
        #[cfg(not(target_os = "macos"))]
        let _ = address;
    }

    /// Goes to an address as the page itself would — a popup's, a stopped
    /// navigation followed once allowed: held by a guard as the page's own are.
    pub fn load_as_page(&self, address: &str) {
        #[cfg(target_os = "macos")]
        self.inner.load(address, false);
        #[cfg(not(target_os = "macos"))]
        let _ = address;
    }

    /// Shields from now on, or none. Laid at once for where the page is.
    pub fn shields(&self, shields: Option<Shields>) {
        #[cfg(target_os = "macos")]
        self.inner.shields(shields);
        #[cfg(not(target_os = "macos"))]
        let _ = shields;
    }

    /// Whether Shields' lists are on the page now.
    pub fn shields_on(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.inner.shields_on();
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// Holds the page's own navigations to what `guard` allows, or lets go.
    pub fn guard(&self, guard: Option<Guard>) {
        #[cfg(target_os = "macos")]
        self.inner.guard(guard);
        #[cfg(not(target_os = "macos"))]
        let _ = guard;
    }

    /// A page of its own text, at `base`.
    pub fn load_html(&self, html: &str, base: Option<&str>) {
        #[cfg(target_os = "macos")]
        self.inner.load_html(html, base);
        #[cfg(not(target_os = "macos"))]
        let _ = (html, base);
    }

    pub fn reload(&self, from_origin: bool) {
        #[cfg(target_os = "macos")]
        self.inner.reload(from_origin);
        #[cfg(not(target_os = "macos"))]
        let _ = from_origin;
    }

    pub fn stop(&self) {
        #[cfg(target_os = "macos")]
        self.inner.stop();
    }

    pub fn back(&self) {
        #[cfg(target_os = "macos")]
        self.inner.back();
    }

    pub fn forward(&self) {
        #[cfg(target_os = "macos")]
        self.inner.forward();
    }

    /// Where it lies in its window, or hidden.
    pub fn place(&self, place: Option<Place>) {
        #[cfg(target_os = "macos")]
        self.inner.place(place);
        #[cfg(not(target_os = "macos"))]
        let _ = place;
    }

    /// Gives it the keyboard.
    pub fn focus(&self) {
        #[cfg(target_os = "macos")]
        self.inner.focus();
    }

    /// Gives the keyboard back to GPUI's view, where the page has it.
    pub fn give_keyboard_back(&self) {
        #[cfg(target_os = "macos")]
        self.inner.give_keyboard_back();
    }

    pub fn state(&self) -> State {
        #[cfg(target_os = "macos")]
        return self.inner.state();
        #[cfg(not(target_os = "macos"))]
        State::default()
    }

    /// Runs `expression` in the page's own world and answers its value as
    /// JSON (`null` for nothing). A promise is not waited for.
    pub fn evaluate(&self, expression: &str) -> oneshot::Receiver<Answer> {
        let (tell, answer) = oneshot::channel();
        let script = wrapped(expression);
        #[cfg(target_os = "macos")]
        self.inner.evaluate(&script, tell);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (script, tell.send(Err("No web view on this system.".into())));
        }
        answer
    }

    /// Runs `body` as the body of an async function in `world` and answers
    /// what it returns, which must be text; `await` works in it.
    pub fn call(&self, body: &str, world: World) -> oneshot::Receiver<Answer> {
        let (tell, answer) = oneshot::channel();
        #[cfg(target_os = "macos")]
        self.inner.call(body, world, tell);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (body, world, tell.send(Err("No web view on this system.".into())));
        }
        answer
    }

    /// The dialog it waits on first, if one is open.
    pub fn dialog(&self) -> Option<Dialog> {
        #[cfg(target_os = "macos")]
        return self.inner.dialog();
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// Answers the first open dialog as its OK (`accept`) or Cancel would; a
    /// prompt's OK with `text`, else its own. False when none is open.
    pub fn answer_dialog(&self, accept: bool, text: Option<&str>) -> bool {
        #[cfg(target_os = "macos")]
        return self.inner.answer_dialog(accept, text);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (accept, text);
            false
        }
    }

    /// Whether its requests are recorded ([`Event::Network`]): WebKit's
    /// resource-load delegate answered.
    pub fn records_network(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.inner.records_network();
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// Answers the request of that number: granted or denied.
    pub fn answer_permission(&self, id: u64, grant: bool) {
        #[cfg(target_os = "macos")]
        self.inner.answer_permission(id, grant);
        #[cfg(not(target_os = "macos"))]
        let _ = (id, grant);
    }

    /// Tells the page its notifications' decision changed, so its
    /// `Notification.permission` says it without a reload. With
    /// [`Config::permissions`] only.
    pub fn tell_notifications(&self, decision: overterm_browser::permissions::Decision) {
        let script = overterm_browser::permissions::state_script(decision);
        #[cfg(target_os = "macos")]
        {
            let (tell, _) = oneshot::channel();
            self.inner.evaluate(&script, tell);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = script;
    }

    /// Where a download goes ([`Download::Named`]): a file that isn't there yet,
    /// in a folder that is; none cancels it.
    pub fn place_download(&self, id: u64, to: Option<&Path>) {
        #[cfg(target_os = "macos")]
        self.inner.place_download(id, to);
        #[cfg(not(target_os = "macos"))]
        let _ = (id, to);
    }

    pub fn cancel_download(&self, id: u64) {
        #[cfg(target_os = "macos")]
        self.inner.cancel_download(id);
        #[cfg(not(target_os = "macos"))]
        let _ = id;
    }

    /// How far a download is, 0 to 1, while it runs.
    pub fn download_progress(&self, id: u64) -> Option<f64> {
        #[cfg(target_os = "macos")]
        return self.inner.download_progress(id);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = id;
            None
        }
    }

    /// Device Mode's scale, pixel ratio and media; none, the engine's own again.
    pub fn emulate(&self, emulation: Option<Emulation>) {
        #[cfg(target_os = "macos")]
        self.inner.emulate(emulation);
        #[cfg(not(target_os = "macos"))]
        let _ = emulation;
    }

    pub fn can_emulate(&self) -> CanEmulate {
        #[cfg(target_os = "macos")]
        return self.inner.can_emulate();
        #[cfg(not(target_os = "macos"))]
        CanEmulate::default()
    }

    /// The page's `prefers-color-scheme`, at once and without a load.
    pub fn set_appearance(&self, appearance: Option<Appearance>) {
        #[cfg(target_os = "macos")]
        self.inner.set_appearance(appearance);
        #[cfg(not(target_os = "macos"))]
        let _ = appearance;
    }

    /// What it says it is from now on (none: the engine's own); true when that
    /// changed, so the page is loaded again for its server to hear it.
    pub fn set_user_agent(&self, agent: Option<&str>) -> bool {
        #[cfg(target_os = "macos")]
        return self.inner.set_user_agent(agent);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = agent;
            false
        }
    }

    /// Every cookie of its store.
    pub fn cookies(&self) -> oneshot::Receiver<Vec<Cookie>> {
        let (tell, answer) = oneshot::channel();
        #[cfg(target_os = "macos")]
        self.inner.cookies(tell);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = tell.send(Vec::new());
        }
        answer
    }

    /// What it shows, as a PNG.
    pub fn snapshot(&self) -> oneshot::Receiver<Result<Vec<u8>, String>> {
        let (tell, answer) = oneshot::channel();
        #[cfg(target_os = "macos")]
        self.inner.snapshot(tell);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = tell.send(Err("No web view on this system.".into()));
        }
        answer
    }

    /// Prints what it shows, asked of the person in the system's own sheet; or, with a
    /// place, writes it there as a PDF in pages, and asks nothing. It goes on after this
    /// returns. The system may run the window's events meanwhile, so not from within GPUI's
    /// own work. False where there is no engine or no window.
    pub fn print(&self, name: &str, to: Option<&Path>) -> bool {
        #[cfg(target_os = "macos")]
        return self.inner.print(name, to);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (name, to);
            false
        }
    }
}

/// The installed Safari's version ("26.2"), read once; where there is none,
/// the browser crate's own.
pub fn safari_version() -> String {
    #[cfg(target_os = "macos")]
    return mac::safari_version();
    #[cfg(not(target_os = "macos"))]
    overterm_browser::device::FALLBACK_SAFARI_VERSION.to_owned()
}

/// The expression run so that its answer is always text: JSON of its value.
/// The expression is handed in as a string, so nothing of it is read as this
/// wrapper's own code.
pub fn wrapped(expression: &str) -> String {
    format!(
        "(function(){{const v=(0,eval)({});return JSON.stringify(v===undefined?null:v);}})()",
        quoted(expression)
    )
}

/// A JavaScript string literal of `text`.
pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for it in text.chars() {
        match it {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Ends a line in JavaScript though not in JSON, and closes a script tag.
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            '<' => out.push_str("\\u003c"),
            it if (it as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", it as u32)),
            it => out.push(it),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_handed_in_as_a_string() {
        assert_eq!(quoted("a\"b\\c\n</script>\u{2028}"), r#""a\"b\\c\n\u003c/script>\u2028""#);
        assert_eq!(quoted("\u{1}"), r#""\u0001""#);
        let script = wrapped("1+1");
        assert!(script.contains(r#"eval)("1+1")"#), "{script}");
    }
}
