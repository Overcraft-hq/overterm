//! A repository of the tests' own and a `gh` of the tests' own: it answers
//! from files beside it and writes down what is posted; nothing reaches
//! GitHub. A shell script: Unix's alone.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext, WeakEntity, px, size};
use overterm_github::pull_request::{CheckState, CheckSummary, State};
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{App, Folder, Platform};
use overterm_window::{ChromeTheme, Tone};

use crate::load::Loader;
use crate::pane::{Log, Mode, Phase, PullRequestPane};
use crate::view::checks_line;

const APP: App =
    App { id: "overterm.test.pullrequests", name: "Test", folder: "test-pullrequests" };

const DETAIL: &str = r#"{"number":7,"title":"Faster prices","headRefName":"fix","headRefOid":"abc123","isCrossRepository":false,"baseRefName":"main","state":"OPEN","isDraft":true,"url":"https://github.com/acme/shop/pull/7",
 "statusCheckRollup":[{"name":"Lint","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/acme/shop/actions/runs/70/job/71"},{"name":"Test","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/acme/shop/actions/runs/70/job/72"}],
 "body":"Does **prices**.\n\n- [x] fast","author":{"login":"ayla"},"additions":10,"deletions":2,"changedFiles":3,
 "comments":[{"id":"IC_1","author":{"login":"deniz"},"body":"Nice.","createdAt":"2026-09-20T09:00:00Z"}],
 "reviews":[{"id":"R_1","author":{"login":"rev"},"body":"","state":"APPROVED","submittedAt":"2026-09-20T09:30:00Z"}]}"#;

const COMMENTS: &str = r#"[{"id":11,"path":"src/prices.rs","line":2,"side":"RIGHT","body":"Why 8?","user":{"login":"rev"},"created_at":"2026-12-01T10:00:00Z","diff_hunk":"@@ -1,3 +1,3 @@\n a\n-b\n+c"}]"#;

const INBOX: &str = r#"{"data":{"viewer":{"login":"ayla"},
  "review":{"issueCount":1,"nodes":[{"id":"PR_1","number":12,"title":"Fix login","url":"https://github.com/acme/web/pull/12","isDraft":false,"updatedAt":"2026-09-20T10:00:00Z","headRefName":"fix/login","isCrossRepository":false,"repository":{"nameWithOwner":"acme/web"},"author":{"login":"deniz"},"reviewDecision":"REVIEW_REQUIRED","commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]}}]},
  "mine":{"issueCount":0,"nodes":[]},"mentioned":{"issueCount":0,"nodes":[]},"assigned":null}}"#;

const OTHER: &str = r#"{"number":12,"title":"Fix login","headRefName":"fix/login","headRefOid":"def","isCrossRepository":false,"baseRefName":"main","state":"OPEN","isDraft":false,"url":"https://github.com/acme/web/pull/12","statusCheckRollup":[],"body":"","author":{"login":"deniz"},"additions":1,"deletions":1,"changedFiles":1,"comments":[],"reviews":[]}"#;

struct Home {
    platform: Platform,
    processes: Processes,
}

impl Home {
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let it = Self { platform, processes };
        it.write("shop/README.md", "# Shop\n");
        it.git(&["init", "--quiet", "--initial-branch=main"]);
        it.git(&["config", "user.name", "Test"]);
        it.git(&["config", "user.email", "test@example.com"]);
        it.git(&["add", "--all"]);
        it.git(&["commit", "--quiet", "--message=one"]);
        it.git(&["checkout", "--quiet", "-b", "fix"]);
        it
    }

    fn path(&self, path: &str) -> PathBuf {
        self.platform.folders().path(Folder::Home).join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn git(&self, arguments: &[&str]) {
        let home = self.platform.folders().path(Folder::Home);
        std::fs::create_dir_all(self.path("shop")).unwrap();
        let ended = Command::new("git")
            .args(arguments)
            .current_dir(self.path("shop"))
            .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home)
            .output()
            .unwrap();
        assert!(ended.status.success(), "git {arguments:?}");
    }

    /// What the stand-in was asked to post, a line each.
    fn posted(&self) -> String {
        std::fs::read_to_string(self.path("posted.txt")).unwrap_or_default()
    }

    fn gh(&self) -> overterm_github::program::Gh {
        self.write("answers/detail.json", DETAIL);
        self.write("answers/comments.json", COMMENTS);
        self.write("answers/inbox.json", INBOX);
        self.write("answers/other.json", OTHER);
        let (answers, posted) = (self.path("answers"), self.path("posted.txt"));
        let (answers, posted) = (answers.display(), posted.display());
        let script = format!(
            "#!/bin/sh\ncase \"$*\" in\n\
             \"pr view fix --json\"*|\"pr view 7 --json\"*) cat '{answers}/detail.json' ;;\n\
             \"pr view 12 --json\"*\"-R acme/web\") cat '{answers}/other.json' ;;\n\
             \"pr view \"*) echo 'no pull requests found for branch \"main\"' >&2; exit 1 ;;\n\
             \"api repos/{{owner}}/{{repo}}/pulls/7/comments --paginate\") cat '{answers}/comments.json' ;;\n\
             \"api repos/acme/web/pulls/12/comments --paginate\") printf '[]' ;;\n\
             \"api graphql\"*) cat '{answers}/inbox.json' ;;\n\
             \"repo view\"*) echo acme/shop ;;\n\
             \"run view 70 --job 71 --log-failed\") printf 'Lint\\tRun\\t2026-01-01T00:00:00.0Z error: unused import\\n' ;;\n\
             \"pr create\"*|\"pr comment\"*|\"api repos/{{owner}}/{{repo}}/pulls/7/comments/11/replies\"*|\"pr ready\"*) echo \"$*\" >> '{posted}'; printf '{{}}' ;;\n\
             *) echo \"unknown $*\" >&2; exit 1 ;;\nesac\n"
        );
        let path = self.path("bin/gh");
        self.write("bin/gh", &script);
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        overterm_github::program::Gh::at(&self.processes, path, &self.platform.environment())
    }
}

