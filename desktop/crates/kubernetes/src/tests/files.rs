//! A container's files: listed once, copied where a person says, and changed only after a yes.
//! Nothing here runs a `kubectl`: the way to the cluster is made up, and so is what it answers.

use std::path::PathBuf;

use overterm_docker::tar;
use overterm_kube_detail::tab::Tab;

use super::*;
use crate::detail::files::Stands;

/// What the script of a listing says.
const ROOT: &str = "d\t-\tetc\0f\t2048\tapp.log\0f\t1\tevil\u{202E}gpj.exe\0l\t-\tlatest\0";
const ETC: &str = "f\t3\thosts\0";

fn is_of(exec: &Exec, script: &str) -> bool {
    exec.words.iter().any(|it| it.contains(script))
}

fn answers(exec: &Exec) -> (i32, Vec<u8>) {
    let at = exec.words.iter().position(|it| it == "overterm").unwrap() + 1;
    if is_of(exec, "exec tar") {
        let mut all = tar::header("./hosts", 3, 0o644, 0, b'0', 0, 0, "").unwrap();
        all.extend_from_slice(b"one");
        all.resize(tar::BLOCK * 4, 0);
        return (0, all);
    }
    if is_of(exec, "exec cat") {
        return (0, b"3\nlog".to_vec());
    }
    if is_of(exec, "cat >&3") {
        return (0, Vec::new());
    }
    match &*exec.words[at] {
        "/" => (0, ROOT.into()),
        "/etc" => (0, ETC.into()),
        _ => (41, Vec::new()),
    }
}

impl Stage {
    /// The Files tab of a pod of `context`.
    fn on_files(context: &str, options: Options, cx: &mut TestAppContext) -> Self {
        let mut stage = Stage::on_pod(context, options, &["web", "proxy"], cx);
        stage.doors.lock().unwrap().answers = Some(Arc::new(answers));
        stage.update(|it, _, cx| it.open_tab(Tab::Files, cx));
        stage
    }

    fn stands(&mut self) -> Stands {
        self.update(|it, _, _| it.files().map(|it| it.stands.clone()).unwrap_or(Stands::New))
    }

    fn files(&mut self) -> Vec<String> {
        self.until("it is listed", |it| {
            matches!(it.stands(), Stands::There | Stands::Not(_) | Stands::Waits)
        });
        self.update(|it, _, _| {
            it.files().unwrap().listing.entries.iter().map(|it| it.shown.clone()).collect()
        })
    }

    fn runs(&self) -> Vec<(String, Exec)> {
        self.doors.lock().unwrap().runs.clone()
    }

    /// What became of the last copy.
    fn copied(&mut self) -> Result<String, String> {
        self.until("it is over", |it| {
            it.update(|it, _, _| {
                let says = it.files().unwrap().says.clone();
                it.changing.is_none()
                    && says.is_some_and(|it| it != Ok(String::new()))
                    && !matches!(&it.files().unwrap().says, Some(Ok(it)) if it.ends_with('…'))
            })
        });
        self.update(|it, _, _| it.files().unwrap().says.take().unwrap())
    }

    fn saves_to(&mut self, path: &std::path::Path) {
        self.until("it is asked where", |it| it.cx.did_prompt_for_new_path());
        let path = path.to_owned();
        self.cx.simulate_new_path_selection(|_| Some(path));
    }

    fn picks(&mut self, path: PathBuf) {
        self.cx.simulate_path_prompt_response(|_| Some(vec![path]));
    }
}

