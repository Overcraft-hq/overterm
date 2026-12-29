//! What a vault has for the text of one of its notes while that is written: a glance at where
//! a link goes, what
//! `[[`, `#`, a property and `/` may become, and a place for what is pasted.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, ClipboardEntry, ClipboardItem, Entity, Image, ImageFormat, Task, WeakEntity};
use jiff::ZonedDateTime;
use overterm_editor::{NoteHelp, Offer};
use overterm_notes::append::{self, Attached};
use overterm_notes::completion::{Completion, Wanted};
use overterm_notes::index::Index;
use overterm_notes::live::To;
use overterm_notes::mention;
use overterm_notes::names;
use overterm_notes::obsidian::Settings;
use overterm_notes::vault::{self, Kind};
use overterm_notes::{drawing, sections};
use overterm_text::Rope;

use crate::hub::Notes;
use crate::links::{Looking, known, meant};

/// What was pasted, before it is read.
enum Pasted {
    Files(Vec<PathBuf>),
    Picture(Image),
}

impl Pasted {
    /// Pictures and PDFs copied as files, or a picture with no text beside it: cells of a
    /// table come with one of themselves.
    fn of(item: &ClipboardItem) -> Option<Self> {
        let is_shown =
            |path: &PathBuf| matches!(Kind::of(&path.to_string_lossy()), Kind::Image | Kind::Pdf);
        let mut has_text = false;
        let mut picture = None;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => {
                    let files: Vec<_> = paths.paths().iter().filter(|it| is_shown(it)).collect();
                    if !files.is_empty() {
                        return Some(Self::Files(files.into_iter().cloned().collect()));
                    }
                    has_text = true;
                }
                ClipboardEntry::String(_) => has_text = true,
                ClipboardEntry::Image(image) => picture = Some(image.clone()),
            }
        }
        picture.filter(|_| !has_text).map(Self::Picture)
    }

    /// Blocks.
    fn read(self) -> Result<Vec<Attached>, String> {
        let file = |path: PathBuf| {
            let said = |it: Option<&std::ffi::OsStr>| {
                it.unwrap_or_default().to_string_lossy().into_owned()
            };
            let contents = std::fs::read(&path).map_err(|error| error.to_string())?;
            let (name, extension) = (said(path.file_stem()), said(path.extension()));
            Ok(Attached { name, extension, contents })
        };
        match self {
            Self::Files(paths) => paths.into_iter().map(file).collect(),
            Self::Picture(image) => {
                let (extension, contents) = match image.format {
                    // Obsidian shows none.
                    ImageFormat::Tiff => ("png", as_png(&image.bytes)?),
                    format => (format.extension(), image.bytes),
                };
                let name = append::pasted_name(&ZonedDateTime::now(), extension);
                let name = names::stem(&name).to_owned();
                Ok(vec![Attached { name, extension: extension.to_owned(), contents }])
            }
        }
    }
}

fn as_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let picture = image::load_from_memory(bytes).map_err(|error| error.to_string())?;
    let mut png = std::io::Cursor::new(Vec::new());
    let written = picture.write_to(&mut png, image::ImageFormat::Png);
    written.map(|()| png.into_inner()).map_err(|error| error.to_string())
}

/// So much is shown of what a link goes to: lines and letters of a note, lines around a
/// place in code and in all.
const GLANCE: (usize, usize) = (12, 1_200);
const AROUND: (usize, usize) = (3, 14);
/// No longer file is read for a glance at it.
const LONGEST: u64 = 2_000_000;

struct Helping {
    notes: WeakEntity<Notes>,
    file: PathBuf,
    /// Its vault, read from the first time something of it is wanted until the
    /// text is closed.
    looking: RefCell<Option<Entity<Looking>>>,
}

impl Notes {
    /// For the text of the note at `file`, as long as that is open.
    pub fn help(notes: &Entity<Self>, file: &Path) -> Rc<dyn NoteHelp> {
        let (notes, file) = (notes.downgrade(), file.to_owned());
        Rc::new(Helping { notes, file, looking: RefCell::default() })
    }
}

impl Helping {
    fn looking(&self, cx: &mut App) -> Option<Entity<Looking>> {
        let book = self.notes.upgrade()?.read(cx).book_of(&self.file, cx)?;
        let mut looking = self.looking.borrow_mut();
        // Another vault may have been chosen.
        if looking.as_ref().is_none_or(|it| it.read(cx).0 != book) {
            *looking = Some(Looking::new(book, cx));
        }
        looking.clone()
    }
}

impl NoteHelp for Helping {
    fn offer(&self, wanted: &Completion, cx: &mut App) -> Offer {
        let now = ZonedDateTime::now();
        if wanted.wanted == Wanted::Command {
            let (index, settings) = (Index::default(), Settings::default());
            return Offer::Known(wanted.candidates(&index, "", &settings, &now));
        }
        let Some(looking) = self.looking(cx) else { return Offer::Known(Vec::new()) };
        let book = looking.read(cx).0.clone();
        let id = looking.entity_id();
        let is_followed = book.read(cx).shown.contains(&id);
        if let Some((vault, index, path)) = known(&book, &self.file, cx) {
            if !is_followed {
                // Known from before: what changed since comes with the next letter.
                book.update(cx, |it, cx| it.show(id, true, cx));
            }
            return Offer::Known(wanted.candidates(&index, &path, vault.settings(), &now));
        }
        if is_followed && book.read(cx).problem.is_some() {
            return Offer::Known(Vec::new());
        }
        let read = book.update(cx, |it, cx| it.is_known(id, cx));
        Offer::Reading(cx.spawn(async move |_| {
            let _ = read.await;
        }))
    }

