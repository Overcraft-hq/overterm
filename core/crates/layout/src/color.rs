//! The colours a tab or an island is marked with, and a program's own.

/// Red, green and blue, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub f32, pub f32, pub f32);

/// A fixed set rather than a picker: marks have to be told apart at a glance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabColor {
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Purple,
    Pink,
    Gray,
}

impl TabColor {
    pub const ALL: [Self; 9] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Cyan,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Gray,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Cyan => "Cyan",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Gray => "Gray",
        }
    }

    /// The other way, whatever its capitals.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.name().eq_ignore_ascii_case(name))
    }

    pub fn rgb(self) -> Rgb {
        match self {
            Self::Red => Rgb(0.94, 0.33, 0.31),
            Self::Orange => Rgb(0.98, 0.58, 0.24),
            Self::Yellow => Rgb(1.00, 0.88, 0.29),
            Self::Green => Rgb(0.36, 0.78, 0.44),
            Self::Cyan => Rgb(0.30, 0.78, 0.85),
            Self::Blue => Rgb(0.36, 0.56, 0.96),
            Self::Purple => Rgb(0.66, 0.47, 0.94),
            Self::Pink => Rgb(0.95, 0.45, 0.70),
            Self::Gray => Rgb(0.60, 0.60, 0.62),
        }
    }

    /// The colour a new island takes: the first no other uses, so that
    /// neighbours never match. Never gray, which is a tab without one.
    pub fn after(used: &[Self]) -> Self {
        let palette = &Self::ALL[..8];
        let free = palette.iter().find(|it| !used.contains(it));
        *free.unwrap_or(&palette[used.len() % palette.len()])
    }
}

/// A program's on its tile. Never orange or red: those are what a tab wants
/// of you.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Green,
    Cyan,
    Blue,
    Purple,
    Pink,
    Gray,
}

impl Tint {
    /// Darker on a light tile, where the dark one would wash out.
    pub fn rgb(self, dark: bool) -> Rgb {
        match (self, dark) {
            (Self::Green, true) => Rgb(0.42, 0.80, 0.50),
            (Self::Green, false) => Rgb(0.10, 0.45, 0.20),
            (Self::Cyan, true) => Rgb(0.36, 0.80, 0.87),
            (Self::Cyan, false) => Rgb(0.00, 0.42, 0.50),
            (Self::Blue, true) => Rgb(0.50, 0.68, 1.00),
            (Self::Blue, false) => Rgb(0.12, 0.34, 0.78),
            (Self::Purple, true) => Rgb(0.76, 0.62, 0.98),
            (Self::Purple, false) => Rgb(0.43, 0.24, 0.74),
            (Self::Pink, true) => Rgb(0.96, 0.56, 0.76),
            (Self::Pink, false) => Rgb(0.68, 0.15, 0.42),
            (Self::Gray, true) => Rgb(0.72, 0.72, 0.75),
            (Self::Gray, false) => Rgb(0.36, 0.36, 0.40),
        }
    }
}
