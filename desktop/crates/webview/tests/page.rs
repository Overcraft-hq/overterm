//! A page loaded from a server of the test's own, in a window that is never
//! shown, its data in memory: what it says, a script's answer, its picture.
#![allow(unsafe_code, reason = "a window of the test's own is handed over as the system's")]

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use futures::channel::mpsc;
    use futures::channel::oneshot;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
    use overterm_webview::{Config, Dialog, DialogKind, Event, Place, Store, WebView, World};
    use raw_window_handle::{
        AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
    };

    struct Host(Retained<NSView>);

    impl HasWindowHandle for Host {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let view = NonNull::from(&*self.0).cast();
            // SAFETY: the view lives as long as `self`.
            Ok(unsafe {
                WindowHandle::borrow_raw(RawWindowHandle::AppKit(AppKitWindowHandle::new(view)))
            })
        }
    }

    const PAGE: &str = "<!doctype html><title>Hello from the test</title>\
        <body><a id=out target=_blank href=/other>other</a><p id=p>forty-two</p></body>";

    /// What `/report` answers, as a file to keep.
    const FILE: &str = "the report's forty-two bytes, nothing more.";

    /// Answers every request with the page, `/report` with a file, until the
    /// test ends.
    fn serve() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}/", listener.local_addr().expect("its address"));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                // Each on its own: WebKit opens connections that it may send nothing by, and
                // one of those would hold up all that come after it.
                std::thread::spawn(move || {
                    let mut asked = [0; 4096];
                    let _ = stream.read(&mut asked);
                    let answer = if asked.starts_with(b"GET /report") {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=\"../report.txt\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{FILE}",
                            FILE.len()
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                            PAGE.len()
                        )
                    };
                    let _ = stream.write_all(answer.as_bytes());
                });
            }
        });
        address
    }

    fn pump_until(what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(20), "waited too long for {what}");
            let until = NSDate::dateWithTimeIntervalSinceNow(0.02);
            NSRunLoop::currentRunLoop().runUntilDate(&until);
        }
    }

    fn wait<T>(what: &str, mut answer: oneshot::Receiver<T>) -> T {
        let mut got = None;
        pump_until(what, || {
            got = answer.try_recv().expect("an answer").or(got.take());
            got.is_some()
        });
        got.expect("an answer")
    }

    /// What the page did since last asked.
    fn heard(told: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Event> {
        let mut all = Vec::new();
        while let Ok(event) = told.try_recv() {
            all.push(event);
        }
        all
    }

    fn stopped(told: &mut mpsc::UnboundedReceiver<Event>, what: &str) -> (String, String) {
        let mut got = None;
        pump_until(what, || {
            for event in heard(told) {
                assert!(!matches!(event, Event::Failed { .. }), "a stopped load isn't a failure");
                if let Event::Stopped { address, method } = event {
                    got = Some((address, method));
                }
            }
            got.is_some()
        });
        got.expect("stopped")
    }

    /// The app's own pages: served by their scheme alone, heard, and never
    /// anywhere else.
    fn own_pages(host: &Host) {
        const OWN: &str = "<!doctype html><title>mine</title><p id=p>a</p>\
            <a id=out href='https://example.invalid/'>out</a><script>\
            const say = it => webkit.messageHandlers.mine.postMessage(it);\
            fetch('own-test://app/none').then(() => say({none: 'there'}), () => say({none: 'gone'}));\
            fetch('own-test://app/part', {headers: {Range: 'bytes=1-2'}}).then(async it =>\
                say({part: await it.text(), status: it.status, on: [1, true, null]}));</script>";
        let (said, mut heard) = mpsc::unbounded();
        let went = Rc::new(std::cell::RefCell::new(Vec::new()));
        let going = went.clone();
        let own = overterm_webview::Own {
            scheme: "own-test",
            serves: std::sync::Arc::new(|asked: &overterm_webview::Asked| {
                let (status, kind, body) = match &*asked.address {
                    "own-test://app/page" => (200, "text/html", OWN),
                    "own-test://app/part" => {
                        assert_eq!(asked.range.as_deref(), Some("bytes=1-2"));
                        (206, "text/plain", "bc")
                    }
                    _ => return None,
                };
                let headers = vec![("Content-Type", kind.to_owned())];
                Some(overterm_webview::Served { status, headers, body: body.as_bytes().into() })
            }),
            hears: "mine",
            said,
            goes: Rc::new(move |it: &overterm_webview::Going| {
                going.borrow_mut().push(it.clone());
                it.address == "own-test://app/page"
            }),
            is_enlarged: true,
        };
        let page = WebView::own(host, own).expect("a view of the app's own");
        page.load("own-test://app/page");
        let mut all = Vec::new();
        pump_until("what it says", || {
            while let Ok(it) = heard.try_recv() {
                all.push(serde_json::from_str::<serde_json::Value>(&it).expect("JSON"));
            }
            all.len() == 2
        });
        all.sort_by_key(|it| it.get("part").is_some());
        assert_eq!(all[0], serde_json::json!({"none": "gone"}));
        let part = serde_json::json!({"part": "bc", "status": 206, "on": [1, true, null]});
        assert_eq!(all[1], part);
        assert!(!page.records_network());
        let _ = wait("a press", page.evaluate("document.getElementById('out').click()"));
        pump_until("a link", || went.borrow().len() == 2);
        assert_eq!(went.borrow()[1].address, "https://example.invalid/");
        assert!(went.borrow()[1].is_page && !went.borrow()[0].is_link);
        let text = wait("the page", page.evaluate("document.title"));
        assert_eq!(text, Ok("\"mine\"".to_owned()));
        // Files still asked for when it goes are nobody's.
        drop(page.evaluate("for (let i = 0; i < 50; i++) fetch('own-test://app/none?' + i)"));
        drop(page);
        for _ in 0..10 {
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.02));
        }
    }

    /// To its end: a load begun while the page's own is under way may lose to it.
    fn arrives(page: &WebView, what: &str, address: &str) {
        pump_until(what, || page.state().address == address && !page.state().is_loading);
    }

    /// While a guard is on, the page's own navigations to another host are
    /// stopped before they leave; the person's load and its own host go.
    fn guarded(page: &WebView, told: &mut mpsc::UnboundedReceiver<Event>, address: &str) {
        let port = address.trim_end_matches('/').rsplit(':').next().expect("a port").to_owned();
        let other = format!("http://localhost:{port}/");
        let mine = address.to_owned();
        page.guard(Some(Rc::new(move |it: &str| it.starts_with(&mine))));
        heard(told);

        let _ = wait("a script", page.evaluate(&format!("location.href = '{other}elsewhere'")));
        let (to, method) = stopped(told, "a link to another host stopped");
        assert_eq!((to.as_str(), method.as_str()), (format!("{other}elsewhere").as_str(), "GET"));
        pump_until("the page still where it was", || !page.state().is_loading);
        assert_eq!(page.state().address, address, "never where it was stopped");

        let form = format!(
            "const f = document.createElement('form'); f.method = 'post'; f.action = '{other}form'; document.body.appendChild(f); f.submit()"
        );
        let _ = wait("a form", page.evaluate(&form));
        let (to, method) = stopped(told, "a form's post stopped");
        assert_eq!((to.as_str(), method.as_str()), (format!("{other}form").as_str(), "POST"));

        // Its own host goes.
        let _ = wait("a script", page.evaluate("location.href = '/own'"));
        arrives(page, "its own host", &format!("{address}own"));

        // The person's load is never held, though it is another host.
        page.load(&other);
        pump_until("the person's load", || {
            let state = page.state();
            state.address == other && !state.is_loading
        });
        assert!(heard(told).iter().all(|it| !matches!(it, Event::Stopped { .. })));

        // Let go: the page goes where it likes.
        page.guard(None);
        page.load(address);
        pump_until("back", || page.state().address == address && !page.state().is_loading);
        let _ = wait("a script", page.evaluate(&format!("location.href = '{other}free'")));
        arrives(page, "unguarded", &format!("{other}free"));
        page.load(address);
        pump_until("back again", || page.state().address == address && !page.state().is_loading);
        heard(told);
    }

    fn dialog_opened(
        page: &WebView,
        told: &mut mpsc::UnboundedReceiver<Event>,
        script: &str,
    ) -> Dialog {
        let _ = wait("a script", page.evaluate(&format!("setTimeout(() => {{ {script} }}, 0)")));
        let mut got = None;
        pump_until("a dialog", || {
            for event in heard(told) {
                if let Event::Dialog(it) = event {
                    got = Some(it);
                }
            }
            got.is_some()
        });
        assert_eq!(page.dialog(), got);
        got.expect("a dialog")
    }

    /// A page's alert, confirm and prompt wait on their answer; its store's
    /// cookies, values and all.
    fn dialogs_and_cookies(page: &WebView, told: &mut mpsc::UnboundedReceiver<Event>) {
        heard(told);
        let confirm = dialog_opened(page, told, "window.said = confirm('Sure?')");
        assert_eq!((confirm.kind, confirm.message.as_str()), (DialogKind::Confirm, "Sure?"));
        assert_eq!(confirm.host, "127.0.0.1");
        assert!(page.answer_dialog(true, None));
        assert_eq!(wait("the answer", page.evaluate("window.said")), Ok("true".into()));
        assert!(!page.answer_dialog(true, None), "none open");

        let prompt = dialog_opened(page, told, "window.said = prompt('Name?', 'Ada')");
        assert_eq!(prompt.default_text.as_deref(), Some("Ada"));
        page.answer_dialog(true, Some("Grace"));
        assert_eq!(wait("the answer", page.evaluate("window.said")), Ok("\"Grace\"".into()));
        dialog_opened(page, told, "window.said = prompt('Name?', 'Ada')");
        page.answer_dialog(true, None);
        assert_eq!(wait("the default", page.evaluate("window.said")), Ok("\"Ada\"".into()));
        dialog_opened(page, told, "window.said = prompt('Name?', 'Ada')");
        page.answer_dialog(false, Some("ignored"));
        assert_eq!(wait("cancelled", page.evaluate("window.said")), Ok("null".into()));
        let alert = dialog_opened(page, told, "alert('Saved'); window.said = 'after'");
        assert_eq!(alert.kind, DialogKind::Alert);
        page.answer_dialog(false, None);
        assert_eq!(wait("after", page.evaluate("window.said")), Ok("\"after\"".into()));

        let _ = wait("a cookie", page.evaluate("document.cookie = 'theme=dark; path=/'"));
        let cookies = wait("the cookies", page.cookies());
        let theme = cookies.iter().find(|it| it.name == "theme").expect("the cookie");
        assert_eq!((theme.value.as_str(), theme.path.as_str()), ("dark", "/"));
        assert!(!theme.http_only && theme.expires.is_none());
    }

    /// The page's console lines, and its requests as WebKit reports them.
    fn console_and_network(page: &WebView, told: &mut mpsc::UnboundedReceiver<Event>) {
        heard(told);
        let script = "console.log('hi', {a: 1}); console.error(new Error('boom')); fetch('/api?x=1', {method: 'POST', body: 'a=1', headers: {'X-Test': 'yes'}})";
        let _ = wait("a script", page.evaluate(script));
        let mut lines = Vec::new();
        let mut sent = None;
        let mut done = false;
        pump_until("the console and the request", || {
            for event in heard(told) {
                match event {
                    Event::Console { level, message, uncaught } => {
                        lines.push((level, message, uncaught))
                    }
                    Event::Network(overterm_browser::network::Event::Sent {
                        url,
                        method,
                        headers,
                        body,
                        ..
                    }) if url.contains("/api") => {
                        sent = Some((method, headers, body));
                    }
                    Event::Network(overterm_browser::network::Event::Completed { .. }) => {
                        done = true
                    }
                    _ => {}
                }
            }
            lines.len() >= 2 && (!page.records_network() || (sent.is_some() && done))
        });
        assert_eq!(lines[0], ("log".to_owned(), "hi {\"a\":1}".to_owned(), false));
        assert_eq!(lines[1].0, "error");
        assert!(lines[1].1.contains("boom"), "{:?}", lines[1]);
        if page.records_network() {
            let (method, headers, body) = sent.expect("the request");
            assert_eq!(method, "POST");
            assert!(
                headers.iter().any(|it| it.name == "X-Test" && it.value == "yes"),
                "{headers:?}"
            );
            assert_eq!(body.as_deref(), Some(&b"a=1"[..]));
        } else {
            println!("page: WebKit's resource-load delegate isn't here; no network log");
        }
    }

    /// A screenshot's mask finds the page's secret places, in its own world.
    fn mask_scripts(page: &WebView, address: &str) {
        use overterm_browser::screenshot::{PLACE_SCRIPT, RECTS_SCRIPT, SCAN_SCRIPT};
        let html = "<!doctype html><body style='margin:0'><input type=password value=hunter2 style='width:100px'>\
            <p id=t>key ghp_abcdefghijklmnopqrstuvwxyz0123456789</p><button data-overterm-ref=e1>Save</button></body>";
        page.load_html(html, Some(address));
        pump_until("the page", || {
            let state = page.state();
            !state.is_loading && state.address == address
        });
        let scan = wait("the scan", page.call(SCAN_SCRIPT, World::Mask)).expect("a scan");
        let scan: serde_json::Value = serde_json::from_str(&scan).expect("JSON");
        assert_eq!(scan["fields"][0]["type"], "password");
        assert!(scan["fields"][0]["value"].is_null(), "a password's value is never read");
        let text = scan["texts"]
            .as_array()
            .expect("texts")
            .iter()
            .find(|it| it["t"].as_str().is_some_and(|it| it.contains("ghp_")));
        let k = text.expect("the token's text")["k"].as_u64().expect("its index");
        let rects = wait(
            "the rects",
            page.call(&format!("const ranges = [[{k}, 4, 44]];\n{RECTS_SCRIPT}"), World::Mask),
        )
        .expect("rects");
        let rects: serde_json::Value = serde_json::from_str(&rects).expect("JSON");
        assert!(rects[0][0][2].as_f64().is_some_and(|it| it > 10.0), "{rects}");
        // The page's own scripts never see what it keeps.
        assert_eq!(
            wait("the page's world", page.evaluate("typeof window.__overtermMask")),
            Ok("\"undefined\"".into())
        );
        let place = wait("the place", page.call(PLACE_SCRIPT, World::Mask)).expect("a place");
        assert!(place.starts_with('['), "{place}");

        // An agent's target: read, and ringed over the page without touching it.
        let mut arguments = serde_json::Map::new();
        arguments.insert("ref".into(), "e1".into());
        arguments.insert("ring".into(), true.into());
        arguments.insert("duration".into(), 1200.into());
        let script =
            overterm_browser::agent::script(overterm_browser::actions::MARK_TARGET, &arguments);
        let said = wait("the target", page.call(&script, World::Agent)).expect("the target");
        assert_eq!(said, r#"{"name":"Save","secret":false,"ringed":true}"#);
        let ring = wait(
            "the ring",
            page.evaluate("!!document.querySelector('[data-overterm-agent-ring]')"),
        );
        assert_eq!(ring, Ok("true".into()));
    }

    /// A page asking for the microphone is told by the app's answer — denied
    /// here, so the test never reaches a device.
    fn devices(page: &WebView, told: &mut mpsc::UnboundedReceiver<Event>, address: &str) {
        page.load(address);
        pump_until("the page", || page.state().address == address && !page.state().is_loading);
        let has = wait(
            "devices",
            page.evaluate("!!(navigator.mediaDevices && navigator.mediaDevices.getUserMedia)"),
        );
        if has != Ok("true".into()) {
            println!("page: no media devices in this web view; not asked");
            return;
        }
        heard(told);
        let ask = "window.said = 'waiting'; navigator.mediaDevices.getUserMedia({audio: true}).then(() => { window.said = 'granted' }, e => { window.said = e.name })";
        let _ = wait("a request", page.evaluate(ask));
        let mut asked = None;
        let start = Instant::now();
        while asked.is_none() && start.elapsed() < Duration::from_secs(5) {
            let until = NSDate::dateWithTimeIntervalSinceNow(0.02);
            NSRunLoop::currentRunLoop().runUntilDate(&until);
            for event in heard(told) {
                if let Event::Permission(it) = event {
                    asked = Some(it);
                }
            }
        }
        let Some(asked) = asked else {
            println!("page: WebKit asked nothing for the microphone here");
            return;
        };
        assert_eq!(asked.kinds, [overterm_browser::permissions::Kind::Microphone]);
        assert_eq!(asked.site, address.trim_end_matches('/'));
        page.answer_permission(asked.id, false);
        pump_until("the page told", || {
            let said = wait("its answer", page.evaluate("window.said"));
            said.is_ok_and(|it| it != "\"waiting\"")
        });
        assert_eq!(wait("denied", page.evaluate("window.said")), Ok("\"NotAllowedError\"".into()));
    }

    /// What its site may use, asked of the app: the page's `Notification`
    /// asks and posts through it, its `getDisplayMedia` (where WebKit has one)
    /// asks first — denied here, so nothing is shared. The location is never
    /// asked here: a test never reaches it.
    fn permissions(host: &Host, address: &str) {
        use overterm_browser::permissions::{Decision, Kind};
        let (tell, mut told) = mpsc::unbounded();
        let permissions = overterm_webview::Permissions::default();
        let config =
            Config { store: Store::Memory, permissions: Some(permissions), ..Config::default() };
        let page = WebView::new(host, &config, tell).expect("a page");
        page.load(address);
        pump_until("the page", || page.state().address == address && !page.state().is_loading);
        let now = || wait("its permission", page.evaluate("Notification.permission"));
        assert_eq!(now(), Ok("\"default\"".into()));
        let asked = page.call("return await Notification.requestPermission();", World::Page);
        let mut request = None;
        pump_until("the question", || {
            for event in heard(&mut told) {
                if let Event::Permission(it) = event {
                    request = Some(it);
                }
            }
            request.is_some()
        });
        let request = request.expect("asked");
        assert_eq!(request.kinds, [Kind::Notifications]);
        assert_eq!(request.site, address.trim_end_matches('/'));
        page.answer_permission(request.id, true);
        assert_eq!(wait("granted", asked), Ok("granted".into()));
        let shown = page.call(
            "return await new Promise(r => { const n = new Notification('Build finished', {body: 'all green'}); n.onshow = () => r('shown'); n.onerror = () => r('refused'); });",
            World::Page,
        );
        let mut posted = None;
        pump_until("the notification", || {
            for event in heard(&mut told) {
                if let Event::Notification { id, notice } = event {
                    posted = Some((id, notice));
                }
            }
            posted.is_some()
        });
        let (id, notice) = posted.expect("posted");
        assert_eq!((notice.title.as_str(), notice.body.as_str()), ("Build finished", "all green"));
        page.answer_permission(id, false);
        assert_eq!(wait("refused by the app", shown), Ok("refused".into()));
        page.tell_notifications(Decision::Block);
        pump_until("told", || now() == Ok("\"denied\"".into()));

        let has = wait(
            "screen sharing",
            page.evaluate("!!(navigator.mediaDevices && navigator.mediaDevices.getDisplayMedia)"),
        );
        if has != Ok("true".into()) {
            println!("page: no screen sharing in this web view; not asked");
            return;
        }
        let shared = page.call(
            "try { await navigator.mediaDevices.getDisplayMedia({video: true}); return 'shared'; } catch (e) { return e.name; }",
            World::Page,
        );
        let mut request = None;
        pump_until("the screen's question", || {
            for event in heard(&mut told) {
                if let Event::Permission(it) = event {
                    request = Some(it);
                }
            }
            request.is_some()
        });
        let request = request.expect("asked");
        assert_eq!(request.kinds, [Kind::Screen]);
        page.answer_permission(request.id, false);
        assert_eq!(wait("not shared", shared), Ok("NotAllowedError".into()));
    }

    fn download_events(
        told: &mut mpsc::UnboundedReceiver<Event>,
        what: &str,
        until: impl Fn(&overterm_webview::Download) -> bool,
    ) -> Vec<overterm_webview::Download> {
        let mut all = Vec::new();
        pump_until(what, || {
            for event in heard(told) {
                if let Event::Download(it) = event {
                    all.push(it);
                }
            }
            all.last().is_some_and(&until)
        });
        all
    }

    /// An attachment: told, its place asked and written there; refused a
    /// place, it is cancelled and nothing is written.
    fn downloads(page: &WebView, told: &mut mpsc::UnboundedReceiver<Event>, address: &str) {
        use overterm_webview::Download;
        let folder = tempfile::tempdir().expect("a folder");
        page.load(address);
        arrives(page, "the page", address);
        heard(told);
        page.load(&format!("{address}report"));
        let asked =
            download_events(told, "its place asked", |it| matches!(it, Download::Named { .. }));
        let Download::Began { id, source } = &asked[0] else { panic!("{asked:?}") };
        assert_eq!(source.as_deref(), Some(format!("{address}report").as_str()));
        let Download::Named { suggested, .. } = &asked[1] else { panic!("{asked:?}") };
        assert!(suggested.ends_with("report.txt"), "{suggested}");
        let to = folder.path().join("report.txt");
        page.place_download(*id, Some(&to));
        let ended = download_events(told, "its end", |it| {
            matches!(it, Download::Finished { .. } | Download::Failed { .. })
        });
        assert_eq!(ended.last(), Some(&Download::Finished { id: *id }));
        assert_eq!(std::fs::read_to_string(&to).expect("written"), FILE);
        assert_eq!(page.download_progress(*id), None, "over");
        // WebKit takes the download's own address back a moment after it.
        arrives(page, "the page stays", address);

        page.load(&format!("{address}report?again"));
        let asked = download_events(told, "asked again", |it| matches!(it, Download::Named { .. }));
        let Download::Named { id, .. } = asked.last().expect("asked") else { unreachable!() };
        page.place_download(*id, None);
        let ended = download_events(told, "cancelled", |it| matches!(it, Download::Failed { .. }));
        assert_eq!(ended.last(), Some(&Download::Failed { id: *id, error: None }));
        assert_eq!(std::fs::read_dir(folder.path()).expect("the folder").count(), 1);
    }

    /// Device Mode beyond the size: the ratio the page reads, print media, the
    /// colour scheme and what it says it is.
    fn device(page: &WebView, address: &str) {
        use overterm_webview::{Appearance, Emulation};
        page.load(address);
        arrives(page, "the page", address);
        let read = |script: &str| wait(script, page.evaluate(script)).expect("an answer");
        let emulation = Emulation { scale: 1.0, pixel_ratio: Some(3.0), print_media: true };
        page.emulate(Some(emulation));
        if page.can_emulate().pixel_ratio {
            assert_eq!(read("window.devicePixelRatio"), "3");
        }
        assert_eq!(read("matchMedia('print').matches"), "true");
        page.emulate(None);
        assert_eq!(read("matchMedia('print').matches"), "false");
        page.set_appearance(Some(Appearance::Dark));
        pump_until("dark", || read("matchMedia('(prefers-color-scheme: dark)').matches") == "true");
        page.set_appearance(Some(Appearance::Light));
        pump_until("light", || {
            read("matchMedia('(prefers-color-scheme: dark)').matches") == "false"
        });
        page.set_appearance(None);
        assert!(page.set_user_agent(Some("Device/1.0")));
        assert!(!page.set_user_agent(Some("Device/1.0")), "unchanged");
        assert_eq!(read("navigator.userAgent"), "\"Device/1.0\"");
        assert!(page.set_user_agent(None));
        assert!(!overterm_webview::safari_version().is_empty());
    }

    /// Shields: a list compiled in a folder of the test's own, laid on the
    /// page where its rule says, its blocked request refused; off, it goes.
    fn shields(page: &WebView, address: &str) {
        use overterm_webview::{Rules, Shields};
        let folder = tempfile::tempdir().expect("a folder");
        let json = r#"[{"trigger":{"url-filter":"tracker"},"action":{"type":"block"}}]"#;
        let lists = vec![("test".to_owned(), json.to_owned())];
        let rules = wait("compiled", Rules::compile(folder.path(), "overterm.test", lists))
            .expect("compiled");
        assert_eq!(rules.len(), 1);
        // Found compiled the second time.
        let again = vec![("test".to_owned(), "not json".to_owned())];
        assert!(wait("looked up", Rules::compile(folder.path(), "overterm.test", again)).is_some());
        let fetch = "(async () => { try { await fetch('/tracker.js'); window.went = 'yes' } catch (e) { window.went = 'no' } })()";
        let went = |page: &WebView| {
            let _ = wait("a fetch", page.evaluate("window.went = 'waiting'"));
            let _ = wait("a fetch", page.evaluate(fetch));
            let mut said = String::new();
            pump_until("the fetch", || {
                said = wait("its end", page.evaluate("window.went")).unwrap_or_default();
                said != "\"waiting\""
            });
            said
        };
        let mine = address.to_owned();
        page.shields(Some(Shields {
            rules,
            applies: Rc::new(move |it: &str| it.starts_with(&mine)),
        }));
        page.load(address);
        arrives(page, "the page", address);
        assert!(page.shields_on());
        assert_eq!(went(page), "\"no\"");
        page.shields(None);
        assert!(!page.shields_on());
        assert_eq!(went(page), "\"yes\"");
    }

    pub fn run() {
        let main = MainThreadMarker::new().expect("the first thread");
        let _app = NSApplication::sharedApplication(main);
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
        // SAFETY: a window of the test's own, never shown, released by its owner.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                frame,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the test holds the window.
        unsafe { window.setReleasedWhenClosed(false) };
        let host = Host(window.contentView().expect("its view"));

        let (tell, mut told) = mpsc::unbounded();
        let config = Config { store: Store::Memory, ..Config::default() };
        let page = WebView::new(&host, &config, tell).expect("a page");
        page.place(Some(Place { x: 10.0, y: 20.0, width: 400.0, height: 300.0 }));
        let view = host.0.subviews().lastObject().expect("the page's view");
        // The window's view isn't flipped: 20 from the top is 280 from the bottom.
        assert_eq!(view.frame().origin.y, 280.0);
        assert!(!view.isHidden());

        let address = serve();
        page.load(&address);
        pump_until("the title", || page.state().title == "Hello from the test");
        let state = page.state();
        assert_eq!(state.address, address);
        assert!(!state.can_go_back);

        let text = wait("a script", page.evaluate("document.getElementById('p').textContent"));
        assert_eq!(text, Ok("\"forty-two\"".to_owned()));
        let nothing = wait("nothing", page.evaluate("undefined"));
        assert_eq!(nothing, Ok("null".to_owned()));
        let thrown =
            wait("an error", page.evaluate("(() => { throw new Error('no such thing') })()"));
        assert!(thrown.as_ref().is_err_and(|it| it.contains("no such thing")), "{thrown:?}");

        // An agent's world sees the page, not the page's own scripts.
        let set =
            wait("the page's world", page.call("window.mine = 5; return 'set';", World::Page));
        assert_eq!(set, Ok("set".to_owned()));
        let theirs =
            wait("the agent's world", page.call("return String(window.mine);", World::Agent));
        assert_eq!(theirs, Ok("undefined".to_owned()));
        let title = wait("the page from it", page.call("return document.title;", World::Agent));
        assert_eq!(title, Ok("Hello from the test".to_owned()));
        let later = wait(
            "an await",
            page.call("await new Promise(r => setTimeout(r, 10)); return 'later';", World::Agent),
        );
        assert_eq!(later, Ok("later".to_owned()));

        // A link that wants a page of its own is told, not followed.
        let _ = wait("a click", page.evaluate("document.getElementById('out').click()"));
        let mut opened = None;
        pump_until("a new page asked for", || {
            while let Ok(event) = told.try_recv() {
                if let Event::Opens(it) = event {
                    opened = Some(it);
                }
            }
            opened.is_some()
        });
        assert_eq!(opened, Some(format!("{address}other")));
        assert_eq!(page.state().address, address);

        let png = wait("a picture", page.snapshot()).expect("a picture");
        assert!(png.starts_with(b"\x89PNG"), "not a PNG");

        guarded(&page, &mut told, &address);
        dialogs_and_cookies(&page, &mut told);
        console_and_network(&page, &mut told);
        mask_scripts(&page, &address);
        devices(&page, &mut told, &address);
        downloads(&page, &mut told, &address);
        device(&page, &address);
        shields(&page, &address);
        permissions(&host, &address);

        // A port of the test's own, closed again: refused at once. Port 1 may
        // be filtered on a CI runner, where the load waits out its timeout.
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let closed = listener.local_addr().expect("its address").port();
        drop(listener);
        page.load(&format!("http://127.0.0.1:{closed}/"));
        let mut failed = false;
        pump_until("a failed load", || {
            while let Ok(event) = told.try_recv() {
                failed |= matches!(event, Event::Failed { .. });
            }
            failed
        });

        own_pages(&host);

        page.place(None);
        assert!(view.isHidden());
        drop(page);
        assert_eq!(host.0.subviews().count(), 0);
        window.close();
        println!("page: ok");
    }
}
