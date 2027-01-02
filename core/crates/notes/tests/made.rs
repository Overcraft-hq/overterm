//! The notes Overterm makes and adds to, and the lists it makes of them.

use std::fs;
use std::time::{Duration, SystemTime};

use jiff::ZonedDateTime;
use jiff::civil::Date;
use overterm_notes::index::{Index, Update};
use overterm_notes::links::Resolver;
use overterm_notes::mention::{self, Mention};
use overterm_notes::obsidian::{LinkFormat, Settings};
use overterm_notes::session::{self, Change, Cost, File, Session, Work};
use overterm_notes::tasks::{self, Dates};
use overterm_notes::vault::{Facts, Made, Problem, Vault};
use overterm_notes::work::{self, Addition, Author, Branch, PullRequest};
use overterm_notes::yaml::Value;
use overterm_notes::{append, parser, search, sections, template};
use tempfile::TempDir;

fn march() -> ZonedDateTime {
    "2026-03-07T09:05:01+00:00[UTC]".parse().unwrap()
}

fn date(text: &str) -> Date {
    text.parse().unwrap()
}

fn folder(files: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::Builder::new().prefix("overterm-made-").tempdir().unwrap();
    for (path, text) in files {
        let place = dir.path().join(path);
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::write(place, text).unwrap();
    }
    dir
}

/// Notes changed one second apart, the first first.
fn index(notes: &[(&str, &str)]) -> Index {
    let mut index = Index::default();
    for (second, (path, text)) in (1..).zip(notes) {
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(second);
        index.set(path, text, Facts { modified, ..Facts::default() });
    }
    index
}

// Templates

#[test]
fn a_template_is_filled_in() {
    let settings =
        Settings { template_date_format: "DD.MM.YYYY".to_owned(), ..Settings::default() };
    for (text, filled) in [
        (
            "# {{title}}\n{{date}} {{ time }} {{date:dddd}} {{Date:[W]WW}} {{other}}",
            "# Plan\n07.03.2026 09:05 Saturday W10 {{other}}",
        ),
        ("{{{title}}} {{title", "{Plan} {{title"),
        ("{{ {{title}} }} {{}} }}", "{{ Plan }} {{}} }}"),
        ("{{time: HH-mm }}", "09-05"),
        ("çay {{TITLE}} ☕", "çay Plan ☕"),
    ] {
        assert_eq!(template::apply(text, "Plan", &march(), &settings), filled, "{text}");
    }
    let many = "{{".repeat(200_000);
    assert_eq!(template::apply(&many, "Plan", &march(), &settings), many);
}

