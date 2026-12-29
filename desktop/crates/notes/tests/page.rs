//! The reading view's own page in the system's web view, in a window that is
//! never shown: a note of a vault made here, drawn, pressed and kept from
//! running what it holds.
#![allow(unsafe_code, reason = "a window of the test's own is handed over as the system's")]

#[cfg(target_os = "macos")]
#[path = "../src/render.rs"]
mod render;
#[cfg(target_os = "macos")]
#[path = "../src/serve.rs"]
mod serve;

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::Path;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use futures::channel::{mpsc, oneshot};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
    use overterm_notes::index::{Index, Update};
    use overterm_notes::vault::Vault;
    use overterm_webview::{Own, Place, WebView};
    use raw_window_handle::{
        AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
    };
    use serde_json::{Value, json};

    use crate::render::{Drawing, Look, SCHEME};
    use crate::serve;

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

    fn pump_until(what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(30), "waited too long for {what}");
            let until = NSDate::dateWithTimeIntervalSinceNow(0.02);
            NSRunLoop::currentRunLoop().runUntilDate(&until);
        }
    }

    /// A script's answer.
    fn ask(page: &WebView, script: &str) -> Value {
        let mut answer: oneshot::Receiver<_> = page.evaluate(script);
        let mut got = None;
        pump_until(script, || {
            got = answer.try_recv().expect("an answer").or(got.take());
            got.is_some()
        });
        let got = got.expect("an answer").unwrap_or_else(|why| panic!("{script}: {why}"));
        serde_json::from_str(&got).expect("JSON")
    }

    const NOTE: &str = r#"---
status: open
---
# One