struct Stage<'a> {
    pane: Entity<PullRequestPane>,
    home: Home,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Stage<'_> {
    cx.executor().allow_parking();
    let home = Home::new();
    let loader = Loader::new(&home.processes, &home.platform.environment()).with_gh(home.gh());
    let platform = home.platform.clone();
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane =
            PullRequestPane::new(loader, platform, WeakEntity::new_invalid(), window, cx);
        let theme = ChromeTheme::of(Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
        pane.apply(&theme, cx);
        pane
    });
    cx.simulate_resize(size(px(480.0), px(900.0)));
    let shop = home.path("shop");
    pane.update(cx, |it, cx| it.look_at(Some(shop), cx));
    Stage { pane, home, cx }
}

impl Stage<'_> {
    fn until(&mut self, what: &str, mut is_so: impl FnMut(&PullRequestPane) -> bool) {
        let begun = Instant::now();
        loop {
            self.cx.run_until_parked();
            if self.pane.read_with(self.cx, |it, _| is_so(it)) {
                return;
            }
            let said = self.read(|it| (it.phase.clone(), it.post_error.clone()));
            assert!(begun.elapsed() < Duration::from_secs(30), "in vain: {what} ({said:?})");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn read<R>(&mut self, read: impl FnOnce(&PullRequestPane) -> R) -> R {
        self.pane.read_with(self.cx, |it, _| read(it))
    }
}

#[gpui::test]
fn the_branchs_pull_request_its_checks_and_a_log(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.cx.run_until_parked();
    // Nothing is asked while it isn't shown.
    assert_eq!(stage.read(|it| it.phase.clone()), Phase::Idle);
    stage.pane.update(stage.cx, |it, cx| it.set_shown(true, cx));
    stage.until("the pull request", |it| it.phase == Phase::Loaded);
    let (title, state, author, checks) = stage.read(|it| {
        let detail = it.detail.as_ref().unwrap();
        (
            detail.summary.title.clone(),
            detail.summary.state,
            detail.author.clone(),
            detail.checks.len(),
        )
    });
    assert_eq!(
        (title.as_str(), state, author.as_str(), checks),
        ("Faster prices", State::Draft, "ayla", 2)
    );
    assert_eq!(stage.read(|it| it.repository()), "acme/shop");
    assert_eq!(stage.read(|it| it.threads.len()), 1);
    assert_eq!(stage.read(|it| it.detail.as_ref().unwrap().conversation.len()), 2);
    // The failed check's log: its failed steps' tail.
    let lint = stage.read(|it| it.detail.as_ref().unwrap().checks[0].clone());
    assert_eq!(lint.state, CheckState::Failure);
    stage.pane.update(stage.cx, |it, cx| it.toggle_log(&lint, cx));
    stage.until("its log", |it| matches!(it.logs.get("Lint"), Some(Log::Loaded(_))));
    let Some(Log::Loaded(log)) = stage.read(|it| it.logs.get("Lint").cloned()) else { panic!() };
    assert!(log.contains("error: unused import"), "{log}");
    stage.pane.update(stage.cx, |it, cx| it.toggle_log(&lint, cx));
    assert!(stage.read(|it| it.logs.is_empty()));
}

#[gpui::test]
fn a_comment_and_a_reply_are_posted_as_the_person(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.pane.update(stage.cx, |it, cx| it.set_shown(true, cx));
    stage.until("the pull request", |it| it.phase == Phase::Loaded);
    stage.pane.update(stage.cx, |it, cx| {
        it.comment.update(cx, |it, cx| it.set_text("Looks good.", cx));
        it.post_comment(cx);
    });
    stage.until("posted", |it| !it.posting);
    assert_eq!(stage.read(|it| it.post_error.clone()), None);
    assert_eq!(stage.home.posted(), "pr comment 7 --body Looks good.\n");
    let left = stage.pane.update(stage.cx, |it, cx| it.comment.read(cx).text().to_owned());
    assert_eq!(left, "", "a comment posted leaves the box");
    // A reply goes to the thread's root comment.
    stage.pane.update_in(stage.cx, |it, window, cx| {
        it.start_reply(11, window, cx);
        it.reply.update(cx, |it, cx| it.set_text("Because the cache.", cx));
        it.post_reply(cx);
    });
    stage.until("replied", |it| !it.posting && it.replying.is_none());
    let posted = stage.home.posted();
    assert!(
        posted.ends_with(
            "api repos/{owner}/{repo}/pulls/7/comments/11/replies -f body=Because the cache.\n"
        ),
        "{posted}"
    );
    // Nothing said, nothing posted.
    stage.pane.update(stage.cx, |it, cx| it.post_comment(cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.home.posted().lines().count(), 2);
}

#[gpui::test]
fn a_branch_without_one_and_one_picked_from_the_inbox(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.git(&["checkout", "--quiet", "main"]);
    stage.pane.update(stage.cx, |it, cx| it.set_shown(true, cx));
    stage.until("none", |it| it.phase == Phase::None);
    assert_eq!(stage.read(|it| it.branch.clone()).as_deref(), Some("main"));
    // Every repository's: one call, by section.
    stage.pane.update(stage.cx, |it, cx| it.set_mode(Mode::Inbox, cx));
    stage.until("the inbox", |it| matches!(&it.inbox, Some(Ok(_))));
    let rows = stage.read(|it| it.inbox.clone().unwrap().unwrap().rows.len());
    assert_eq!(rows, 1);
    // Picked: another repository's, by -R; let go, the branch's again.
    stage.pane.update(stage.cx, |it, cx| it.pick(12, Some("acme/web".into()), cx));
    stage.until("the picked one", |it| it.phase == Phase::Loaded);
    assert_eq!(stage.read(|it| it.mode), Mode::Branch);
    assert_eq!(stage.read(|it| it.repository()), "acme/web");
    stage.pane.update(stage.cx, |it, cx| it.unpick(cx));
    stage.until("none again", |it| it.phase == Phase::None);
}

#[test]
fn a_write_is_sent_by_gh_with_its_words() {
    let home = Home::new();
    let loader = Loader::new(&home.processes, &home.platform.environment()).with_gh(home.gh());
    let target = crate::load::Target {
        root: home.path("shop"),
        selector: crate::load::Selector::Number { number: 7, repository: None },
    };
    let write = overterm_github::write::Write::Ready { number: 7 };
    futures::executor::block_on(loader.write(&target, &write)).unwrap();
    assert_eq!(home.posted(), "pr ready 7\n");
}

#[test]
fn what_the_checks_say() {
    let mut summary = CheckSummary::default();
    assert_eq!(checks_line(&summary), "No checks");
    summary.passed = 3;
    assert_eq!(checks_line(&summary), "3 checks passing");
    summary.failed = 1;
    assert_eq!(checks_line(&summary), "1 failing of 4");
}

#[gpui::test]
fn create_pull_request_starts_from_the_branchs_commit(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.git(&["checkout", "--quiet", "-b", "feat/kupon-kodu"]);
    stage.home.write("shop/kupon.txt", "x\n");
    stage.home.git(&["add", "--all"]);
    stage.home.git(&[
        "commit",
        "--quiet",
        "--message=Coupons at checkout",
        "--message=They stack.",
    ]);
    stage.pane.update(stage.cx, |it, cx| it.set_shown(true, cx));
    stage.until("none", |it| it.phase == Phase::None);
    stage.pane.update(stage.cx, |it, cx| it.start_create(cx));
    stage.until("the form", |it| it.creating.is_some());
    let (title, body, base) = stage.pane.update(stage.cx, |it, cx| {
        let text = |field: &gpui::Entity<overterm_field::Field>| field.read(cx).text().to_owned();
        (text(&it.title), text(&it.body), text(&it.base))
    });
    // No origin: main. One commit: its subject and body.
    assert_eq!(
        (title.as_str(), body.as_str(), base.as_str()),
        ("Coupons at checkout", "They stack.", "main")
    );
    assert_eq!(stage.read(|it| it.repository()), "acme/shop");
    // Not pushed: refused before anything is asked.
    stage.pane.update_in(stage.cx, |it, window, cx| it.create(window, cx));
    let said = stage.read(|it| it.post_error.clone()).unwrap_or_default();
    assert!(said.starts_with("Push the branch first"), "{said}");
    assert_eq!(stage.home.posted(), "");
}

/// What the branch's note still has to be done stands over its pull request, and not over
/// one that was picked.
#[gpui::test]
fn the_branchs_note_stands_over_its_pull_request(cx: &mut TestAppContext) {
    let stage = open(cx);
    stage.pane.update(stage.cx, |it, cx| {
        it.note = Some(overterm_window::BranchNote {
            file: "fix.md".into(),
            open: vec!["round".into()],
            says: "Branch note — 1 open task".into(),
            in_strip: false,
        });
        cx.notify();
    });
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("open the branch's note").is_some());
    stage.pane.update(stage.cx, |it, cx| it.pick(12, Some("acme/web".into()), cx));
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("open the branch's note").is_none());
}