#[test]
fn a_new_note_can_start_from_a_template() {
    let dir = folder(&[
        (".obsidian/templates.json", r#"{"folder": "Templates"}"#),
        ("Templates/Meeting.md", "# {{title}}\n- [ ] "),
        ("Templates/Old/Nested.md", ""),
        ("Templates/10.md", ""),
        ("Templates/9.md", ""),
        ("Plan.md", ""),
    ]);
    let vault = Vault::new(dir.path());
    let mut index = Index::default();
    index.take(Update::all(&vault, &index.known()));
    let templates = template::templates(index.notes(), vault.settings());
    assert_eq!(templates, ["Templates/9.md", "Templates/10.md", "Templates/Meeting.md"]);
    let made = vault.make_note("Standup", "", Some(templates[2]), &march()).unwrap();
    assert_eq!(vault.read(&made).unwrap(), "# Standup\n- [ ] ");
    // A template that can't be read makes no note.
    let gone = vault.make_note("Nothing", "", Some("Templates/Gone.md"), &march()).unwrap_err();
    assert!(gone.is_not_found() && !vault.exists("Nothing.md"));
    assert_eq!(vault.template("Templates/Meeting"), Some("Templates/Meeting.md".to_owned()));
    assert_eq!(vault.template(" /Templates/Meeting.md"), vault.template("Templates/Meeting"));
    assert_eq!((vault.template(""), vault.template("../outside")), (None, None));
}

#[test]
fn daily_notes_are_found_by_their_day() {
    let settings = Settings {
        daily_folder: "Daily/".to_owned(),
        daily_format: "YYYY/MM-DD".to_owned(),
        ..Settings::default()
    };
    let paths = [
        "Daily/2026/03-07.md",
        "Daily/2026/03-01.md",
        "Daily/2026/3-9.md",
        "Daily/notes.md",
        "Other/2026/03-04.md",
        "Daily/2026/03-12.md",
    ];
    let days = template::daily_notes(paths.into_iter(), &settings);
    let found: Vec<&str> = days.iter().map(|(_, path)| *path).collect();
    assert_eq!(found, ["Daily/2026/03-01.md", "Daily/2026/03-07.md", "Daily/2026/03-12.md"]);
    let seventh = template::day_of("Daily/2026/03-07.md", &settings).unwrap();
    assert_eq!(seventh, date("2026-03-07"));
    assert_eq!(template::day_of("daily/2026/03-07.MD", &settings), Some(seventh));
    assert_eq!(template::day_of("daily/2026/03-07.txt", &settings), None);
    assert_eq!(template::beside(seventh, false, &days), Some("Daily/2026/03-01.md"));
    assert_eq!(template::beside(seventh, true, &days), Some("Daily/2026/03-12.md"));
    assert_eq!(template::beside(days[0].0, false, &days), None);
    assert_eq!(template::beside(days[2].0, true, &days), None);
    // From a day that has none, the nearest.
    assert_eq!(template::beside(date("2026-03-09"), false, &days), Some("Daily/2026/03-07.md"));
    assert_eq!(template::daily_note(&march(), &settings), "Daily/2026/03-07.md");
    assert_eq!(template::daily_note(&march(), &Settings::default()), "2026-03-07.md");
}

#[test]
fn todays_note_is_made_from_the_template_once() {
    let settings = r#"{"folder": "Daily/", "format": "YYYY/MM-DD", "template": "Templates/Day"}"#;
    let dir = folder(&[
        (".obsidian/daily-notes.json", settings),
        ("Templates/Day.md", "# {{title}}\n- [ ] "),
    ]);
    let vault = Vault::new(dir.path());
    let made = vault.daily_note(&march()).unwrap();
    assert_eq!(made, Made { path: "Daily/2026/03-07.md".to_owned(), is_new: true });
    assert_eq!(vault.read(&made.path).unwrap(), "# 03-07\n- [ ] ");
    vault.write(&made.path, "# 03-07\n- [ ] ", "edited").unwrap();
    assert_eq!(vault.daily_note(&march()).unwrap(), Made { is_new: false, ..made.clone() });
    assert_eq!(vault.read(&made.path).unwrap(), "edited");
    // Without its template a day still has a note.
    fs::remove_file(dir.path().join("Templates/Day.md")).unwrap();
    let next = march().tomorrow().unwrap();
    assert_eq!(vault.read(&vault.daily_note(&next).unwrap().path).unwrap(), "");
}

// Notes made

#[test]
fn a_link_not_written_yet_is_made_where_it_is_then_found() {
    let dir = folder(&[
        (".obsidian/app.json", r#"{"newFileLocation": "folder", "newFileFolderPath": "Inbox"}"#),
        ("Projects/Plan.md", "[[Later]]"),
    ]);
    let vault = Vault::new(dir.path());
    let link = |target: &str| vault.linked_note(target, "Projects/Plan.md");
    let made = link("Later").unwrap();
    assert_eq!(made, Made { path: "Inbox/Later.md".to_owned(), is_new: true });
    vault.write(&made.path, "", "kept").unwrap();
    assert_eq!(link("later").unwrap(), Made { path: "Inbox/Later.md".to_owned(), is_new: false });
    assert_eq!(vault.read(&made.path).unwrap(), "kept");
    for (target, path) in [
        ("Area/Sub", "Area/Sub.md"),
        ("/Area/Top.md", "Area/Top.md"),
        ("../Above", "Above.md"),
        ("./Beside", "Projects/Beside.md"),
    ] {
        let made = link(target).unwrap();
        assert_eq!(made, Made { path: path.to_owned(), is_new: true }, "{target}");
        let resolver = Resolver::new(["Projects/Plan.md", path]);
        let found = resolver.resolve(target, "Projects/Plan.md").map(|file| &**file);
        assert_eq!(found, Some(path), "{target}");
    }
    assert!(matches!(link("../../Outside"), Err(Problem::Outside(_))));
    for refused in ["", "What?", "a//:b", ".hidden/note"] {
        assert!(matches!(link(refused), Err(Problem::Name(_))), "{refused}");
    }
}

#[test]
fn nothing_is_made_in_obsidians_folder() {
    let dir = folder(&[(".obsidian/app.json", "{}"), ("Templates/T.md", "# {{title}}")]);
    let vault = Vault::new(dir.path());
    let refused = |done: Result<Made, Problem>| assert!(matches!(done, Err(Problem::Obsidians)));
    refused(vault.linked_note(".obsidian/plugins/x/main", "Plan.md"));
    refused(vault.linked_note(".Obsidian/workspace", "Plan.md"));
    let made = vault.make_note("T", ".obsidian", Some("Templates/T.md"), &march());
    assert!(matches!(made, Err(Problem::Obsidians)));
    assert!(matches!(vault.add_folder(".obsidian/New"), Err(Problem::Obsidians)));
    let there: Vec<_> = fs::read_dir(dir.path().join(".obsidian")).unwrap().collect();
    assert_eq!(there.len(), 1);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join(".obsidian"), dir.path().join("Settings"))
            .unwrap();
        assert!(!vault.may_write("Settings/new.md"));
    }
    assert!(vault.may_write("Area/obsidian notes.md"));
}

#[test]
fn new_notes_are_untitled_and_numbered() {
    let dir = folder(&[
        ("Inbox/Untitled.md", ""),
        ("Inbox/.Untitled 1.md.icloud", ""),
        ("Inbox/UNTITLED 2.md", ""),
    ]);
    let vault = Vault::new(dir.path());
    assert_eq!(vault.free_name("Untitled", "md", "Inbox"), "Inbox/Untitled 3.md");
    assert_eq!(vault.free_name("Untitled", "", "Inbox"), "Inbox/Untitled");
    assert_eq!(vault.free_name("Untitled", "md", ""), "Untitled.md");
    assert_eq!(vault.free_name("Untitled", "md", "Not there"), "Not there/Untitled.md");
    let made = vault.make_note(" Ideas.md ", "Inbox", None, &march()).unwrap();
    assert_eq!((&*made, &*vault.read(&made).unwrap()), ("Inbox/Ideas.md", ""));
    let again = vault.make_note("Ideas", "Inbox", None, &march()).unwrap_err();
    assert_eq!(again.to_string(), "There is a note named “Ideas” here already.");
    assert!(matches!(vault.make_note("Away", "..", None, &march()), Err(Problem::Outside(_))));
    let refused = |name| vault.make_note(name, "", None, &march()).unwrap_err().to_string();
    assert_eq!(
        (refused("  "), refused(".md")),
        ("A name, please.".into(), "A name, please.".into())
    );
    assert_eq!(refused("Ideas: one"), "A note's name can't have “:” in it.");
}

