//! With a stand-in for terraform, as `overterm-terraform-run` has one for its own tests.

use std::fs;
use std::time::Instant;

use gpui::{TestAppContext, VisualTestContext, WindowHandle};
use overterm_terraform_run::session::Place;
use overterm_window::Workspace;

use super::*;
use crate::editing::Editing;
use crate::host::{First, document_of, workspace};

const STAND_IN: &str = "overterm-terraform-stand-in";

/// A checkout with one folder, an app, and what it takes for terraform.
struct Desk {
    editing: Editing,
    folder: PathBuf,
    bin: PathBuf,
}

/// A test that fails half way leaves no terraform running.
impl Drop for Desk {
    fn drop(&mut self) {
        self.editing.launch.processes.shutdown(std::time::Duration::from_millis(200));
    }
}

/// Where a build of the whole workspace puts it: above a test's own folder.
fn stand_in() -> Option<PathBuf> {
    let name = format!("{STAND_IN}{}", std::env::consts::EXE_SUFFIX);
    let test = std::env::current_exe().unwrap();
    let there = test.ancestors().skip(1).take(6).map(|it| it.join(&name)).find(|it| it.is_file());
    if there.is_none() {
        // `cargo test --workspace` builds it; this crate alone doesn't.
        eprintln!("not run: {STAND_IN} isn't built");
    }
    there
}

impl Desk {
    /// None where the stand-in isn't built.
    fn new(says: &[(&str, &str)], cx: &mut TestAppContext) -> Option<Self> {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let stand_in = stand_in()?;
        let launch = crate::isolated();
        let folders = launch.platform.folders().clone();
        let home = folders.make(Folder::Home).unwrap();
        let bin = home.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let program = bin.join(format!("terraform{}", std::env::consts::EXE_SUFFIX));
        // Linux starts no program that is open for writing, and a copy may still be, in
        // a child that another test starts.
        if !(cfg!(target_os = "linux") && fs::hard_link(&stand_in, &program).is_ok()) {
            fs::copy(&stand_in, &program).unwrap();
        }
        for (file, text) in says {
            fs::write(bin.join(file), text).unwrap();
        }
        let settings = serde_json::json!({ "terraform.path": program }).to_string();
        let own = folders.make(Folder::Settings).unwrap();
        fs::write(own.join("settings.json"), settings).unwrap();
        let checkout = home.join("shop");
        let folder = checkout.join("live");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir(checkout.join(".git")).unwrap();
        let editing = cx.update(|cx| Editing::isolated_in(launch, cx));
        Some(Self { editing, folder, bin })
    }

    fn says(&self, file: &str, text: &str) {
        fs::write(self.bin.join(file), text).unwrap();
    }

    fn open(
        &self,
        name: &str,
        text: &str,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<Workspace>, Entity<EditorPane>) {
        let file = self.folder.join(name);
        fs::write(&file, text).unwrap();
        let is_served = Servers::starts_providers(&file);
        let first = First::File(file);
        let window = cx.add_window(|window, cx| workspace(&self.editing, first, window, cx));
        cx.run_until_parked();
        let editor = window.update(cx, |it, _, cx| {
            document_of(it.front_item().unwrap()).unwrap().read(cx).editor().cloned().unwrap()
        });
        let editor = editor.unwrap();
        until("it is read", cx, |cx| !editor.read_with(cx, |it, _| it.is_reading()));
        // Nor is there a server here, which is known once it was looked whether one may
        // start.
        let is_looked = |it: &Terraforms| {
            let of = it.served.get(&self.folder);
            !is_served
                || of.is_some_and(|it| it.looked.is_some() && it.looking.is_none() && !it.is_now)
        };
        until("it is looked at", cx, |cx| {
            self.editing.terraforms.read_with(cx, |it, _| is_looked(it))
                && !editor.read_with(cx, |it, _| it.is_served())
        });
        (window, editor)
    }

    /// In the checkout, with nothing of whoever runs this.
    fn git(&self, words: &[&str]) -> bool {
        let mut git = std::process::Command::new("git");
        let git = git.args(words).current_dir(self.folder.parent().unwrap());
        git.env("HOME", self.editing.launch.platform.folders().path(Folder::Home));
        git.env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", "");
        git.output().is_ok_and(|it| it.status.success())
    }

    /// Whether the checkout is a real one now.
    fn has_git(&self) -> bool {
        fs::remove_dir(self.folder.parent().unwrap().join(".git")).unwrap();
        let has = self.git(&["init", "--quiet"]);
        if !has {
            eprintln!("not run: there is no git");
        }
        has
    }

    /// The repository has a provider in this folder of it.
    fn brings(&self, folder: &str, provider: &str) {
        let at = self.folder.parent().unwrap().join(folder).join(".terraform/x/provider");
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(&at, provider).unwrap();
        assert!(self.git(&["add", "--force", folder]));
    }