#[gpui::test]
fn new_task_is_asked_with_the_pull_requests_branch(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let told = asked.clone();
    stage.pane.update(stage.cx, |it, _| {
        it.set_opens_task(std::rc::Rc::new(move |asked, _, _| told.borrow_mut().push(asked)));
    });
    stage.pane.update(stage.cx, |it, cx| it.set_shown(true, cx));
    stage.until("the pull request", |it| it.phase == Phase::Loaded);
    assert!(stage.read(|it| it.offers_task()));
    assert!(stage.cx.debug_bounds("New Task").is_some());
    stage.pane.update_in(stage.cx, |it, window, cx| it.new_task(window, cx));
    stage.until("asked", |_| !asked.borrow().is_empty());
    let asked = asked.borrow()[0].clone();
    assert_eq!(asked.branch, "fix");
    assert_eq!(asked.base, None, "the repository has it: checked out as it is");
    assert_eq!(asked.text, "Pull request #7: Faster prices\nhttps://github.com/acme/shop/pull/7");
}

#[gpui::test]
fn a_branch_only_on_origin_is_fetched_and_begun_from_there(cx: &mut TestAppContext) {
    let stage = open(cx);
    let home = &stage.home;
    home.git(&["init", "--quiet", "--bare", "../remote.git"]);
    let remote = home.path("remote.git");
    home.git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    home.git(&["push", "--quiet", "origin", "fix:elsewhere"]);
    let loader = Loader::new(&home.processes, &home.platform.environment());
    let shop = home.path("shop");
    let base = futures::executor::block_on(loader.task_base(&shop, "elsewhere"));
    assert_eq!(base, Ok(Some("origin/elsewhere".to_owned())));
    home.git(&["rev-parse", "--verify", "--quiet", "refs/remotes/origin/elsewhere"]);
    let missing = futures::executor::block_on(loader.task_base(&shop, "nowhere"));
    assert!(missing.unwrap_err().starts_with("nowhere couldn’t be fetched"));
}

