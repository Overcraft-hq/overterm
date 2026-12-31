use std::io;
use std::path::PathBuf;
use std::sync::LazyLock;

use fontdb::{Database, FaceInfo, ID, Source};
use overterm_reader::wire::{In, Out, send_bytes};
use overterm_reader::{Clock, Lost};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider as _;
use skrifa::{FontRef, MetadataProvider as _};

use crate::{FILE, Face, Family, Generic, Script, Style, Wanted, answer};

/// Of all the fonts one program is given.
const TOGETHER: u64 = 400 << 20;

/// So many questions a file may have put: each can mean a look into every font
/// there is.
const QUESTIONS: usize = 2_000;

/// Reading what fonts there are takes a while: once, and only for a file that
/// asks.
static FONTS: LazyLock<Database> = LazyLock::new(|| {
    let mut fonts = Database::new();
    fonts.load_system_fonts();
    fonts
});

/// The app's side: what one program asked for so far.
#[derive(Debug, Default)]
pub struct Installed {
    /// Those it has, as they are numbered.
    files: Vec<PathBuf>,
    bytes: u64,
    questions: usize,
}

impl Installed {
    /// A question is read, and its answer given: none too for a font that is
    /// too large, and when there were too many. What asked goes on without.
    ///
    /// While the app looks, and reads the font from the disk, `clock` stands: the
    /// first time that can take many seconds.
    pub fn answer(
        &mut self,
        input: &mut In,
        to: &mut dyn io::Write,
        clock: &Clock,
    ) -> Result<(), Lost> {
        let wanted = Wanted::read(input)?;
        self.questions += 1;
        let found = (self.questions <= QUESTIONS).then(|| clock.stands(|| self.find(&wanted)));
        let Some((path, index, id)) = found.flatten().and_then(place) else {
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
            clock.stands(|| read_through(data));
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
                names.extend(asked_for(&Family::Generic(Generic::Serif)));
                let stretch = STRETCHES[(*stretch as usize).clamp(1, 9) - 1];
                // What letters it lacks are asked for next.
                query(&names, *weight, stretch, *style)
                    .or_else(|| FONTS.faces().next().map(|info| info.id))
            }
            Wanted::With { letter, but } => {
                let but: Vec<ID> = but.iter().filter_map(|face| self.id(*face)).collect();
                let like = FONTS.face(*but.first()?)?;
                let is_alike = |info: &&FaceInfo| {
                    !but.contains(&info.id)
                        && (info.style == like.style
                            || info.weight == like.weight
                            || info.stretch == like.stretch)
                };
                having(*letter, FONTS.faces().filter(is_alike).map(|info| info.id))
            }
            Wanted::Called { names, weight, style } => called(names, *weight, *style),
            Wanted::Script { script, is_serif, weight } => {
                let (letter, serif, sans) = common(*script);
                let (first, then) = if *is_serif { (serif, sans) } else { (sans, serif) };
                let of_list = first.iter().chain(then).filter_map(|name| {
                    query(&[fontdb::Family::Name(name)], *weight, STRETCHES[4], Style::Upright)
                });
                having(letter, of_list.chain(FONTS.faces().map(|info| info.id)))
            }
        }
    }

    fn id(&self, face: Face) -> Option<ID> {
        let path = self.files.get(face.file as usize)?;
        let is_it = |info: &&FaceInfo| {
            info.index == face.index && file(&info.source).is_some_and(|file| file == path)
        };
        FONTS.faces().find(is_it).map(|info| info.id)
    }
}