    /// The stand-in as terraform-ls, which says nothing and goes on. What counts is that it
    /// is started.
    fn has_server(&self, cx: &TestAppContext) {
        self.says("serve.hangs", "");
        let program = self.bin.join(format!("terraform{}", std::env::consts::EXE_SUFFIX));
        let servers = self.editing.terraforms.read_with(cx, |it, _| it.servers.clone());
        servers.set_program("terraform", Some((program, vec!["serve".to_owned()])));
    }

    /// Until it is known whether all that is there is formatted.
    fn is_checked(&self, cx: &mut TestAppContext) -> bool {
        let passes = |cx: &TestAppContext| {
            self.editing.terraforms.read_with(cx, |it, _| {
                let scope = it.modules.get(&self.folder)?.scope.as_ref()?;
                it.scopes.get(scope).filter(|it| it.asking.is_none())?.passes
            })
        };
        until("fmt -check ends", cx, |cx| passes(cx).is_some());
        passes(cx).unwrap()
    }

    fn says_now(&self, cx: &TestAppContext) -> Says {
        let says = |it: &Terraforms| it.modules.get(&self.folder).map(|it| it.says.clone());
        self.editing.terraforms.read_with(cx, |it, _| says(it)).unwrap_or_default()
    }

    /// What was asked of the stand-in, of these words.
    fn count(&self, word: &str) -> usize {
        let place = |number: usize| self.bin.join("calls").join(number.to_string());
        let calls = (0..).map_while(|number| fs::read_to_string(place(number)).ok());
        calls.filter(|it| it.contains(&format!("argument {word}\n"))).count()
    }
}

#[track_caller]
fn until(what: &str, cx: &mut TestAppContext, is_so: impl Fn(&mut TestAppContext) -> bool) {
    let begun = Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed().as_secs() < 30, "{what}");
        cx.run_until_parked();
    }
}

/// Types at the text's beginning and saves it.
fn save(
    typed: &str,
    window: WindowHandle<Workspace>,
    pane: &Entity<EditorPane>,
    cx: &mut TestAppContext,
) {
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    if !typed.is_empty() {
        inside.simulate_input(typed);
    }
    let saved = Rc::new(std::cell::Cell::new(None));
    let tells = saved.clone();
    window
        .update(cx, |_, window, cx| {
            let saves = pane.update(cx, |pane, cx| pane.save(window, cx));
            cx.spawn(async move |_, _| tells.set(Some(saves.await))).detach();
        })
        .unwrap();
    until("it is saved", cx, |_| saved.get().is_some());
    assert_eq!(saved.get(), Some(true));
}

fn wrong(file: &str, line: usize) -> String {
    let place = |column: usize| serde_json::json!({ "line": line, "column": column, "byte": 0 });
    serde_json::json!({
        "format_version": "1.0", "valid": false, "error_count": 1, "warning_count": 0,
        "diagnostics": [{
            "severity": "error", "summary": "Unsupported argument", "detail": "No b here.",
            "range": { "filename": file, "start": place(1), "end": place(2) }
        }]
    })
    .to_string()
}

const RIGHT: &str = r#"{ "format_version": "1.0", "valid": true, "diagnostics": [] }"#;
const NO_INIT: &str = r#"{ "format_version": "1.0", "valid": false, "diagnostics": [
    { "severity": "error", "summary": "Missing required provider", "detail": "run terraform init" }
] }"#;

#[test]
fn whose_files_they_are() {
    let of = |name: &str| (is_validated(Path::new(name)), is_formatted(Path::new(name)));
    for name in ["main.tf", "/a/dev.TFVARS", "a.tofu", "tests/a.tftest.hcl"] {
        assert_eq!(of(name), (true, true), "{name}");
    }
    assert_eq!(of("a.tfmock.hcl"), (false, true));
    for name in [".terraform.lock.hcl", "terragrunt.hcl", "terraform.tfstate", "tf", "a.tf.bak"] {
        assert_eq!(of(name), (false, false), "{name}");
    }
}

#[test]
fn what_validate_says() {
    let says = |json: &str| read(Validation::read(json.as_bytes()).unwrap());
    assert_eq!(says(RIGHT), (Says::Valid, BTreeMap::new()));
    let (stands, found) = says(NO_INIT);
    assert_eq!(stands, Says::NeedsInit("Missing required provider".into()));
    assert!(found.is_empty(), "nothing can be said of its code");
    let (stands, found) = says(&wrong("../net/a.tf", 3));
    assert_eq!((stands, found.len()), (Says::Wrong(1, 0), 1));
    assert_eq!(Says::Wrong(1, 2).words().0, "1 error, 2 warnings");
    assert_eq!(Says::Wrong(0, 1).words().0, "1 warning");
    assert_eq!(plain(Path::new("a/b/../net/./c.tf")), Path::new("a/net/c.tf"));
}

