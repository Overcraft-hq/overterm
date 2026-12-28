use std::fs;

use overterm_activity::made::{Computer, Program};
use overterm_activity::process::Os;
use overterm_terraform_run::{By, Logged, Went, What};

use super::*;

const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"dev\"\n  }\n}\n";

/// A computer that is made up, and a checkout that is there.
struct Rig {
    computer: Computer,
    seen: Seen,
    root: PathBuf,
    pane: EntityId,
    _folder: tempfile::TempDir,
}

/// What is said, whether it is of the whole checkout, and its end.
type Listed = (String, bool, Option<(Went, String)>);

const SHELL: u32 = 10;

fn rig() -> Rig {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().canonicalize().unwrap();
    let root = home.join("acme/envs/dev");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir(home.join("acme/.git")).unwrap();
    fs::write(root.join("main.tf"), S3).unwrap();
    let computer = Computer::new(Os::HERE);
    computer.add(Program::new(SHELL, 1, "zsh"));
    let seen = Seen {
        system: Arc::new(computer.clone()),
        session: Session::default(),
        git: None,
        home,
        running: HashMap::new(),
        passed: HashSet::new(),
        ran: HashMap::new(),
        has: HashMap::new(),
    };
    Rig { computer, seen, root, pane: EntityId::from(7), _folder: folder }
}

impl Rig {
    fn runs(&self, pid: u32, parent: u32, line: &str) {
        let name = line.split(' ').next().unwrap();
        let program = Program::new(pid, parent, name).words(line);
        self.computer.add(program.folder(self.root.to_str().unwrap()));
    }

    fn looks(&mut self, rests: bool) -> bool {
        self.ends(rests, None)
    }

    fn ends(&mut self, rests: bool, ended: Option<(&str, i32)>) -> bool {
        let root = format!("{SHELL}.1.0").parse().unwrap();
        let folder = self.root.clone();
        let ended = ended.map(|(line, code)| Ended {
            pane: self.pane,
            line: Line::read(line, &folder, &self.seen.home),
            code: Some(code),
        });
        let looked = Looked { pane: self.pane, root: Some(root), folder, rests };
        self.seen.look(&[looked], ended.into_iter().collect())
    }

    /// The last first.
    fn lines(&self) -> Vec<Listed> {
        let line = |it: Logged| {
            assert_eq!(it.by, By::Terminal);
            let What::Typed { said, is_whole } = it.what else { panic!("{:?}", it.what) };
            (said, is_whole, it.end)
        };
        self.seen.session.logged().into_iter().map(line).collect()
    }
}

fn ended() -> Option<(Went, String)> {
    Some((Went::Well, "ended".to_owned()))
}

/// Nobody has said how: that is no success.
fn unsaid() -> Option<(Went, String)> {
    Some((Went::NotSaid, "ended; nobody knows how".to_owned()))
}

#[test]
fn one_that_is_seen_is_of_its_own_state() {
    let mut rig = rig();
    rig.runs(20, SHELL, "terraform apply");
    // In a terminal of another program's.
    rig.runs(30, 1, "terraform apply");
    assert!(rig.looks(false));
    assert_eq!(rig.lines(), [("terraform apply".to_owned(), false, None)]);
    assert!(rig.looks(false));
    assert_eq!(rig.lines().len(), 1, "it is the same one");
    rig.computer.remove(20);
    rig.ends(true, Some(("terraform apply", 1)));
    let end = Some((Went::Badly, "ended with 1".to_owned()));
    assert_eq!(rig.lines(), [("terraform apply".to_owned(), false, end)]);
    assert!(!rig.looks(true), "nothing runs");
}

#[test]
fn a_scripts_and_an_agents_are_seen_too() {
    let mut rig = rig();
    rig.runs(20, SHELL, "make deploy");
    assert!(rig.looks(false));
    rig.runs(21, 20, "tofu destroy");
    rig.looks(false);
    rig.computer.remove(21);
    rig.computer.remove(20);
    rig.ends(true, Some(("make apply", 0)));
    assert_eq!(rig.lines(), [("tofu destroy".to_owned(), false, unsaid())]);
    // Nor has it failed because the script did, nor gone well because another line has.
    for (line, code) in [("make apply", 2), ("tofu import a.b c", 0), ("ls", 0)] {
        rig.runs(22, SHELL, "tofu destroy");
        rig.looks(false);
        rig.computer.remove(22);
        rig.ends(true, Some((line, code)));
        let ends: Vec<_> = rig.lines().into_iter().filter(|it| it.0 == "tofu destroy").collect();
        assert_eq!(ends[0].2, unsaid(), "{line}");
    }
}