#[gpui::test]
fn folders_are_gone_through_one_at_a_time(cx: &mut TestAppContext) {
    let mut stage = Stage::on_files("fake-dev", options(), cx);
    assert_eq!(stage.files(), ["etc", "app.log", "evil\\u{202e}gpj.exe", "latest"]);
    let runs = stage.runs();
    assert_eq!((runs.len(), &*runs[0].0), (1, "fake-dev"));
    let words = &runs[0].1.words;
    let wanted = ["exec", "--namespace=shop", "--container=web", "pod/cart-7f9", "--", "sh", "-c"];
    assert_eq!(words[..7], wanted);
    // Only by itself once: what goes on elsewhere reads nothing of it.
    stage.passes(30);
    assert_eq!(stage.runs().len(), 1);

    stage.press("file etc");
    assert_eq!(stage.files(), ["hosts"]);
    stage.press("files Up");
    assert_eq!(stage.files().len(), 4);
    stage.press("files Go to…");
    stage.keys("cmd-a");
    stage.types("/nowhere/../gone");
    stage.keys("enter");
    stage.files();
    let why = "There is no folder /gone that can be opened.";
    assert_eq!(stage.stands(), Stands::Not(why.into()));
    // Another container begins where it begins.
    stage.press("files of proxy");
    assert_eq!(stage.files().len(), 4);
    assert!(stage.runs().last().unwrap().1.words.contains(&"--container=proxy".into()));
}

#[gpui::test]
fn a_production_pod_is_looked_into_after_a_yes(cx: &mut TestAppContext) {
    let mut stage = Stage::on_files("fake-prod", options(), cx);
    stage.passes(5);
    assert_eq!((stage.stands(), stage.runs().len()), (Stands::Waits, 0));
    stage.press("files List Files…");
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    assert!(asks.is_grave && asks.title == "Look into the files of a production pod?");
    assert!(stage.runs().is_empty());
    stage.press("say yes");
    assert_eq!(stage.files().len(), 4);
    // It holds for this pod, until the app ends.
    stage.press("file etc");
    assert_eq!(stage.files(), ["hosts"]);
    assert_eq!(stage.question_of(), None);
}

#[gpui::test]
fn a_context_without_shells_shows_no_files(cx: &mut TestAppContext) {
    let mut options = options();
    let own = ContextSettings { shells: Some(false), ..Default::default() };
    options.contexts.insert("fake-dev".into(), own);
    let mut stage = Stage::on_files("fake-dev", options, cx);
    stage.files();
    assert!(matches!(stage.stands(), Stands::Not(why) if why.contains("shells setting")));
    assert!(stage.runs().is_empty());
}

#[gpui::test]
fn a_copy_goes_where_the_person_says_and_over_nothing_unasked(cx: &mut TestAppContext) {
    let mut stage = Stage::on_files("fake-dev", options(), cx);
    stage.files();
    let folder = tempfile::tempdir().unwrap();
    let (log, etc) = (folder.path().join("app.log"), folder.path().join("etc"));
    stage.press("copy out app.log");
    stage.saves_to(&log);
    let said = stage.copied().unwrap();
    assert!(said.starts_with("Copied app.log: 1 file, 3 B, to "), "{said}");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "log");

    std::fs::write(&log, "mine").unwrap();
    stage.press("copy out app.log");
    stage.saves_to(&log);
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    assert!(asks.is_destructive && asks.title.starts_with("Replace "));
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "mine");
    stage.press("say yes");
    stage.copied().unwrap();
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "log");

    stage.press("copy out etc");
    stage.saves_to(&etc);
    stage.copied().unwrap();
    assert_eq!(std::fs::read_to_string(etc.join("hosts")).unwrap(), "one");
    let before = stage.runs().len();
    stage.press("copy out etc");
    stage.saves_to(&etc);
    assert!(stage.copied().unwrap_err().contains("already: choose another name"));
    assert_eq!(stage.runs().len(), before);
}

