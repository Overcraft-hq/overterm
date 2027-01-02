//! PLY, its three encodings: points with colours and normals, faces of any
//! number of corners.

use crate::error::{Error, Kind, Result};
use crate::format::Format;
use crate::limits::{Job, grouped};
use crate::model::{Color, Mesh, Model, Up};
use crate::text::{Text, array, coordinate};
use crate::tools;

#[derive(Clone, Copy, PartialEq)]
enum Scalar {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Scalar {
    fn of(word: &str) -> Option<Self> {
        Some(match word {
            "char" | "int8" => Self::I8,
            "uchar" | "uint8" => Self::U8,
            "short" | "int16" => Self::I16,
            "ushort" | "uint16" => Self::U16,
            "int" | "int32" => Self::I32,
            "uint" | "uint32" => Self::U32,
            "float" | "float32" => Self::F32,
            "double" | "float64" => Self::F64,
            _ => return None,
        })
    }

    /// A colour's part: whole numbers are of 255 (or 65535).
    fn whole(self) -> f64 {
        match self {
            Self::I8 | Self::U8 | Self::I32 | Self::U32 => 255.0,
            Self::I16 | Self::U16 => 65535.0,
            Self::F32 | Self::F64 => 1.0,
        }
    }
}

struct Property {
    name: String,
    scalar: Scalar,
    /// A list's count.
    count: Option<Scalar>,
}

struct Element {
    name: String,
    count: usize,
    properties: Vec<Property>,
}

#[derive(Clone, Copy, PartialEq)]
enum Encoding {
    Ascii,
    Little,
    Big,
}

struct Values<'a> {
    text: Text<'a>,
    encoding: Encoding,
}

impl Values<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut bytes = array::<N>(self.text.bytes, self.text.at)?;
        self.text.at += N;
        if self.encoding == Encoding::Big {
            bytes.reverse();
        }
        Some(bytes)
    }

    fn next(&mut self, scalar: Scalar) -> Result<f64> {
        let value = if self.encoding == Encoding::Ascii {
            self.text.skip_whitespace();
            self.text.number()
        } else {
            match scalar {
                Scalar::I8 => self.bytes().map(|bytes| i8::from_le_bytes(bytes).into()),
                Scalar::U8 => self.bytes().map(|bytes| u8::from_le_bytes(bytes).into()),
                Scalar::I16 => self.bytes().map(|bytes| i16::from_le_bytes(bytes).into()),
                Scalar::U16 => self.bytes().map(|bytes| u16::from_le_bytes(bytes).into()),
                Scalar::I32 => self.bytes().map(|bytes| i32::from_le_bytes(bytes).into()),
                Scalar::U32 => self.bytes().map(|bytes| u32::from_le_bytes(bytes).into()),
                Scalar::F32 => self.bytes().map(|bytes| f32::from_le_bytes(bytes).into()),
                Scalar::F64 => self.bytes().map(f64::from_le_bytes),
            }
        };
        value.ok_or_else(|| {
            Error::damaged("This PLY file is damaged: it ends before its last face.")
        })
    }
}

fn damaged() -> Error {
    Error::damaged("This PLY file is damaged: its header can't be read.")
}

fn header(text: &mut Text) -> Result<(Encoding, Vec<Element>)> {
    if text.line() != "ply" {
        return Err(Error::unsupported("This isn't a PLY file: it doesn't begin as one."));
    }
    let mut encoding = None;
    let mut elements: Vec<Element> = Vec::new();
    for _ in 0..1000 {
        if text.is_at_end() {
            break;
        }
        let line = text.line();
        match line.split_whitespace().collect::<Vec<_>>()[..] {
            ["format", kind, ..] => {
                encoding = match kind {
                    "ascii" => Some(Encoding::Ascii),
                    "binary_little_endian" => Some(Encoding::Little),
                    "binary_big_endian" => Some(Encoding::Big),
                    _ => None,
                }
            }
            ["element", name, count] => {
                let count = count.parse().map_err(|_| damaged())?;
                elements.push(Element { name: name.into(), count, properties: Vec::new() });
            }
            ["property", "list", count, scalar, name] => {
                elements.last_mut().ok_or_else(damaged)?.properties.push(Property {
                    name: name.into(),
                    scalar: Scalar::of(scalar).ok_or_else(damaged)?,
                    count: Some(Scalar::of(count).ok_or_else(damaged)?),
                });
            }
            ["property", scalar, name] => {
                elements.last_mut().ok_or_else(damaged)?.properties.push(Property {
                    name: name.into(),
                    scalar: Scalar::of(scalar).ok_or_else(damaged)?,
                    count: None,
                });
            }
            ["end_header", ..] => return Ok((encoding.ok_or_else(damaged)?, elements)),
            _ => {}
        }
    }
    Err(damaged())
}