// Added to a note

#[test]
fn terminal_text_is_fenced_under_its_command() {
    let settings = Settings::default();
    let entry =
        |text, command, folder| append::terminal(text, command, folder, &march(), &settings);
    assert_eq!(
        entry("a\n```inner```\n", Some("make `x`"), None),
        "#### 09:05 — `make 'x'`\n````\na\n```inner```\n````\n"
    );
    assert_eq!(
        entry("\n\n  ok\n", Some("for i in 1\ndo echo\ndone"), Some("~/app")),
        "#### 09:05 — `for i in 1 do echo done` in ~/app\n```\n  ok\n```\n"
    );
    assert_eq!(entry("", Some(""), Some("")), "#### 09:05\n```\n\n```\n");
    for (note, whole) in [
        ("", "E\n"),
        ("# Day", "# Day\n\nE\n"),
        ("# Day\n", "# Day\n\nE\n"),
        ("# Day\n\n", "# Day\n\nE\n"),
        ("# Day\n\n\n", "# Day\n\n\nE\n"),
        ("# Day\r\n", "# Day\r\n\r\nE\r\n"),
    ] {
        assert_eq!(append::after(note, "E\n"), whole, "{note:?}");
    }
}

#[test]
fn a_quick_line_is_an_item_or_a_task() {
    let item = |text, is_task| append::item(text, is_task);
    assert_eq!(item("check the retry path", false).unwrap(), "- check the retry path");
    assert_eq!(item("  ask about the flag  ", true).unwrap(), "- [ ] ask about the flag");
    assert_eq!(item("two\nlines", false).unwrap(), "- two lines");
    assert_eq!(item("  \n ", true), None);
}

#[test]
fn a_quick_line_goes_under_its_time_and_checkout() {
    let settings = Settings::default();
    let heading = |checkout, branch| append::heading(&march(), &settings, checkout, branch);
    assert_eq!(
        heading(Some("~/code/app"), Some("feature-x")),
        "#### 09:05 — ~/code/app (feature-x)"
    );
    assert_eq!(heading(Some("/srv/app"), None), "#### 09:05 — /srv/app");
    assert_eq!(heading(None, Some("x")), "#### 09:05");
    let under = append::under;
    assert_eq!(under("", "#### 14:05", "- one"), "#### 14:05\n- one\n");
    assert_eq!(
        under("# Today\n\nSome text", "#### 14:05", "- one"),
        "# Today\n\nSome text\n\n#### 14:05\n- one\n"
    );
    // A second thought in the same minute.
    let first = under("# Today\n", "#### 14:05 — ~/app", "- one");
    assert_eq!(
        under(&(first + "\n"), "#### 14:05 — ~/app", "- [ ] two"),
        "# Today\n\n#### 14:05 — ~/app\n- one\n- [ ] two\n"
    );
    assert_eq!(
        under("#### 14:05 — ~/app\n- one\n", "#### 14:06 — ~/app", "- two"),
        "#### 14:05 — ~/app\n- one\n\n#### 14:06 — ~/app\n- two\n"
    );
    assert_eq!(
        under("#### 14:05\n- one\nwritten by hand\n", "#### 14:05", "- two"),
        "#### 14:05\n- one\nwritten by hand\n\n#### 14:05\n- two\n"
    );
    assert_eq!(under("#### 1\r\n- a\r\n", "#### 1", "- b"), "#### 1\r\n- a\r\n- b\r\n");
}

#[test]
fn a_pasted_picture_is_named_and_shown_as_obsidian_does() {
    assert_eq!(append::pasted_name(&march(), "png"), "Pasted image 20260307090501.png");
    let picture = "assets/Pasted image 1.png";
    let resolver = Resolver::new([picture, "Notes/A.md"]);
    let embed = |settings: &Settings| append::embed(picture, "Notes/A.md", &resolver, settings);
    let mut settings = Settings::default();
    assert_eq!(embed(&settings), "![[Pasted image 1.png]]");
    settings.markdown_links = true;
    assert_eq!(embed(&settings), "![](assets/Pasted%20image%201.png)");
    settings.link_format = LinkFormat::Relative;
    assert_eq!(embed(&settings), "![](../assets/Pasted%20image%201.png)");
}

#[test]
fn what_is_pasted_is_kept_where_attachments_go() {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join(".obsidian")).unwrap();
    let says = r#"{"attachmentFolderPath": "./assets"}"#;
    fs::write(folder.path().join(".obsidian/app.json"), says).unwrap();
    let vault = Vault::new(folder.path());
    let file = |name: &str| append::Attached {
        name: name.to_owned(),
        extension: "png".to_owned(),
        contents: name.as_bytes().to_vec(),
    };
    let resolver = Resolver::new(["Map.png", "Work/A.md"]);
    let shown = append::attach(&vault, "Work/A.md", &[file("Map"), file("Map")], &resolver);
    assert_eq!(shown.unwrap(), "![[Work/assets/Map.png]]\n![[Map 1.png]]");
    let kept = fs::read(folder.path().join("Work/assets/Map 1.png")).unwrap();
    assert_eq!(kept, b"Map");
}