#[gpui::test]
fn a_file_goes_into_a_container_after_a_yes(cx: &mut TestAppContext) {
    let mut stage = Stage::on_files("fake-dev", options(), cx);
    stage.files();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("app.log");
    std::fs::write(&file, "new").unwrap();
    let puts = |stage: &Stage| {
        let runs = stage.runs().into_iter().map(|it| it.1);
        runs.filter(|it| is_of(it, "cat >&3")).collect::<Vec<_>>()
    };
    stage.press("files Copy In…");
    stage.picks(file.clone());
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    assert_eq!(asks.title, "Copy app.log into pod shop/cart-7f9?");
    let lines = asks.lines.join("\n");
    assert!(lines.contains("/app.log in container web") && lines.contains("is replaced"));
    assert!(asks.is_destructive && asks.typed.is_none() && puts(&stage).is_empty());
    stage.press("say yes");
    let said = stage.copied().unwrap();
    assert_eq!(said, "Copied app.log into pod shop/cart-7f9 at /.");
    let put = puts(&stage).pop().unwrap();
    assert_eq!(put.input, b"new");
    let told = &put.words[put.words.len() - 4..];
    assert_eq!(told, ["/", "app.log", "3", "replaces"]);

    // A no is a no.
    std::fs::rename(&file, folder.path().join("other")).unwrap();
    stage.files();
    stage.press("files Copy In…");
    stage.picks(folder.path().join("other"));
    stage.until("it asks", |it| it.question_of().is_some());
    assert!(!stage.question_of().unwrap().is_destructive);
    stage.keys("escape");
    assert_eq!(puts(&stage).len(), 1);
}

#[gpui::test]
fn a_folder_goes_into_a_container_after_a_yes(cx: &mut TestAppContext) {
    let mut stage = Stage::on_files("fake-dev", options(), cx);
    stage.files();
    let here = tempfile::tempdir().unwrap();
    let (site, etc) = (here.path().join("site"), here.path().join("etc"));
    std::fs::create_dir_all(site.join("css")).unwrap();
    std::fs::create_dir(&etc).unwrap();
    std::fs::write(site.join("css/a.css"), "new").unwrap();
    std::fs::write(site.join("index"), "it").unwrap();
    stage.press("files Copy Folder In…");
    stage.picks(etc);
    let why = "etc is there already, so nothing was copied.";
    assert_eq!(stage.copied(), Err(why.into()));
    assert_eq!(stage.question_of(), None);
    stage.press("files Copy Folder In…");
    stage.picks(site);
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    assert_eq!(asks.title, "Copy site into pod shop/cart-7f9?");
    assert!(asks.lines[0].starts_with("2 files, 5 B, of this computer go to /site in container"));
    assert!(!asks.is_destructive);
    stage.press("say yes");
    assert_eq!(stage.copied().unwrap(), "Copied site into pod shop/cart-7f9 at /.");
    let put = stage.runs().into_iter().map(|it| it.1).find(|it| is_of(it, "tar -xf")).unwrap();
    let names: Vec<_> = tar::entries(&put.input).into_iter().map(|it| it.header.name).collect();
    assert_eq!(names, ["./css/", "./index", "./css/a.css"]);
}

#[gpui::test]
fn nothing_goes_into_a_container_of_a_read_only_context(cx: &mut TestAppContext) {
    let mut options = options();
    let own = ContextSettings { writable: Some(false), ..Default::default() };
    options.contexts.insert("fake-dev".into(), own);
    let mut stage = Stage::on_files("fake-dev", options, cx);
    assert_eq!(stage.files().len(), 4, "to look is no change");
    stage.passes(1);
    stage.press("files Copy In…");
    assert!(!stage.cx.did_prompt_for_paths());
    assert!(stage.update(|it, _, _| it.changing.is_none()));
}

#[gpui::test]
fn on_production_the_pods_name_is_typed(cx: &mut TestAppContext) {
    let mut stage = Stage::on_files("fake-prod", options(), cx);
    stage.files();
    stage.passes(1);
    stage.press("files List Files…");
    stage.until("it asks", |it| it.question_of().is_some());
    stage.press("say yes");
    stage.files();
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a"), "new").unwrap();
    stage.press("files Copy In…");
    stage.picks(folder.path().join("a"));
    stage.until("it asks", |it| it.question_of().is_some());
    assert_eq!(stage.question_of().unwrap().typed.as_deref(), Some("till-0"));
}