/// Where a property's value goes in a row: place, normal, colour.
fn slot(name: &str) -> Option<usize> {
    Some(match name {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        "nx" => 3,
        "ny" => 4,
        "nz" => 5,
        "red" | "diffuse_red" | "r" => 6,
        "green" | "diffuse_green" | "g" => 7,
        "blue" | "diffuse_blue" | "b" => 8,
        _ => return None,
    })
}

pub(crate) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    let mut text = Text::new(bytes);
    let (encoding, elements) = header(&mut text)?;
    let find = |name: &str| elements.iter().find(|element| element.name == name);
    let vertices = find("vertex")
        .ok_or_else(|| Error::new(Kind::Nothing, "Nothing to show: this PLY file has no points."))?
        .count;
    job.limits.check_vertices(vertices)?;
    let faces = find("face").map_or(0, |faces| faces.count);
    if faces == 0 {
        return Err(Error::unsupported(format!(
            "This PLY file is a cloud of {} points with no faces between them, which isn't shown.",
            grouped(vertices)
        )));
    }
    job.limits.check_triangles(faces)?;
    let mut values = Values { text, encoding };
    let mut mesh = Mesh::default();
    let mut total = 0;
    for element in &elements {
        // An element with nothing in it takes no bytes however many it claims.
        if element.properties.is_empty() {
            continue;
        }
        let slots: Vec<Option<usize>> =
            element.properties.iter().map(|property| slot(&property.name)).collect();
        let has =
            |wanted: std::ops::Range<usize>| wanted.into_iter().all(|at| slots.contains(&Some(at)));
        let is_vertex = element.name == "vertex";
        let is_face = element.name == "face";
        if is_vertex && !has(0..3) {
            return Err(damaged());
        }
        let (has_normals, has_colors) = (has(3..6), has(6..9));
        let mut row = [0f64; 9];
        let mut corners: Vec<u32> = Vec::new();
        for item in 0..element.count {
            job.every(item)?;
            corners.clear();
            for (property, slot) in element.properties.iter().zip(&slots) {
                if let Some(count) = property.count {
                    let length = values.next(count)?;
                    if !(0.0..=100_000.0).contains(&length) {
                        return Err(damaged());
                    }
                    let are_corners =
                        is_face && matches!(&*property.name, "vertex_indices" | "vertex_index");
                    for _ in 0..length as usize {
                        let value = values.next(property.scalar)?;
                        if are_corners {
                            if !(0.0..vertices as f64).contains(&value) {
                                return Err(Error::damaged(
                                    "This PLY file is damaged: a face names a point that isn't there.",
                                ));
                            }
                            corners.push(value as u32);
                        }
                    }
                } else {
                    let value = values.next(property.scalar)?;
                    if let Some(slot) = *slot {
                        row[slot] = if slot >= 6 { value / property.scalar.whole() } else { value };
                    }
                }
            }
            let color = Color::srgb([row[6], row[7], row[8], 1.0]);
            if is_vertex {
                let mut point = [0f32; 3];
                for axis in 0..3 {
                    point[axis] = coordinate(row[axis]).ok_or_else(damaged)?;
                }
                mesh.positions.push(point);
                if has_normals {
                    mesh.normals.push([row[3] as f32, row[4] as f32, row[5] as f32]);
                }
                if has_colors {
                    mesh.vertex_colors.push(color);
                }
            } else if is_face && corners.len() >= 3 {
                total += corners.len() - 2;
                job.limits.check_triangles(total)?;
                if has_colors {
                    mesh.triangle_colors.extend((2..corners.len()).map(|_| color));
                }
                let places: Option<Vec<[f32; 3]>> = corners
                    .iter()
                    .map(|&corner| mesh.positions.get(corner as usize).copied())
                    .collect();
                match places {
                    Some(places) => tools::triangulate(&places, |triangle| {
                        mesh.indices.extend(triangle.map(|at| corners[at]));
                    }),
                    // Faces before their points: a fan needs none.
                    None => (1..corners.len() - 1).for_each(|at| {
                        mesh.indices.extend([corners[0], corners[at], corners[at + 1]]);
                    }),
                }
            }
        }
    }
    if total == 0 {
        return Err(Error::new(Kind::Nothing, "Nothing to show: this PLY file has no faces."));
    }
    let mut model = Model::new(Format::Ply, None, Up::Z);
    model.add_body(String::new(), mesh);
    model.finished(job, true)
}