/// Formatted with a save where all the checkout is, and by command anywhere.
#[gpui::test]
fn a_save_formats_where_all_is_formatted(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[("validate.stdout", RIGHT)], cx) else { return };
    let (window, pane) = desk.open("main.tf", "a=1\n", cx);
    assert!(desk.is_checked(cx));
    desk.says("fmt.stdout", "a = 1\n");
    save("x", window, &pane, cx);
    let written = || fs::read_to_string(desk.folder.join("main.tf")).unwrap();
    assert_eq!(written(), "a = 1\n");
    until("validated", cx, |cx| desk.says_now(cx) == Says::Valid);
}

#[gpui::test]
fn a_save_leaves_a_checkout_that_isnt(cx: &mut TestAppContext) {
    let says = [("fmt.exit", "3"), ("fmt.stdout", "live/main.tf\n"), ("validate.stdout", RIGHT)];
    let Some(desk) = Desk::new(&says, cx) else { return };
    let (window, pane) = desk.open("main.tf", "a=1\n", cx);
    assert!(!desk.is_checked(cx));
    save("x", window, &pane, cx);
    assert_eq!(fs::read_to_string(desk.folder.join("main.tf")).unwrap(), "xa=1\n");
    // By command it is formatted, and the checkout is asked about again.
    desk.says("fmt.exit", "0");
    desk.says("fmt.stdout", "a = 1\n");
    let format = overterm_editor::Command::named("editor.format").unwrap();
    VisualTestContext::from_window(window.into(), cx)
        .update(|window, cx| window.dispatch_action(format.action(), cx));
    let text = |cx: &TestAppContext| pane.read_with(cx, |it, _| it.text().to_string());
    until("formatted", cx, |cx| text(cx) == "a = 1\n");
    until("asked again", cx, |cx| desk.is_checked(cx));
}

#[gpui::test]
fn what_is_wrong_is_said_at_its_line(cx: &mut TestAppContext) {
    let says = [("validate.stdout", &*wrong("main.tf", 2))];
    let Some(desk) = Desk::new(&says, cx) else { return };
    let (window, pane) = desk.open("main.tf", "a = 1\nb = 2\n", cx);
    save("#", window, &pane, cx);
    until("found", cx, |cx| desk.says_now(cx) == Says::Wrong(1, 0));
    let found = |cx: &mut TestAppContext| {
        pane.read_with(cx, |it, _| it.problems().next().map(|it| (it.0, it.1.to_owned())))
    };
    assert_eq!(found(cx), Some((2, "Unsupported argument: No b here.".into())));
    let terraforms = &desk.editing.terraforms;
    let pressed = pane.read_with(cx, |it, cx| terraforms.read(cx).press(it));
    let file = desk.folder.join("main.tf");
    assert_eq!(pressed, Pressed::Goes(Target::Line { file, line: 2, column: Some(1) }));
    // Edited while it runs, the text is another than was read.
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input("x");
    assert_eq!(found(cx), None);
    // In a file that is opened after it, too.
    desk.says("validate.stdout", &wrong("net.tf", 1));
    save("", window, &pane, cx);
    until("again", cx, |_| desk.count("validate") == 2);
    until("found there", cx, |cx| desk.says_now(cx) == Says::Wrong(1, 0));
    assert_eq!(found(cx), None);
    let (_, net) = desk.open("net.tf", "c = 3\n", cx);
    cx.run_until_parked();
    assert_eq!(net.read_with(cx, |it, _| it.problems().count()), 1);
    // All is well again.
    desk.says("validate.stdout", RIGHT);
    save("y", window, &pane, cx);
    until("valid", cx, |cx| desk.says_now(cx) == Says::Valid);
    assert_eq!(net.read_with(cx, |it, _| it.problems().count()), 0);
}

/// Said once; only a person has it looked at again.
#[gpui::test]
fn a_folder_that_needs_an_init(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[("validate.stdout", NO_INIT)], cx) else { return };
    let (window, pane) = desk.open("main.tf", "a = 1\n", cx);
    save("#", window, &pane, cx);
    let needs = Says::NeedsInit("Missing required provider".into());
    until("said", cx, |cx| desk.says_now(cx) == needs);
    save("#", window, &pane, cx);
    cx.run_until_parked();
    assert_eq!((desk.says_now(cx), desk.count("validate")), (needs, 1));
    let terraforms = &desk.editing.terraforms;
    let pressed = pane.read_with(cx, |it, cx| terraforms.read(cx).press(it));
    assert_eq!(pressed, Pressed::Type(desk.folder.clone(), "terraform init"));
    desk.says("validate.stdout", RIGHT);
    // What isn't saved is saved for it, and that is one run.
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input("#");
    let asks = overterm_editor::Command::named("terraform.validate").unwrap();
    inside.update(|window, cx| window.dispatch_action(asks.action(), cx));
    until("valid", cx, |cx| desk.says_now(cx) == Says::Valid);
    cx.run_until_parked();
    assert_eq!(desk.count("validate"), 2);
    assert!(!pane.read_with(cx, |it, _| it.is_unsaved()));
    assert_eq!(desk.count("init"), 0, "nobody runs one");
}

