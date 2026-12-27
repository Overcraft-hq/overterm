//! Another name for what the caret is on, everywhere in the checkout. The
//! language server says where; what will change is made ready and said before
//! anything does, and so is which files can't be changed. A file that is open
//! in a pane changes there, any other on the disk.

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, AppContext as _, AsyncApp, BackgroundExecutor, Bounds, Context, Entity, Global,
    PromptLevel, Role, SharedString, Subscription, Task, WeakEntity, Window, div, prelude::*, px,
    size,
};
use gpui_base::input::{Enter, Escape, Input, InputAccessibility, InputEvent, InputState};
use overterm_field::here;
use overterm_lsp::{Fault, FileEdit, WorkspaceEdit};
use overterm_text::{Change, Disk, Document, Edit, Kind, Rope, Selection, Splice};

use crate::bridge::{moved, sorted};
use crate::keys;
use crate::matching::is_name;
use crate::pane::EditorPane;
use crate::picker::{field_style, raised};
use crate::places::top;
use crate::popup::{Popup, child};

/// So many files are named in a question; the rest are counted.
const NAMED: usize = 12;

const HOW: &str = if cfg!(target_os = "macos") {
    "Return renames it, Esc leaves it"
} else {
    "Enter renames it, Esc leaves it"
};

/// The field for the new name, at the old one.
pub(crate) struct Renaming {
    place: Selection,
    old: String,
    field: Entity<InputState>,
    said: SharedString,
    asking: Option<Task<()>>,
    _events: Subscription,
}

/// The panes that have a file, whatever window they are in.
#[derive(Default)]
struct Panes(Vec<WeakEntity<EditorPane>>);

impl Global for Panes {}

/// What a pane has as a file's edits are made ready.
struct Seen {
    pane: WeakEntity<EditorPane>,
    path: PathBuf,
    text: Rope,
    version: u64,
    is_unsaved: bool,
    can_edit: bool,
}

/// One file's part, ready to be made.
struct Part {
    name: String,
    places: usize,
    way: Way,
}

enum Way {
    /// For the text a pane has at this version.
    InPane { pane: WeakEntity<EditorPane>, version: u64, changes: Vec<Change> },
    /// Changed, and to be written.
    OnDisk(Box<Document>),
}

/// A file that keeps the old name, and why.
struct Refused {
    name: String,
    why: String,
}

#[derive(Default)]
struct Plan {
    parts: Vec<Part>,
    refused: Vec<Refused>,
}

const EDITED: &str = "it was edited meanwhile";

/// Reads what isn't open; not on the interface's thread.
fn plan(edit: &WorkspaceEdit, panes: &[Seen], own: Option<&Path>) -> Plan {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let panes: Vec<_> = panes.iter().map(|pane| (real(&pane.path), pane)).collect();
    let own = own.map(real);
    let top = own.as_deref().and_then(top);
    let mut plan = Plan::default();
    for file in &edit.files {
        let path = real(&file.path);
        let name = top.and_then(|top| path.strip_prefix(top).ok()).unwrap_or(&path);
        let name = name.display().to_string();
        let pane = panes.iter().find(|(one, _)| *one == path).map(|(_, pane)| *pane);
        match part(file, pane) {
            Ok((0, _)) => {}
            Ok((places, way)) => plan.parts.push(Part { name, places, way }),
            Err(why) => plan.refused.push(Refused { name, why }),
        }
    }
    plan
}

fn part(file: &FileEdit, pane: Option<&Seen>) -> Result<(usize, Way), String> {
    if let Some(pane) = pane {
        if !pane.can_edit {
            return Err("it can only be read".into());
        }
        if pane.is_unsaved && !file.is_open() {
            return Err("it has unsaved edits the language server doesn’t know of".into());
        }
        let changes = file.changes(&pane.text).ok_or(EDITED)?;
        let (pane, version) = (pane.pane.clone(), pane.version);
        return Ok((changes.len(), Way::InPane { pane, version, changes }));
    }
    let mut document = Document::open(&file.path).map_err(|error| error.to_string())?;
    if let Some(why) = document.read_only() {
        return Err(why.to_owned());
    }
    let changes = file.changes(document.buffer().text()).ok_or(EDITED)?;
    let places = changes.len();
    let edit = Edit { changes, selections: Vec::new() };
    let edited = document.buffer_mut().edit(edit, Kind::Command, &[]);
    edited.map_err(|error| error.to_string())?;
    Ok((places, Way::OnDisk(Box::new(document))))
}

