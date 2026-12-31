//! A drawing or a page has words, and the program that draws it opens no file,
//! a font's neither. So it asks the app: for a font by name, or for another
//! that has a letter. The app looks among the installed ones ([`Installed`])
//! and hands the font's file in; the program keeps it as long as it runs
//! ([`Asked`]).

mod asked;
mod installed;

use overterm_reader::wire::{self, In, Out, sound};

pub use asked::{Asked, Font};
pub use installed::{Families, Installed, families};

/// One of the fonts in a file, which the app numbers as it hands them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Face {
    pub file: u32,
    pub index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Wanted {
    /// The first of `families` that is there, or the one nearest to them.
    Named {
        families: Vec<Family>,
        weight: u32,
        /// As CSS counts them, 1 to 9.
        stretch: u32,
        style: Style,
    },
    /// One that has `letter`, like the first of `but` and none of them.
    With { letter: char, but: Vec<Face> },
    /// The one that has one of `names` itself, as a font calls itself in a
    /// PDF: `Verdana,Bold`, `SegoeUI-Italic`. Or none.
    Called { names: Vec<String>, weight: u32, style: Style },
    /// Any one for texts of `script`.
    Script { script: Script, is_serif: bool, weight: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    Upright,
    Italic,
    Oblique,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Family {
    Generic(Generic),
    Name(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Generic {
    Serif,
    Sans,
    Cursive,
    Fantasy,
    Monospace,
}

/// One whose letters are other ones in each country, or are missing from
/// nearly every font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    Japanese,
    Simplified,
    Traditional,
    Korean,
}

const STYLES: [Style; 3] = [Style::Upright, Style::Italic, Style::Oblique];
const GENERICS: [Generic; 5] =
    [Generic::Serif, Generic::Sans, Generic::Cursive, Generic::Fantasy, Generic::Monospace];
const SCRIPTS: [Script; 4] =
    [Script::Japanese, Script::Simplified, Script::Traditional, Script::Korean];

/// Of one question: more names, or fonts tried in vain, nobody has.
const MOST: usize = 256;

const NAMED: u32 = 1;
const WITH: u32 = 2;
const CALLED: u32 = 3;
const SCRIPT: u32 = 4;
/// Behind the generic ones: a name follows.
const NAME: u32 = GENERICS.len() as u32;

impl Wanted {
    pub fn write(&self, out: &mut Out) -> std::io::Result<()> {
        match self {
            Self::Named { families, weight, stretch, style } => {
                out.number(NAMED)?;
                out.count(families.len().min(MOST))?;
                for family in families.iter().take(MOST) {
                    match family {
                        Family::Generic(generic) => out.number(number(&GENERICS, generic))?,
                        Family::Name(name) => {
                            out.number(NAME)?;
                            out.text(name)?;
                        }
                    }
                }
                out.list(&[*weight, *stretch, number(&STYLES, style)])
            }
            Self::With { letter, but } => {
                out.number(WITH)?;
                out.number(u32::from(*letter))?;
                out.count(but.len().min(MOST))?;
                for face in but.iter().take(MOST) {
                    out.list(&[face.file, face.index])?;
                }
                Ok(())
            }
            Self::Called { names, weight, style } => {
                out.number(CALLED)?;
                out.count(names.len().min(MOST))?;
                for name in names.iter().take(MOST) {
                    out.text(name)?;
                }
                out.list(&[*weight, number(&STYLES, style)])
            }
            Self::Script { script, is_serif, weight } => {
                out.list(&[SCRIPT, number(&SCRIPTS, script), u32::from(*is_serif), *weight])
            }
        }
    }

    pub fn read(input: &mut In) -> wire::Result<Self> {
        match input.number()? {
            NAMED => {
                let mut families = Vec::new();
                for _ in 0..input.count(MOST)? {
                    families.push(match input.number()? {
                        NAME => Family::Name(input.text()?),
                        generic => Family::Generic(one(&GENERICS, generic)?),
                    });
                }
                let (weight, stretch) = (read_weight(input)?, input.number()?);
                sound((1..=9).contains(&stretch))?;
                let style = one(&STYLES, input.number()?)?;
                Ok(Self::Named { families, weight, stretch, style })
            }
            WITH => {
                let letter = char::from_u32(input.number()?).ok_or(wire::Damaged)?;
                let count = input.count(MOST)?;
                let but = input.list::<u32, 2>(count)?;
                let but = but.into_iter().map(|[file, index]| Face { file, index }).collect();
                Ok(Self::With { letter, but })
            }
            CALLED => {
                let names = (0..input.count(MOST)?).map(|_| input.text()).collect::<Result<_, _>>();
                let (names, weight) = (names?, read_weight(input)?);
                Ok(Self::Called { names, weight, style: one(&STYLES, input.number()?)? })
            }
            SCRIPT => {
                let script = one(&SCRIPTS, input.number()?)?;
                Ok(Self::Script { script, is_serif: input.flag()?, weight: read_weight(input)? })
            }
            _ => Err(wire::Damaged),
        }
    }
}

fn number<T: PartialEq>(all: &[T], one: &T) -> u32 {
    all.iter().position(|other| other == one).unwrap_or_default() as u32
}

fn one<T: Copy>(all: &[T], number: u32) -> wire::Result<T> {
    all.get(number as usize).copied().ok_or(wire::Damaged)
}

fn read_weight(input: &mut In) -> wire::Result<u32> {
    let weight = input.number()?;
    sound(weight <= 1000)?;
    Ok(weight)
}

/// The app's answer to a [`Wanted`], a font's file behind the last.
mod answer {
    pub const NONE: u32 = 0;
    /// One of a file that was handed in before.
    pub const KNOWN: u32 = 1;
    pub const NEW: u32 = 2;
}

/// A font's file may have so many bytes: macOS' of emoji has 183 MB.
const FILE: u64 = 200 << 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_the_same_on_the_other_side() {
        let named = Wanted::Named {
            families: vec![Family::Name("A".into()), Family::Generic(Generic::Monospace)],
            weight: 700,
            stretch: 5,
            style: Style::Italic,
        };
        let with = Wanted::With { letter: 'ş', but: vec![Face { file: 0, index: 7 }] };
        let called =
            Wanted::Called { names: vec!["A,Bold".into()], weight: 700, style: Style::Oblique };
        let script = Wanted::Script { script: Script::Korean, is_serif: true, weight: 400 };
        for wanted in [named, with, called, script] {
            let mut said = Vec::new();
            let mut out = Out::new(&mut said);
            wanted.write(&mut out).unwrap();
            out.done().unwrap();
            assert_eq!(Wanted::read(&mut In::new(&mut &*said)), Ok(wanted));
            assert!(Wanted::read(&mut In::new(&mut &said[..said.len() - 1])).is_err());
        }
    }
}