/// A provider that came with the repository starts when somebody says so, that one and
/// no other.
#[gpui::test]
fn providers_that_the_repository_brings(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[("validate.stdout", RIGHT)], cx) else { return };
    if !desk.has_git() {
        return;
    }
    let (window, pane) = desk.open("main.tf", "a = 1\n", cx);
    // One that an init fetched: nobody has to be asked.
    let provider = desk.folder.join(".terraform/providers/x/provider");
    fs::create_dir_all(provider.parent().unwrap()).unwrap();
    fs::write(&provider, "one").unwrap();
    save("#", window, &pane, cx);
    until("valid", cx, |cx| desk.says_now(cx) == Says::Valid);
    assert_eq!(desk.count("validate"), 1);

    assert!(desk.git(&["add", "--force", "live"]));
    save("#", window, &pane, cx);
    until("said", cx, |cx| desk.says_now(cx) == Says::Carries);
    // terraform-ls would start it too, so it is one question for both.
    until("both", cx, |cx| pane.read_with(cx, |it, _| it.awaits_yes()));
    assert!(!cx.has_pending_prompt(), "a save asks nothing");
    let asks = |cx: &mut TestAppContext| {
        let validate = overterm_editor::Command::named("terraform.validate").unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, cx| window.dispatch_action(validate.action(), cx));
        until("asked", cx, |cx| cx.has_pending_prompt());
    };
    asks(cx);
    let (question, detail) = cx.pending_prompt().unwrap();
    assert!(question.contains("came with the repository"), "{question}");
    let place = ["shop", "live", ".terraform"].join(std::path::MAIN_SEPARATOR_STR);
    assert!(detail.contains(&format!("in {place}, and 1 file there")), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!((desk.says_now(cx), desk.count("validate")), (Says::Carries, 1));
    asks(cx);
    cx.simulate_prompt_answer("Start");
    until("valid", cx, |cx| desk.says_now(cx) == Says::Valid);
    // For what is there, a save is their word from now on.
    save("#", window, &pane, cx);
    until("again", cx, |_| desk.count("validate") == 3);
    until("valid", cx, |cx| desk.says_now(cx) == Says::Valid);
    // Another in its place, from the repository or by whoever writes over it.
    fs::write(&provider, "another").unwrap();
    save("#", window, &pane, cx);
    until("said", cx, |cx| desk.says_now(cx) == Says::Carries);
    assert_eq!(desk.count("validate"), 3);
}

/// terraform-ls starts the providers of every folder in the checkout, so it waits for
/// those of another than the one that is open; and one yes is for it and for validate.
#[gpui::test]
fn the_server_waits_for_the_same_yes(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[("validate.stdout", RIGHT)], cx) else { return };
    if !desk.has_git() {
        return;
    }
    desk.brings("other", "one");
    let waits = |pane: &Entity<EditorPane>, cx: &TestAppContext| {
        pane.read_with(cx, |it, _| it.awaits_yes())
    };
    let (window, pane) = desk.open("main.tf", "a = 1\n", cx);
    assert!(waits(&pane, cx));
    // Validate has to do with its own folder alone.
    save("#", window, &pane, cx);
    until("valid", cx, |cx| desk.says_now(cx) == Says::Valid);
    assert!(waits(&pane, cx));
    // A press on what the foot says of the server.
    let presses = |cx: &mut TestAppContext| {
        pane.update(cx, |_, cx| cx.emit(EditorEvent::AllowServer));
        until("asked", cx, |cx| cx.has_pending_prompt());
        cx.pending_prompt().unwrap().1
    };
    let detail = presses(cx);
    let place = ["shop", "other", ".terraform"].join(std::path::MAIN_SEPARATOR_STR);
    assert!(detail.contains(&format!("in {place}, and 1 file there")), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(waits(&pane, cx));
    presses(cx);
    cx.simulate_prompt_answer("Start");
    until("it may", cx, |cx| !waits(&pane, cx));

    // Another file, once the folder itself brings one: that is looked at again.
    desk.brings("live", "one");
    let (window, net) = desk.open("net.tf", "b = 2\n", cx);
    assert!(waits(&net, cx));
    save("#", window, &net, cx);
    until("said", cx, |cx| desk.says_now(cx) == Says::Carries);
    let validate = overterm_editor::Command::named("terraform.validate").unwrap();
    VisualTestContext::from_window(window.into(), cx)
        .update(|window, cx| window.dispatch_action(validate.action(), cx));
    until("asked", cx, |cx| cx.has_pending_prompt());
    let detail = cx.pending_prompt().unwrap().1;
    let [live, other] =
        ["live", "other"].map(|it| ["shop", it, ".terraform"].join(std::path::MAIN_SEPARATOR_STR));
    assert!(detail.contains(&format!("in {live}, {other}, and 2 files")), "{detail}");
    cx.simulate_prompt_answer("Start");
    until("both", cx, |cx| desk.says_now(cx) == Says::Valid && !waits(&net, cx));
}

