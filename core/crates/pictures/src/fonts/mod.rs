//! A drawing has words, and the process that draws opens no file, a font's
//! neither. So it asks the app: for a font by name, or for another that has a
//! letter. The app looks among the installed ones ([`installed`]) and hands
//! the font's file in; the process keeps it for the drawing ([`asked`]).

pub(crate) mod asked;
pub(crate) mod installed;

use overterm_reader::wire::{self, In, Out, sound};
use resvg::usvg::FontResolver;
use svgtypes::FontFamily;

/// Where a drawing's fonts come from.
pub(crate) trait Fonts: Send + Sync {
    fn resolver(&self) -> FontResolver<'_>;
}

/// For what has no words.
#[cfg(test)]
pub(crate) struct NoFonts;

#[cfg(test)]
impl Fonts for NoFonts {
    fn resolver(&self) -> FontResolver<'_> {
        FontResolver::default()
    }
}

/// One of the fonts in a file, which the app numbers as it hands them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Face {
    pub file: u32,
    pub index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Wanted {
    /// The first of `families` that is there.
    Named {
        families: Vec<Family>,
        weight: u32,
        /// As CSS counts them, 1 to 9, and 0 to 2 for upright, italic, oblique.
        stretch: u32,
        style: u32,
    },
    /// One that has `letter`, like the first of `but` and none of them.
    With { letter: char, but: Vec<Face> },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Family {
    /// A place in [`GENERIC`].
    Generic(u32),
    Name(String),
}

const GENERIC: [FontFamily; 5] = [
    FontFamily::Serif,
    FontFamily::SansSerif,
    FontFamily::Cursive,
    FontFamily::Fantasy,
    FontFamily::Monospace,
];

impl Family {
    fn of(family: &FontFamily) -> Self {
        match family {
            FontFamily::Named(name) => Self::Name(name.clone()),
            generic => {
                let at = GENERIC.iter().position(|one| one == generic).unwrap_or_default();
                Self::Generic(at as u32)
            }
        }
    }
}

/// Of one question: more names, or fonts tried in vain, nobody has.
const MOST: usize = 256;

const NAMED: u32 = 1;
const WITH: u32 = 2;
const NAME: u32 = GENERIC.len() as u32;

impl Wanted {
    pub fn write(&self, out: &mut Out) -> std::io::Result<()> {
        match self {
            Self::Named { families, weight, stretch, style } => {
                out.number(NAMED)?;
                out.count(families.len().min(MOST))?;
                for family in families.iter().take(MOST) {
                    match family {
                        Family::Generic(number) => out.number(*number)?,
                        Family::Name(name) => {
                            out.number(NAME)?;
                            out.text(name)?;
                        }
                    }
                }
                out.list(&[*weight, *stretch, *style])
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
        }
    }

    pub fn read(input: &mut In) -> wire::Result<Self> {
        match input.number()? {
            NAMED => {
                let mut families = Vec::new();
                for _ in 0..input.count(MOST)? {
                    families.push(match input.count(GENERIC.len())? as u32 {
                        NAME => Family::Name(input.text()?),
                        generic => Family::Generic(generic),
                    });
                }
                let (weight, stretch, style) = (input.number()?, input.number()?, input.number()?);
                sound(weight <= 1000 && (1..=9).contains(&stretch) && style <= 2)?;
                Ok(Self::Named { families, weight, stretch, style })
            }
            WITH => {
                let letter = char::from_u32(input.number()?).ok_or(wire::Damaged)?;
                let count = input.count(MOST)?;
                let but = input.list::<u32, 2>(count)?;
                let but = but.into_iter().map(|[file, index]| Face { file, index }).collect();
                Ok(Self::With { letter, but })
            }
            _ => Err(wire::Damaged),
        }
    }
}

/// The app's answer to a [`Wanted`], a font's file behind the last.
pub(crate) mod answer {
    pub const NONE: u32 = 0;
    /// One of a file that was handed in before.
    pub const KNOWN: u32 = 1;
    pub const NEW: u32 = 2;
}

/// A font's file may have so many bytes: macOS' of emoji has 183 MB.
pub(crate) const FILE: u64 = 200 << 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_the_same_on_the_other_side() {
        let named = Wanted::Named {
            families: vec![Family::of(&FontFamily::Named("A".into())), Family::Generic(4)],
            weight: 700,
            stretch: 5,
            style: 1,
        };
        let with = Wanted::With { letter: 'ş', but: vec![Face { file: 0, index: 7 }] };
        for wanted in [named, with] {
            let mut said = Vec::new();
            let mut out = Out::new(&mut said);
            wanted.write(&mut out).unwrap();
            out.done().unwrap();
            assert_eq!(Wanted::read(&mut In::new(&mut &*said)), Ok(wanted));
            assert!(Wanted::read(&mut In::new(&mut &said[..said.len() - 1])).is_err());
        }
    }
}
