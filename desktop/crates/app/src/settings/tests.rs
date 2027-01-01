//! What a person sets, as the app takes it.

use std::fs;
use std::time::Instant;

use futures::channel::mpsc::unbounded;
use gpui::{TestAppContext, VisualTestContext, WindowHandle};
use overterm_platform::Folder;

use super::*;
use crate::APP;
use crate::config::Configuration;
use crate::editing::{Asked, Editing};
use crate::host::{First, document_of, workspace};

struct Bench {
    platform: Platform,
    settings: Entity<Settings>,
}

impl Bench {
    fn new(text: &str, cx: &mut TestAppContext) -> Self {
        Self::of(Platform::isolated(APP).unwrap(), Some(text), cx)
    }

    fn of(platform: Platform, text: Option<&str>, cx: &mut TestAppContext) -> Self {
        // The disk is another thread's, which a test's clock doesn't know.
        cx.executor().allow_parking();
        if let Some(text) = text {
            let folder = platform.folders().make(Folder::Settings).unwrap();
            fs::write(folder.join("settings.json"), text).unwrap();
        }
        let settings = cx.update(|cx| Settings::open(&platform, cx));
        Self { platform, settings }
    }

    /// The app is started again.
    fn again(self, cx: &mut TestAppContext) -> Self {
        Self::of(self.platform, None, cx)
    }

    #[cfg(unix)]
    fn text(&self, cx: &mut TestAppContext) -> String {
        fs::read_to_string(self.settings.read_with(cx, |it, _| it.file().to_owned())).unwrap()
    }

    /// Somebody else writes the file.
    fn writes(&self, text: &str, cx: &mut TestAppContext) {
        writes(&self.settings, text, cx);
    }

    fn value(&self, key: &str, cx: &mut TestAppContext) -> Option<Value> {
        self.settings.read_with(cx, |it, _| it.value(key))
    }

    fn about(&self, cx: &mut TestAppContext) -> About {
        self.settings.read_with(cx, |it, _| it.now.about.clone())
    }

    fn does(&self, cx: &mut TestAppContext, what: impl FnOnce(&mut Store<Disk>) + Send + 'static) {
        self.settings.update(cx, |it, cx| it.does(cx, what));
        settle(&self.settings, cx);
    }

    /// The person's Keep, of all there is.
    fn keeps(&self, cx: &mut TestAppContext) {
        let about = self.about(cx);
        self.does(cx, move |store| about.keep(store));
    }

    fn marks(&self, cx: &mut TestAppContext) -> Marks {
        self.settings.read_with(cx, |it, _| it.marks())
    }
}

fn writes(settings: &Entity<Settings>, text: &str, cx: &mut TestAppContext) {
    fs::write(settings.read_with(cx, |it, _| it.file().to_owned()), text).unwrap();
    settings.update(cx, Settings::reload);
    settle(settings, cx);
}

/// Until what was begun has ended, the second look at a file that is wrong too.
fn settle(settings: &Entity<Settings>, cx: &mut TestAppContext) {
    let reading = settings.update(cx, |it, _| it.reading.take());
    let ended = Rc::new(std::cell::Cell::new(reading.is_none()));
    if let Some(reading) = reading {
        let ended = ended.clone();
        cx.spawn(async move |_| {
            reading.await;
            ended.set(true);
        })
        .detach();
    }
    let begun = Instant::now();
    while !ended.get() {
        assert!(begun.elapsed().as_secs() < 20, "it never ends");
        cx.run_until_parked();
        cx.executor().advance_clock(HALF_WRITTEN);
    }
    cx.run_until_parked();
}

fn window(editing: &Editing, cx: &mut TestAppContext) -> WindowHandle<Workspace> {
    let file = editing.launch.platform.folders().make(Folder::Home).unwrap().join("a.txt");
    fs::write(&file, "one\ttwo\n").unwrap();
    let window = cx.add_window(|window, cx| workspace(editing, First::File(file), window, cx));
    cx.run_until_parked();
    window
}

fn app(cx: &mut TestAppContext) -> Editing {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    writes(&editing.settings, "{}", cx);
    editing
}