/// An Inbox card's Show Log: the pull request picked by its number, its failed checks' logs
/// open as it loads.
#[gpui::test]
fn show_log_picks_the_pull_request_and_opens_its_failed_logs(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let shop = stage.home.path("shop");
    stage.pane.update(stage.cx, |it, cx| {
        it.look_at(Some(shop), cx);
        it.pick(7, None, cx);
    });
    let lint = overterm_github::pull_request::Check {
        name: "Lint".into(),
        state: CheckState::Failure,
        url: Some("https://github.com/acme/shop/actions/runs/70/job/71".into()),
        workflow: None,
    };
    stage.pane.update(stage.cx, |it, cx| {
        it.open_log(&lint, cx);
        it.set_shown(true, cx);
    });
    stage.until("its log", |it| {
        it.phase == Phase::Loaded
            && matches!(it.logs.get("Lint"), Some(Log::Loaded(text)) if text.contains("unused import"))
    });
    // Asked again, an open log stays open.
    stage.pane.update(stage.cx, |it, cx| it.open_log(&lint, cx));
    assert!(stage.read(|it| it.logs.contains_key("Lint")));
}

/// A fork's pull request: New Task begins at its head, fetched by the repository's own
/// `pull/7/head`, on a branch of its own — never one named as the fork's.
#[gpui::test]
fn a_forks_pull_request_begins_at_its_head_on_a_branch_of_its_own(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let home = &stage.home;
    home.write(
        "answers/detail.json",
        &DETAIL.replace(r#""isCrossRepository":false"#, r#""isCrossRepository":true"#),
    );
    home.git(&["init", "--quiet", "--bare", "../remote.git"]);
    let remote = home.path("remote.git");
    home.git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    home.git(&["commit", "--quiet", "--allow-empty", "--message=the fork's"]);
    home.git(&["push", "--quiet", "origin", "fix:refs/pull/7/head"]);
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(home.path("shop"))
        .output()
        .unwrap();
    let head = String::from_utf8(head.stdout).unwrap().trim().to_owned();
    // The checkout moves on: the fork's head is what is begun at, not where it stands.
    home.git(&["commit", "--quiet", "--allow-empty", "--message=later"]);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let told = asked.clone();
    stage.pane.update(stage.cx, |it, _| {
        it.set_opens_task(std::rc::Rc::new(move |asked, _, _| told.borrow_mut().push(asked)));
    });
    stage.pane.update(stage.cx, |it, cx| it.set_shown(true, cx));
    stage.until("the pull request", |it| it.phase == Phase::Loaded);
    assert!(stage.read(|it| it.detail.as_ref().unwrap().cross_repository));
    assert!(stage.read(|it| it.offers_task()));
    stage.pane.update_in(stage.cx, |it, window, cx| it.new_task(window, cx));
    stage.until("asked", |_| !asked.borrow().is_empty());
    let asked = asked.borrow()[0].clone();
    assert_eq!(asked.branch, "pr-7");
    assert_eq!(asked.base.as_deref(), Some(head.as_str()));
    assert!(
        asked
            .text
            .starts_with("Pull request #7: Faster prices\nhttps://github.com/acme/shop/pull/7\n")
    );
    assert!(asked.text.contains("It comes from a fork (fix): this branch, pr-7"), "{}", asked.text);
    // A pull request GitHub has no head of says so.
    let loader = Loader::new(&stage.home.processes, &stage.home.platform.environment());
    let shop = stage.home.path("shop");
    let missing = futures::executor::block_on(loader.fork_base(&shop, 8));
    assert!(missing.unwrap_err().starts_with("#8’s head couldn’t be fetched"));
}

/// Overgit's row opens a pull request in a pane never shown before: picked before the pane is
/// first told where it is, it is that checkout's, not let go.
#[gpui::test]
fn one_picked_before_the_pane_was_told_where_it_is_stays(cx: &mut TestAppContext) {
    let stage = open(cx);
    let shop = stage.home.path("shop");
    stage.pane.update(stage.cx, |it, cx| {
        it.look_at(None, cx);
        it.pick(7, None, cx);
        it.look_at(Some(shop.clone()), cx);
    });
    assert_eq!(stage.pane.read_with(stage.cx, |it, _| it.picked.clone()), Some((7, None)));
    // Another checkout after that lets it go.
    let elsewhere = stage.home.path("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    stage.pane.update(stage.cx, |it, cx| it.look_at(Some(elsewhere), cx));
    assert_eq!(stage.pane.read_with(stage.cx, |it, _| it.picked.clone()), None);
}
