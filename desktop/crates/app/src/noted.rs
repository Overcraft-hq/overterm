//! What the app does with notes beside their own view: the vault's rows in ⌘K, which are its
//! notes and one made by what is typed, and a block of shell run in a terminal.
//!
//! A block is run where nothing but a shell can hear it: at a prompt that the person sees
//! beside the note, with nothing typed at it, or else in a new terminal in the checkout that
//! the note is about, or in the note's own folder where no tab is in one. So it never lands in an agent, over ssh, or in a program that waits
//! for a "yes", Terraform's among them. It is asked every time, with all of it and where it
//! goes: a note may have come from somebody else.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, Context, Entity, PromptLevel, Task, Window, WindowHandle};
use overterm_editor::Target;
use overterm_field::here;
use overterm_notes_view::{Inside, Line, Notes, Offered};
use overterm_palette_view::{Entry, Group, Typed};
use overterm_search::checkout::{ContentMatch, Found};
use overterm_search_view::{Asked, InNotes, Scope};
use overterm_settings::visible;
use overterm_terminal::Launch;
use overterm_window::{Corner, Workspace};

use crate::document::Document;
use crate::host::{type_in, types};

/// Of the note in front, where the caret is in a block that can be run.
pub fn run_row(document: &Entity<Document>, cx: &App) -> Option<Entry> {
    let command = document.read(cx).block_at_caret(cx)?;
    let document = document.downgrade();
    let run = move |window: &mut Window, cx: &mut App| {
        let command = command.clone();
        let _ = document.update(cx, |it, cx| it.ask_to_run(command, window, cx));
    };
    let mut entry = Entry::new(Group::Action, "note.run", "Run Code Block in Terminal", run)
        .subtitle("The shell block the caret is in, asked first");
    entry.verb = Some("run it");
    Some(entry)
}

/// The templates that can be put into the note in front, once its vault is read.
pub fn template_rows(document: &Entity<Document>, cx: &mut App) -> Option<Task<Vec<Entry>>> {
    let (notes, file) = document.read(cx).note(cx)?;
    let templates = notes.update(cx, |it, cx| it.templates(&file, cx));
    let document = document.downgrade();
    Some(cx.spawn(async move |_| {
        let entry = |(name, path): (String, String)| {
            let document = document.clone();
            let run = move |window: &mut Window, cx: &mut App| {
                let _ = document.update(cx, |it, cx| it.insert_template(&path, window, cx));
            };
            let title = format!("Insert Template: {name}");
            let mut entry = Entry::new(Group::Action, format!("note.template.{name}"), title, run);
            entry.verb = Some("put it in");
            entry
        };
        templates.await.into_iter().map(entry).collect()
    }))
}

/// Asks about a block's command of the note at `file`, and runs it.
pub fn ask_to_run(
    notes: &Entity<Notes>,
    file: &Path,
    command: String,
    window: &Window,
    cx: &mut Context<Workspace>,
) {
    let about = notes.update(cx, |it, cx| it.checkout_of(file, cx));
    let own = file.parent().unwrap_or(file).to_owned();
    cx.spawn_in(window, async move |this, cx| {
        let Ok(asks) = this.read_with(cx, |it, cx| {
            let free = it.free_terminals(cx).into_iter();
            free.map(|(it, _)| (it.downgrade(), it.read(cx).is_shells())).collect::<Vec<_>>()
        }) else {
            return;
        };
        let looks = cx.background_executor().spawn(async move {
            asks.into_iter().find_map(|(terminal, is_shells)| is_shells().then_some(terminal))
        });
        let (beside, folder) = (looks.await, about.await.unwrap_or(own));
        let asked = here::update(&this, cx, |workspace, window, cx| {
            let beside = beside.and_then(|it| it.upgrade());
            let question = match &beside {
                Some(it) => format!("Run this in “{}”?", it.read(cx).title()),
                None => format!("Run this in a new terminal in {}?", workspace.tilde(&folder)),
            };
            let detail = visible::displayed(&command);
            let answers = ["Cancel", "Run"];
            let said = window.prompt(PromptLevel::Info, &question, Some(&detail), &answers, cx);
            (beside, said)
        });
        let Some((beside, said)) = asked else { return };
        if !matches!(said.await, Ok(1)) {
            return;
        }
        let beside = here::update(&this, cx, |workspace, window, cx| {
            let Some(terminal) = beside else {
                type_in(workspace, folder, command.clone(), true, window, cx);
                return None;
            };
            // The one that the question named, or none.
            if !workspace.free_terminals(cx).iter().any(|it| it.0 == terminal) {
                not_run("something else is going on there now", workspace, window, cx);
                return None;
            }
            workspace.go_to_terminal(&terminal, window, cx);
            Some(terminal.downgrade())
        });
        let Some(Some(terminal)) = beside else { return };
        if let Some(Err(why)) = types(&terminal, &command, true, cx).await {
            here::update(&this, cx, |it, window, cx| not_run(&why, it, window, cx));
        }
    })
    .detach();
}

