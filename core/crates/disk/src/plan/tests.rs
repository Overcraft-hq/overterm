use super::*;
use crate::caches::Cache;
use crate::made::GB;
use crate::text::slashed;

const HOME: &str = "/h";

fn row(id: &str, name: &str, clean: Clean, note: &str, size: u64) -> Row {
    Row::of_size(Cache::new(id, name, Vec::new(), clean, note), size)
}

fn command(line: &str, dry_run: Option<&str>) -> Clean {
    Clean::Command { line: line.to_owned(), dry_run: dry_run.map(str::to_owned) }
}

fn go() -> Row {
    let clean = command("go clean -cache", Some("go clean -n -cache"));
    row("go-build", "Go build cache", clean, "", GB)
}

fn pnpm() -> Row {
    let note = "only what no project references goes";
    let mut row = row("pnpm", "pnpm store", command("pnpm store prune", None), note, 3 * GB);
    row.cache.takes_all = false;
    row
}

fn gradle() -> Row {
    let clean = Clean::Trash(vec!["/h/.gradle/caches".into()]);
    row("gradle", "Gradle caches", clean, "dependencies download again", GB / 2)
}

fn docker() -> Row {
    row("docker-images", "Docker images", Clean::Docker, "", 2 * GB)
}

fn trash() -> Row {
    row("trash", "Trash", Clean::Nothing("emptied in Finder".to_owned()), "", GB)
}

fn downloads() -> Row {
    row("downloads-installers", "Old installers", Clean::Look("press Look".to_owned()), "", 0)
}

fn plan(rows: &[Row]) -> Plan {
    Plan::new(&rows.iter().collect::<Vec<_>>(), &HashMap::new())
}

#[test]
fn each_is_taken_as_its_own_clean_would_take_it() {
    let mut measuring = row("uv", "uv cache", command("uv cache clean", None), "", 0);
    measuring.state = State::Measuring;
    let plan = plan(&[go(), pnpm(), gradle(), docker(), trash(), measuring, downloads()]);
    assert_eq!(plan.count(), 7);
    assert_eq!(plan.line().as_deref(), Some("go clean -n -cache; pnpm store prune"));
    assert_eq!(plan.paths(), [PathBuf::from("/h/.gradle/caches")]);
    assert_eq!(plan.docker.len(), 1);
    let why: Vec<&str> = plan.skipped.iter().map(|one| &*one.why).collect();
    assert_eq!(
        why,
        ["emptied in Finder", "still measuring", "not read yet — Look in Downloads first"]
    );
    assert!(plan.acts() && plan.unavailable().is_none());
    let button = plan.question(&[], (Os::Mac, Path::new(HOME))).button;
    assert_eq!(button, "Type and Move to Trash");
}

#[test]
fn the_total_says_what_it_leaves_open() {
    let all = plan(&[go(), pnpm(), gradle(), docker(), trash()]);
    assert_eq!(all.total().as_deref(), Some("up to 3.5 GB"), "a dry run frees nothing");
    assert_eq!(all.menu(), "Clean Selected (5) — up to 3.5 GB…");
    let mut go = go();
    go.is_dry_run_typed = true;
    let whole = plan(&[go.clone(), gradle()]);
    assert_eq!(whole.typed[0].line, "go clean -cache", "its dry run was typed");
    assert_eq!(whole.total().as_deref(), Some("1.5 GB"));
    let partial = Row { is_partial: true, ..gradle() };
    assert_eq!(plan(std::slice::from_ref(&partial)).menu(), "Clean Selected (1)…");
    assert_eq!(plan(&[go, partial]).total().as_deref(), Some("at least 1 GB"));
}

#[test]
fn what_does_nothing_is_greyed_with_why() {
    let why = |rows: &[Row]| plan(rows).unavailable().unwrap();
    assert!(why(&[docker()]).starts_with("Docker’s are cleaned on the Docker page: Clean Up"));
    assert_eq!(why(&[trash()]), "Nothing to clean: Trash — emptied in Finder");
    let several = "Nothing to clean here: Docker’s are cleaned on the Docker page; the rest have \
                   nothing Overterm cleans";
    assert_eq!(why(&[trash(), docker(), downloads()]), several);
    let busy = HashMap::from([("gradle".to_owned(), "a terraform run is using it".to_owned())]);
    let busy = Plan::new(&[&gradle()], &busy);
    assert!(!busy.acts() && busy.skipped[0].why == "a terraform run is using it");
}

#[test]
fn the_clipboard_gets_the_commands_themselves() {
    let (go, gradle, pnpm) = (go(), gradle(), pnpm());
    let lines = commands(&[&go, &gradle, &pnpm]);
    assert_eq!(lines.as_deref(), Some("go clean -cache\npnpm store prune"));
    assert_eq!(commands(&[&gradle]), None);
}

#[test]
fn the_question_says_of_each_what_happens() {
    let plan = plan(&[go(), pnpm(), gradle(), docker(), trash()]);
    let left = [Left::new(Path::new("/h/x"), "something runs in it")];
    let asked = plan.question(&left, (Os::Mac, Path::new(HOME)));
    assert_eq!(asked.title, "Clean 5 selected tools?");
    for part in [
        "not run — press Return there",
        "go clean -n -cache; pnpm store prune",
        "each runs whether the one before it failed or not",
        "Go build cache — its dry run: lists what would go, removes nothing",
        "pnpm store — up to 3 GB — then: only what no project references goes",
        "Moved to the Trash",
        "Gradle caches — 500 MB\n    ~/.gradle/caches\n    then: dependencies download again",
        "Docker images — 2 GB",
        "Skipped — nothing to clean:\n• Trash — emptied in Finder",
        "Together up to 3.5 GB could go. Nothing is deleted here.",
        "Left out, read just now:\n~/x: something runs in it",
    ] {
        let detail = slashed(&asked.detail);
        assert!(detail.contains(part), "{part}\n---\n{detail}");
    }
    let said = "2 commands typed in a new tab, not run — press Return there, then Measure Again. \
                One is a dry run: Clean again types the command itself.";
    assert_eq!(plan.typed_said().as_deref(), Some(said));
}

#[test]
fn what_is_refused_just_now_is_taken_out() {
    let paths = vec!["/h/a".into(), "/h/b".into()];
    let two = row("xcode-derived", "Xcode DerivedData", Clean::Trash(paths), "", GB);
    let left = [
        Left::new(Path::new("/h/.gradle/caches"), "something runs in it"),
        Left::new(Path::new("/h/a"), "mounted"),
    ];
    let plan = plan(&[gradle(), two]).without(&left);
    assert_eq!(plan.paths(), [PathBuf::from("/h/b")]);
    assert_eq!(plan.moved[0].size, None, "a part of it stays");
    assert_eq!((&*plan.skipped[0].id, &*plan.skipped[0].why), ("gradle", "something runs in it"));
}
