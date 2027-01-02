//! STL, binary and text. It has no units, no bodies and (but for two old
//! habits in the binary one) no colours.

use crate::error::{Error, Kind, Result};
use crate::format::Format;
use crate::limits::{Job, grouped};
use crate::model::{Color, Instance, Mesh, Model, Part, Transform, Up};
use crate::text::{Text, says, u16_at, u32_at};
use crate::tools::Welder;

const HEADER: usize = 84;
const TRIANGLE: usize = 50;

/// Binary by its size (84 bytes and 50 a triangle), never by its first word:
/// binary files beginning "solid" are common.
pub(crate) fn is_binary(bytes: &[u8]) -> bool {
    // Cut short, or with something after: a text one holds no zero byte.
    bytes.len() >= HEADER && (is_whole_binary(bytes) || bytes[..bytes.len().min(512)].contains(&0))
}

/// As long as it says it is.
pub(crate) fn is_whole_binary(bytes: &[u8]) -> bool {
    u32_at(bytes, 80).is_some_and(|count| {
        bytes.len() as u64 == HEADER as u64 + u64::from(count) * TRIANGLE as u64
    })
}

pub(crate) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    if is_binary(bytes) { binary(bytes, job) } else { ascii(bytes, job) }
}

fn not_a_number() -> Error {
    Error::damaged("This STL file is damaged: a point's place isn't a number.")
}

fn nothing() -> Error {
    Error::new(Kind::Nothing, "Nothing to show: this STL file has no triangles.")
}

fn binary(bytes: &[u8], job: &Job) -> Result<Model> {
    let claimed = u32_at(bytes, 80).unwrap_or(0) as usize;
    let count = claimed.min((bytes.len() - HEADER) / TRIANGLE);
    job.limits.check_triangles(count)?;
    if count == 0 {
        return Err(if claimed > 0 {
            Error::damaged("This STL file is damaged: it ends before its first triangle.")
        } else {
            nothing()
        });
    }
    let mut model = Model::new(Format::Stl, None, Up::Z);
    if count < claimed {
        model.note(format!(
            "The file is cut short: {} of its {} triangles are here.",
            grouped(count),
            grouped(claimed)
        ));
    }
    let mut mesh = Mesh::default();
    // Materialise Magics: "COLOR=" and four bytes in the header, and a
    // triangle's own where bit 15 is clear, red lowest. Others (VisCAM): bit
    // 15 set says a colour is there, blue lowest.
    let magics = bytes[..80].windows(10).find(|window| window.starts_with(b"COLOR="));
    if let Some(magics) = magics {
        mesh.color = Some(Color::rgba([magics[6], magics[7], magics[8], 255]));
    }
    let mut welder = Welder::expecting(count / 2 + 3);
    mesh.indices.reserve_exact(count * 3);
    for (triangle, data) in bytes[HEADER..].as_chunks::<TRIANGLE>().0.iter().take(count).enumerate()
    {
        job.every(triangle)?;
        for corner in data[12..48].as_chunks::<12>().0 {
            let point = [0, 4, 8].map(|at| {
                f32::from_le_bytes([corner[at], corner[at + 1], corner[at + 2], corner[at + 3]])
            });
            if !point.iter().all(|value| value.abs() < 1e15) {
                return Err(not_a_number());
            }
            mesh.indices.push(welder.index(point));
        }
        let own = u16_at(data, 48).unwrap_or(0);
        if (own & 0x8000 == 0) == magics.is_some() {
            if mesh.triangle_colors.is_empty() {
                mesh.triangle_colors = vec![Color::NONE; count];
            }
            let fifths = |shift: u16| f64::from(own >> shift & 31) / 31.0;
            let (low, middle, high) = (fifths(0), fifths(5), fifths(10));
            mesh.triangle_colors[triangle] = Color::srgb(if magics.is_some() {
                [low, middle, high, 1.0]
            } else {
                [high, middle, low, 1.0]
            });
        }
    }
    mesh.positions = welder.positions;
    model.add_body(String::new(), mesh);
    model.finished(job, true)
}

impl Model {
    /// A mesh that is a part of its own, where it says it is.
    pub(crate) fn add_body(&mut self, name: String, mesh: Mesh) {
        self.instances.push(Instance {
            mesh: self.meshes.len(),
            part: self.parts.len(),
            transform: Transform::IDENTITY,
            color: None,
        });
        self.meshes.push(mesh);
        self.parts.push(Part::named(name));
    }
}

fn ascii(bytes: &[u8], job: &Job) -> Result<Model> {
    let neither = || {
        Error::unsupported(
            "This isn't an STL file: it is neither the binary kind nor the text one.",
        )
    };
    let mut model = Model::new(Format::Stl, None, Up::Z);
    let mut text = Text::new(bytes);
    let mut welder = Welder::expecting(bytes.len() / 600);
    let mut mesh = Mesh::default();
    let mut name = String::new();
    let mut corners: Vec<u32> = Vec::new();
    let mut total = 0;
    let mut saw_solid = false;
    let mut words = 0;
    loop {
        text.skip_whitespace();
        let Some(word) = text.word() else { break };
        words += 1;
        job.every(words)?;
        if says(word, "vertex") {
            corners.push(welder.index(text.point().ok_or_else(not_a_number)?));
        } else if says(word, "endloop") || says(word, "endfacet") {
            // Three points a facet; one with more is its fan.
            for at in 1..corners.len().saturating_sub(1) {
                mesh.indices.extend([corners[0], corners[at], corners[at + 1]]);
                total += 1;
            }
            job.limits.check_triangles(total)?;
            corners.clear();
        } else if says(word, "solid") {
            if !mesh.indices.is_empty() {
                mesh.positions = std::mem::replace(&mut welder, Welder::expecting(0)).positions;
                model.add_body(std::mem::take(&mut name), std::mem::take(&mut mesh));
            }
            let start = text.at;
            name = text.rest();
            // The whole file on one line: the name ends where it does.
            if let Some(facet) = name.to_ascii_lowercase().find("facet") {
                name.truncate(facet);
                name.truncate(name.trim_end().len());
                text.at = start;
            }
            saw_solid = true;
            if model.parts.len() > job.limits.parts {
                return Err(Error::too_large(format!(
                    "Too many parts to show here: more than {}.",
                    grouped(job.limits.parts)
                )));
            }
        } else if !saw_solid {
            return Err(neither());
        } else if says(word, "endsolid") {
            text.skip_line();
        }
    }
    if !saw_solid {
        return Err(neither());
    }
    if total == 0 {
        return Err(nothing());
    }
    if !mesh.indices.is_empty() {
        mesh.positions = welder.positions;
        model.add_body(name, mesh);
    }
    model.finished(job, true)
}