fn not_run(why: &str, it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let words = format!("The block wasn’t run: {why}");
    let corner = Corner { title: "Notes".into(), words: words.into(), open: None };
    it.show_corner(corner, |_, _, _| (), window, cx);
}

/// `front` is the file in front, which a new note may belong beside.
pub fn palette_rows(notes: &Entity<Notes>, front: Option<PathBuf>) -> Typed {
    let (offers, notes) = (Notes::offers(notes, front), notes.clone());
    Rc::new(move |typed, cx| {
        let (rows, more) = offers.of(typed, cx);
        let entry = |row: overterm_notes_view::Row| {
            let (notes, does) = (notes.clone(), row.does.clone());
            let verb = match &does {
                Offered::Open(_) => "open the note",
                Offered::Make { .. } => "make the note",
            };
            let run = move |window: &mut Window, cx: &mut App| match does.clone() {
                Offered::Open(file) => open(file, window, cx),
                Offered::Make { name, folder } => make(&notes, name, folder, window, cx),
            };
            let mut entry = Entry::new(Group::Note, row.id, row.title, run).subtitle(row.subtitle);
            entry.verb = Some(verb);
            entry
        };
        (rows.into_iter().map(entry).collect(), more)
    })
}

/// The notes of a vault, as the window's search asks for them.
pub fn looked_in(inside: Inside) -> InNotes {
    let (names, lines) = (inside.clone(), inside.clone());
    InNotes {
        names: Rc::new(move |query, most, cx| {
            let found = names.names(query, most, cx);
            cx.background_executor().spawn(async move {
                let found = found.await;
                Found::new(found.items, found.is_cut)
            })
        }),
        lines: Rc::new(move |query, most, cx| {
            let found = lines.lines(query, most, cx);
            cx.background_executor().spawn(async move {
                let found = found.await;
                let line = |it: Line| ContentMatch {
                    path: it.path,
                    line: i64::try_from(it.line).unwrap_or(0) + 1,
                    text: it.text,
                };
                let lines = found.items.into_iter().map(line).collect();
                (Found::new(lines, found.is_cut), found.away)
            })
        }),
        file: Rc::new(move |path, cx| inside.file(path, cx)),
    }
}

/// Lays the window's search over it, at what the notes of a vault say of `words`.
pub fn look_in(
    inside: Inside,
    words: String,
    launch: &Launch,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let (notes, scope) = (Some(looked_in(inside)), Some(Scope::Notes));
    let asked = Asked { needle: Some(words), notes, scope, ..Asked::default() };
    crate::host::looks(launch, asked, workspace, window, cx);
}

fn open(file: PathBuf, window: &Window, cx: &mut App) {
    let here = window.window_handle().downcast::<Workspace>();
    // Which window has it is looked for in all of them, this one too.
    cx.defer(move |cx| crate::host::go_to(&Target::File(file), here, cx));
}

fn make(notes: &Entity<Notes>, name: String, folder: String, window: &Window, cx: &mut App) {
    let here: Option<WindowHandle<Workspace>> = window.window_handle().downcast();
    let title = format!("“{name}” couldn’t be made");
    let making = Notes::make(notes, name, folder, cx);
    cx.spawn(async move |cx| match (making.await, here) {
        (Ok(file), here) => {
            cx.update(|cx| crate::host::go_to(&Target::File(file), here, cx));
        }
        (Err(why), Some(here)) => {
            let _ = here.update(cx, |_, window, cx| {
                let said = window.prompt(PromptLevel::Warning, &title, Some(&why), &["OK"], cx);
                cx.background_executor().spawn(async move { said.await.ok() }).detach();
            });
        }
        (Err(_), None) => {}
    })
    .detach();
}