/// Writes a file that is as it was read. One that is gone isn't made again.
fn write(document: &mut Document) -> Result<(), String> {
    let looked = document.file().map(|file| file.look());
    if !matches!(looked, Some(Ok(Disk::Same))) {
        return Err(EDITED.into());
    }
    let save = document.save().map_err(|error| error.to_string())?;
    save.run().map(drop).map_err(|error| error.to_string())
}

/// `3 places in 2 files`.
fn counted(parts: &[Part]) -> String {
    let several = |count: usize, one: &str| match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {one}s"),
    };
    let places = parts.iter().map(|part| part.places).sum();
    format!("{} in {}", several(places, "place"), several(parts.len(), "file"))
}

/// The first of these, a line each, and how many more there are.
fn named(lines: impl ExactSizeIterator<Item = String>) -> String {
    let more = lines.len().saturating_sub(NAMED);
    let mut named: Vec<_> = lines.take(NAMED).collect();
    if more > 0 {
        named.push(format!("and {more} more"));
    }
    named.join("\n")
}

impl Plan {
    fn is_only(&self, pane: &WeakEntity<EditorPane>) -> bool {
        let is_its =
            |part: &Part| matches!(&part.way, Way::InPane { pane: one, .. } if one == pane);
        self.refused.is_empty() && self.parts.iter().all(is_its)
    }

    /// What will change, and what won't.
    fn said(&self) -> String {
        let mut said = Vec::new();
        if !self.parts.is_empty() {
            let part = |part: &Part| format!("{}: {}", part.name, part.places);
            let files = named(self.parts.iter().map(part));
            said.push(format!("{}\n{files}", counted(&self.parts)));
        }
        if !self.refused.is_empty() {
            said.push(kept(&self.refused));
        }
        said.join("\n\n")
    }
}

fn kept(refused: &[Refused]) -> String {
    let files = named(refused.iter().map(|one| format!("{}: {}", one.name, one.why)));
    format!("The old name stays in\n{files}")
}

/// Has every part made, as far as it can still be; those that couldn't.
async fn make(parts: Vec<Part>, executor: &BackgroundExecutor, cx: &mut AsyncApp) -> Vec<Refused> {
    let mut refused = Vec::new();
    let (mut on_disk, mut in_panes) = (Vec::new(), Vec::new());
    for Part { name, way, .. } in parts {
        match way {
            Way::OnDisk(document) => on_disk.push((name, document)),
            Way::InPane { pane, version, changes } => {
                in_panes.push((name, pane, version, changes));
            }
        }
    }
    // Those that may fail go first.
    let are_others = !on_disk.is_empty() || in_panes.len() > 1;
    let written = executor.spawn(async move {
        let write = |(name, mut document): (String, Box<Document>)| {
            write(&mut document).err().map(|why| Refused { name, why })
        };
        on_disk.into_iter().filter_map(write).collect::<Vec<_>>()
    });
    refused.extend(written.await);
    for (name, pane, version, changes) in in_panes {
        let made = EditorPane::in_window(&pane, cx, |pane, window, cx| {
            if pane.document.buffer().version() != version || !pane.can_edit() {
                return false;
            }
            let was_unsaved = pane.is_unsaved();
            let selections = sorted(&pane.standing(cx));
            pane.edit(Edit::carrying(changes, &selections), Kind::Command, window, cx);
            // The others are written: this one with them, unless there is
            // more in it that the person hasn't saved.
            if are_others && !was_unsaved {
                pane.save(window, cx).detach();
            }
            true
        });
        if !made.unwrap_or(false) {
            refused.push(Refused { name, why: EDITED.into() });
        }
    }
    refused
}