/// The yes is to what the question said, and what is there by then is another.
#[gpui::test]
fn a_provider_that_comes_while_the_question_stands(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[], cx) else { return };
    if !desk.has_git() {
        return;
    }
    desk.has_server(cx);
    desk.brings("other", "one");
    let (_window, pane) = desk.open("main.tf", "a = 1\n", cx);
    pane.update(cx, |_, cx| cx.emit(EditorEvent::AllowServer));
    until("asked", cx, |cx| cx.has_pending_prompt());
    desk.brings("other", "another");
    cx.simulate_prompt_answer("Start");
    until("asked once more", cx, |cx| cx.has_pending_prompt());
    assert!(pane.read_with(cx, |it, _| it.awaits_yes()));
    assert_eq!(desk.count("serve"), 0);
    cx.simulate_prompt_answer("Start");
    until("it starts", cx, |_| desk.count("serve") == 1);
    assert!(!cx.has_pending_prompt());
}

/// It would start what it finds, any moment.
#[gpui::test]
fn a_provider_that_comes_while_the_server_runs(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[], cx) else { return };
    if !desk.has_git() {
        return;
    }
    desk.has_server(cx);
    let running = || desk.editing.launch.processes.running().len();
    let file = desk.folder.join("main.tf");
    fs::write(&file, "a = 1\n").unwrap();
    let first = First::File(file);
    let window = cx.add_window(|window, cx| workspace(&desk.editing, first, window, cx));
    until("it starts", cx, |_| desk.count("serve") == 1);
    let pane = window.update(cx, |it, _, cx| {
        document_of(it.front_item().unwrap()).unwrap().read(cx).editor().cloned().unwrap()
    });
    let pane = pane.unwrap();
    let waits = |cx: &mut TestAppContext| pane.read_with(cx, |it, _| it.awaits_yes());
    assert!(!waits(cx));
    for (provider, starts) in [("one", 2), ("another", 3)] {
        desk.brings("other", provider);
        until("it is ended", cx, |cx| waits(cx) && running() == 0);
        assert!(!cx.has_pending_prompt(), "nobody is asked before they want it");
        pane.update(cx, |_, cx| cx.emit(EditorEvent::AllowServer));
        until("asked", cx, |cx| cx.has_pending_prompt());
        cx.simulate_prompt_answer("Start");
        until("it starts again", cx, |_| desk.count("serve") == starts);
    }
    assert!(!waits(cx));
}

/// A save asks nothing, and a press while it is at work is still one.
#[gpui::test]
fn validate_pressed_while_a_saves_runs(cx: &mut TestAppContext) {
    let says = [("validate.stdout", RIGHT), ("validate.then", "")];
    let Some(desk) = Desk::new(&says, cx) else { return };
    if !desk.has_git() {
        return;
    }
    let (window, pane) = desk.open("main.tf", "a = 1\n", cx);
    save("#", window, &pane, cx);
    until("it runs", cx, |_| desk.bin.join("validate.ready").exists());
    desk.brings("live", "one");
    pane.update(cx, |_, cx| cx.emit(EditorEvent::Validate));
    cx.run_until_parked();
    desk.says("validate.go", "");
    until("asked", cx, |cx| cx.has_pending_prompt());
    assert_eq!(desk.count("validate"), 1);
    cx.simulate_prompt_answer("Start");
    until("valid", cx, |cx| desk.says_now(cx) == Says::Valid);
    assert_eq!(desk.count("validate"), 2);
}

/// There is a repository, and git doesn't answer.
#[gpui::test]
fn nobody_can_say_whose_they_are(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[("validate.stdout", RIGHT)], cx) else { return };
    fs::create_dir(desk.folder.join(".terraform")).unwrap();
    let (window, pane) = desk.open("main.tf", "a = 1\n", cx);
    save("#", window, &pane, cx);
    until("said", cx, |cx| desk.says_now(cx) == Says::Carries);
    assert_eq!(desk.count("validate"), 0);
    // With none around it there is nobody who could have brought them.
    fs::remove_dir(desk.folder.parent().unwrap().join(".git")).unwrap();
    save("#", window, &pane, cx);
    until("valid", cx, |cx| desk.says_now(cx) == Says::Valid);
}