Goes to [[Other#Two|the other]], [[Nobody]] and [out](https://example.invalid/).

- [ ] a task
- [x] done

![[Other]]
![[dot.png]]

<img src="x" onerror="window.ran = 1"><script>window.ran = 2</script>
<a href="javascript:window.ran = 3" id="bad">bad</a>
<iframe src="https://example.invalid/"></iframe>

![far](https://example.invalid/a.png)

```mermaid
graph TD; A-->B
```

$x^2$ #work

## Last
"#;

    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    fn script(vault: &Vault, path: &str, text: &str) -> String {
        let mut index = Index::default();
        let known = index.known();
        index.take(Update::all(vault, &known));
        let look = Look { is_dark: true, shown: [("bg", gpui::black())].into() };
        Drawing {
            path,
            text,
            index: &index,
            now: jiff::ZonedDateTime::now(),
            breaks: true,
            look: &look,
            reads: &|path| vault.read_if_here(path),
        }
        .script()
    }

    pub fn run() {
        use base64::Engine as _;
        let folder = tempfile::tempdir().expect("a folder");
        let top = folder.path().join("vault");
        std::fs::create_dir(&top).expect("a vault");
        let put = |name: &str, bytes: &[u8]| std::fs::write(top.join(name), bytes).expect("a file");
        put("One.md", NOTE.as_bytes());
        put("Other.md", b"# Two\n\nembedded words\n");
        let dot = base64::engine::general_purpose::STANDARD.decode(DOT).expect("a picture");
        put("dot.png", &dot);
        std::fs::write(folder.path().join("secret.txt"), "secret").expect("a file");

        let main = MainThreadMarker::new().expect("the first thread");
        let _app = NSApplication::sharedApplication(main);
        // SAFETY: a window of our own, on the main thread, closed at the end.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(640.0, 480.0)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        let host = Host(window.contentView().expect("a view"));
        let (said, mut heard) = mpsc::unbounded();
        let root = top.clone();
        let own = Own {
            scheme: SCHEME,
            serves: Arc::new(move |asked| serve::serve(asked, Some(&root))),
            hears: "note",
            said,
            goes: Rc::new(|going| serve::goes(serve::PAGE, going)),
        };
        let page = WebView::own(&host, own).expect("a page");
        page.place(Some(Place { x: 0.0, y: 0.0, width: 640.0, height: 480.0 }));
        page.load(serve::PAGE);
        let mut next = |what: &str, is_it: &dyn Fn(&Value) -> bool| {
            let mut got = None;
            pump_until(what, || {
                while let Ok(it) = heard.try_recv() {
                    let it: Value = serde_json::from_str(&it).expect("JSON");
                    if is_it(&it) {
                        got = Some(it);
                        break;
                    }
                }
                got.is_some()
            });
            got.expect(what)
        };
        next("the page", &|it| it.get("ready").is_some());
        let vault = Vault::new(top.clone());
        assert_eq!(ask(&page, &script(&vault, "One.md", NOTE)), Value::Null);
        assert_eq!(next("the note", &|it| it.get("rendered").is_some()), json!({"rendered": true}));
        next("a diagram", &|it| it["mermaid"] == 1);

        // The note, its property, and the note in it.
        let text = ask(&page, "document.body.innerText").to_string();
        for words in ["the other", "embedded words", "status", "a task"] {
            assert!(text.contains(words), "{words}: {text}");
        }
        assert_eq!(ask(&page, "document.querySelectorAll('.katex').length > 0"), json!(true));
        pump_until("the picture", || {
            ask(&page, "[...document.images].some(it => it.naturalWidth === 1)") == json!(true)
        });
        // Nothing of the note runs, and it brings no frame and no other's image.
        assert_eq!(ask(&page, "typeof window.ran"), json!("undefined"));
        assert_eq!(
            ask(&page, "document.querySelectorAll('#note script, #note iframe').length"),
            json!(0)
        );
        assert_eq!(
            ask(&page, "[...document.images].some(it => it.src.startsWith('http'))"),
            json!(false)
        );

        let press = |what: &str| {
            let script = format!(
                "(() => {{ const it = [...document.querySelectorAll({what})][0]; it.click(); return it.tagName; }})()"
            );
            ask(&page, &script)
        };
        press("'input[type=checkbox]'");
        assert_eq!(next("a task", &|_| true), json!({"toggleTask": 7}));
        press("'a[data-target=\"Other\"]'");
        let link = next("a link", &|_| true);
        assert_eq!((&link["open"], &link["anchor"]), (&json!("Other"), &json!("Two")));
        press("'a[href=\"https://example.invalid/\"]'");
        assert_eq!(next("a link out", &|_| true), json!({"external": "https://example.invalid/"}));
        press("'a[data-tag]'");
        assert_eq!(next("a tag", &|_| true)["tag"], json!("work"));
        assert_eq!(ask(&page, "location.href"), json!(serve::PAGE));

        // The image of another server is asked for, and shown once the
        // app hands it over.
        press("'button.remote-image'");
        let asked = next("an image", &|_| true);
        assert_eq!(asked, json!({"loadImage": "https://example.invalid/a.png"}));
        ask(
            &page,
            &format!(
                "OT.remoteImage('https://example.invalid/a.png', 'data:image/png;base64,{DOT}')"
            ),
        );
        pump_until("it", || {
            ask(&page, "[...document.images].some(it => it.src.startsWith('data:'))") == json!(true)
        });

        // The page's own search, which the bar asks: round, and back.
        let finds = |words: &str, back: bool| {
            let script = format!("find({words:?}, false, {back}, true)");
            let found = ask(&page, &script);
            (found, ask(&page, "getSelection().toString()"))
        };
        assert_eq!(finds("EMBEDDED", false), (json!(true), json!("embedded")));
        assert_eq!(finds("embedded", false), (json!(true), json!("embedded")));
        assert_eq!(finds("a task", true), (json!(true), json!("a task")));
        // One more letter of the same words finds the same place.
        let typed = r#"(() => { const at = getSelection(); at.collapseToStart(); return find("a tas", false, false, true) && at.anchorNode.data; })()"#;
        assert!(ask(&page, typed).as_str().is_some_and(|it| it.contains("a task")));
        assert_eq!(finds("not in the note", false).0, json!(false));

        // Nothing but the app's files and the vault's, and no other computer.
        let gets = |address: &str| {
            let script = format!(
                "window.got = null; fetch({address:?}).then(async it => window.got = await it.text(), () => window.got = 'refused'); 0"
            );
            ask(&page, &script);
            let mut got = Value::Null;
            pump_until(address, || {
                got = ask(&page, "window.got");
                !got.is_null()
            });
            got
        };
        for other in [
            "overterm-note://vault/%2e%2e/secret.txt",
            "overterm-note://vault/none.md",
            "https://example.invalid/",
        ] {
            assert_eq!(gets(other), json!("refused"), "{other}");
        }
        let _ = ask(&page, "location.href = 'https://example.invalid/'; 0");
        let _ = ask(&page, "OT.scrollToAnchor('Last'); 0");
        assert_eq!(ask(&page, "location.href"), json!(serve::PAGE));
        assert!(Path::new(&top).exists());

        // On paper: a PDF of what it shows, in pages, with nobody asked.
        let paper = folder.path().join("One.pdf");
        assert!(page.print("One", Some(&paper)));
        let whole =
            || std::fs::read(&paper).is_ok_and(|it| it.trim_ascii_end().ends_with(b"%%EOF"));
        pump_until("the paper", whole);
        let printed = std::fs::read(&paper).expect("a PDF");
        assert!(printed.starts_with(b"%PDF") && printed.len() > 4000, "{} bytes", printed.len());
        drop(page);

        // A base's own page: its rows, its views, and a row pressed.
        const LIST: &str = "views:\n  - type: table\n    name: All\n    order: [file.name, status]\n  - type: cards\n    name: Cards\n    order: [file.name]\n";
        put("All.base", LIST.as_bytes());
        let (said, mut heard) = mpsc::unbounded();
        let root = top.clone();
        let own = Own {
            scheme: SCHEME,
            serves: Arc::new(move |asked| serve::serve(asked, Some(&root))),
            hears: "note",
            said,
            goes: Rc::new(|going| serve::goes(serve::BASE, going)),
        };
        let page = WebView::own(&host, own).expect("a page");
        page.place(Some(Place { x: 0.0, y: 0.0, width: 640.0, height: 480.0 }));
        page.load(serve::BASE);
        let mut next = |what: &str| {
            let mut got = None;
            pump_until(what, || {
                got = heard.try_recv().ok();
                got.is_some()
            });
            serde_json::from_str::<Value>(&got.expect(what)).expect("JSON")
        };
        assert!(next("the base's page").get("ready").is_some());
        ask(&page, &script(&vault, "All.base", LIST));
        // Every file of the vault, as Obsidian has it: also the picture and itself.
        assert_eq!(next("the base"), json!({ "rendered": true, "baseRows": 4 }));
        let text = ask(&page, "document.body.innerText").to_string();
        assert!(text.contains("4 results") && text.contains("open"), "{text}");
        ask(&page, "document.querySelectorAll('.base-tab')[1].click(); 0");
        assert_eq!(next("a view"), json!({ "rendered": true, "baseView": "Cards" }));
        assert_eq!(ask(&page, "document.querySelectorAll('.base-card').length"), json!(4));
        let row = "[...document.querySelectorAll('.base-row')].find(it => it.innerText.includes('Other')).click(); 0";
        ask(&page, row);
        assert_eq!(next("a row"), json!({ "openFile": "Other.md", "newTab": false }));
        drop(page);
        window.close();
        println!("page: ok");
    }
}