// The work's notes

#[test]
fn a_branch_has_a_note() {
    assert_eq!(work::branch_path("overterm", "feat/notes:x"), "Branches/overterm/feat-notes-x.md");
    let settings =
        Settings { template_date_format: "YYYY-MM-DD".to_owned(), ..Settings::default() };
    let branch = Branch { repository: "overterm", branch: "feat/x", checkout: "~/p" };
    let text = branch.text(None, &march(), &settings);
    let note = parser::parse(&text);
    assert_eq!(note.property("branch"), Some(&Value::Text("feat/x".to_owned())));
    assert_eq!(note.property("checkout"), Some(&Value::Text("~/p".to_owned())));
    assert_eq!((note.all_tags(), note.title()), (vec!["branch"], Some("feat/x")));
    // A name that YAML reads as something else.
    for odd in ["#12-fix", "123", "yes", "a'b\"c", "- x"] {
        let text = Branch { branch: odd, ..branch }.text(None, &march(), &settings);
        let note = parser::parse(&text);
        assert_eq!(note.property("branch"), Some(&Value::Text(odd.to_owned())), "{text}");
    }
    let template = "# {{branch}} in {{ Repo }}\nat {{checkout}}, {{date}} — {{title}} {{other}}";
    let branch = Branch { repository: "overterm", branch: "fix/notes", checkout: "/tmp/wt" };
    assert_eq!(
        branch.text(Some(template), &march(), &settings),
        "# fix/notes in overterm\nat /tmp/wt, 2026-03-07 — fix/notes {{other}}"
    );
}

#[test]
fn a_branchs_open_tasks_are_known() {
    let text = "# feat/x\n- [ ] write tests\n- [x] sketch\n- [/] docs";
    let index = index(&[
        ("Branches/overterm/feat-x.md", text),
        ("Projects/Plan.md", "- [ ] not a branch's"),
    ]);
    let notes: Vec<_> = work::branch_notes(&index).into_iter().collect();
    assert_eq!(notes, [("Branches/overterm/feat-x.md", vec!["write tests", "docs"])]);
    assert_eq!(work::branch_mark(0), "Branch note — open it");
    assert_eq!(work::branch_mark(1), "Branch note — 1 open task");
    assert_eq!(work::branch_mark(3), "Branch note — 3 open tasks");
}

#[test]
fn a_brief_is_its_section_or_the_note_without_its_title() {
    for (text, brief) in [
        (
            "---\nbranch: feat/x\n---\n# feat/x\nIntro.\n## Brief\nAdd the board.\n```\n# not a heading\n```\n### Detail\nKeep it.\n## Log\nNot this.",
            "Add the board.\n```\n# not a heading\n```\n### Detail\nKeep it.",
        ),
        ("---\nrepo: o\n---\n# feat/x\n\nDo the thing.\n- [ ] a", "Do the thing.\n- [ ] a"),
        ("# brief\nAll of it", "All of it"),
        ("---\nrepo: o\n---\n# feat/x\n", ""),
        ("First words.\n# Later\nMore", "First words.\n# Later\nMore"),
        ("", ""),
    ] {
        assert_eq!(work::brief(text), brief, "{text}");
    }
    assert_eq!(work::brief(&"x".repeat(9_000)).len(), work::BRIEF);
}

const PULL_REQUEST: &str = r#"{"number": 42, "title": "Retry the upload", "url": "https://github.com/acme/app/pull/42",
    "author": {"login": "dana"}, "baseRefName": "main", "headRefName": "fix/retry",
    "files": [{"path": "Sources/Upload.swift", "additions": 3}, {"path": "README.md"}]}"#;

#[test]
fn a_pull_request_has_a_note() {
    let request = PullRequest::read(PULL_REQUEST.as_bytes()).unwrap();
    assert_eq!((request.number, request.author.as_deref()), (42, Some("dana")));
    assert_eq!(request.head.as_deref(), Some("fix/retry"));
    assert_eq!(request.files, ["Sources/Upload.swift", "README.md"]);
    for other in ["[]", r#"{"number": 1}"#, "no"] {
        assert_eq!(PullRequest::read(other.as_bytes()), None, "{other}");
    }
    let text = request.text("app", "/srv/app", &march());
    assert!(text.starts_with("---\npr: 42\nurl: https://github.com/acme/app/pull/42\n"), "{text}");
    assert!(text.contains("# PR #42: Retry the upload\n"));
    assert!(text.contains("- [ ] `Sources/Upload.swift`\n- [ ] `README.md`\n"));
    assert!(text.contains("by @dana into `main`\n"));
    let url = "https://github.com/acme/app/pull/42".to_owned();
    assert_eq!(PullRequest::of_note(&text), Some((42, Some(url))));
    assert_eq!(PullRequest::path("acme/app", 42), "Reviews/acme-app/PR 42.md");
    assert_eq!(PullRequest::path(" ", 42), "Reviews/repository/PR 42.md");
    assert_eq!(PullRequest::of_note("# Just a note"), None);
    assert_eq!(PullRequest::of_note("---\npr: soon\n---\n"), None);
    assert_eq!(PullRequest::of_note("---\npr: \"7\"\n---\n"), Some((7, None)));
    assert_eq!(PullRequest::of_note("---\npr: -7\n---\n"), None);
}

