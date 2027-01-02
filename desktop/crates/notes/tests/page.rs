//! The reading view's own page in the system's web view, in a window that is
//! never shown: a note of a vault made here, drawn, pressed and kept from
//! running what it holds.
#![allow(unsafe_code, reason = "a window of the test's own is handed over as the system's")]

#[cfg(target_os = "macos")]
#[path = "../src/plane.rs"]
mod keys;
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
    use overterm_notes::drawing::{self, Encoding, Text};
    use overterm_notes::index::{Index, Update};
    use overterm_notes::vault::Vault;
    use overterm_webview::{Own, Place, WebView};
    use raw_window_handle::{
        AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
    };
    use serde_json::{Value, json};

    use crate::render::{Drawing, Look, SCHEME};
    use crate::{keys, render, serve};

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
        .expect("a page")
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
            is_enlarged: true,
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

        // A drawing in a note is its picture, and one that can't be read says so.
        const BOX: &str = r##"{"type":"excalidraw","version":2,"elements":[{"type":"rectangle","id":"a","x":0,"y":0,"width":90,"height":40}]}"##;
        put("Box.excalidraw", BOX.as_bytes());
        put("Bad.excalidraw", b"{");
        let shown = "A box:\n\n![[Box.excalidraw]]\n\n![[Bad.excalidraw]]\n";
        ask(&page, &script(&vault, "Shown.md", shown));
        assert_eq!(next("the picture", &|it| it.get("drawings").is_some())["drawings"], json!(1));
        let pictures = "[...document.querySelectorAll('.embed.drawing')].map(it => !!it.querySelector('svg path'))";
        assert_eq!(ask(&page, pictures), json!([true, false]));
        let text = ask(&page, "document.body.innerText").to_string();
        assert!(text.contains("This drawing can't be shown"), "{text}");
        let _ = ask(&page, &script(&vault, "One.md", NOTE));
        next("the note again", &|it| it["mermaid"] == 1);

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
            is_enlarged: false,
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
        // Every file of the vault, as Obsidian has it: also the pictures and itself.
        assert_eq!(next("the base"), json!({ "rendered": true, "baseRows": 6 }));
        let text = ask(&page, "document.body.innerText").to_string();
        assert!(text.contains("6 results") && text.contains("open"), "{text}");
        ask(&page, "document.querySelectorAll('.base-tab')[1].click(); 0");
        assert_eq!(next("a view"), json!({ "rendered": true, "baseView": "Cards" }));
        assert_eq!(ask(&page, "document.querySelectorAll('.base-card').length"), json!(6));
        let row = "[...document.querySelectorAll('.base-row')].find(it => it.innerText.includes('Other')).click(); 0";
        ask(&page, row);
        assert_eq!(next("a row"), json!({ "openFile": "Other.md", "newTab": false }));
        drop(page);

        // A canvas's: its cards and edges, the note in one, a press on a card, and
        // nothing of what a link card names.
        const BOARD: &str = r##"{"nodes":[
            {"id":"g","type":"group","x":-40,"y":-60,"width":760,"height":420,"label":"Release","color":"6"},
            {"id":"t","type":"text","text":"# Ship it\n\nAsk [[Other]] <img src=x onerror='window.ran = 1'>\n- [ ] x","x":0,"y":0,"width":260,"height":160},
            {"id":"n","type":"file","file":"Other.md","subpath":"#Two","x":320,"y":0,"width":360,"height":300,"color":"4"},
            {"id":"p","type":"file","file":"dot.png","x":320,"y":320,"width":60,"height":60},
            {"id":"m","type":"file","file":"gone.md","x":400,"y":320,"width":200,"height":120},
            {"id":"l","type":"link","url":"https://example.invalid/release","x":0,"y":200,"width":260,"height":100}],
            "edges":[{"id":"e","fromNode":"t","toNode":"n","label":"then"},{"id":"f","fromNode":"t","toNode":"l","color":"1"}]}"##;
        put("Board.canvas", BOARD.as_bytes());
        let (said, mut heard) = mpsc::unbounded();
        let root = top.clone();
        let own = Own {
            scheme: SCHEME,
            serves: Arc::new(move |asked| serve::serve(asked, Some(&root))),
            hears: "note",
            said,
            goes: Rc::new(|going| serve::goes(serve::CANVAS, going)),
            is_enlarged: false,
        };
        let page = WebView::own(&host, own).expect("a page");
        page.place(Some(Place { x: 0.0, y: 0.0, width: 640.0, height: 480.0 }));
        page.load(serve::CANVAS);
        let mut next = |what: &str| {
            let mut got = None;
            pump_until(what, || {
                got = heard.try_recv().ok();
                got.is_some()
            });
            serde_json::from_str::<Value>(&got.expect(what)).expect("JSON")
        };
        assert!(next("the canvas's page").get("ready").is_some());
        ask(&page, &script(&vault, "Board.canvas", BOARD));
        assert_eq!(next("the canvas"), json!({ "rendered": true, "canvas": 6 }));
        let info = ask(&page, "OT.canvasInfo()");
        assert_eq!((&info["cards"], &info["edges"]), (&json!(6), &json!(2)));
        let text = info["text"].as_str().expect("words");
        for words in ["Ship it", "Ask Other", "embedded words", "https://example.invalid/release"] {
            assert!(text.contains(words), "{words}: {text}");
        }
        assert!(text.contains("Not in the vault."), "{text}");
        pump_until("its picture", || {
            ask(&page, "[...document.images].some(it => it.naturalWidth === 1)") == json!(true)
        });
        assert_eq!(ask(&page, "typeof window.ran"), json!("undefined"));
        assert_eq!(
            ask(&page, "document.querySelectorAll('iframe, object, embed').length"),
            json!(0)
        );
        let press = |what: &str| {
            ask(&page, &format!("document.querySelector({what:?}).click(); 0"));
        };
        press("[data-id=l]");
        assert_eq!(next("a link card"), json!({ "external": "https://example.invalid/release" }));
        press("[data-id=n] .card-title");
        let opened = next("a note's card");
        assert_eq!((&opened["openFile"], &opened["anchor"]), (&json!("Other.md"), &json!("Two")));
        press("[data-id=t] a");
        assert_eq!(next("a link on a card")["open"], json!("Other"));
        // The window's keys do as the page's own and the wheel.
        let place = || {
            ask(
                &page,
                "(({ e, f }) => [e, f, OT.canvasInfo().zoom])(new DOMMatrix(getComputedStyle(document.getElementById('world')).transform))",
            )
        };
        let number = |it: &Value, at: usize| it[at].as_f64().expect("a number");
        let first = place();
        ask(&page, &format!("{}; 0", keys::on_canvas("+").expect("a key")));
        let nearer = place();
        assert!((number(&nearer, 2) / number(&first, 2) - 1.25).abs() < 1e-6, "{first} {nearer}");
        ask(&page, &format!("{}; 0", keys::on_canvas("right").expect("a key")));
        let moved = place();
        assert!((number(&nearer, 0) - number(&moved, 0) - 48.0).abs() < 0.1, "{nearer} {moved}");
        ask(&page, &format!("{}; 0", keys::on_canvas("0").expect("a key")));
        assert_eq!(place(), first);
        // Drawn again as it is now, it stays where it is looked at.
        ask(&page, &format!("{}; 0", keys::on_canvas("down").expect("a key")));
        let looked = place();
        ask(&page, &script(&vault, "Board.canvas", &BOARD.replace("Ship it", "Shipped")));
        next("the canvas again");
        assert_eq!(place(), looked);
        assert!(ask(&page, "OT.canvasInfo().text").to_string().contains("Shipped"));
        assert_eq!(std::fs::read(top.join("Board.canvas")).expect("the file"), BOARD.as_bytes());
        // A drawing's card has its picture.
        let board = BOARD.replace("gone.md", "Box.excalidraw");
        ask(&page, &script(&vault, "Board.canvas", &board));
        next("the canvas with it");
        assert_eq!(next("its picture")["drawings"], json!(1));
        let pictures =
            "document.querySelectorAll('[data-id=m] .embed.drawing svg path').length > 0";
        assert_eq!(ask(&page, pictures), json!(true));
        drop(page);
        drawing(&host, folder.path());
        window.close();
        println!("page: ok");
    }

    /// A drawing's page: Excalidraw, its scene as the file has it, what is drawn told as the
    /// file is to have it, and nothing from outside.
    fn drawing(host: &Host, folder: &Path) {
        let (said, mut heard) = mpsc::unbounded();
        let served = Arc::new(std::sync::Mutex::new(Vec::new()));
        let serves = served.clone();
        let own = Own {
            scheme: SCHEME,
            serves: Arc::new(move |asked| {
                let it = serve::serve(asked, None);
                serves.lock().expect("a list").push((asked.address.clone(), it.is_some()));
                it
            }),
            hears: "draw",
            said,
            goes: Rc::new(|going| serve::goes(serve::DRAW, going)),
            is_enlarged: false,
        };
        let begun = Instant::now();
        let page = WebView::own(host, own).expect("a page");
        page.place(Some(Place { x: 0.0, y: 0.0, width: 900.0, height: 600.0 }));
        page.load(serve::DRAW);
        let mut next = |what: &str| {
            let mut got = None;
            pump_until(what, || {
                got = heard.try_recv().ok();
                got.is_some()
            });
            serde_json::from_str::<Value>(&got.expect(what)).expect("JSON")
        };
        assert!(next("Excalidraw").get("ready").is_some());
        println!("page: Excalidraw is there after {:?}", begun.elapsed());

        // What the plugin wrote, packed, and drawn on: every other byte stays.
        let file = drawing::new(true, None)
            .replace("# Excalidraw Data", "My own words.\n\n# Excalidraw Data");
        let lay = |file: &str, saves| {
            let script = render::on_canvas(file, true, saves, true).expect("a drawing");
            ask(&page, &script)
        };
        let count = |many: usize| {
            pump_until("the elements", || ask(&page, "OT.state().count") == json!(many));
        };
        assert_eq!(lay(&file, Encoding::Compressed), Value::Null);
        pump_until("a canvas", || ask(&page, "OT.state().ready") == json!(true));
        // It is as wide as its place, which goes with the pane.
        for width in [900.0, 420.0, 1200.0, 900.0] {
            page.place(Some(Place { x: 0.0, y: 0.0, width, height: 600.0 }));
            pump_until("a canvas that fits", || {
                let is = ask(&page, "OT.state()");
                [&is["page"], &is["width"], &is["appWidth"]]
                    .iter()
                    .all(|it| it.as_f64().is_some_and(|it| (it - width).abs() <= 1.0))
            });
        }
        let boxes = json!([
            { "type": "rectangle", "id": "one", "x": 0, "y": 0, "width": 200, "height": 80,
              "label": { "text": "Login service" }, "link": "[[Plan#Goals]]" },
            { "type": "ellipse", "id": "two", "x": 0, "y": 200, "width": 200, "height": 80 },
            { "type": "arrow", "x": 100, "y": 80, "width": 0, "height": 120,
              "start": { "id": "one" }, "end": { "id": "two" } },
        ]);
        // The page takes the first that Excalidraw says of a scene for that scene as it was
        // laid: what is added before it has said so is told with the next. So it is added
        // until the page tells of it.
        let mut draw = |script: &str| {
            let mut told = None;
            pump_until("what was drawn", || {
                ask(&page, script);
                let begun = Instant::now();
                while told.is_none() && begun.elapsed() < Duration::from_secs(1) {
                    let until = NSDate::dateWithTimeIntervalSinceNow(0.02);
                    NSRunLoop::currentRunLoop().runUntilDate(&until);
                    told = heard.try_recv().ok();
                }
                told.is_some()
            });
            let it: Value = serde_json::from_str(&told.expect("a change")).expect("JSON");
            let change = &it["change"];
            let texts = change["texts"].as_array().unwrap_or_else(|| panic!("{it}"));
            let text = |it: &Value| Text {
                id: it["id"].as_str().expect("an id").to_owned(),
                text: it["text"].as_str().expect("words").to_owned(),
            };
            let texts: Vec<Text> = texts.iter().map(text).collect();
            let encoding = Encoding::named(change["encoding"].as_str().expect("a name"));
            let scene = change["scene"].as_str().expect("a scene").to_owned();
            (scene, encoding.expect("an encoding"), texts)
        };
        let (scene, encoding, texts) = draw(&format!("OT.add({boxes})"));
        assert_eq!(encoding, Encoding::Compressed);
        assert!(!texts.is_empty() && texts.iter().all(|it| it.text == "Login service"));
        let boxed = texts.len();
        let read = drawing::Drawing::parse(&file, true).expect("a drawing");
        let after = read.redrawn(&scene, encoding, &texts).expect("one that is read again");
        assert!(after.contains("My own words.") && after.contains("Login service ^"));
        let again = drawing::Drawing::parse(&after, true).expect("a drawing");
        assert_eq!((again.encoding(), again.texts()), (Encoding::Compressed, texts));
        // Packed as the plugin packs it: in lines of 256.
        assert!(again.scene().lines().all(|it| it.len() <= 256));

        // The file as it is now, brought anew: the same, and nothing to write.
        assert_eq!(lay(&after, Encoding::Json), Value::Null);
        count(4 * boxed);
        // What waits is told at once when it is asked for, before the answer.
        let more = "OT.add([{ type: 'text', x: 0, y: 400, text: 'more' }]); OT.flush(); 0";
        let (scene, encoding, texts) = draw(more);
        assert!(encoding == Encoding::Json && texts.last().is_some_and(|it| it.text == "more"));
        let scene: Value = serde_json::from_str(&scene).expect("JSON");
        let there = scene["elements"].as_array().map(Vec::len);
        assert_eq!(there, Some(4 * boxed + texts.len() - boxed));
        // One that this Excalidraw would lose something of, or can't read, isn't laid.
        // More may be there than the page told of: it may have been added once again.
        let there = ask(&page, "OT.state().count");
        for (scene, why) in [
            (r#"{"elements":[{"type":"hologram"}]}"#, "hologram"),
            (r#"{"elements":[],"version":3}"#, "newer"),
            (r#"{"mine":1}"#, "no elements"),
            ("{", "JSON"),
        ] {
            let script = render::on_canvas(scene, false, Encoding::Json, false).expect("a file");
            let said = ask(&page, &script).to_string();
            assert!(said.contains(why), "{scene}: {said}");
        }
        assert_eq!(ask(&page, "OT.state().count"), there);

        // A picture of it, for the clipboard and a file.
        for (kind, start) in [("svg", "<svg"), ("png", "data:image/png;base64,")] {
            let mut answer = page.call(
                &format!("return await OT.exportImage({kind:?})"),
                overterm_webview::World::Page,
            );
            let mut got = None;
            pump_until(kind, || {
                got = answer.try_recv().expect("an answer").or(got.take());
                got.is_some()
            });
            let picture = got.expect("an answer").expect("a picture");
            assert!(picture.starts_with(start), "{}", &picture[..picture.len().min(80)]);
        }

        // It reaches no other computer, nor a file of the vault.
        for other in ["https://example.invalid/", "overterm-note://vault/One.md"] {
            ask(
                &page,
                &format!(
                    "window.got = null; fetch({other:?}).then(() => window.got = 'there', () => window.got = 'refused'); 0"
                ),
            );
            pump_until(other, || !ask(&page, "window.got").is_null());
            assert_eq!(ask(&page, "window.got"), json!("refused"), "{other}");
        }
        let _ = ask(&page, "location.href = 'https://example.invalid/'; 0");
        assert_eq!(ask(&page, "location.href"), json!(serve::DRAW));

        // An agent's, laid out by a page that is never shown.
        let (said, mut heard) = mpsc::unbounded();
        let own = Own {
            scheme: SCHEME,
            serves: Arc::new(|asked| serve::serve(asked, None)),
            hears: "draw",
            said,
            goes: Rc::new(|going| serve::goes(serve::DRAW, going)),
            is_enlarged: false,
        };
        let begun = Instant::now();
        let hidden = WebView::own(host, own).expect("a page");
        hidden.load(serve::DRAW);
        pump_until("the page out of sight", || heard.try_recv().is_ok());
        let made = ask(&hidden, &render::converted(&boxes, Encoding::Compressed));
        println!("page: an agent's drawing is made after {:?}", begun.elapsed());
        assert_eq!(
            (&made["count"], &made["texts"][0]["text"]),
            (&json!(4), &json!("Login service"))
        );
        let scene = made["scene"].as_str().expect("a scene");
        let empty = drawing::new(true, None);
        let read = drawing::Drawing::parse(&empty, true).expect("a drawing");
        assert!(read.redrawn(scene, Encoding::Compressed, &[]).is_some());
        // A diagram's: its title, two boxes with their links, the arrow between them and its
        // word.
        let of = |id: &str| drawing::Box {
            id: id.into(),
            lines: vec![id.into(), "create".into()],
            link: Some("compose.yaml:3".into()),
        };
        let uses =
            drawing::Arrow { from: "web".into(), to: "db".into(), label: Some("uses".into()) };
        let diagram = drawing::Diagram::new("Plan", vec![of("web"), of("db")], vec![uses]);
        let made =
            ask(&hidden, &render::converted(&diagram.skeletons().into(), Encoding::Compressed));
        let texts: Vec<_> =
            made["texts"].as_array().expect("texts").iter().map(|it| &it["text"]).collect();
        for words in ["Plan", "web\ncreate", "db\ncreate", "uses"] {
            assert!(texts.contains(&&json!(words)), "{words}: {texts:?}");
        }
        let scene = made["scene"].as_str().expect("a scene");
        assert!(read.redrawn(scene, Encoding::Compressed, &[]).is_some());
        let mut answer = hidden.evaluate(&render::converted(&json!([null]), Encoding::Json));
        pump_until("a refusal", || match answer.try_recv().expect("an answer") {
            Some(it) => it.is_err(),
            None => false,
        });
        drop(hidden);

        // A big one: 5,000 elements.
        let many: Vec<_> = (0..5_000)
            .map(|at| {
                json!({ "type": "rectangle", "x": at % 100 * 120, "y": at / 100 * 90,
                        "width": 100, "height": 60 })
            })
            .collect();
        let made = ask(&page, &format!("OT.convert({}, 'json').scene", json!(many)));
        let made = made.as_str().expect("a scene");
        let begun = Instant::now();
        let script = render::on_canvas(made, false, Encoding::Json, false).expect("a drawing");
        assert_eq!(ask(&page, &script), Value::Null);
        count(5_000);
        ask(&page, "new Promise(requestAnimationFrame) && 0");
        println!(
            "page: a drawing of 5,000 elements, {} KB, is there after {:?}",
            made.len() / 1024,
            begun.elapsed()
        );
        // All that was asked for was in the program, but for what was asked above.
        let missed: Vec<_> = served.lock().expect("a list").clone();
        let missed: Vec<_> = missed.into_iter().filter(|it| !it.1).map(|it| it.0).collect();
        assert_eq!(missed, ["overterm-note://vault/One.md"]);
        assert!(folder.exists());
        drop(page);
    }
}