/// Nothing is found, looked for or started with Terraform switched off.
#[gpui::test]
fn switched_off(cx: &mut TestAppContext) {
    let Some(mut desk) = Desk::new(&[("validate.stdout", RIGHT)], cx) else { return };
    let file = desk.editing.settings.read_with(cx, |it, _| it.file().to_owned());
    fs::write(&file, r#"{ "terraform.enabled": false }"#).unwrap();
    let launch = desk.editing.launch.clone();
    fs::remove_file(file.with_file_name("settings-confirmed.json")).unwrap();
    desk.editing = cx.update(|cx| Editing::isolated_in(launch, cx));
    let (window, pane) = desk.open("main.tf", "a = 1\n", cx);
    save("#", window, &pane, cx);
    let asks = overterm_editor::Command::named("terraform.validate").unwrap();
    VisualTestContext::from_window(window.into(), cx)
        .update(|window, cx| window.dispatch_action(asks.action(), cx));
    cx.run_until_parked();
    assert_eq!((desk.count("validate"), desk.count("fmt")), (0, 0));
    assert_eq!(desk.says_now(cx), Says::Nothing);
}

/// Chosen in the menu. An init holds nothing up: it is only said, where something is asked.
#[gpui::test]
fn a_quit_says_which_init_ends_with_it(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[("init.then", "")], cx) else { return };
    fs::write(desk.folder.join("main.tf"), "resource \"acme_disk\" \"a\" {}\n").unwrap();
    // With a shell there is a question.
    let first = First::Terminal(Some(desk.folder.clone()));
    let window = cx.add_window(|window, cx| workspace(&desk.editing, first, window, cx));
    let terraforms = desk.editing.terraforms.clone();
    cx.update(|cx| {
        crate::menu_bar::answer(true, cx);
        asks_before_a_close(&terraforms, &desk.editing.panes, cx);
    });
    let session = terraforms.read_with(cx, |it, _| it.session().clone());
    let finds = terraforms.read_with(cx, |it, cx| it.finds(&desk.folder, cx));
    let home = terraforms.read_with(cx, |it, _| it.home.clone());
    let root = root_at(&desk.folder, &home).unwrap();
    let place = Place {
        checkout: desk.folder.parent().unwrap().to_owned(),
        root: "live".to_owned(),
        workspace: "default".to_owned(),
    };
    let init = futures::executor::block_on(async {
        session.init(&finds.await.unwrap(), &root, place, &[], Box::new(|| Ok(None))).await.unwrap()
    });
    until("the init runs", cx, |_| desk.bin.join("init.ready").exists());

    let quits = |cx: &mut TestAppContext| {
        let app = crate::menu_bar::menus().remove(0);
        let line = app.items.into_iter().find_map(|it| match it {
            gpui::MenuItem::Action { name, action, .. } if name == "Quit Overterm" => Some(action),
            _ => None,
        });
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.update(|window, cx| window.dispatch_action(line.unwrap(), cx));
        until("it is asked", cx, |cx| {
            assert!(window.update(cx, |_, _, _| ()).is_ok(), "its window is gone");
            cx.has_pending_prompt()
        });
        let (title, detail) = cx.pending_prompt().unwrap();
        assert_eq!(title, "Quit Overterm?");
        cx.simulate_prompt_answer("Cancel");
        // It hears of that only now. While it asks, another press is none.
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt(), "the app stays");
        detail
    };
    let detail = quits(cx);
    assert!(detail.contains("An init of live is on its way, and ends with Overterm"), "{detail}");
    assert!(!init.is_over(), "nobody has quit");
    desk.says("init.go", "");
    until("it is over", cx, |_| init.is_over());
    assert!(!quits(cx).contains("An init"));
}

// The bar under the text.

/// Whether something of the bar is drawn.
fn is_drawn(what: &'static str, window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> bool {
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.update(|window, _| window.refresh());
    inside.run_until_parked();
    inside.debug_bounds(what).is_some_and(|it| it.size.width > gpui::px(0.0))
}

#[track_caller]
fn click(what: &'static str, window: WindowHandle<Workspace>, cx: &mut TestAppContext) {
    until(what, cx, |cx| is_drawn(what, window, cx));
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    let there = inside.debug_bounds(what).unwrap().center();
    inside.simulate_click(there, gpui::Modifiers::default());
    inside.run_until_parked();
}

fn marks(pane: &Entity<EditorPane>, cx: &TestAppContext) -> Vec<(usize, String)> {
    pane.read_with(cx, |it, _| it.problems().map(|it| (it.0, it.1.to_owned())).collect())
}