#[test]
fn a_post_is_the_note_without_its_properties() {
    let comment = |text: &str| work::comment(text);
    assert_eq!(
        comment("---\npr: 4\n---\n\n# Review\nLooks good.\n\n").as_deref(),
        Some("# Review\nLooks good.")
    );
    assert_eq!(comment("---\npr: 4\n---\n\n  \n"), None);
    for letter in ["x", "ş", "👩‍👩‍👧"] {
        let cut = comment(&letter.repeat(work::COMMENT + 10)).unwrap();
        assert_eq!(cut.chars().count(), work::COMMENT);
        assert!(cut.ends_with("longer than a comment can be)"));
    }
}

#[test]
fn a_pull_requests_link_says_where_a_post_goes() {
    for (link, reference) in [
        ("https://github.com/acme/app/pull/42", Some("acme/app#42")),
        (" https://github.example.com/acme/app/pull/7/files ", Some("acme/app#7")),
        ("https://github.com/acme/app/pull/42?w=1#top", Some("acme/app#42")),
        ("https://github.com/acme/app/issues/42", None),
        ("https:///acme/app/pull/42", None),
        ("42", None),
        ("http://github.com/acme/app/pull/42", None),
    ] {
        assert_eq!(PullRequest::reference(link).as_deref(), reference, "{link}");
    }
    let same = PullRequest::is_same_link;
    assert!(same("https://github.com/Acme/app/pull/42/", "https://github.com/acme/app/pull/42"));
    assert!(!same("https://github.com/acme/app/pull/42", "https://github.com/acme/other/pull/42"));
}

fn masked(text: &str) -> String {
    text.replace("sk-abcdef123456", "•••").replace("hunter2", "•••")
}

fn author() -> Author {
    Author {
        agent: Some("Claude Code".to_owned()),
        checkout: Some("shop-api".to_owned()),
        branch: Some("feat/x".to_owned()),
    }
}

#[test]
fn an_agents_title_is_never_a_path() {
    for (title, name) in [
        ("../../etc/passwd", "-..-etc-passwd"),
        ("a/b:c", "a-b-c"),
        (".hidden", "hidden"),
        ("Summary.md", "Summary"),
        ("two\nlines", "two lines"),
        ("  ", "Note"),
        ("...", "Note"),
        ("What? [draft] #1", "What- -draft- -1"),
        ("a\u{0}b\u{7}", "ab"),
    ] {
        assert_eq!(Addition::name(title), name, "{title:?}");
    }
    for long in ["x", "ş", "漢", "👩‍👩‍👧"] {
        let name = Addition::name(&long.repeat(400));
        assert!(name.len() <= 240 && name.starts_with(long), "{name}");
    }
}

#[test]
fn an_addition_says_who_and_no_secret() {
    let body = "Shipped.\napi_key=sk-abcdef123456\nDB postgres://me:hunter2@db/x\n";
    let addition = Addition::new("Done", body, author(), &masked);
    let first = "1970-01-01T00:00:00.5+00:00[UTC]".parse().unwrap();
    let text = addition.text(&first);
    let head = "---\nadded-by: \"Claude Code\"\ncheckout: \"shop-api\"\nbranch: \"feat/x\"\nadded: 1970-01-01T00:00:00Z\n---\nShipped.\n";
    assert!(text.starts_with(head), "{text}");
    assert!(!text.contains("sk-abcdef") && !text.contains("hunter2"));
    // Nothing in a value gets out of its property.
    let odd = Author { agent: Some("a\"b\\c\nd".to_owned()), ..Author::default() };
    let text = Addition::new("Odd", "", odd, &masked).text(&first);
    assert!(text.starts_with("---\nadded-by: \"a\\\"b\\\\c d\"\nadded: "), "{text}");
    assert_eq!(parser::parse(&text).property("added-by").unwrap().as_str(), Some("a\"b\\c d"));
}

#[test]
fn an_addition_is_asked_about_and_never_over_a_note() {
    let body = (1..=12).map(|line| format!("line {line}")).collect::<Vec<_>>().join("\n");
    let addition = Addition::new("Plan", &body, author(), &masked);
    let question = addition.question("Work");
    for said in ["“Plan” in Work/", "Claude Code · shop-api · feat/x", "line 8", "4 more lines"]
    {
        assert!(question.contains(said), "{said}: {question}");
    }
    assert!(!question.contains("line 9"));
    assert!(addition.question("").contains("in the vault's top folder\n"));
    let dir = folder(&[("Work/Plan.md", "# Plan\n")]);
    let vault = Vault::new(dir.path());
    let path = vault.free_name(&addition.name, "md", "Work");
    assert_eq!(path, "Work/Plan 1.md");
    vault.add(&path, addition.text(&march()).as_bytes()).unwrap();
    assert!(vault.add("Work/Plan.md", b"new").is_err());
    assert_eq!(vault.read("Work/Plan.md").unwrap(), "# Plan\n");
}

// Tasks

