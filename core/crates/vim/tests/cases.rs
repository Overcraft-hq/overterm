//! Cases kept as data, `|` the cursor in each, for any engine to be tried on.
//!
//! - `cases/engine.json` has those of the Swift engine's own tests, all of them.
//!   `after` is what is right; where that engine says otherwise, `swift` is what
//!   it says and `why` why not. `sessions` are its tests that go on after an
//!   answer: `keys` are pressed, or something is done outside the engine
//!   (`copy`, `select`), and what else the step names has to be so then.
//! - `cases/vim.json` has more, each answered by Vim itself. `after` is this
//!   engine's answer. `vim` is Vim's where it is another, `swift` the Swift
//!   engine's; the group's `why` says why.
//!
//! `cargo test -p overterm-vim --test cases -- --ignored` asks the Vim installed
//! here again.

mod pane;

use std::process::{Command, Stdio};

use overterm_vim::{Do, Fold, Key, Mode, Scroll};
use pane::{Editor, read};
use serde_json::Value;

const ENGINE: &str = include_str!("cases/engine.json");
const VIM: &str = include_str!("cases/vim.json");

fn parsed(json: &str) -> Value {
    serde_json::from_str(json).expect("the cases are JSON")
}

fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value[name].as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_else(|| panic!("no {name} in {value}"))
}

/// What is wrong with each, all at once.
fn all_right(wrong: &[String], of: usize) {
    assert!(of > 100, "only {of} cases");
    assert!(wrong.is_empty(), "{} of {of} are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn the_swift_engines_cases() {
    let (mut wrong, mut count) = (Vec::new(), 0);
    for group in list(&parsed(ENGINE), "groups") {
        for case in list(group, "cases") {
            let mut editor = Editor::new(text(case, "text"));
            editor.clipboard = group["clipboard"].as_str().map(str::to_owned);
            editor.keys(text(case, "keys"));
            count += 1;
            if editor.shown() != text(case, "after") {
                wrong.push(format!("{}: {case}, got {:?}", group["name"], editor.shown()));
            }
        }
    }
    all_right(&wrong, count);
}

#[test]
fn what_vim_answered() {
    let cases = parsed(VIM);
    let (mut wrong, mut count) = (Vec::new(), 0);
    for group in list(&cases, "groups") {
        for case in list(group, "cases") {
            let mut editor = Editor::new(text(case, "text"));
            editor.clipboard = cases["clipboard"].as_str().map(str::to_owned);
            editor.indents = true;
            editor.keys(text(case, "keys"));
            count += 1;
            let copied = case["copied"].as_str();
            let is_copied = copied.is_none() || copied == editor.clipboard.as_deref();
            if editor.shown() != text(case, "after") || !is_copied {
                let (shown, copied) = (editor.shown(), &editor.clipboard);
                wrong.push(format!("{}: {case}, got {shown:?}, {copied:?}", group["name"]));
            }
        }
    }
    all_right(&wrong, count);
}

#[test]
fn the_swift_engines_sessions() {
    let cases = parsed(ENGINE);
    let sessions = list(&cases, "sessions");
    assert!(!sessions.is_empty());
    for session in sessions {
        let mut editor = Editor::new(text(session, "text"));
        for step in list(session, "steps") {
            let about = format!("{}: {step}", session["name"]);
            editor.asked.clear();
            if let Some(copied) = step["copy"].as_str() {
                editor.clipboard = Some(copied.to_owned());
            }
            if let Some([start, end]) = step["select"].as_array().map(Vec::as_slice) {
                let place = |at: &Value| at.as_u64().expect("a place") as usize;
                editor.select(place(start)..place(end), false);
            }
            let (mut taken, mut statuses) = (true, Vec::new());
            for key in read(step["keys"].as_str().unwrap_or_default()) {
                let before = editor.vim.status();
                taken = editor.key(&key);
                let status = editor.vim.status();
                if status != before {
                    statuses.push(status);
                }
            }
            for (name, wanted) in step.as_object().expect("a step") {
                let vim = &editor.vim;
                let is: Value = match name.as_str() {
                    "keys" | "copy" | "select" => continue,
                    "after" => editor.shown().into(),
                    "mode" => mode(vim.mode()).into(),
                    "status" => vim.status().into(),
                    "statuses" => statuses.clone().into(),
                    "pending" => vim.pending().into(),
                    "taken" => taken.into(),
                    "clipboard" => editor.clipboard.clone().into(),
                    "selection" => vec![editor.selection.start, editor.selection.end].into(),
                    "asked" => editor.asked.iter().map(asked).collect::<Vec<_>>().into(),
                    name => panic!("{name} is no part of a step"),
                };
                assert_eq!(&is, wanted, "{name} of {about}");
            }
        }
    }
}

fn mode(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => "normal",
        Mode::Insert => "insert",
        Mode::Replace => "replace",
        Mode::Visual => "visual",
        Mode::VisualLine => "visual line",
        Mode::CommandLine => "command line",
    }
}