#[test]
fn one_that_nobody_saw_is_of_the_whole_checkout() {
    let mut rig = rig();
    rig.ends(true, Some(("terraform taint a.b", 0)));
    assert_eq!(rig.lines(), [("terraform taint".to_owned(), true, ended())]);
    // The one was seen, the other wasn't.
    rig.runs(20, SHELL, "terraform apply");
    rig.looks(false);
    rig.computer.remove(20);
    rig.ends(true, Some(("terraform untaint a.b && terraform apply", 0)));
    let lines: Vec<_> = rig.lines().into_iter().take(2).map(|it| (it.0, it.1)).collect();
    let said = |it: &str| it.to_owned();
    assert_eq!(lines, [(said("terraform untaint"), true), (said("terraform apply"), false)]);
    let count = rig.lines().len();
    for line in ["terraform plan", "terraform fmt", "ls", "make lint", "terraform test"] {
        rig.ends(true, Some((line, 0)));
    }
    assert_eq!(rig.lines().len(), count);
    rig.ends(true, Some(("make apply", 0)));
    assert_eq!(rig.lines()[0].0, "make apply");
}

#[test]
fn a_line_that_goes_elsewhere_is_of_both() {
    let mut rig = rig();
    let other = rig.seen.home.join("other");
    fs::create_dir_all(other.join(".git")).unwrap();
    rig.ends(true, Some(("cd ~/other && terraform import a.b c", 0)));
    let tops: Vec<_> = rig.seen.session.logged().into_iter().map(|it| it.place.checkout).collect();
    assert_eq!(tops, [other, rig.seen.home.join("acme")]);
}

#[test]
fn a_stand_in_and_the_real_one_are_one() {
    let mut rig = rig();
    rig.runs(20, SHELL, "bash /shims/terraform apply");
    rig.runs(21, 20, "terraform apply");
    rig.looks(false);
    assert_eq!(rig.lines(), [("terraform apply".to_owned(), false, None)]);
    rig.computer.remove(21);
    rig.looks(false);
    assert_eq!(rig.lines().len(), 1);
    rig.computer.remove(20);

    rig.runs(40, SHELL, "terragrunt run --all apply");
    rig.runs(41, 40, "terraform apply");
    rig.looks(false);
    assert_eq!(rig.lines()[0], ("terragrunt run --all apply".to_owned(), true, None));
    assert_eq!(rig.lines().len(), 2);
}

/// A shell that says nothing of what it runs, and a checkout that has nothing of the kind.
#[test]
fn nothing_is_read_where_there_is_nothing_of_terraforms() {
    let mut rig = rig();
    fs::remove_file(rig.root.join("main.tf")).unwrap();
    rig.runs(20, SHELL, "terraform apply");
    assert!(!rig.looks(false));
    assert!(rig.lines().is_empty());
    assert_eq!(rig.computer.asked("processes"), 0);
    // The person's word is enough.
    rig.ends(true, Some(("terraform apply", 0)));
    assert_eq!(rig.lines().len(), 1);
}

/// In a real shell: one that waits, and one that is over at once.
#[cfg(unix)]
#[gpui::test]
fn what_is_typed_in_a_pane_is_listed(cx: &mut gpui::TestAppContext) {
    use super::super::losses::tests::{types, until, waits_as};
    use crate::editing::Editing;
    use crate::host::{First, workspace};

    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/bash".into());
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap().join("envs/dev");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir(folder.path().join(".git")).unwrap();
    fs::write(root.join("main.tf"), S3).unwrap();
    waits_as(&root.join("terraform"));
    let session = editing.terraforms.read_with(cx, |it, _| it.session().clone());
    let first = First::Terminal(Some(root));
    let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
    let is_free = |cx: &mut gpui::TestAppContext| {
        window.update(cx, |it, _, cx| !it.free_terminals(cx).is_empty()).unwrap()
    };
    until("a prompt", cx, is_free);
    let since = session.clock();

    types("./terraform apply", window, cx);
    until("it is listed", cx, |_| !session.logged().is_empty());
    let line = session.logged().remove(0);
    assert_eq!((line.place.name(), &*line.place.workspace), ("envs/dev", "default"));
    assert_eq!(line.what, What::Typed { said: "terraform apply".to_owned(), is_whole: false });
    assert!(line.end.is_none() && session.was_written(&line.place, since));
    let since = session.clock();
    gpui::VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("ctrl-c");
    until("it has ended", cx, |_| session.logged()[0].end.is_some());
    assert!(session.was_written(&line.place, since), "what it wrote until then counts too");
    until("a prompt again", cx, is_free);

    types("terraform() { true; }; terraform taint a.b", window, cx);
    until("it is listed too", cx, |_| session.logged().len() == 2);
    let line = session.logged().remove(0);
    assert_eq!(line.what, What::Typed { said: "terraform taint".to_owned(), is_whole: true });
}