#[test]
fn a_tasks_dates_are_read() {
    let ship = Dates::of("ship it 📅 2026-03-07 ⏳ 2026-03-05 ✅ 2026-03-06");
    assert_eq!(ship.text, "ship it");
    assert_eq!(ship.due, Some(date("2026-03-07")));
    assert_eq!(ship.scheduled, Some(date("2026-03-05")));
    assert_eq!(ship.done, Some(date("2026-03-06")));
    let call = Dates::of("call [due:: 2026-01-02] back (Scheduled:: 2026-01-01)");
    assert_eq!((call.due, &*call.text), (Some(date("2026-01-02")), "call back"));
    assert_eq!(call.scheduled, Some(date("2026-01-01")));
    for plain in ["nothing dated 2026-03-07", "📅 soon", "📅 2026-02-30", "[due::", "📅", ""]
    {
        assert_eq!(Dates::of(plain), Dates { text: plain.to_owned(), ..Dates::default() });
    }
    let start = Dates::of("📅 later 🛫\u{fe0f} 2026-03-01 go");
    assert_eq!((start.start, &*start.text), (Some(date("2026-03-01")), "📅 later go"));
    let today = date("2026-03-07");
    assert!(!ship.is_overdue(today) && ship.is_overdue(date("2026-03-08")));
    assert_eq!(ship.label(false, today).as_deref(), Some("due today"));
    assert_eq!(ship.label(true, today).as_deref(), Some("done Mar 6"));
    assert_eq!(call.label(false, today).as_deref(), Some("due Jan 2"));
    assert_eq!(call.label(false, date("2027-01-01")).as_deref(), Some("due Jan 2, 2026"));
    assert_eq!(Dates::of("plain").label(false, today), None);
}

#[test]
fn open_tasks_are_listed_by_note() {
    let index = index(&[
        ("Old.md", "# Old plan\n- [ ] a"),
        ("Work/New.md", "- [ ] b\n- [x] done\n- [-] dropped"),
        ("Done.md", "- [x] all done"),
    ]);
    let groups = tasks::open(&index);
    let said: Vec<_> = groups.iter().map(|group| (group.path, group.title)).collect();
    assert_eq!(said, [("Work/New.md", "New"), ("Old.md", "Old plan")]);
    assert_eq!(groups[0].tasks.iter().map(|task| &*task.text).collect::<Vec<_>>(), ["b"]);
    assert_eq!(tasks::more(2, 3).as_deref(), Some("1 more note with open tasks"));
    assert_eq!(tasks::more(60, 75).as_deref(), Some("15 more notes with open tasks"));
    assert_eq!((tasks::more(3, 3), tasks::more(3, 2)), (None, None));
}

#[test]
fn open_tasks_are_filtered_by_their_words_or_their_note() {
    let index = index(&[
        ("Home.md", "- [ ] buy milk"),
        ("Work/Plan.md", "# Release\n- [ ] ship the Café build\n- [ ] write notes"),
    ]);
    let all = tasks::open(&index);
    assert_eq!(tasks::filtered(&all, "  "), all);
    let ship = tasks::filtered(&all, "cafe SHIP");
    assert_eq!((ship.len(), ship[0].path, ship[0].tasks.len()), (1, "Work/Plan.md", 1));
    assert_eq!(tasks::filtered(&all, "release")[0].tasks.len(), 2);
    assert_eq!(tasks::filtered(&all, "work/")[0].path, "Work/Plan.md");
    assert!(tasks::filtered(&all, "nothing").is_empty());
}

// Offered

#[test]
fn a_palette_offers_notes_once_something_is_typed() {
    let index = index(&[
        ("Work/Plan.md", "---\naliases: [Roadmap]\n---\n# Plan\nShip it."),
        ("Plan B.md", "Other plan"),
        ("Drawings/Flow.excalidraw.md", ""),
        ("Inbox.md", ""),
    ]);
    let rows = |query| {
        let rows = search::rows(&index, query, 20).into_iter();
        rows.map(|row| (row.path, row.title, row.subtitle)).collect::<Vec<_>>()
    };
    assert_eq!(rows(" "), []);
    let mut plans = rows("plan");
    plans.sort();
    let [b, a] = [("Plan B.md", "Plan B", "Note"), ("Work/Plan.md", "Plan", "Work")];
    assert_eq!(plans, [b, a].map(|(path, title, folder)| (path, title, folder.to_owned())));
    assert_eq!(rows("roadmap"), [("Work/Plan.md", "Plan", "alias “Roadmap” — Work".to_owned())]);
    assert_eq!(rows("flow")[0].1, "Flow");
    assert_eq!(search::new_name(&index, " Meeting notes "), Some("Meeting notes"));
    assert_eq!(search::new_name(&index, "Meeting.md"), Some("Meeting"));
    for taken in ["plan", "inbox.md", "flow", "a/b", "what?", ".hidden", "   "] {
        assert_eq!(search::new_name(&index, taken), None, "{taken}");
    }
}

#[test]
fn a_link_is_found_where_the_pointer_is() {
    let note = parser::parse("See [[Plan#Goals|the plan]] and ![[Flow]] here");
    let link = note.link_at(8).unwrap();
    assert_eq!((&*link.target, link.heading.as_deref()), ("Plan", Some("Goals")));
    assert_eq!(note.link_at(37).unwrap().target, "Flow");
    assert_eq!((note.link_at(1), note.link_at(30)), (None, None));
    assert_eq!(parser::parse("[[never closed").link_at(4), None);
    let note = parser::parse("[a](docs/a.md#Top)");
    assert!(note.link_at(5).unwrap().is_markdown);
}