fn question(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Option<Question> {
    cx.run_until_parked();
    window.update(cx, |it, _, _| it.question().cloned()).unwrap()
}

fn answer(
    answer: Option<usize>,
    editing: &Editing,
    window: WindowHandle<Workspace>,
    cx: &mut TestAppContext,
) {
    window.update(cx, |it, window, cx| it.answer(answer, window, cx)).unwrap();
    settle(&editing.settings, cx);
}

const PRODUCTION: &str = r#"{ "kubernetes.contexts": { "acme": { "class": "production" } } }"#;
const REMOTE: &str = r#"{ "kubernetes.contexts": { "acme": { "class": "remote" } } }"#;

fn class(contexts: &Value) -> Option<&str> {
    contexts.as_entries()?.get("acme")?.get("class")?.as_str()
}

fn class_of(settings: &Entity<Settings>, cx: &mut TestAppContext) -> Option<String> {
    settings.read_with(cx, |it, _| match it.marks() {
        Marks::NotRead => panic!("it was read"),
        Marks::Read(it) => class(&it.contexts).map(ToOwned::to_owned),
    })
}

#[gpui::test]
fn what_is_set_holds_and_the_rest_is_by_default(cx: &mut TestAppContext) {
    let bench = Bench::new(
        r#"{
            // As a person writes it.
            "editor.vimMode": true,
            "editor.tabSize": 2,
            "editor.softWrap": "always",
            "editor.languageServers": false,
            "editor.fontFamily": "Menlo",
            "editor.lineHeight": "compact",
            "general.scrollbackLines": 500,
        }"#,
        cx,
    );
    let own = bench.platform.folders().path(Folder::Settings).to_owned();
    bench.settings.read_with(cx, |it, _| {
        assert!(it.file().starts_with(own), "an isolated run has its own");
        let options = it.editor(&Options::default(), &VimMemory::default());
        assert!(options.vim.is_some() && options.servers.is_none());
        assert_eq!((options.tab_width, options.wraps), (2, Wraps::Always));
        assert!(options.completions && options.git_marks && options.indent_guides);
        assert!(!options.format_on_save && !options.relative_line_numbers);
        let letters = Letters { family: Some("Menlo".into()), size: 13.0, line_height: 1.2 };
        assert_eq!(it.letters(), letters);
        assert_eq!(it.restores(), Restores { tabs: true, lines: Some(500) });
        assert_eq!(it.over_ghostty(), []);
    });
    let wishes =
        |bench: &Bench, cx: &mut TestAppContext| bench.settings.read_with(cx, |it, _| it.wishes());
    assert_eq!(wishes(&bench, cx), Wishes { lines: 500, ..Wishes::default() });
    let others = r#"{
        "general.confirmClose": "whenRunning", "general.closeGrace": 0,
        "general.newTabDirectory": "home", "notifications.longCommandSeconds": 60,
        "appearance.unfocusedPaneDim": 0.5, "terminal.bell": "sound"
    }"#;
    let others = Bench::new(others, cx);
    let grace = Duration::ZERO;
    let wanted = Wishes {
        asks_always: false,
        grace,
        lines: 2000,
        opens_at_home: true,
        bell: Bell { marks: false, sounds: true },
        long_command: Duration::from_secs(60),
        dim: 0.5,
    };
    assert_eq!(wishes(&others, cx), wanted);
    let without = Bench::new(r#"{ "general.restoreTabs": false }"#, cx);
    let restores = without.settings.read_with(cx, |it, _| it.restores());
    assert_eq!(restores, Restores { tabs: false, lines: None });
    // Told of those alone that are others.
    let told = Rc::new(std::cell::RefCell::new(Vec::new()));
    let tells = told.clone();
    let told_of = move |_: Entity<Settings>, Changed(keys): &Changed, _: &mut App| {
        tells.borrow_mut().extend(keys.iter().copied());
    };
    cx.update(|cx| cx.subscribe(&bench.settings, told_of).detach());
    bench.writes(r#"{ "editor.tabSize": 2, "general.restoreScrollback": false }"#, cx);
    let keys = [
        "editor.fontFamily",
        "editor.languageServers",
        "editor.lineHeight",
        "editor.softWrap",
        "editor.vimMode",
        "general.restoreScrollback",
        "general.scrollbackLines",
    ];
    assert_eq!(told.take(), keys);
    assert_eq!(bench.settings.read_with(cx, |it, _| it.restores().lines), None);
    bench.writes(
        r#"{ "editor.tabSize": 2, /* the same */ "general.restoreScrollback": false }"#,
        cx,
    );
    assert_eq!(told.take(), [""; 0]);
}

/// Nobody calls: the folder is watched.
/// The settings page's keys go to keybindings.json beside the settings, and are
/// read back as a change by anyone is.
#[gpui::test]
fn the_pages_keys_are_written_beside_the_settings(cx: &mut TestAppContext) {
    let bench = Bench::new("{}", cx);
    assert_eq!(bench.settings.read_with(cx, |it, _| it.keys_text().map(str::to_owned)), None);
    let text = "[\n  { \"key\": \"ctrl+alt+y\", \"command\": \"tabs.pin\" }\n]\n";
    let _written = bench.settings.update(cx, |it, cx| it.write_keys(text.to_owned(), cx));
    settle(&bench.settings, cx);
    let file = bench.settings.read_with(cx, |it, _| it.file().with_file_name(disk::KEYS));
    assert_eq!(fs::read_to_string(file).unwrap(), text);
    let read = bench.settings.read_with(cx, |it, _| it.keys_text().map(str::to_owned));
    assert_eq!(read.as_deref(), Some(text));
    let said: Vec<_> = bench.settings.read_with(cx, |it, _| it.keys().said().collect());
    assert_eq!(said.len(), 1);
}

/// The JSON view's Save: the text as typed, comments and all, taken as the settings.
#[gpui::test]
fn the_json_views_text_is_saved_as_typed(cx: &mut TestAppContext) {
    let bench = Bench::new("{}", cx);
    let text = "{\n  // mine\n  \"editor.tabSize\": 3,\n}\n";
    let _written = bench.settings.update(cx, |it, cx| it.save_text(text.to_owned(), cx));
    settle(&bench.settings, cx);
    let file = bench.settings.read_with(cx, |it, _| it.file().to_owned());
    assert_eq!(fs::read_to_string(file).unwrap(), text);
    assert_eq!(bench.value("editor.tabSize", cx), Some(Value::Int(3)));
    assert_eq!(bench.settings.read_with(cx, |it, _| it.text().to_owned()), text);
}

#[gpui::test]
fn a_change_of_the_file_is_heard_of(cx: &mut TestAppContext) {
    let bench = Bench::new("{}", cx);
    let begun = Instant::now();
    let mut written = 1;
    // Watching begins on a thread, and may not have when the first is written.
    while bench.value("editor.tabSize", cx) == Some(Value::Int(4)) {
        assert!(begun.elapsed().as_secs() < 30, "nobody heard of it");
        written = written % 3 + 1;
        let file = bench.settings.read_with(cx, |it, _| it.file().to_owned());
        fs::write(file, format!("{{ \"editor.tabSize\": {written} }}")).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        cx.run_until_parked();
        cx.executor().advance_clock(HALF_WRITTEN);
        cx.run_until_parked();
    }
}

#[gpui::test]
fn what_holds_stays_while_the_file_is_wrong(cx: &mut TestAppContext) {
    let editing = app(cx);
    let settings = editing.settings.clone();
    let size =
        |cx: &mut TestAppContext| settings.read_with(cx, |it, _| it.number("editor.tabSize"));
    let window = window(&editing, cx);
    let corner = |cx: &mut TestAppContext| {
        window.update(cx, |it, _, _| it.corner_words()).unwrap().map(String::from)
    };
    writes(&settings, r#"{ "editor.tabSize": 2 }"#, cx);
    // Half of it, and the whole a moment later: nobody is told.
    let file = settings.read_with(cx, |it, _| it.file().to_owned());
    fs::write(&file, r#"{ "editor.tabSize": "#).unwrap();
    settings.update(cx, Settings::reload);
    cx.run_until_parked();
    assert_eq!((size(cx), corner(cx)), (2.0, None));
    fs::write(&file, r#"{ "editor.tabSize": 8 }"#).unwrap();
    settle(&settings, cx);
    assert_eq!((size(cx), corner(cx)), (8.0, None));
    // It stays so.
    writes(&settings, "{\n  \"editor.tabSize\": 3,\n  nonsense\n}", cx);
    let said = corner(cx).expect("somebody is told");
    assert!(said.contains("on line 4") && said.contains("What was set before holds"), "{said}");
    assert_eq!(size(cx), 8.0);
    // Its button goes there.
    window.update(cx, |it, window, cx| it.open_corner(window, cx)).unwrap();
    cx.run_until_parked();
    let opened = window.update(cx, |it, _, cx| it.front_item().unwrap().file(cx)).unwrap();
    assert_eq!(opened.canonicalize().unwrap(), file.canonicalize().unwrap());
    // Said once, and again when it is wrong in another way.
    settings.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(corner(cx), None);
    writes(&settings, r#"{ "editor.tabSize": 99 }"#, cx);
    assert!(corner(cx).expect("it is another").contains("editor.tabSize"));
    // Gone, all is by default.
    fs::remove_file(&file).unwrap();
    settings.update(cx, Settings::reload);
    settle(&settings, cx);
    assert_eq!(size(cx), 4.0);
}

/// The words of a notice can be left out, though no list of settings has that yet.
#[gpui::test]
fn the_apps_own_switch_holds_too(cx: &mut TestAppContext) {
    const KEY: &str = overterm_notify::SAYS_WHAT;
    let off = format!(r#"{{ "{KEY}": false }}"#);
    let bench = Bench::new(&off, cx);
    let says = |cx: &mut TestAppContext| {
        bench.settings.read_with(cx, |it, _| {
            let notices = overterm_notify::Settings::read(|key| it.value(key));
            (notices.says_what, it.now.faults[0].as_ref().map(|it| it.words.clone()))
        })
    };
    assert_eq!(says(cx), (false, None));
    // Half written it stays off: a locked screen would show them meanwhile.
    bench.writes(r#"{ "notifications.showWords": "#, cx);
    let (says_what, fault) = says(cx);
    assert!(!says_what && fault.is_some());
    let heard = Rc::new(std::cell::RefCell::new(Vec::new()));
    let hears = heard.clone();
    let hearing = cx.update(|cx| {
        cx.subscribe(&bench.settings, move |_, it: &Changed, _| hears.borrow_mut().push(it.clone()))
    });
    bench.writes("{}", cx);
    assert_eq!(says(cx), (true, None));
    assert_eq!(*heard.borrow(), [Changed([KEY].into())]);
    drop(hearing);
    bench.writes(&off.replace("false", "\"no\""), cx);
    let words = "\"notifications.showWords\" must be true or false; its default applies.";
    assert_eq!(says(cx), (true, Some(words.into())));
}

/// The Swift app takes one by its path: their theme isn't gone unsaid.
#[gpui::test]
fn a_theme_that_is_a_file_is_said_once(cx: &mut TestAppContext) {
    let editing = app(cx);
    let window = window(&editing, cx);
    let corner = |cx: &mut TestAppContext| {
        window.update(cx, |it, _, _| it.corner_words()).unwrap().map(String::from)
    };
    let text = "{\n  \"appearance.themeLight\": \"Day\",\n  \"appearance.theme\": \"~/mine\"\n}";
    writes(&editing.settings, text, cx);
    let said = corner(cx).expect("it is said");
    assert!(said.starts_with("appearance.theme names a file"), "{said}");
    let line = editing.settings.read_with(cx, |it, _| it.now.faults[0].as_ref().unwrap().line);
    assert_eq!(line, Some(3));
    window.update(cx, |it, window, cx| it.open_corner(window, cx)).unwrap();
    cx.run_until_parked();
    writes(&editing.settings, &text.replace("Day", "Dawn"), cx);
    assert_eq!(corner(cx), None, "once");
    let light = r#"{ "appearance.themeLight": "C:\\mine", "appearance.theme": "Nord" }"#;
    writes(&editing.settings, light, cx);
    assert!(corner(cx).expect("it is another").starts_with("appearance.themeLight names a file"));
}

/// Whatever an agent writes into the file, what a person marked holds until they
/// say otherwise.
#[gpui::test]
fn a_mark_that_somebody_else_changed_waits_for_the_person(cx: &mut TestAppContext) {
    let editing = app(cx);
    let window = window(&editing, cx);
    writes(&editing.settings, PRODUCTION, cx);
    let asked = question(window, cx).expect("it is asked");
    assert!(asked.words.contains("acme"), "{}", asked.words);
    assert_eq!(asked.answers, ["Keep", "Take Back"]);
    assert_eq!(class_of(&editing.settings, cx), None);
    // By no time.
    cx.executor().advance_clock(Duration::from_secs(24 * 3600));
    assert!(question(window, cx).is_some() && class_of(&editing.settings, cx).is_none());
    answer(Some(0), &editing, window, cx);
    assert_eq!(question(window, cx), None);
    assert_eq!(class_of(&editing.settings, cx).as_deref(), Some("production"));

    writes(&editing.settings, REMOTE, cx);
    assert_eq!(class_of(&editing.settings, cx).as_deref(), Some("production"));
    answer(Some(1), &editing, window, cx);
    assert_eq!(question(window, cx), None);
    assert_eq!(class_of(&editing.settings, cx).as_deref(), Some("production"));
    let file = editing.settings.read_with(cx, |it, _| it.file().to_owned());
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains("production") && !text.contains("remote"), "{text}");
}

#[gpui::test]
fn it_can_be_put_aside_and_is_asked_of_another_change(cx: &mut TestAppContext) {
    let editing = app(cx);
    let window = window(&editing, cx);
    writes(&editing.settings, PRODUCTION, cx);
    answer(None, &editing, window, cx);
    editing.settings.update(cx, |_, cx| cx.notify());
    assert_eq!(question(window, cx), None);
    assert_eq!(class_of(&editing.settings, cx), None);
    // What is answered is what is held now, not what was asked before.
    writes(&editing.settings, REMOTE, cx);
    let asked = question(window, cx).expect("it is another change");
    assert!(asked.words.contains("remote"), "{}", asked.words);
    // The file is as it was again: there is nothing to say.
    writes(&editing.settings, "{}", cx);
    assert_eq!(question(window, cx), None);
}

/// Who writes a long change can't have it kept unseen.
#[gpui::test]
fn a_long_change_is_kept_only_when_all_of_it_was_shown(cx: &mut TestAppContext) {
    let editing = app(cx);
    let window = window(&editing, cx);
    let names: Vec<_> = (0..30).map(|it| format!("\"1234567890{it:02}\"")).collect();
    let accounts = format!("{{ \"terraform.productionAccounts\": [{}] }}", names.join(", "));
    writes(&editing.settings, &accounts, cx);
    let mut seen = String::new();
    let mut pages = 0;
    loop {
        let asked = question(window, cx).expect("it goes on");
        seen.push_str(&asked.words);
        pages += 1;
        let is_last = (0..30).all(|it| seen.contains(&format!("1234567890{it:02}")));
        assert_eq!(asked.answers[0], if is_last { "Keep" } else { "Next" });
        assert_eq!(asked.answers[1], "Take Back");
        answer(Some(0), &editing, window, cx);
        if is_last {
            break;
        }
    }
    assert!(pages > 2, "{pages}");
    assert_eq!(question(window, cx), None);
    let marks = editing.settings.read_with(cx, |it, _| it.marks());
    let Marks::Read(marked) = marks else { panic!("it was read") };
    assert_eq!(marked.production_accounts.len(), 30);
}

/// In one window: the one in front, or the next that comes there.
#[gpui::test]
fn one_window_asks(cx: &mut TestAppContext) {
    let editing = app(cx);
    let windows = [window(&editing, cx), window(&editing, cx)];
    let activate = |at: usize, cx: &mut TestAppContext| {
        windows[at].update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
    };
    activate(0, cx);
    writes(&editing.settings, PRODUCTION, cx);
    let asks = |cx: &mut TestAppContext| windows.map(|it| question(it, cx).is_some());
    assert_eq!(asks(cx), [true, false]);
    activate(1, cx);
    assert_eq!(asks(cx), [true, false], "it stands where it was asked");
    // That one goes, unanswered.
    windows[0].update(cx, |_, window, _| window.remove_window()).unwrap();
    activate(1, cx);
    cx.run_until_parked();
    editing.settings.update(cx, |_, cx| cx.notify());
    assert!(question(windows[1], cx).is_some());
    answer(Some(0), &editing, windows[1], cx);
    assert_eq!(class_of(&editing.settings, cx).as_deref(), Some("production"));
}

/// "Nothing is marked" is only said of a file that was read.
#[gpui::test]
fn not_read_is_told_from_nothing_marked(cx: &mut TestAppContext) {
    let nothing = Marked {
        contexts: Value::Entries(BTreeMap::new()),
        roots: Value::Entries(BTreeMap::new()),
        production_pattern: String::new(),
        production_accounts: Vec::new(),
    };
    let isolated = || Platform::isolated(APP).unwrap();
    let none = Bench::of(isolated(), None, cx);
    assert_eq!(none.marks(cx), Marks::Read(nothing.clone()));
    let pattern = r#"{ "terraform.productionPattern": " prod " }"#;
    let one = Bench::new(pattern, cx);
    let marked = Marked { production_pattern: "prod".into(), ..nothing };
    assert_eq!(one.marks(cx), Marks::Read(marked.clone()));

    // Broken as the app starts: what the person said the last time holds.
    let one = {
        one.writes("{ \"terraform", cx);
        assert_eq!(one.marks(cx), Marks::Read(marked.clone()));
        one.again(cx)
    };
    assert_eq!(one.marks(cx), Marks::Read(marked));
    assert!(one.settings.read_with(cx, |it, _| it.now.faults[0].is_some()));

    // Nothing is known of the time before. Mended, it is somebody's word that the
    // person hasn't seen: neither "none" nor what it says.
    let new = Bench::new("{ nonsense", cx);
    assert_eq!(new.marks(cx), Marks::NotRead);
    let new = new.again(cx);
    assert_eq!(new.marks(cx), Marks::NotRead, "that nothing was read isn't a record");
    new.writes(PRODUCTION, cx);
    assert_eq!(new.marks(cx), Marks::NotRead);
    let held = new.settings.read_with(cx, |it, _| it.now.about.clone());
    new.settings.update(cx, |it, cx| it.does(cx, move |store| held.keep(store)));
    settle(&new.settings, cx);
    assert_eq!(class_of(&new.settings, cx).as_deref(), Some("production"));
}

/// He meant something by it, and the setting itself holds nothing then: that isn't "nothing
/// is marked".
#[gpui::test]
fn a_mark_that_nobody_understands_is_not_nothing_marked(cx: &mut TestAppContext) {
    let odd = [
        (r#""terraform.productionPattern": "prod(?!uct)""#, "isn't a regular expression."),
        (r#""terraform.roots": { "envs/prod": { "class": "prod" } }"#, "must be one of"),
        (r#""terraform.roots": { "envs/prod": { "clas": "production" } }"#, "isn't a field"),
        (r#""terraform.roots": "envs/prod""#, "terraform.roots"),
        (r#""kubernetes.contexts": { "acme": { "class": 1 } }"#, "must be one of"),
        (r#""terraform.productionAccounts": [123456789012]"#, "a value that nobody can use"),
        (r#""terraform.productionAccounts": ["12345678901"]"#, "is no account"),
    ];
    let fault = |bench: &Bench, cx: &mut TestAppContext| {
        bench.settings.read_with(cx, |it, _| it.now.faults[0].clone())
    };
    for (line, why) in odd {
        let bench = Bench::new(&format!("{{ {line} }}"), cx);
        assert_eq!(bench.marks(cx), Marks::NotRead, "{line}");
        let words = fault(&bench, cx).expect(line).words;
        assert!(words.starts_with("What you marked as production can't be told: "), "{words}");
        assert!(words.contains(why) && !words.contains("marks nothing"), "{words}");
        // While it is half written nobody knows better.
        bench.writes(&format!("{{ {line}, "), cx);
        assert_eq!(bench.marks(cx), Marks::NotRead, "{line}");
        // Somebody else takes it out: that isn't the person's word, now or at the next start.
        bench.writes("{}", cx);
        assert_eq!(bench.marks(cx), Marks::NotRead, "{line}");
        let bench = bench.again(cx);
        assert_eq!(bench.marks(cx), Marks::NotRead, "{line}");
        bench.keeps(cx);
        assert_eq!(fault(&bench, cx), None);
        assert!(matches!(bench.marks(cx), Marks::Read(_)), "{line}");
        let bench = bench.again(cx);
        assert!(matches!(bench.marks(cx), Marks::Read(_)), "{line}");
    }

    // As the app starts with half a file, it is what he had confirmed.
    let bench = Bench::new(&format!("{{ {} }}", odd[0].0), cx);
    bench.writes("{ \"terraform", cx);
    let bench = bench.again(cx);
    assert_eq!(bench.marks(cx), Marks::NotRead);

    // Somebody else spoils a mark that is there: it holds until he has said so.
    let bench = Bench::new(PRODUCTION, cx);
    bench.writes(r#"{ "kubernetes.contexts": { "acme": { "class": "prod" } } }"#, cx);
    assert_eq!(class_of(&bench.settings, cx).as_deref(), Some("production"));
    bench.keeps(cx);
    assert_eq!(bench.marks(cx), Marks::NotRead);

    // What says nothing of production spoils none of it.
    let other = r#""kubernetes.contexts": { "acme": { "class": "production", "hidden": 7 } }"#;
    let bench = Bench::new(&format!("{{ {other} }}"), cx);
    assert_eq!(class_of(&bench.settings, cx).as_deref(), Some("production"));
}

/// The page of a cluster changes one entry of it.
#[gpui::test]
fn an_entry_is_changed_by_what_the_file_has(cx: &mut TestAppContext) {
    let changes = |bench: &Bench, cx: &mut TestAppContext| {
        let becomes = |file: Option<&Value>| {
            let mut all = file.and_then(Value::as_entries).cloned().unwrap_or_default();
            all.entry("acme".into()).or_default().insert("hidden".into(), Value::Bool(true));
            Ok(Value::Entries(all))
        };
        let key = "kubernetes.contexts";
        let mut told = bench.settings.update(cx, |it, cx| it.change(key, becomes, cx));
        settle(&bench.settings, cx);
        told.try_recv().unwrap().unwrap()
    };
    let bench = Bench::new(PRODUCTION, cx);
    assert_eq!(changes(&bench, cx), Ok(()));
    assert_eq!(class_of(&bench.settings, cx).as_deref(), Some("production"));
    let Some(Value::Entries(all)) = bench.value("kubernetes.contexts", cx) else { panic!() };
    assert_eq!(all["acme"]["hidden"], Value::Bool(true));
    // What waits for the person isn't settled by it.
    bench.writes(REMOTE, cx);
    assert!(changes(&bench, cx).unwrap_err().contains("changed outside"));
    assert_eq!(class_of(&bench.settings, cx).as_deref(), Some("production"));
    let odd = r#"{ "kubernetes.contexts": { "acme": { "class": "prod" } } }"#;
    let bench = Bench::new(odd, cx);
    assert!(changes(&bench, cx).unwrap_err().contains("must be one of"));
    assert_eq!(bench.marks(cx), Marks::NotRead);
    bench.writes("{ \"kubernetes", cx);
    assert!(changes(&bench, cx).unwrap_err().contains("doesn't parse"));
}

const NO_PATTERN: &str = r#""terraform.productionPattern": "prod(?!uct)""#;
const NO_ACCOUNT: &str = r#""terraform.productionAccounts": [123456789012]"#;

/// The setting held nothing by it, so nothing of it changes when it goes.
#[gpui::test]
fn a_mark_nobody_understood_is_the_persons_to_take_away(cx: &mut TestAppContext) {
    // Another program empties the list. A Keep of what was there before that isn't one.
    let bench = Bench::new(&format!("{{ {NO_ACCOUNT} }}"), cx);
    bench.writes("{}", cx);
    let old = bench.about(cx);
    let lines: Vec<_> = old.gone.lines().collect();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("[123456789012]") && lines[0].ends_with("is gone"), "{lines:?}");
    bench.writes(r#"{ "terraform.productionAccounts": [] }"#, cx);
    assert_ne!(old, bench.about(cx));
    bench.does(cx, move |store| old.keep(store));
    assert_eq!(bench.marks(cx), Marks::NotRead);
    bench.keeps(cx);
    assert!(matches!(bench.marks(cx), Marks::Read(_)));

    // The person mends it in the app. What he sets beside it says nothing of it, though a file
    // of one line is written anew for that.
    let bench = Bench::new(&format!("{{ {NO_PATTERN} }}"), cx);
    let set = |key: &'static str, value: Option<Value>, cx: &mut TestAppContext| {
        bench.settings.update(cx, |it, cx| it.set(key, value, cx));
        settle(&bench.settings, cx);
    };
    set("editor.tabSize", Some(Value::Int(3)), cx);
    assert_eq!(bench.value("editor.tabSize", cx), Some(Value::Int(3)));
    assert_eq!(bench.marks(cx), Marks::NotRead);
    set("terraform.productionPattern", Some(Value::String("prod".into())), cx);
    let Marks::Read(marked) = bench.marks(cx) else { panic!("he has mended it") };
    assert_eq!(marked.production_pattern, "prod");
    assert!(bench.about(cx).is_empty());
    let bench = bench.again(cx);
    assert!(matches!(bench.marks(cx), Marks::Read(_)));

    // Take Back: both stand there again, the one that the store holds a change of too.
    let both = format!("{{\n  // Mine.\n  {NO_PATTERN},\n  {NO_ACCOUNT}\n}}\n");
    for file in [both.clone(), both.replace("// Mine.", "").replace('\n', " ")] {
        let bench = Bench::new(&file, cx);
        bench.writes(r#"{ "terraform.productionAccounts": ["123456789012"] }"#, cx);
        assert_eq!(bench.marks(cx), Marks::NotRead);
        let about = bench.about(cx);
        assert!(!about.held.is_empty() && about.gone.lines().count() == 1);
        bench.does(cx, move |store| about.take_back(store));
        assert!(bench.about(cx).is_empty());
        assert_eq!(bench.marks(cx), Marks::NotRead);
        let file = fs::read_to_string(bench.settings.read_with(cx, |it, _| it.file().to_owned()));
        let file = overterm_settings::read::object(&file.unwrap()).unwrap();
        assert_eq!(file["terraform.productionPattern"], "prod(?!uct)");
        assert_eq!(file["terraform.productionAccounts"][0], 123456789012_u64);
    }
}

/// The file is one line, as a program writes it: what was added there goes all the same.
#[gpui::test]
fn take_back_takes_away_what_was_not_there(cx: &mut TestAppContext) {
    let bench = Bench::new(r#"{ "editor.tabSize": 3 }"#, cx);
    let other = r#"{ "editor.tabSize": 3, "agents.coordination": false }"#;
    for file in [other.to_owned(), other.replace(", ", ",\n")] {
        bench.writes(&file, cx);
        assert_eq!(bench.about(cx).held.len(), 1);
        let about = bench.about(cx);
        bench.does(cx, move |store| about.take_back(store));
        assert!(bench.about(cx).is_empty());
        assert_eq!(bench.value("agents.coordination", cx), Some(Value::Bool(true)));
        assert_eq!(bench.value("editor.tabSize", cx), Some(Value::Int(3)));
        let file = fs::read_to_string(bench.settings.read_with(cx, |it, _| it.file().to_owned()));
        assert!(!file.unwrap().contains("agents.coordination"));
    }
}

/// The window asks about it as about every security setting.
#[gpui::test]
fn the_window_asks_about_a_mark_that_went(cx: &mut TestAppContext) {
    let editing = app(cx);
    writes(&editing.settings, &format!("{{ {NO_PATTERN} }}"), cx);
    writes(&editing.settings, "{}", cx);
    let window = window(&editing, cx);
    let asked = question(window, cx).expect("it is asked about");
    assert_eq!(asked.title.to_string(), words::TITLE);
    answer(Some(1), &editing, window, cx);
    assert_eq!(editing.settings.read_with(cx, |it, _| it.marks()), Marks::NotRead);
    writes(&editing.settings, "{}", cx);
    while question(window, cx).is_some() {
        answer(Some(0), &editing, window, cx);
    }
    assert!(matches!(editing.settings.read_with(cx, |it, _| it.marks()), Marks::Read(_)));
}

/// Not even a file that nobody may read, or that is none.
#[gpui::test]
fn what_cannot_be_read_is_not_read(cx: &mut TestAppContext) {
    let platform = Platform::isolated(APP).unwrap();
    let folder = platform.folders().make(Folder::Settings).unwrap();
    fs::create_dir(folder.join("settings.json")).unwrap();
    let bench = Bench::of(platform, None, cx);
    assert_eq!(bench.marks(cx), Marks::NotRead);
    assert!(!folder.join("settings-confirmed.json").exists());
    let bench = bench.again(cx);
    assert_eq!(bench.marks(cx), Marks::NotRead);
    // Read once, it holds when it can't be any more.
    fs::remove_dir(folder.join("settings.json")).unwrap();
    bench.writes(r#"{ "editor.tabSize": 2 }"#, cx);
    assert!(matches!(bench.marks(cx), Marks::Read(_)));
    fs::remove_file(folder.join("settings.json")).unwrap();
    fs::create_dir(folder.join("settings.json")).unwrap();
    bench.settings.update(cx, Settings::reload);
    settle(&bench.settings, cx);
    assert_eq!(bench.value("editor.tabSize", cx), Some(Value::Int(2)));
    assert!(matches!(bench.marks(cx), Marks::Read(_)));
}

#[gpui::test]
fn an_open_file_and_the_terminals_follow(cx: &mut TestAppContext) {
    let editing = app(cx);
    let window = window(&editing, cx);
    let editor = window
        .update(cx, |it, _, cx| {
            document_of(it.front_item().unwrap()).unwrap().read(cx).editor().cloned().unwrap()
        })
        .unwrap();
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input("x");
    writes(
        &editing.settings,
        r#"{
            "editor.vimMode": true, "editor.fontSize": 20, "editor.fontFamily": "Menlo",
            "appearance.fontSize": 21, "appearance.cursorStyle": "underline",
            "appearance.theme": "Dracula"
        }"#,
        cx,
    );
    editor.read_with(cx, |it, _| {
        assert!(it.vim_mode().is_some());
        assert_eq!((it.look().font_size, &*it.look().font.family), (20.0, "Menlo"));
        assert_eq!(it.text().to_string(), "xone\ttwo\n");
    });
    // The configuration is read again on a thread of its own.
    let is_taken = |cx: &mut TestAppContext| {
        editing.configuration.read_with(cx, |it: &Configuration, _| {
            let color = it.settings().colors.background;
            it.settings().cursor == ghostty_vt::CursorShape::Underline
                && (color.r, color.g, color.b) == (0x28, 0x2a, 0x36)
        })
    };
    let begun = Instant::now();
    while !is_taken(cx) {
        assert!(begun.elapsed().as_secs() < 20);
        cx.run_until_parked();
    }
    // A file has the theme's colours, too, and its own letters still.
    cx.run_until_parked();
    editor.read_with(cx, |it, _| assert_eq!(it.look().font_size, 20.0));
}

/// As the Swift app writes them.
#[gpui::test]
fn what_goes_over_ghosttys(cx: &mut TestAppContext) {
    let bench = Bench::new(
        r#"{
            "appearance.fontFamily": "Menlo", "appearance.ligatures": false,
            "appearance.lineHeight": 10, "appearance.windowPadding": 4,
            "terminal.scrollbackMegabytes": 20, "terminal.copyOnSelect": "clipboard",
            "appearance.cursorBlink": false, "appearance.boldIsBright": true,
            "appearance.theme": "Nord", "appearance.themeLight": "Day"
        }"#,
        cx,
    );
    let lines = |cx: &mut TestAppContext| {
        let lines = bench.settings.read_with(cx, |it, _| it.over_ghostty());
        lines.into_iter().map(|(name, value)| format!("{name} = {value}")).collect::<Vec<_>>()
    };
    let has = lines(cx);
    for line in [
        "theme = Nord",
        "font-family = ",
        "font-family = Menlo",
        "font-feature = -calt",
        "font-feature = -liga",
        "font-feature = -dlig",
        "adjust-cell-height = 10%",
        "window-padding-x = 4",
        "window-padding-y = 4",
        "scrollback-limit = 20000000",
        "copy-on-select = clipboard",
        "cursor-style-blink = false",
        "bold-color = bright",
    ] {
        assert!(has.iter().any(|it| it == line), "{line}: {has:?}");
    }
    assert_eq!(has.len(), 13, "{has:?}");
    let place = |line: &str| has.iter().position(|it| it == line).unwrap();
    assert_eq!(place("font-family = ") + 1, place("font-family = Menlo"));
    bench.writes(
        r#"{
            "appearance.theme": "Nord", "appearance.themeLight": "Day",
            "appearance.followSystemAppearance": true
        }"#,
        cx,
    );
    assert_eq!(lines(cx), ["theme = light:Day,dark:Nord"]);
    // A name, and no file somewhere, whose lines may start a program.
    bench.writes(r#"{ "appearance.theme": "/tmp/theme" }"#, cx);
    assert_eq!(lines(cx), [""; 0]);
}

/// A person's dotfiles: the link stays one, and who may read it stays who could.
#[cfg(unix)]
#[gpui::test]
fn a_link_is_written_through(cx: &mut TestAppContext) {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let platform = Platform::isolated(APP).unwrap();
    let folder = platform.folders().make(Folder::Settings).unwrap();
    let dotfiles = platform.folders().make(Folder::Home).unwrap().join("dotfiles");
    fs::create_dir_all(&dotfiles).unwrap();
    let real = dotfiles.join("overterm.json");
    fs::write(&real, "{\n  // Mine.\n}\n").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    symlink(&real, folder.join("settings.json")).unwrap();
    let watched = Disk::new(&platform).folders();
    assert!(watched.contains(&dotfiles.canonicalize().unwrap()), "{watched:?}");
    let bench = Bench::of(platform, None, cx);
    bench.writes("{\n  // Mine.\n  \"terraform.productionPattern\": \"x\"\n}\n", cx);
    let held = bench.settings.read_with(cx, |it, _| it.now.about.clone());
    assert_eq!(held.held.len(), 1);
    bench.settings.update(cx, |it, cx| it.does(cx, move |store| held.take_back(store)));
    settle(&bench.settings, cx);
    let text = bench.text(cx);
    assert!(text.contains("// Mine.") && !text.contains("productionPattern"), "{text}");
    assert!(folder.join("settings.json").is_symlink());
    assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
}

/// What can't be taken back is said, and stays held.
#[cfg(unix)]
#[gpui::test]
fn a_file_that_cannot_be_written(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let editing = app(cx);
    let window = window(&editing, cx);
    writes(&editing.settings, PRODUCTION, cx);
    assert!(question(window, cx).is_some());
    let folder = editing.launch.platform.folders().path(Folder::Settings).to_owned();
    let may = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    may(0o500);
    let is_refused = fs::write(folder.join("probe"), "").is_err();
    answer(Some(1), &editing, window, cx);
    let said = window.update(cx, |it, _, _| it.corner_words()).unwrap();
    may(0o700);
    // Whoever runs this as root may write anywhere.
    if is_refused {
        assert!(said.expect("it is said").contains("couldn't be changed"));
        assert_eq!(class_of(&editing.settings, cx), None);
        assert!(question(window, cx).is_some(), "it is still to be answered");
    }
}

/// From the file to the key that is pressed, as the app starts and when the file is
/// another.
#[gpui::test]
fn the_keys_one_chose_are_the_ones_to_press(cx: &mut TestAppContext) {
    use overterm_editor::{Command, Servers};
    use overterm_field::chosen;

    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let launch = crate::isolated();
    let folders = launch.platform.folders().clone();
    let keys = folders.make(Folder::Settings).unwrap().join("keybindings.json");
    fs::write(&keys, r#"[{ "key": "ctrl+alt+x", "command": "editor.deleteLine" }]"#).unwrap();
    let file = folders.make(Folder::Home).unwrap().join("a.txt");
    fs::write(&file, "one\ntwo\nthree\nfour\n").unwrap();
    let nothing = overterm_platform::process::Environment::empty();
    let servers = Servers::new(&launch.platform, launch.processes.clone(), nothing);
    cx.update(|cx| {
        crate::open(launch, &Arc::new(servers), Some(Asked::File(file)), unbounded().1, cx)
    });
    cx.run_until_parked();
    let window = cx.windows()[0].downcast::<Workspace>().unwrap();
    let editor = window
        .update(cx, |it, _, cx| {
            document_of(it.front_item().unwrap()).unwrap().read(cx).editor().cloned().unwrap()
        })
        .unwrap();
    let begun = Instant::now();
    while editor.read_with(cx, |it, _| it.is_reading()) {
        assert!(begun.elapsed().as_secs() < 20);
        cx.run_until_parked();
    }
    let text = |cx: &mut TestAppContext| editor.read_with(cx, |it, _| it.text().to_string());
    let press = |keys: &'static str, cx: &mut TestAppContext| {
        VisualTestContext::from_window(window.into(), cx).simulate_keystrokes(keys);
        cx.run_until_parked();
    };
    press("ctrl-alt-x", cx);
    assert_eq!(text(cx), "two\nthree\nfour\n");
    let ours = Command::named("editor.deleteLine").unwrap().ours()[0];
    press(ours, cx);
    assert_eq!(text(cx), "two\nthree\nfour\n", "it is on the other key alone");

    let is_pinned = |cx: &mut TestAppContext| {
        window.update(cx, |it, _, _| it.tabs().selected().unwrap().is_pinned()).unwrap()
    };
    press("ctrl-alt-j", cx);
    assert!(!is_pinned(cx));
    let others = r#"[
        { "key": "ctrl+alt+j d", "command": "tabs.pin" },
        { "key": "ctrl+alt+shift+]", "command": "tabs.pin" }
    ]"#;
    let begun = Instant::now();
    while !cx.update(|cx| chosen::is_chosen("tabs.pin", cx)) {
        assert!(begun.elapsed().as_secs() < 30, "nobody heard of it");
        fs::write(&keys, others).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        cx.run_until_parked();
        cx.executor().advance_clock(HALF_WRITTEN);
        cx.run_until_parked();
    }
    press("ctrl-alt-j d", cx);
    assert!(is_pinned(cx));
    // With Shift the system tells of the other sign on the key.
    press("ctrl-alt-}", cx);
    assert!(!is_pinned(cx));
    // The other command has its own key again.
    press("ctrl-alt-x", cx);
    assert_eq!(text(cx), "two\nthree\nfour\n");
    press(ours, cx);
    assert_eq!(text(cx), "three\nfour\n");
}

#[gpui::test]
fn less_moves_where_the_person_or_the_system_says_so(cx: &mut TestAppContext) {
    let says = [("system", [false, false, true]), ("reduced", [true; 3]), ("full", [false; 3])];
    for (word, wanted) in says {
        let bench = Bench::new(&format!(r#"{{ "accessibility.motion": "{word}" }}"#), cx);
        let of = |system| bench.settings.read_with(cx, |it, _| it.reduces_motion(system));
        assert_eq!([None, Some(false), Some(true)].map(of), wanted, "{word}");
    }
}

#[gpui::test]
fn the_chrome_is_drawn_as_the_person_or_the_system_says(cx: &mut TestAppContext) {
    let contrast =
        [("system", [false, false, true]), ("high", [true; 3]), ("standard", [false; 3])];
    for (word, wanted) in contrast {
        let bench = Bench::new(&format!(r#"{{ "accessibility.contrast": "{word}" }}"#), cx);
        let of = |system| bench.settings.read_with(cx, |it, _| it.access_of(system, None));
        assert_eq!(
            [None, Some(false), Some(true)].map(|it| of(it).high_contrast),
            wanted,
            "{word}"
        );
    }
    let shapes = [("system", [false, false, true]), ("always", [true; 3])];
    for (word, wanted) in shapes {
        let bench = Bench::new(&format!(r#"{{ "accessibility.statusShapes": "{word}" }}"#), cx);
        let of = |system| bench.settings.read_with(cx, |it, _| it.access_of(None, system));
        assert_eq!([None, Some(false), Some(true)].map(|it| of(it).shapes), wanted, "{word}");
    }
}

/// Paler than Ghostty has one, and over all of the pane.
#[gpui::test]
fn a_picture_behind_the_text_is_as_the_settings_say(cx: &mut TestAppContext) {
    let lines = |file: &str, cx: &mut TestAppContext| {
        let bench = Bench::new(file, cx);
        let lines = bench.settings.read_with(cx, |it, _| it.over_ghostty());
        let lines = lines.into_iter().map(|(name, value)| format!("{name} = {value}"));
        lines.collect::<Vec<_>>()
    };
    let of = "background-image";
    let sea = r#"{ "appearance.backgroundImage": "/sea.png" }"#;
    let wanted =
        [format!("{of} = /sea.png"), format!("{of}-opacity = 0.25"), format!("{of}-fit = cover")];
    assert_eq!(lines(sea, cx), wanted);
    let own = r#"{ "appearance.backgroundImage": "/sea.png",
        "appearance.backgroundImageOpacity": 0.6, "appearance.backgroundImageFit": "none" }"#;
    let wanted =
        [format!("{of} = /sea.png"), format!("{of}-opacity = 0.6"), format!("{of}-fit = none")];
    assert_eq!(lines(own, cx), wanted);
}

#[gpui::test]
fn the_browser_reads_its_profiles_and_user_agent(cx: &mut TestAppContext) {
    let bench = Bench::new(
        r#"{
            "browser.profiles": { "5f0c9b0e-2d3a-4b1c-9e8f-0a1b2c3d4e5f": { "name": "Work", "color": "green" } },
            "browser.userAgent": "custom",
            "browser.userAgentCustom": " Mine/1.0 ",
            "browser.historyDays": 7,
            "browser.shieldsOff": ["ads.test"],
        }"#,
        cx,
    );
    bench.settings.read_with(cx, |it, _| {
        let names: Vec<String> = it.browser_profiles().into_iter().map(|it| it.name).collect();
        assert_eq!(names, ["Default", "Work"]);
        let wishes = it.browser();
        assert_eq!(wishes.user_agent, overterm_browser_column::UserAgentChoice::Custom);
        assert_eq!(wishes.user_agent_custom, " Mine/1.0 ");
        assert_eq!((wishes.history, wishes.history_days, wishes.downloads_ask), (true, 7, false));
        assert!(wishes.shields, "on by default");
        assert_eq!(wishes.shields_off, ["ads.test"]);
    });
}