/// Its buttons do what the commands do, and it is under Terraform's files alone.
#[gpui::test]
fn the_bar_validates_formats_and_says_how_it_stands(cx: &mut TestAppContext) {
    let says = [("validate.stdout", &*wrong("main.tf", 2))];
    let Some(desk) = Desk::new(&says, cx) else { return };
    let (window, pane) = desk.open("main.tf", "a=1\nb = 2\n", cx);
    assert!(desk.is_checked(cx));
    until("it says that a save formats", cx, |cx| is_drawn("terraform note", window, cx));
    assert!(!is_drawn("terraform state", window, cx), "nobody has asked yet");

    // What isn't saved is saved for it.
    VisualTestContext::from_window(window.into(), cx).simulate_input("#");
    click("terraform validate", window, cx);
    until("found", cx, |cx| desk.says_now(cx) == Says::Wrong(1, 0));
    assert_eq!(marks(&pane, cx), [(2, "Unsupported argument: No b here.".to_owned())]);
    assert!(!pane.read_with(cx, |it, _| it.is_unsaved()));
    assert!(is_drawn("terraform why", window, cx));
    // A press goes to what is wrong.
    let caret = |cx: &TestAppContext| pane.read_with(cx, |it, cx| it.selections(cx)[0].start);
    assert!(caret(cx) < 4);
    click("terraform state", window, cx);
    until("it goes there", cx, |cx| caret(cx) == 5);

    desk.says("fmt.stdout", "a = 1\nb = 2\n");
    click("terraform format", window, cx);
    let text = |cx: &TestAppContext| pane.read_with(cx, |it, _| it.text().to_string());
    until("formatted", cx, |cx| text(cx) == "a = 1\nb = 2\n");
    assert!(pane.read_with(cx, |it, _| it.is_unsaved()), "no file is written");
    assert_eq!(marks(&pane, cx), [], "the text is another");

    let notes = desk.folder.join("notes.txt");
    fs::write(&notes, "a\n").unwrap();
    let other = First::File(notes);
    let other = cx.add_window(|window, cx| workspace(&desk.editing, other, window, cx));
    cx.run_until_parked();
    assert!(!is_drawn("terraform bar", other, cx));
}

/// Typed in a terminal and not run.
#[gpui::test]
fn the_bar_offers_the_init_that_is_needed(cx: &mut TestAppContext) {
    let Some(desk) = Desk::new(&[("validate.stdout", NO_INIT)], cx) else { return };
    let (window, _pane) = desk.open("main.tf", "a = 1\n", cx);
    assert!(!is_drawn("terraform init", window, cx));
    click("terraform validate", window, cx);
    until("said", cx, |cx| matches!(desk.says_now(cx), Says::NeedsInit(_)));
    assert!(!is_drawn("terraform why", window, cx), "there is nothing to ask");
    let tabs = |cx: &mut TestAppContext| window.update(cx, |it, _, _| it.tabs().iter().count());
    let before = tabs(cx).unwrap();
    click("terraform init", window, cx);
    until("a terminal opens", cx, |cx| tabs(cx).unwrap() == before + 1);
    assert_eq!(desk.count("init"), 0, "nobody runs one");
}

/// What an agent would be told has no secret in it, and it is shown before any is asked.
#[gpui::test]
fn the_bar_asks_why(cx: &mut TestAppContext) {
    let secret = "AKIAIOSFODNN7EXAMPLE";
    let found = wrong("main.tf", 2).replace("No b here.", &format!("key = {secret}"));
    let Some(desk) = Desk::new(&[("validate.stdout", &*found)], cx) else { return };
    let (window, _pane) = desk.open("main.tf", "a = 1\nb = 2\n", cx);
    click("terraform validate", window, cx);
    until("found", cx, |cx| desk.says_now(cx) == Says::Wrong(1, 0));

    let found = desk.editing.terraforms.read_with(cx, |it, _| {
        it.modules[&desk.folder].found.values().flatten().cloned().collect::<Vec<_>>()
    });
    let (terraform, folder) = (desk.editing.terraform.clone(), desk.folder.clone());
    let brief = Rc::new(std::cell::RefCell::new(None));
    let tells = brief.clone();
    cx.update(|cx| {
        let puts = overterm_terraform_view::why_invalid(&terraform, folder, found, cx);
        cx.spawn(async move |_| *tells.borrow_mut() = Some(puts.await)).detach();
    });
    until("it is put together", cx, |_| brief.borrow().is_some());
    let brief = brief.take().unwrap().unwrap();
    assert!(brief.subject.contains("terraform validate in live"), "{}", brief.subject);
    assert!(brief.text.contains("Unsupported argument"), "{}", brief.text);
    assert!(!format!("{brief:?}").contains(secret), "{brief:?}");
    let all = format!("{} {}", brief.text, brief.question);
    assert!(all.contains("Don't run init, plan or apply"), "{all}");

    click("terraform why", window, cx);
    until("it is shown", cx, |cx| window.update(cx, |it, _, _| it.has_sheet()).unwrap());
}

const TEST_FILE: &str = "mock_provider \"acme\" {}\nrun \"plans\" {\n  command = plan\n}\n# ş\n";
const TEST_FAILED: &str = r#"{"type":"test_abstract","test_abstract":{"net.tftest.hcl":["plans"]}}
{"type":"test_run","test_run":{"path":"net.tftest.hcl","run":"plans","status":"fail"},"@testfile":"net.tftest.hcl","@testrun":"plans"}
{"type":"diagnostic","diagnostic":{"severity":"error","summary":"Test assertion failed","detail":"too small","range":{"filename":"net.tftest.hcl","start":{"line":3,"column":3},"end":{"line":3,"column":9}}},"@testfile":"net.tftest.hcl","@testrun":"plans"}
{"type":"test_summary","test_summary":{"status":"fail","passed":0,"failed":1,"errored":0,"skipped":0}}
"#;