#[test]
fn a_glance_is_the_first_lines_or_the_section() {
    let text = "---\ntags: [x]\n---\n# Plan\nOne\n## Goals\nShip\n## Later\nMore";
    let glance = |title, text, anchor, lines| sections::glance(title, text, anchor, lines, 1_200);
    assert_eq!(glance("Plan", text, None, 3), "Plan\n\n# Plan\nOne\n## Goals\n…");
    assert_eq!(glance("Plan", text, Some("Goals"), 12), "Plan › Goals\n\n## Goals\nShip");
    let nope = "Plan › Nope\n\n(nothing under that heading)";
    assert_eq!(glance("Plan", text, Some("Nope"), 12), nope);
    assert_eq!(glance("E", "", None, 12), "E\n\n(an empty note)");
    assert_eq!(sections::glance("E", "şşş", None, 12, 2), "E\n\nşş\n…");
}

// Code a note names

fn mention(path: &str, line: usize, column: usize, end_line: usize) -> Mention {
    let some = |number| Some(number).filter(|number| *number > 0);
    let (line, column, end_line) = (some(line), some(column), some(end_line));
    Mention { path: path.to_owned(), line, column, end_line }
}

#[test]
fn a_mention_is_a_path_with_a_folder_or_a_line() {
    for (word, read) in [
        ("Sources/App/Main.swift:42", mention("Sources/App/Main.swift", 42, 0, 0)),
        ("`src/a.ts:10-20`,", mention("src/a.ts", 10, 0, 20)),
        ("main.go:7:3.", mention("main.go", 7, 3, 0)),
        ("./docs/README.md", mention("docs/README.md", 0, 0, 0)),
        ("(\"src/çay.rs:3\").", mention("src/çay.rs", 3, 0, 0)),
    ] {
        assert_eq!(Mention::parse(word), Some(read), "{word}");
    }
    for prose in [
        "notes.md",
        "e.g.",
        "https://x.io/a.js",
        "../secret/a.txt:1",
        "/etc/hosts.txt:1",
        "~/a/b.txt",
        "a/b.swift:0",
        "a/b.swift:9-3",
        "v1.2",
        "a//b.rs",
        "a/b.rs:1:2:3",
        "a/b.rs:1-2:3",
        "a/b.rs:",
        "a/.env",
        "C:\\a\\b.rs",
        "",
        "`",
        "a/b.rs:99999999999999999999",
    ] {
        assert_eq!(Mention::parse(prose), None, "{prose}");
    }
    assert_eq!(Mention::parse(&format!("a/{}.rs", "b".repeat(500))), None);
}

#[test]
fn a_mention_is_found_where_the_pointer_is() {
    let line = "Fix in `Sources/a.swift:12` first.";
    assert_eq!(Mention::at(line, 12), Some(mention("Sources/a.swift", 12, 0, 0)));
    assert_eq!(
        (Mention::at(line, 1), Mention::at(line, 6), Mention::at(line, 99)),
        (None, None, None)
    );
    assert_eq!(Mention::at("[see](lib/x.rb:3)", 5).unwrap().path, "lib/x.rb");
    assert_eq!(Mention::at("ş\u{3000}a/b.rs", 5).unwrap().path, "a/b.rs");
    // Inside a letter.
    assert_eq!(Mention::at("ş a/b.rs", 1), None);
}

