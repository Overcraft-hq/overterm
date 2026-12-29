//! The vault's rows in ⌘K: its notes, and one made by what is typed.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, Entity, PromptLevel, Window, WindowHandle};
use overterm_editor::Target;
use overterm_notes_view::{Notes, Offered};
use overterm_palette_view::{Entry, Group, Typed};
use overterm_window::Workspace;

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
