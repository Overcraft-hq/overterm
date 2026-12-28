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
    use std::time::{Duration, Instant};

    use futures::channel::mpsc;
    use futures::channel::oneshot;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
    use overterm_webview::{Config, Event, Place, Store, WebView, World};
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

    /// Answers every request with the page, until the test ends.
    fn serve() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}/", listener.local_addr().expect("its address"));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut asked = [0; 4096];
                let _ = stream.read(&mut asked);
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                    PAGE.len()
                );
                let _ = stream.write_all(answer.as_bytes());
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

        page.load("http://127.0.0.1:1/");
        let mut failed = false;
        pump_until("a failed load", || {
            while let Ok(event) = told.try_recv() {
                failed |= matches!(event, Event::Failed { .. });
            }
            failed
        });

        page.place(None);
        assert!(view.isHidden());
        drop(page);
        assert_eq!(host.0.subviews().count(), 0);
        window.close();
        println!("page: ok");
    }
}
