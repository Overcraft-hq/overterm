//! A model as it passes from the process that reads to the app, in
//! [`overterm_reader::wire`]'s numbers.
//!
//! The answer is taken on trust in nothing. The process read a file from
//! anywhere, so [`decode`] looks at every count before it makes room, and at
//! every index, number and name again. A form of another [`VERSION`] is
//! refused: the app and its reader come in one package, and a cache's old
//! file is read again.

use std::io::{self, Read, Write};

use overterm_reader::plain;
use overterm_reader::wire::{self, Damaged, Four, In, Out, sound};

use crate::error::{NAME, Result, SENTENCE};
use crate::format::Format;
use crate::limits::Limits;
use crate::model::{Bounds, Color, Instance, Mesh, Model, Part, Texture, Transform, Unit, Up};

pub(crate) const MAGIC: [u8; 4] = *b"OT3D";
pub const VERSION: u32 = 1;

const NOTES: usize = 100;

/// Writes `model` to `out`, which needs no buffer of its own.
pub fn encode(model: &Model, out: &mut dyn Write) -> io::Result<()> {
    let mut out = Out::new(out);
    out.head(MAGIC, VERSION)?;
    out.place(Format::ALL.iter().position(|format| *format == model.format))?;
    out.place(Unit::ALL.iter().position(|unit| Some(*unit) == model.unit))?;
    out.number(u32::from(model.up == Up::Z))?;
    out.place(model.shells)?;
    out.count(model.parts.len())?;
    for part in &model.parts {
        out.text(&part.name)?;
        out.count(part.triangles)?;
        out.number(u32::from(part.bounds.is_some()))?;
        if let Some(bounds) = &part.bounds {
            out.list(&bounds.min)?;
            out.list(&bounds.max)?;
        }
    }
    out.count(model.textures.len())?;
    for texture in &model.textures {
        out.number(texture.width)?;
        out.number(texture.height)?;
        out.bytes(&texture.rgba)?;
    }
    out.count(model.meshes.len())?;
    for mesh in &model.meshes {
        out.number(mesh.color.map_or(0, |color| color.0))?;
        out.place(mesh.texture)?;
        out.count(mesh.positions.len())?;
        out.count(mesh.indices.len())?;
        out.count(mesh.edges.len())?;
        for is_there in [
            !mesh.normals.is_empty(),
            !mesh.uvs.is_empty(),
            !mesh.vertex_colors.is_empty(),
            !mesh.triangle_colors.is_empty(),
        ] {
            out.number(u32::from(is_there))?;
        }
        out.list(mesh.positions.as_flattened())?;
        out.list(&mesh.indices)?;
        out.list(&mesh.edges)?;
        out.list(mesh.normals.as_flattened())?;
        out.list(mesh.uvs.as_flattened())?;
        out.list(&mesh.vertex_colors)?;
        out.list(&mesh.triangle_colors)?;
    }
    out.count(model.instances.len())?;
    for instance in &model.instances {
        out.count(instance.mesh)?;
        out.count(instance.part)?;
        out.number(instance.color.map_or(0, |color| color.0))?;
        out.list(&instance.transform.0)?;
    }
    out.count(model.notes.len())?;
    for note in &model.notes {
        out.text(note)?;
    }
    out.done()
}