fn asked(what: &Do) -> &'static str {
    match what {
        Do::Scroll(Scroll::Center) => "center",
        Do::Scroll(Scroll::Top) => "top",
        Do::Scroll(Scroll::Bottom) => "bottom",
        Do::Fold(Fold::Toggle) => "fold toggle",
        Do::Fold(Fold::Close) => "fold close",
        Do::Fold(Fold::Open) => "fold open",
        Do::Fold(Fold::CloseAll) => "fold close all",
        Do::Fold(Fold::OpenAll) => "fold open all",
        Do::Save => "save",
        Do::SaveAndClose => "save and close",
        Do::Close { .. } => "close",
        what => panic!("{what:?} is not for the app"),
    }
}

/// Reads the cases, and writes for each the lines, the cursor's line and byte,
/// and the unnamed register. The options are those the app has.
const SCRIPT: &str = r#"
set nocompatible encoding=utf-8 noswapfile nobackup viminfo= belloff=all
set backspace=indent,eol,start nojoinspaces ignorecase smartcase clipboard= nomore
set expandtab shiftwidth=4 softtabstop=4 tabstop=4 autoindent
let s:said = []
for s:case in json_decode(join(readfile($CASES), ''))
  %bwipe!
  enew!
  delmarks!
  let s:levels = &undolevels
  set undolevels=-1
  call setline(1, s:case.lines)
  exe "normal! a \<bs>\<esc>"
  let &undolevels = s:levels
  call setline(1, s:case.lines)
  call setreg('"', s:case.clipboard)
  for s:name in split('abcdefghijklmnopqrstuvwxyz', '\zs') | call setreg(s:name, []) | endfor
  let @/ = ''
  call cursor(s:case.line, s:case.column)
  try | call feedkeys(eval(s:case.keys), 'tx') | catch | endtry
  call add(s:said, [getline(1, '$'), line('.'), col('.'), getreg('"')])
  exe "normal! \<esc>"
endfor
call writefile([json_encode(s:said)], $SAID)
qa!
"#;

/// The keys as a string of Vim's own.
fn quoted(keys: &str) -> String {
    let names = |key: &Key| {
        Some(match key {
            Key::Escape => "\\<Esc>".to_owned(),
            Key::Enter => "\\<CR>".to_owned(),
            Key::Backspace => "\\<BS>".to_owned(),
            Key::Delete => "\\<Del>".to_owned(),
            Key::Tab => "\\<Tab>".to_owned(),
            Key::Left => "\\<Left>".to_owned(),
            Key::Right => "\\<Right>".to_owned(),
            Key::Up => "\\<Up>".to_owned(),
            Key::Down => "\\<Down>".to_owned(),
            Key::Control(letter) => format!("\\<C-{letter}>"),
            Key::Letter(letter) => letter.replace('\\', "\\\\").replace('"', "\\\""),
            _ => return None,
        })
    };
    let keys: String =
        read(keys).iter().map(|key| names(key).expect("a key of the cases")).collect();
    format!("\"{keys}\"")
}

#[test]
#[ignore = "asks the installed vim"]
fn vim_answers_so_still() {
    let cases = parsed(VIM);
    let groups = list(&cases, "groups").iter();
    let cases: Vec<_> = groups.flat_map(|group| list(group, "cases")).collect();
    let folder = tempfile::tempdir().expect("a folder");
    let path = |name: &str| folder.path().join(name);
    let given: Vec<Value> = cases
        .iter()
        .map(|case| {
            let shown = text(case, "text");
            let before = &shown[..shown.find('|').expect("a cursor")];
            let column = before.len() - before.rfind('\n').map_or(0, |at| at + 1) + 1;
            let text = shown.replacen('|', "", 1);
            serde_json::json!({
                "lines": text.split('\n').collect::<Vec<_>>(),
                "line": before.matches('\n').count() + 1,
                "column": column,
                "keys": quoted(self::text(case, "keys")),
                "clipboard": "X",
            })
        })
        .collect();
    std::fs::write(path("cases.json"), Value::from(given).to_string()).expect("written");
    std::fs::write(path("ask.vim"), SCRIPT).expect("written");
    let status = Command::new("vim")
        .args(["-N", "-u", "NONE", "-i", "NONE", "-n", "-X", "--not-a-term", "-T", "dumb", "-S"])
        .arg(path("ask.vim"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", folder.path())
        .env("LANG", "en_US.UTF-8")
        .env("CASES", path("cases.json"))
        .env("SAID", path("said.json"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("vim is installed");
    assert!(status.success(), "{status}");
    let said = parsed(&std::fs::read_to_string(path("said.json")).expect("vim's answers"));
    let said = said.as_array().expect("a list");
    assert_eq!(said.len(), cases.len());
    let mut wrong = Vec::new();
    for (case, said) in cases.iter().zip(said) {
        let place = |at: usize| said[at].as_u64().expect("a place") as usize - 1;
        let mut lines: Vec<String> =
            list_of(&said[0]).iter().map(|line| line.as_str().unwrap_or_default().into()).collect();
        lines[place(1)].insert(place(2), '|');
        let shown = lines.join("\n");
        let wanted = case["vim"].as_str().unwrap_or_else(|| text(case, "after"));
        let copied = case["copied"].as_str().filter(|_| case["vim"].is_null());
        if shown != wanted || copied.is_some_and(|copied| said[3] != copied) {
            wrong.push(format!("{case}, vim says {shown:?}, {}", said[3]));
        }
    }
    all_right(&wrong, cases.len());
}

fn list_of(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}
