//! The app's side: it finds what a drawing asks for among the fonts of this
//! computer, as `usvg` does where it may open files itself.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use overterm_reader::Lost;
use overterm_reader::wire::{In, Out, send_bytes};
use resvg::usvg::FontResolver;
use resvg::usvg::fontdb::{self, Database, ID, Source};

use super::{FILE, Face, Family, Wanted, answer};

/// Of all the fonts one drawing is given.
const TOGETHER: u64 = 400 << 20;

/// So many questions a drawing may put: each can mean a look into every font
/// there is.
const QUESTIONS: usize = 2_000;

/// Reading what fonts there are takes a while: once, and only for a drawing
/// that asks.
static FONTS: LazyLock<Arc<Database>> = LazyLock::new(|| {
    let mut fonts = Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

/// What one drawing asked for so far.
#[derive(Default)]
pub(crate) struct Installed {
    /// Those it has, as they are numbered.
    files: Vec<PathBuf>,
    bytes: u64,
    questions: usize,
}

impl Installed {
    /// A question is read, and its answer given: none too for a font that is
    /// too large, and when there were too many. The drawing is drawn without.
    pub fn answer(&mut self, input: &mut In, to: &mut dyn io::Write) -> Result<(), Lost> {
        let wanted = Wanted::read(input)?;
        self.questions += 1;
        let found = if self.questions <= QUESTIONS { self.find(&wanted) } else { None };
        let Some((path, index, id)) = found.and_then(place) else {
            return Ok(to.write_all(&answer::NONE.to_le_bytes())?);
        };
        let known = self.files.iter().position(|file| *file == path);
        if let Some(file) = known {
            return Ok(say(answer::KNOWN, file, index, to)?);
        }
        let given = FONTS.with_face_data(id, |data, _| {
            let length = data.len() as u64;
            if length > FILE || self.bytes + length > TOGETHER {
                return None;
            }
            self.bytes += length;
            let said = say(answer::NEW, self.files.len(), index, to);
            Some(said.and_then(|()| send_bytes(data, to)))
        });
        match given.flatten() {
            Some(given) => {
                self.files.push(path);
                Ok(given?)
            }
            None => Ok(to.write_all(&answer::NONE.to_le_bytes())?),
        }
    }

    fn find(&self, wanted: &Wanted) -> Option<ID> {
        match wanted {
            Wanted::Named { families, weight, stretch, style } => {
                let mut names = Vec::new();
                for family in families {
                    names.extend(asked_for(family));
                }
                // One there always is, or nearly.
                names.extend(asked_for(&Family::Generic(0)));
                let found = FONTS.query(&fontdb::Query {
                    families: &names,
                    weight: fontdb::Weight(u16::try_from(*weight).unwrap_or(400)),
                    stretch: STRETCHES[(*stretch as usize).clamp(1, 9) - 1],
                    style: match style {
                        1 => fontdb::Style::Italic,
                        2 => fontdb::Style::Oblique,
                        _ => fontdb::Style::Normal,
                    },
                });
                // What letters it lacks are asked for next.
                found.or_else(|| FONTS.faces().next().map(|info| info.id))
            }
            Wanted::With { letter, but } => {
                let but: Vec<ID> = but.iter().filter_map(|face| self.id(*face)).collect();
                // It takes the first as what the other is to be like.
                but.first()?;
                FontResolver::default_fallback_selector()(*letter, &but, &mut Arc::clone(&FONTS))
            }
        }
    }

    fn id(&self, face: Face) -> Option<ID> {
        let path = self.files.get(face.file as usize)?;
        let is_it = |info: &&fontdb::FaceInfo| {
            info.index == face.index && file(&info.source).is_some_and(|file| file == path)
        };
        FONTS.faces().find(is_it).map(|info| info.id)
    }
}

/// `family`, and what is meant where that isn't installed. `fontdb` takes a
/// general one's name from fontconfig's files, the last that is said there,
/// and doesn't look whether there is such a font: on Ubuntu there is none.
fn asked_for(family: &Family) -> impl Iterator<Item = fontdb::Family<'_>> {
    const SERIF: &[&str] = &["Noto Serif", "DejaVu Serif", "Liberation Serif"];
    const SANS: &[&str] =
        &["Noto Sans", "DejaVu Sans", "Liberation Sans", "Adwaita Sans", "Ubuntu Sans"];
    const MONOSPACE: &[&str] =
        &["DejaVu Sans Mono", "Noto Sans Mono", "Liberation Mono", "Adwaita Mono"];
    let (first, instead) = match family {
        // As wide as the one they stand for, letter by letter.
        Family::Name(name) => (
            fontdb::Family::Name(name),
            match &*name.to_ascii_lowercase() {
                "arial" | "helvetica" | "helvetica neue" => {
                    &["Arial", "Liberation Sans", "Nimbus Sans"][..]
                }
                "times" | "times new roman" => {
                    &["Times New Roman", "Liberation Serif", "Nimbus Roman"]
                }
                "courier" | "courier new" => &["Courier New", "Liberation Mono", "Nimbus Mono PS"],
                _ => &[],
            },
        ),
        Family::Generic(1) => (fontdb::Family::SansSerif, SANS),
        Family::Generic(2) => (fontdb::Family::Cursive, SANS),
        Family::Generic(3) => (fontdb::Family::Fantasy, SANS),
        Family::Generic(4) => (fontdb::Family::Monospace, MONOSPACE),
        Family::Generic(_) => (fontdb::Family::Serif, SERIF),
    };
    std::iter::once(first).chain(instead.iter().map(|name| fontdb::Family::Name(name)))
}

fn say(what: u32, file: usize, index: u32, to: &mut dyn io::Write) -> io::Result<()> {
    let mut out = Out::new(to);
    out.number(what)?;
    out.count(file)?;
    out.number(index)?;
    out.done()
}

const STRETCHES: [fontdb::Stretch; 9] = [
    fontdb::Stretch::UltraCondensed,
    fontdb::Stretch::ExtraCondensed,
    fontdb::Stretch::Condensed,
    fontdb::Stretch::SemiCondensed,
    fontdb::Stretch::Normal,
    fontdb::Stretch::SemiExpanded,
    fontdb::Stretch::Expanded,
    fontdb::Stretch::ExtraExpanded,
    fontdb::Stretch::UltraExpanded,
];

fn place(id: ID) -> Option<(PathBuf, u32, ID)> {
    let info = FONTS.face(id)?;
    Some((file(&info.source)?.clone(), info.index, id))
}

/// Every installed font is one.
fn file(source: &Source) -> Option<&PathBuf> {
    match source {
        Source::File(path) | Source::SharedFile(path, _) => Some(path),
        Source::Binary(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the computer has and the drawing asks for.
    #[test]
    fn there_is_a_font_where_there_are_any() {
        let families = [
            Family::Generic(0),
            Family::Generic(1),
            Family::Generic(2),
            Family::Generic(3),
            Family::Generic(4),
            Family::Name("Helvetica".into()),
            Family::Name("No Such Font".into()),
        ];
        for family in families {
            let wanted =
                Wanted::Named { families: vec![family.clone()], weight: 400, stretch: 5, style: 0 };
            let found = Installed::default().find(&wanted).and_then(place);
            assert_eq!(found.is_some(), !FONTS.is_empty(), "{family:?}");
            eprintln!("{family:?}: {found:?}");
        }
    }
}