impl EditorPane {
    /// Others' names change in it too.
    pub(crate) fn is_known(cx: &mut Context<Self>) {
        let pane = cx.weak_entity();
        let panes = &mut cx.default_global::<Panes>().0;
        panes.retain(|pane| pane.is_upgradable());
        panes.push(pane);
    }

    pub(crate) fn known(cx: &mut Context<Self>) -> Vec<WeakEntity<Self>> {
        cx.default_global::<Panes>().0.clone()
    }

    /// The panes of the other files that are open, one of each.
    pub(crate) fn others<'a>(&self, cx: &'a Context<Self>) -> Vec<&'a Self> {
        let own = cx.weak_entity();
        let mut panes: Vec<&Self> = Vec::new();
        for pane in cx.try_global::<Panes>().into_iter().flat_map(|panes| &panes.0) {
            if *pane != own
                && let Some(pane) = pane.upgrade().map(|pane| pane.read(cx))
                && pane.file() != self.file()
                && !panes.iter().any(|one| one.file() == pane.file())
            {
                panes.push(pane);
            }
        }
        panes
    }

    /// Asks for a new name for what the caret is on, or right after.
    pub(crate) fn rename_symbol(
        &mut self,
        _: &keys::RenameSymbol,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.service.server.is_none() {
            return self.say_fault(&Fault::NoServer, cx);
        }
        if !self.can_edit() {
            return;
        }
        let place = self.word_at_caret(cx);
        let old = self.text().slice(place.clone()).to_string();
        if !old.chars().next().is_some_and(is_name) {
            return self.say("There is no name here", cx);
        }
        // To be seen, and for the server to know which is meant.
        let caret = self.standing(cx)[0].0.start.clamp(place.start, place.end);
        self.go(vec![(caret..caret, false)], cx);
        let label = SharedString::from(format!("New name for {old}"));
        let field = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("New name").context_menu(false);
            field.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput)).with_label(Some(label)),
            );
            field.set_value(old.clone(), window, cx);
            field.select_all(window, cx);
            field
        });
        let events = here::subscribe(&field, window, cx, |pane, _, event, window, cx| {
            // A click elsewhere; not when the whole window is left.
            if matches!(event, InputEvent::Blur) && window.is_window_active() {
                pane.renaming = None;
                cx.notify();
            }
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        self.renaming =
            Some(Renaming { place, old, field, said: HOW.into(), asking: None, _events: events });
        cx.notify();
    }

    pub(crate) fn renaming_follows(&mut self, splices: &[Splice]) {
        if let Some(renaming) = &mut self.renaming {
            let start = moved(splices, renaming.place.start, false);
            renaming.place = start..moved(splices, renaming.place.end, true).max(start);
        }
    }

    pub(crate) fn leave_renaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.take().is_some() {
            self.take_keyboard(window, cx);
            cx.notify();
        }
    }

    /// Asks the server; what it can't do is said at the field, for another
    /// name.
    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = &mut self.renaming else { return };
        let new = renaming.field.read(cx).text().to_string().trim().to_owned();
        if new.is_empty() || new == renaming.old {
            return self.leave_renaming(window, cx);
        }
        let Some(server) = &self.service.server else { return };
        // A word's end is still the word; its start is in no doubt.
        let answer = server.rename(renaming.place.start, &new);
        renaming.said = "Asking the language server…".into();
        renaming.asking = Some(cx.spawn_in(window, async move |pane, cx| {
            let answer = answer.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| match answer {
                Ok(edit) => {
                    let old = pane.renaming.as_ref().map(|renaming| renaming.old.clone());
                    pane.leave_renaming(window, cx);
                    pane.make_ready(edit, old.unwrap_or_default(), new, window, cx);
                }
                Err(fault) => {
                    let words = pane.fault_words(&fault);
                    if let Some(renaming) = &mut pane.renaming {
                        (renaming.said, renaming.asking) = (words.into(), None);
                    }
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// The edit is there: what it comes to is found, said, and done. From
    /// here on it goes to its end, whatever becomes of this pane.
    fn make_ready(
        &mut self,
        edit: WorkspaceEdit,
        old: String,
        new: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panes = Self::known(cx);
        let own = cx.weak_entity();
        let seen: Vec<_> = panes
            .into_iter()
            .filter_map(|weak| {
                if weak == own {
                    return self.seen_as(weak);
                }
                weak.upgrade()?.read(cx).seen_as(weak)
            })
            .collect();
        let file = self.file().map(Path::to_owned);
        let executor = cx.background_executor().clone();
        let ready = executor.spawn(async move { plan(&edit, &seen, file.as_deref()) });
        cx.spawn_in(window, async move |pane, cx| {
            let plan = ready.await;
            let is_only = plan.is_only(&pane);
            if plan.parts.is_empty() && plan.refused.is_empty() {
                let _ = pane.update(cx, |pane, cx| pane.say("Nothing has that name", cx));
                return;
            }
            if !is_only {
                let (question, choices): (_, &[&str]) =
                    match (plan.parts.is_empty(), plan.refused.is_empty()) {
                        (true, _) => (format!("“{old}” can’t be renamed"), &["OK"]),
                        (_, true) => (format!("Rename “{old}” to “{new}”?"), &["Rename", "Cancel"]),
                        (_, false) => (
                            format!("Rename “{old}” to “{new}” where it can be?"),
                            &["Rename There", "Cancel"],
                        ),
                    };
                let level = match plan.refused.is_empty() {
                    true => PromptLevel::Info,
                    false => PromptLevel::Warning,
                };
                let said = plan.said();
                let Ok(answer) = cx
                    .update(|window, cx| window.prompt(level, &question, Some(&said), choices, cx))
                else {
                    return;
                };
                if !matches!(answer.await, Ok(0)) || plan.parts.is_empty() {
                    return;
                }
            }
            let done = format!("Renamed {}", counted(&plan.parts));
            let refused = make(plan.parts, &executor, cx).await;
            if refused.is_empty() {
                let _ = pane.update(cx, |pane, cx| pane.say(done, cx));
                return;
            }
            let _ = cx.update(|window, cx| {
                let words = "Not all of it was renamed";
                let answer =
                    window.prompt(PromptLevel::Warning, words, Some(&kept(&refused)), &["OK"], cx);
                cx.background_executor().spawn(answer).detach();
            });
        })
        .detach();
    }

    /// None while its file is still read: that is as the disk has it.
    fn seen_as(&self, pane: WeakEntity<Self>) -> Option<Seen> {
        if self.is_reading() {
            return None;
        }
        let buffer = self.document.buffer();
        Some(Seen {
            pane,
            path: self.file()?.to_owned(),
            text: buffer.text().clone(),
            version: buffer.version(),
            is_unsaved: self.is_unsaved(),
            can_edit: self.can_edit(),
        })
    }

    /// The field, at the name; at the text's top when that isn't seen.
    pub(crate) fn rename_box(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let place = self.renaming.as_ref()?.place.start;
        let at = self.pin(place, cx).or_else(|| {
            let view = self.view.read(cx);
            let (area, height) = (view.text_bounds()?, view.line_height()?);
            Some(Bounds::new(area.origin, size(px(0.), height)))
        })?;
        let (renaming, look) = (self.renaming.as_ref()?, &self.look);
        renaming.field.update(cx, |field, _| field.set_editor_style(field_style(look)));
        let content = raised(look)
            .w(px(320.))
            .px(px(10.))
            .py(px(7.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .capture_action(cx.listener(|pane, _: &Enter, window, cx| {
                cx.stop_propagation();
                pane.rename(window, cx);
            }))
            .capture_action(cx.listener(|pane, _: &Escape, window, cx| {
                cx.stop_propagation();
                pane.leave_renaming(window, cx);
            }))
            .child(div().overflow_hidden().child(Input::new(&renaming.field)))
            .child(
                div()
                    .id("renaming")
                    .role(Role::Status)
                    .aria_label(renaming.said.clone())
                    .text_color(look.dim)
                    .child(renaming.said.clone()),
            );
        let content = child(content, (320., f32::MAX));
        // The names are under one another.
        Some(Popup::new(at, content).before(px(11.)).shown())
    }

    #[cfg(test)]
    pub(crate) fn renames(&self) -> Option<String> {
        self.renaming.as_ref().map(|renaming| renaming.said.to_string())
    }
}