    fn glance(&self, to: &To, text: &Rope, cx: &mut App) -> Option<Task<Option<String>>> {
        let notes = self.notes.upgrade()?;
        let file = self.file.clone();
        let (target, anchor, is_markdown) = match to {
            To::Address(_) => return None,
            To::Code(mention) => {
                let found = notes.update(cx, |it, cx| it.code(&file, mention, cx));
                let mention = mention.clone();
                return Some(cx.background_executor().spawn(async move {
                    let text = mention::text(&found.await.ok()?, LONGEST)?;
                    let code = mention::excerpt(&text, &mention, AROUND.0, AROUND.1);
                    Some(format!(
                        "{mention} — Go to Definition, or a press in Live Preview, opens it\n\n\
                         ```\n{code}\n```"
                    ))
                }));
            }
            To::Note { target, anchor, is_markdown } => {
                (target.clone(), anchor.clone(), *is_markdown)
            }
        };
        let looking = self.looking(cx)?;
        let (book, id) = (looking.read(cx).0.clone(), looking.entity_id());
        let read = book.update(cx, |it, cx| it.is_known(id, cx));
        let own = text.clone();
        Some(cx.spawn(async move |cx| {
            let _ = read.await;
            let (vault, index, path) = cx.update(|cx| known(&book, &file, cx))?;
            let found = match &*target {
                "" => Some(path.as_str().into()),
                _ => meant(&index, &path, &target, is_markdown),
            };
            let Some(found) = found else {
                return Some(format!("“{target}” isn’t written yet: following the link makes it."));
            };
            let title = vault::title(&found).to_owned();
            let drawn = format!("{title}\n\nAn Excalidraw drawing.");
            match Kind::of(&found) {
                Kind::Note => {}
                Kind::Drawing => return Some(drawn),
                _ => return None,
            }
            let open = if *found == *path {
                Some(own.to_string())
            } else {
                // As it is being written, where it is open.
                let place = vault.place(&found).ok()?;
                cx.update(|cx| {
                    let open = notes.read(cx).open.clone();
                    open(&place, cx)
                })
            };
            let shown = cx.background_executor().spawn(async move {
                if open.is_none() && vault.is_away(&found) {
                    return Some(format!(
                        "{title}\n\nOnly in the cloud, not on this computer yet."
                    ));
                }
                let text = open.or_else(|| vault.read_if_here(&found))?;
                if drawing::is_drawn(&found, &text) {
                    return Some(drawn);
                }
                let (lines, most) = GLANCE;
                Some(sections::glance(&title, &text, anchor.as_deref(), lines, most))
            });
            shown.await
        }))
    }

    fn keep(&self, pasted: &ClipboardItem, cx: &mut App) -> Option<Task<Result<String, String>>> {
        let pasted = Pasted::of(pasted)?;
        let looking = self.looking(cx)?;
        let (book, id) = (looking.read(cx).0.clone(), looking.entity_id());
        let read = book.update(cx, |it, cx| it.is_known(id, cx));
        let file = self.file.clone();
        Some(cx.spawn(async move |cx| {
            let _ = read.await;
            let Some((vault, index, path)) = cx.update(|cx| known(&book, &file, cx)) else {
                return Err("The vault can't be read.".to_owned());
            };
            let folder = vault.folder_for_attachment(&path);
            let folder = if folder.is_empty() { vault.name() } else { folder };
            let kept = cx.background_executor().spawn(async move {
                let files = pasted.read()?;
                let shown = append::attach(&vault, &path, &files, index.resolver());
                shown.map_err(|why| why.to_string())
            });
            let kept = kept.await;
            book.update(cx, |it, cx| it.read_again(cx));
            kept.map_err(|why| format!("The pasted image couldn't be saved in “{folder}”: {why}"))
        }))
    }
}

#[cfg(test)]
#[test]
fn a_picture_obsidian_cant_show_is_made_one_it_can() {
    let mut tiff = std::io::Cursor::new(Vec::new());
    let picture = image::DynamicImage::new_rgba8(3, 2);
    picture.write_to(&mut tiff, image::ImageFormat::Tiff).unwrap();
    let copied = Image::from_bytes(ImageFormat::Tiff, tiff.into_inner());
    let pasted = Pasted::of(&ClipboardItem::new_image(&copied)).unwrap();
    let kept = pasted.read().unwrap().remove(0);
    assert_eq!(kept.extension, "png");
    let kept = image::load_from_memory_with_format(&kept.contents, image::ImageFormat::Png);
    assert_eq!((kept.as_ref().unwrap().width(), kept.unwrap().height()), (3, 2));
}