/// The model `encode` wrote, whole and within `limits`.
pub fn decode(input: &mut dyn Read, limits: &Limits) -> Result<Model> {
    let mut input = In::new(input);
    input.head(MAGIC, VERSION)?;
    let format = *Format::ALL.get(input.number()? as usize).ok_or(Damaged)?;
    let unit = match input.place()? {
        None => None,
        Some(unit) => Some(*Unit::ALL.get(unit).ok_or(Damaged)?),
    };
    let up = if input.flag()? { Up::Z } else { Up::Y };
    let mut model = Model::new(format, unit, up);
    model.shells = input.place()?;
    for _ in 0..input.count(limits.parts)? {
        let name = plain(&input.text()?, NAME);
        let triangles = input.count(limits.triangles)?;
        let bounds = if input.flag()? {
            let [min, max] = [input.array()?, input.array()?];
            sound(min.iter().zip(&max).all(|(low, high)| low <= high && (high - low).is_finite()))?;
            Some(Bounds { min, max })
        } else {
            None
        };
        model.parts.push(Part { name, bounds, triangles });
    }
    let mut left = limits.texture_bytes;
    for _ in 0..input.count(limits.textures)? {
        let [width, height] = [input.number()?, input.number()?];
        let side = 1..=limits.texture_pixels;
        sound(side.contains(&width) && side.contains(&height))?;
        let size = width as usize * height as usize * 4;
        left = left.checked_sub(size).ok_or(Damaged)?;
        let mut rgba = vec![0; size];
        input.fill(&mut rgba)?;
        model.textures.push(Texture { width, height, rgba });
    }
    let (mut vertices, mut corners) = (limits.vertices, limits.triangles.saturating_mul(3));
    for _ in 0..input.count(limits.instances)? {
        let mesh = read_mesh(&mut input, &mut vertices, &mut corners)?;
        sound(
            mesh.texture
                .is_none_or(|texture| texture < model.textures.len() && !mesh.uvs.is_empty()),
        )?;
        model.meshes.push(mesh);
    }
    for _ in 0..input.count(limits.instances)? {
        let [mesh, part] = [input.number()? as usize, input.number()? as usize];
        sound(mesh < model.meshes.len() && part < model.parts.len())?;
        let color = read_color(&mut input)?;
        let transform = Transform(input.array()?);
        model.instances.push(Instance { mesh, part, transform, color });
    }
    limits.check_triangles(model.triangles())?;
    for _ in 0..input.count(NOTES)? {
        let note = plain(&input.text()?, SENTENCE);
        model.notes.push(note);
    }
    Ok(model)
}

impl Four for Color {
    fn four(self) -> [u8; 4] {
        self.bytes()
    }
    fn of(four: [u8; 4]) -> Self {
        Self(u32::from_le_bytes(four))
    }
}

fn read_color(input: &mut In) -> wire::Result<Option<Color>> {
    Ok(Some(Color(input.number()?)).filter(|color| *color != Color::NONE))
}

/// `list`, where it was said to be there.
fn list_if<T: Four, const N: usize>(
    input: &mut In,
    is: bool,
    count: usize,
) -> wire::Result<Vec<[T; N]>> {
    if is { input.list(count) } else { Ok(Vec::new()) }
}

fn read_mesh(input: &mut In, vertices: &mut usize, corners: &mut usize) -> wire::Result<Mesh> {
    let color = read_color(input)?;
    let texture = input.place()?;
    let count = input.count(*vertices)?;
    let indices = input.count(*corners)?;
    *vertices -= count;
    *corners -= indices;
    // Three lines a triangle, of two ends each.
    let edges = input.count(indices.saturating_mul(2))?;
    sound(indices.is_multiple_of(3) && edges.is_multiple_of(2))?;
    let [has_normals, has_uvs, has_colors, has_triangle_colors] =
        [input.flag()?, input.flag()?, input.flag()?, input.flag()?];
    let mesh = Mesh {
        positions: input.list(count)?,
        indices: input.list::<_, 1>(indices)?.into_flattened(),
        edges: input.list::<_, 1>(edges)?.into_flattened(),
        normals: list_if(input, has_normals, count)?,
        uvs: list_if(input, has_uvs, count)?,
        vertex_colors: list_if::<_, 1>(input, has_colors, count)?.into_flattened(),
        triangle_colors: list_if::<_, 1>(input, has_triangle_colors, indices / 3)?.into_flattened(),
        color,
        texture,
    };
    let is_there = |index: &u32| (*index as usize) < count;
    sound(mesh.indices.iter().all(is_there) && mesh.edges.iter().all(is_there))?;
    Ok(mesh)
}