impl Desk {
    /// As a test that somebody else began: an agent, or the place for plans.
    fn tests(&self, cx: &TestAppContext) -> overterm_terraform_run::session::TestRun {
        let terraforms = &self.editing.terraforms;
        let session = terraforms.read_with(cx, |it, _| it.session().clone());
        let finds = terraforms.read_with(cx, |it, cx| it.finds(&self.folder, cx));
        let home = terraforms.read_with(cx, |it, _| it.home.clone());
        let checkout = Checkout::open(self.folder.parent().unwrap(), &home).unwrap();
        let root = checkout.root("live").unwrap();
        let place = Place {
            checkout: checkout.top().to_owned(),
            root: "live".to_owned(),
            workspace: "default".to_owned(),
        };
        futures::executor::block_on(async {
            let terraform = finds.await.unwrap();
            let nothing = BTreeSet::new();
            session.test(&terraform, &root, &checkout, place, None, &nothing).await.unwrap()
        })
    }
}

/// Beside what validate has, until the text is another or the root is tested again.
#[gpui::test]
fn a_tests_failures_stand_at_their_lines(cx: &mut TestAppContext) {
    let says = [
        ("test.stdout", TEST_FAILED),
        ("test.exit", "1"),
        ("fmt.exit", "3"),
        ("fmt.stdout", "live/net.tftest.hcl\n"),
        ("validate.stdout", &*wrong("net.tftest.hcl", 1)),
    ];
    let Some(desk) = Desk::new(&says, cx) else { return };
    fs::write(desk.folder.join("main.tf"), "resource \"acme_disk\" \"a\" {}\n").unwrap();
    let (window, pane) = desk.open("net.tftest.hcl", TEST_FILE, cx);
    let failed = (3, "Test assertion failed: too small".to_owned());
    let invalid = (1, "Unsupported argument: No b here.".to_owned());

    desk.tests(cx);
    until("its failure is marked", cx, |cx| marks(&pane, cx) == [failed.clone()]);
    click("terraform validate", window, cx);
    until("found", cx, |cx| desk.says_now(cx) == Says::Wrong(1, 0));
    assert_eq!(marks(&pane, cx), [invalid.clone(), failed.clone()]);
    // In a pane that is opened after it, too: its text is the one that was read.
    let other = First::File(desk.folder.join("net.tftest.hcl"));
    let other = cx.add_window(|window, cx| workspace(&desk.editing, other, window, cx));
    cx.run_until_parked();
    let later = other.update(cx, |it, _, cx| {
        document_of(it.front_item().unwrap()).unwrap().read(cx).editor().cloned().unwrap()
    });
    let later = later.unwrap();
    until("there too", cx, |cx| marks(&later, cx).contains(&failed));

    // An edit takes them, and a test that ends then says nothing of an unsaved text.
    VisualTestContext::from_window(window.into(), cx).simulate_input(" ");
    assert_eq!(marks(&pane, cx), []);
    let run = desk.tests(cx);
    until("it is over", cx, |_| run.is_over());
    let terraforms = desk.editing.terraforms.clone();
    let last = |cx: &mut TestAppContext| {
        terraforms.read_with(cx, |it, _| it.tested.values().next().map(|it| it.began))
    };
    until("it is heard of", cx, |cx| last(cx) == Some(run.began()));
    cx.run_until_parked();
    assert_eq!(marks(&pane, cx), []);

    // Passed, they are gone wherever they stood.
    save("", window, &pane, cx);
    until("validated", cx, |cx| marks(&pane, cx).contains(&invalid));
    desk.tests(cx);
    until("marked again", cx, |cx| marks(&pane, cx).contains(&failed));
    desk.says(
        "test.stdout",
        "{\"type\":\"test_summary\",\"test_summary\":{\"status\":\"pass\"}}\n",
    );
    desk.says("test.exit", "0");
    desk.tests(cx);
    until("they are gone", cx, |cx| marks(&pane, cx) == [invalid.clone()]);
}

/// What it read by then is another text than the one on the screen.
#[gpui::test]
fn a_validate_that_is_overtaken_marks_nothing(cx: &mut TestAppContext) {
    let says = [("validate.stdout", &*wrong("main.tf", 1)), ("validate.then", "")];
    let Some(desk) = Desk::new(&says, cx) else { return };
    let (window, pane) = desk.open("main.tf", "a = 1\n", cx);
    click("terraform validate", window, cx);
    until("it runs", cx, |_| desk.bin.join("validate.ready").exists());
    assert_eq!(desk.says_now(cx), Says::Running);
    // The keyboard is the text's again.
    VisualTestContext::from_window(window.into(), cx).simulate_input("#");
    assert!(pane.read_with(cx, |it, _| it.is_unsaved()));
    desk.says("validate.go", "");
    until("it ends", cx, |cx| desk.says_now(cx) == Says::Wrong(1, 0));
    assert_eq!(marks(&pane, cx), []);
}