#[test]
fn a_mention_names_a_file_of_its_checkout_only() {
    let dir = folder(&[("repo/src/a.swift", "a\nb\n"), ("outside.txt", "secret")]);
    let root = dir.path().join("repo");
    let link = |file: &str, lines| Mention::link(&dir.path().join(file), &root, lines);
    assert_eq!(link("repo/src/a.swift", Some(7..=7)).unwrap(), "`src/a.swift:7`");
    assert_eq!(link("repo/src/a.swift", Some(7..=9)).unwrap(), "`src/a.swift:7-9`");
    assert_eq!(link("repo/src/a.swift", None).unwrap(), "`src/a.swift`");
    assert_eq!(link("outside.txt", None), None);
    assert_eq!(mention("a/b.swift", 4, 0, 9).to_string(), "a/b.swift:4-9");
    assert_eq!(mention("a/b.swift", 4, 2, 0).to_string(), "a/b.swift:4:2");
    let copied = link("repo/src/a.swift", Some(3..=5)).unwrap();
    assert_eq!(Mention::parse(&copied), Some(mention("src/a.swift", 3, 0, 5)));

    assert_eq!(mention("src/a.swift", 1, 0, 0).file(&root), Some(root.join("src/a.swift")));
    for path in ["src/missing.swift", "src", "../outside.txt", ""] {
        assert_eq!(mention(path, 1, 0, 0).file(&root), None, "{path}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join("outside.txt"), root.join("src/out.txt"))
            .unwrap();
        assert_eq!(mention("src/out.txt", 1, 0, 0).file(&root), None);
    }

    let known = [root.clone()];
    let checkout = |property: &str| mention::checkout(property, dir.path(), &known);
    let said = root.to_str().unwrap();
    for same in [said, &format!("{said}/"), "~/repo", " ~/repo "] {
        assert_eq!(checkout(same), Some(&*root), "{same}");
    }
    for other in ["relative/path", "/etc", "~", "", "~repo", &format!("{said}/src")] {
        assert_eq!(checkout(other), None, "{other}");
    }
}

#[test]
fn a_mentions_code_is_shown_when_it_is_a_small_text() {
    let dir = folder(&[("a.swift", "let a = 1\n")]);
    let file = dir.path().join("a.swift");
    assert_eq!(mention::text(&file, 2_000).as_deref(), Some("let a = 1\n"));
    assert_eq!(mention::text(&file, 4), None);
    assert_eq!(mention::text(dir.path(), 2_000), None);
    assert_eq!(mention::text(&dir.path().join("missing.swift"), 2_000), None);
    fs::write(&file, [0xff, 0xfe, 0xfd]).unwrap();
    assert_eq!(mention::text(&file, 2_000), None);

    let text = (1..=20).map(|line| format!("line {line}")).collect::<Vec<_>>().join("\n");
    let excerpt =
        |line, end, around| mention::excerpt(&text, &mention("a", line, 0, end), around, 14);
    assert_eq!(excerpt(10, 0, 1), " 9  line 9\n10  line 10\n11  line 11");
    assert_eq!(excerpt(99, 0, 0), "20  line 20");
    assert_eq!(excerpt(2, 9_999, usize::MAX).lines().count(), 14);
    assert_eq!(mention::excerpt("a\nb", &mention("a", 0, 0, 0), 3, 14), "1  a\n2  b");
    let long = mention::excerpt(&"ş".repeat(300), &Mention::default(), 3, 14);
    assert_eq!(long.chars().count(), 3 + 200 + 1);
}

#[test]
fn a_session_is_a_note_of_what_was_asked_and_done() {
    let mut session = Session {
        repository: "shop".into(),
        branch: "fix/tax".into(),
        checkout: "~/shop".into(),
        task: "\nFix the tax\nin the cart\n".into(),
        agent: Some("Claude Code".into()),
        conversation: Some("0b1c".into()),
        pull_request: Some("#12 (open)".into()),
        work: Work {
            base: Some("origin/main".into()),
            commits: vec![("a1b2c3d".into(), "Round half up".into())],
            count: 3,
            files: Some(vec![
                File { path: "a.rs".into(), change: Change::Lines(12, 4) },
                File { path: "a.png".into(), change: Change::Binary },
                File { path: "b`.rs".into(), change: Change::New },
            ]),
        },
        cost: Cost::Read {
            dollars: Some(1.2),
            is_partly: false,
            tokens: "340k".into(),
            models: vec!["one".into()],
        },
    };
    let settings = Settings::default();
    let place = session.place(&march());
    assert_eq!(place, ("Sessions/shop".into(), "fix-tax 2026-03-07 0905".into()));
    let text = "---
repo: shop
branch: fix/tax
checkout: ~/shop
agent: Claude Code
session: 0b1c
saved: \"2026-03-07 09:05\"
tags: [session]
---
# Fix the tax

Branch [[Branches/shop/fix-tax|fix/tax]] from `origin/main` · pull request #12 (open)

## Task

> Fix the tax
> in the cart

## Commits

- `a1b2c3d` Round half up
- … and 2 more

## Changed files

3 files · +12 −4 against `origin/main`, uncommitted changes included

- `a.rs` +12 −4
- `a.png` (binary)
- `b'.rs` (new, not committed)

## Cost

≈ $1.20 at list prices · 340k tokens · `one`

_An estimate from the agent’s own log, not your bill._
";
    let said = session.text(&march(), &settings);
    assert_eq!(said, text.replace("\"2026-03-07 09:05\"", "2026-03-07 09:05"));
    let line = session.line("Sessions/shop/fix-tax 1.md", &march(), &settings);
    let link = "[[Sessions/shop/fix-tax 1|2026-03-07 09:05]]";
    assert_eq!(line, format!("- {link} — Claude Code · 3 commits · 3 files"));

    // What isn't known is said, and never as nothing.
    (session.task, session.cost) = (String::new(), Cost::NoAgent);
    (session.branch, session.agent) = ("fix/#12".into(), None);
    session.work = Work::default();
    let said = session.text(&march(), &settings);
    for line in [
        "# fix/#12",
        "Branch [fix/#12](Branches/shop/fix-%2312.md) · pull request #12 (open)",
        "_No task text was kept for this worktree._",
        "_No base to count commits against._",
        "_Git didn’t say which._",
        "_No agent was found in this tab._",
    ] {
        assert!(said.lines().any(|it| it == line), "{line}\n{said}");
    }
}

#[test]
fn a_branchs_note_lists_its_sessions() {
    for (note, linked) in [
        ("", "## Sessions\n\n- new\n"),
        ("# A\n\ntext", "# A\n\ntext\n\n## Sessions\n\n- new\n"),
        ("## Sessions\n", "## Sessions\n\n- new\n"),
        ("## sessions\n\n- old\n", "## sessions\n\n- old\n- new\n"),
        ("## Sessions\n- old\n\n\n## Log\nx", "## Sessions\n- old\n- new\n\n## Log\nx"),
        ("## Sessions\n### May\n- old\n# B\n", "## Sessions\n### May\n- old\n- new\n\n# B\n"),
        ("```\n## Sessions\n```\n", "```\n## Sessions\n```\n\n## Sessions\n\n- new\n"),
        ("## Sessions\r\n\r\n- old\r\n", "## Sessions\r\n\r\n- old\r\n- new\r\n"),
    ] {
        assert_eq!(session::linked(note, "- new"), linked, "{note:?}");
    }
}
