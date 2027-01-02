//! A 3D file as a preview draws it, whatever it was written as.

use overterm_reader::plain;

use crate::error::SENTENCE;
use crate::format::Format;

/// The model: triangles, where they stand, what they are called and their
/// colours.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub format: Format,
    /// What one unit of the file is, said by the file; none where the format
    /// has none (STL, PLY, OBJ).
    pub unit: Option<Unit>,
    pub up: Up,
    pub parts: Vec<Part>,
    pub meshes: Vec<Mesh>,
    pub instances: Vec<Instance>,
    pub textures: Vec<Texture>,
    /// Separate closed or open surfaces, where the format has no bodies of
    /// its own (an STL is one heap of triangles); none where `parts` are them.
    pub shells: Option<usize>,
    /// What was left out, each a sentence.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Up {
    Y,
    Z,
}

/// One body of triangles, in its own coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    /// Three vertices a triangle.
    pub indices: Vec<u32>,
    /// One a vertex, or none: drawn flat then, each triangle by its own plane.
    pub normals: Vec<[f32; 3]>,
    /// One a vertex, or none. v grows downwards, as a picture's rows do.
    pub uvs: Vec<[f32; 2]>,
    /// One a vertex, or none.
    pub vertex_colors: Vec<Color>,
    /// One a triangle, or none; [`Color::NONE`] where it has the mesh's.
    pub triangle_colors: Vec<Color>,
    /// The whole mesh's, unless the file says none.
    pub color: Option<Color>,
    /// The picture laid over it, in [`Model::textures`].
    pub texture: Option<usize>,
    /// Its outline: two vertices a line, where two faces meet at an angle or
    /// one has no neighbour. Empty for a mesh of millions.
    pub edges: Vec<u32>,
}

impl Mesh {
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    /// Each triangle's three points.
    pub fn corners(&self) -> &[[u32; 3]] {
        self.indices.as_chunks().0
    }
}

/// A mesh put somewhere: the same one may stand in many places.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub mesh: usize,
    pub part: usize,
    pub transform: Transform,
    /// Instead of the mesh's own colour.
    pub color: Option<Color>,
}

/// What a parts list names and hides: a body of the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub name: String,
    /// Where it stands, all its instances together.
    pub bounds: Option<Bounds>,
    pub triangles: usize,
}

impl Part {
    pub(crate) fn named(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Self::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// Four bytes a pixel, the first row on top.
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Bounds {
    pub fn size(&self) -> [f32; 3] {
        [0, 1, 2].map(|axis| self.max[axis] - self.min[axis])
    }

    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: [0, 1, 2].map(|axis| self.min[axis].min(other.min[axis])),
            max: [0, 1, 2].map(|axis| self.max[axis].max(other.max[axis])),
        }
    }
}

impl Model {
    pub(crate) fn new(format: Format, unit: Option<Unit>, up: Up) -> Self {
        Self {
            format,
            unit,
            up,
            parts: Vec::new(),
            meshes: Vec::new(),
            instances: Vec::new(),
            textures: Vec::new(),
            shells: None,
            notes: Vec::new(),
        }
    }

    /// Drawn: a mesh standing in three places counts three times.
    pub fn triangles(&self) -> usize {
        self.instances.iter().fold(0usize, |sum, instance| {
            sum.saturating_add(self.meshes.get(instance.mesh).map_or(0, Mesh::triangles))
        })
    }

    pub fn bounds(&self) -> Option<Bounds> {
        self.parts.iter().filter_map(|part| part.bounds).reduce(|a, b| a.union(&b))
    }

    /// Said once, and never more than a panel holds.
    pub(crate) fn note(&mut self, sentence: impl AsRef<str>) {
        let sentence = plain(sentence.as_ref(), SENTENCE);
        if self.notes.len() < 20 && !self.notes.contains(&sentence) {
            self.notes.push(sentence);
        }
    }
}

/// A 4×4 transform, column-major.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform(pub [f32; 16]);

impl Transform {
    pub const IDENTITY: Self =
        Self([1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.]);

    /// `self` after `inner`: a component's own transform inside its object's.
    pub fn after(&self, inner: &Self) -> Self {
        let mut out = [0f32; 16];
        for column in 0..4 {
            for row in 0..4 {
                out[column * 4 + row] =
                    (0..4).map(|k| self.0[k * 4 + row] * inner.0[column * 4 + k]).sum();
            }
        }
        Self(out)
    }

    pub fn apply(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let m = &self.0;
        [0, 1, 2].map(|row| m[row] * x + m[4 + row] * y + m[8 + row] * z + m[12 + row])
    }

    pub fn is_finite(&self) -> bool {
        self.0.iter().all(|value| value.is_finite())
    }
}

/// A file's unit of length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Micron,
    Millimeter,
    Centimeter,
    Meter,
    Kilometer,
    Inch,
    Foot,
}

impl Unit {
    pub const ALL: [Self; 7] = [
        Self::Micron,
        Self::Millimeter,
        Self::Centimeter,
        Self::Meter,
        Self::Kilometer,
        Self::Inch,
        Self::Foot,
    ];

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Micron => "µm",
            Self::Millimeter => "mm",
            Self::Centimeter => "cm",
            Self::Meter => "m",
            Self::Kilometer => "km",
            Self::Inch => "in",
            Self::Foot => "ft",
        }
    }

    pub fn meters(self) -> f64 {
        match self {
            Self::Micron => 1e-6,
            Self::Millimeter => 1e-3,
            Self::Centimeter => 1e-2,
            Self::Meter => 1.0,
            Self::Kilometer => 1e3,
            Self::Inch => 0.0254,
            Self::Foot => 0.3048,
        }
    }

    /// The unit that is `meters` long, if one of these is.
    pub fn of(meters: f64) -> Option<Self> {
        Self::ALL.into_iter().find(|unit| (unit.meters() - meters).abs() <= unit.meters() * 1e-4)
    }
}

/// A colour as four bytes in sRGB, red the lowest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub u32);

impl Color {
    /// Where a triangle has no colour of its own.
    pub const NONE: Self = Self(0);

    pub fn bytes(self) -> [u8; 4] {
        self.0.to_le_bytes()
    }

    pub(crate) fn rgba([red, green, blue, alpha]: [u8; 4]) -> Self {
        // Never 0, which says "no colour": a clear one is still a colour.
        Self(u32::from_le_bytes([red, green, blue, alpha.max(1)]))
    }

    pub(crate) fn srgb([red, green, blue, alpha]: [f64; 4]) -> Self {
        // `as` takes what is no number for 0 and stops at a byte's ends.
        let byte = |value: f64| (value * 255.0 + 0.5) as u8;
        Self::rgba([byte(red), byte(green), byte(blue), byte(alpha)])
    }

    /// glTF, USD and STEP say colours in linear light.
    pub(crate) fn linear([red, green, blue, alpha]: [f64; 4]) -> Self {
        let encode = |value: f64| {
            let value = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
            if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
        };
        Self::srgb([encode(red), encode(green), encode(blue), alpha])
    }

    /// `#RRGGBB` or `#RRGGBBAA`, as 3MF and slicers write them.
    pub(crate) fn hex(text: &str) -> Option<Self> {
        let digits = text.trim().trim_start_matches('#');
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(Self::rgba((value << 8 | 0xFF).to_be_bytes())),
            8 => Some(Self::rgba(value.to_be_bytes())),
            _ => None,
        }
    }
}