fn query(
    families: &[fontdb::Family<'_>],
    weight: u32,
    stretch: fontdb::Stretch,
    style: Style,
) -> Option<ID> {
    FONTS.query(&fontdb::Query {
        families,
        weight: fontdb::Weight(u16::try_from(weight).unwrap_or(400)),
        stretch,
        style: match style {
            Style::Upright => fontdb::Style::Normal,
            Style::Italic => fontdb::Style::Italic,
            Style::Oblique => fontdb::Style::Oblique,
        },
    })
}

/// A file is mapped, and read where it is first looked at: here all of it is.
fn read_through(data: &[u8]) {
    /// No system reads less at once.
    const PAGE: usize = 4096;
    std::hint::black_box(data.iter().step_by(PAGE).fold(0, |all, byte| all ^ byte));
}

/// The first of `ids` that can draw `letter`; if none can, one that at least
/// knows it, for there are letters without a picture. macOS has some of its
/// fonts in a form that nothing but itself draws.
fn having(letter: char, ids: impl Iterator<Item = ID>) -> Option<ID> {
    let mut blank = None;
    for id in ids {
        let has = FONTS.with_face_data(id, |data, index| draws(data, index, letter));
        match has.flatten() {
            Some(true) => return Some(id),
            Some(false) => blank = blank.or(Some(id)),
            None => {}
        }
    }
    blank
}

/// Whether a font has a picture of a letter; none if it doesn't know it.
fn draws(data: &[u8], index: u32, letter: char) -> Option<bool> {
    let font = FontRef::from_index(data, index).ok()?;
    // A font of symbols has them in the letters' places: a hand for an "a".
    let letters = Some(font.charmap()).filter(|letters| !letters.is_symbol())?;
    let glyph = letters.map(letter).filter(|glyph| glyph.to_u32() != 0)?;
    let has_outline = || {
        let mut pen = Asked(false);
        let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        let outline = font.outline_glyphs().get(glyph)?;
        outline.draw(settings, &mut pen).ok()?;
        pen.0.then_some(())
    };
    let in_svg = || font.svg().ok()?.glyph_data(glyph).ok()?;
    Some(
        has_outline().is_some()
            || font.color_glyphs().get(glyph).is_some()
            || in_svg().is_some()
            || font.bitmap_strikes().glyph_for_size(Size::unscaled(), glyph).is_some(),
    )
}

/// Asked only whether there is an outline.
struct Asked(bool);

impl OutlinePen for Asked {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {
        self.0 = true;
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.0 = true;
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.0 = true;
    }
    fn close(&mut self) {}
}

/// By the name it has in PostScript first, which says all of it, and by its
/// family's otherwise.
fn called(names: &[String], weight: u32, style: Style) -> Option<ID> {
    for name in names.iter().map(|name| bare(name)).filter(|name| !name.is_empty()) {
        if let Some(info) = FONTS.faces().find(|info| bare(&info.post_script_name) == name) {
            return Some(info.id);
        }
    }
    for name in names {
        let name = bare(name.split([',', '-']).next().unwrap_or_default());
        let family = FONTS.faces().filter(|_| !name.is_empty()).find_map(|info| {
            info.families.iter().map(|(family, _)| family).find(|family| bare(family) == name)
        });
        if let Some(family) = family {
            return query(&[fontdb::Family::Name(family)], weight, STRETCHES[4], style);
        }
    }
    None
}

/// `Segoe UI`, `SegoeUI` and `segoe-ui` are one.
fn bare(name: &str) -> String {
    let letters = name.chars().filter(|letter| !matches!(letter, ' ' | '-' | '_' | ','));
    letters.flat_map(char::to_lowercase).collect()
}

/// A letter that only fonts for this script have, and the families that macOS,
/// Windows and Linux come with: with serifs, and without.
fn common(script: Script) -> (char, &'static [&'static str], &'static [&'static str]) {
    match script {
        Script::Japanese => (
            'あ',
            &["Hiragino Mincho ProN", "Yu Mincho", "MS Mincho", "Noto Serif CJK JP", "IPAMincho"],
            &[
                "Hiragino Sans",
                "Hiragino Kaku Gothic ProN",
                "Yu Gothic",
                "Meiryo",
                "MS Gothic",
                "Noto Sans CJK JP",
                "IPAGothic",
            ],
        ),
        Script::Simplified => (
            '们',
            &["Songti SC", "STSong", "SimSun", "Noto Serif CJK SC", "AR PL UMing CN"],
            &[
                "PingFang SC",
                "Hiragino Sans GB",
                "Heiti SC",
                "Microsoft YaHei",
                "SimHei",
                "Noto Sans CJK SC",
                "WenQuanYi Zen Hei",
                "WenQuanYi Micro Hei",
            ],
        ),
        Script::Traditional => (
            '們',
            &["Songti TC", "PMingLiU", "MingLiU", "Noto Serif CJK TC", "AR PL UMing TW"],
            &["PingFang TC", "Heiti TC", "Microsoft JhengHei", "Noto Sans CJK TC"],
        ),
        Script::Korean => (
            '한',
            &["AppleMyungjo", "Nanum Myeongjo", "Batang", "Noto Serif CJK KR"],
            &["Apple SD Gothic Neo", "Malgun Gothic", "Gulim", "Noto Sans CJK KR", "NanumGothic"],
        ),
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
        Family::Generic(Generic::Sans) => (fontdb::Family::SansSerif, SANS),
        Family::Generic(Generic::Cursive) => (fontdb::Family::Cursive, SANS),
        Family::Generic(Generic::Fantasy) => (fontdb::Family::Fantasy, SANS),
        Family::Generic(Generic::Monospace) => (fontdb::Family::Monospace, MONOSPACE),
        Family::Generic(Generic::Serif) => (fontdb::Family::Serif, SERIF),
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

/// The families installed, sorted and each once, and those of them whose faces
/// are all fixed-pitch: what a font setting's list offers. The first time it
/// reads every font there is, which takes a while: never on the interface's
/// thread.
pub fn families() -> Families {
    let mut all = std::collections::BTreeMap::<String, bool>::new();
    for face in FONTS.faces() {
        // The first name is the English one, as the system lists it.
        let Some((name, _)) = face.families.first() else { continue };
        let fixed = all.entry(name.clone()).or_insert(true);
        *fixed &= face.monospaced;
    }
    let monospaced = all.iter().filter(|(_, fixed)| **fixed).map(|(it, _)| it.clone()).collect();
    Families { all: all.into_keys().collect(), monospaced }
}

/// What [`families`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Families {
    pub all: Vec<String>,
    pub monospaced: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(wanted: &Wanted) -> Option<(PathBuf, u32, ID)> {
        Installed::default().find(wanted).and_then(place)
    }

    /// Whatever the computer has and the drawing asks for.
    #[test]
    fn there_is_a_font_where_there_are_any() {
        let families = [
            Family::Generic(Generic::Serif),
            Family::Generic(Generic::Sans),
            Family::Generic(Generic::Cursive),
            Family::Generic(Generic::Fantasy),
            Family::Generic(Generic::Monospace),
            Family::Name("Helvetica".into()),
            Family::Name("No Such Font".into()),
        ];
        for family in families {
            let wanted = Wanted::Named {
                families: vec![family.clone()],
                weight: 400,
                stretch: 5,
                style: Style::Upright,
            };
            let found = find(&wanted);
            assert_eq!(found.is_some(), !FONTS.is_empty(), "{family:?}");
            eprintln!("{family:?}: {found:?}");
        }
    }

    /// As it calls itself, or as somebody else writes that.
    #[test]
    fn one_that_is_called_is_that_one_or_none() {
        let called = |name: &str| {
            let names = vec![name.to_owned()];
            find(&Wanted::Called { names, weight: 400, style: Style::Upright })
        };
        assert!(called("NoSuchFont-Bold").is_none() && called("").is_none());
        // A family has several, of one name each.
        for info in FONTS.faces().filter(|info| !info.post_script_name.is_empty()).take(20) {
            let name = &info.post_script_name;
            assert!(called(name).is_some() && called(&name.to_uppercase()).is_some(), "{name}");
            let family = &info.families[0].0;
            assert!(called(family).is_some() && called(&format!("{family},Bold")).is_some());
        }
    }

    /// Where they are installed: in the order of the fonts they come before
    /// many that have the letter.
    #[test]
    fn a_font_of_symbols_has_no_letters() {
        for info in FONTS.faces() {
            let name = &info.post_script_name;
            if ["Webdings", "Wingdings"].iter().any(|symbols| name.starts_with(symbols)) {
                let has = FONTS.with_face_data(info.id, |data, index| draws(data, index, 'ß'));
                assert_eq!(has, Some(None), "{name}");
            }
        }
    }

    #[test]
    fn a_font_for_a_script_can_draw_it() {
        for script in crate::SCRIPTS {
            for is_serif in [true, false] {
                let found = find(&Wanted::Script { script, is_serif, weight: 400 });
                eprintln!("{script:?} {is_serif}: {found:?}");
                assert!(found.is_some() || cfg!(not(target_os = "macos")), "{script:?}");
            }
        }
    }
}
