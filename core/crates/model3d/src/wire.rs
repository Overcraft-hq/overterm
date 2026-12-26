//! What passes between the app and the process that reads: numbers of four
//! and eight bytes, the lowest first, and texts and lists after their count.
//!
//! The answer is taken on trust in nothing. The process read a file from
//! anywhere, so [`decode`] looks at every count before it makes room, and at
//! every index, number and name again. A form of another [`VERSION`] is
//! refused: the app and its reader come in one package, and a cache's old
//! file is read again.

use std::io::{self, Read, Write};

use crate::error::{Error, Kind, NAME, Result, SENTENCE, plain};
use crate::format::Format;
use crate::limits::Limits;
use crate::model::{Bounds, Color, Instance, Mesh, Model, Part, Texture, Transform, Unit, Up};

const MAGIC: [u8; 4] = *b"OT3D";
pub const VERSION: u32 = 1;

/// The longest text there is: a name, a note, a sentence.
const TEXT: usize = 4 << 10;
const NOTES: usize = 100;
/// "None", for a number that is a place in a list or a count.
const ABSENT: u32 = u32::MAX;

/// Writes `model` to `out`, which needs no buffer of its own.
pub fn encode(model: &Model, out: &mut dyn Write) -> io::Result<()> {
    let mut out = Out::new(out);
    out.head()?;
    out.number(place(Format::ALL.iter().position(|format| *format == model.format)))?;
    out.number(place(Unit::ALL.iter().position(|unit| Some(*unit) == model.unit)))?;
    out.number(u32::from(model.up == Up::Z))?;
    out.number(place(model.shells))?;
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
        out.number(place(mesh.texture))?;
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
    input.head()?;
    let format = *Format::ALL.get(input.number()? as usize).ok_or_else(damaged)?;
    let unit = match input.place()? {
        None => None,
        Some(unit) => Some(*Unit::ALL.get(unit).ok_or_else(damaged)?),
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
        left = left.checked_sub(size).ok_or_else(damaged)?;
        let mut rgba = vec![0; size];
        input.fill(&mut rgba)?;
        model.textures.push(Texture { width, height, rgba });
    }
    let (mut vertices, mut corners) = (limits.vertices, limits.triangles.saturating_mul(3));
    for _ in 0..input.count(limits.instances)? {
        let mesh = input.mesh(&mut vertices, &mut corners)?;
        sound(
            mesh.texture
                .is_none_or(|texture| texture < model.textures.len() && !mesh.uvs.is_empty()),
        )?;
        model.meshes.push(mesh);
    }
    for _ in 0..input.count(limits.instances)? {
        let [mesh, part] = [input.number()? as usize, input.number()? as usize];
        sound(mesh < model.meshes.len() && part < model.parts.len())?;
        let color = input.color()?;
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

fn damaged() -> Error {
    Error::new(Kind::Reader, "The 3D reader's answer couldn't be read.")
}

fn sound(is_it: bool) -> Result<()> {
    if is_it { Ok(()) } else { Err(damaged()) }
}

fn place(at: Option<usize>) -> u32 {
    at.and_then(|at| u32::try_from(at).ok()).unwrap_or(ABSENT)
}

/// What a list is made of: four bytes each.
trait Four: Copy {
    fn four(self) -> [u8; 4];
    fn of(four: [u8; 4]) -> Self;
    fn is_sound(self) -> bool {
        true
    }
}

impl Four for u32 {
    fn four(self) -> [u8; 4] {
        self.to_le_bytes()
    }
    fn of(four: [u8; 4]) -> Self {
        Self::from_le_bytes(four)
    }
}

impl Four for f32 {
    fn four(self) -> [u8; 4] {
        self.to_le_bytes()
    }
    fn of(four: [u8; 4]) -> Self {
        Self::from_le_bytes(four)
    }
    fn is_sound(self) -> bool {
        self.is_finite()
    }
}

impl Four for Color {
    fn four(self) -> [u8; 4] {
        self.bytes()
    }
    fn of(four: [u8; 4]) -> Self {
        Self(u32::from_le_bytes(four))
    }
}

/// So many bytes at a time, between numbers and what they are written as.
const ROOM: usize = 48 << 10;

pub(crate) struct Out<'a> {
    out: &'a mut dyn Write,
    room: Vec<u8>,
}

impl<'a> Out<'a> {
    pub fn new(out: &'a mut dyn Write) -> Self {
        Self { out, room: Vec::with_capacity(ROOM) }
    }

    pub fn head(&mut self) -> io::Result<()> {
        self.bytes(&MAGIC)?;
        self.number(VERSION)
    }

    pub fn number(&mut self, number: u32) -> io::Result<()> {
        self.bytes(&number.to_le_bytes())
    }

    pub fn long(&mut self, number: u64) -> io::Result<()> {
        self.bytes(&number.to_le_bytes())
    }

    pub fn count(&mut self, count: usize) -> io::Result<()> {
        let count = u32::try_from(count).map_err(|_| io::ErrorKind::InvalidInput)?;
        self.number(count)
    }

    pub fn text(&mut self, text: &str) -> io::Result<()> {
        let text = &text[..text.floor_char_boundary(TEXT)];
        self.count(text.len())?;
        self.bytes(text.as_bytes())
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.room.len() + bytes.len() > ROOM {
            self.flush()?;
        }
        if bytes.len() > ROOM {
            return self.out.write_all(bytes);
        }
        self.room.extend_from_slice(bytes);
        Ok(())
    }

    fn list<T: Four>(&mut self, list: &[T]) -> io::Result<()> {
        for piece in list.chunks(ROOM / 4) {
            if self.room.len() + piece.len() * 4 > ROOM {
                self.flush()?;
            }
            self.room.extend(piece.iter().flat_map(|one| one.four()));
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.write_all(&self.room)?;
        self.room.clear();
        Ok(())
    }

    /// What is left in the buffer goes out too.
    pub fn done(mut self) -> io::Result<()> {
        self.flush()?;
        self.out.flush()
    }
}

/// Never reads past what it is asked for: more may follow.
pub(crate) struct In<'a> {
    input: &'a mut dyn Read,
}

impl<'a> In<'a> {
    pub fn new(input: &'a mut dyn Read) -> Self {
        Self { input }
    }

    pub fn fill(&mut self, bytes: &mut [u8]) -> Result<()> {
        self.input.read_exact(bytes).map_err(|_| damaged())
    }

    pub fn head(&mut self) -> Result<()> {
        let mut magic = [0; 4];
        self.fill(&mut magic)?;
        sound(magic == MAGIC && self.number()? == VERSION)
    }

    pub fn number(&mut self) -> Result<u32> {
        let mut four = [0; 4];
        self.fill(&mut four)?;
        Ok(u32::from_le_bytes(four))
    }

    pub fn long(&mut self) -> Result<u64> {
        let mut eight = [0; 8];
        self.fill(&mut eight)?;
        Ok(u64::from_le_bytes(eight))
    }

    fn count(&mut self, most: usize) -> Result<usize> {
        let count = self.number()? as usize;
        sound(count <= most)?;
        Ok(count)
    }

    fn flag(&mut self) -> Result<bool> {
        Ok(self.count(1)? == 1)
    }

    fn place(&mut self) -> Result<Option<usize>> {
        Ok(Some(self.number()?).filter(|at| *at != ABSENT).map(|at| at as usize))
    }

    fn color(&mut self) -> Result<Option<Color>> {
        Ok(Some(Color(self.number()?)).filter(|color| *color != Color::NONE))
    }

    pub fn text(&mut self) -> Result<String> {
        let mut text = vec![0; self.count(TEXT)?];
        self.fill(&mut text)?;
        String::from_utf8(text).map_err(|_| damaged())
    }

    fn array<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut array = [0.0; N];
        for value in &mut array {
            *value = f32::from_bits(self.number()?);
        }
        sound(array.iter().all(|value| value.is_finite()))?;
        Ok(array)
    }

    /// `count` pieces of `N` numbers each.
    fn list<T: Four, const N: usize>(&mut self, count: usize) -> Result<Vec<[T; N]>> {
        let mut list = Vec::with_capacity(count);
        let most = ROOM / (4 * N);
        let mut room = vec![0; most.min(count) * 4 * N];
        while list.len() < count {
            let room = &mut room[..most.min(count - list.len()) * 4 * N];
            self.fill(room)?;
            let fours = room.as_chunks().0;
            sound(fours.iter().all(|four| T::of(*four).is_sound()))?;
            list.extend(fours.as_chunks::<N>().0.iter().map(|piece| piece.map(|four| T::of(four))));
        }
        Ok(list)
    }

    /// `list`, where it was said to be there.
    fn list_if<T: Four, const N: usize>(&mut self, is: bool, count: usize) -> Result<Vec<[T; N]>> {
        if is { self.list(count) } else { Ok(Vec::new()) }
    }

    fn mesh(&mut self, vertices: &mut usize, corners: &mut usize) -> Result<Mesh> {
        let color = self.color()?;
        let texture = self.place()?;
        let count = self.count(*vertices)?;
        let indices = self.count(*corners)?;
        *vertices -= count;
        *corners -= indices;
        // Three lines a triangle, of two ends each.
        let edges = self.count(indices.saturating_mul(2))?;
        sound(indices.is_multiple_of(3) && edges.is_multiple_of(2))?;
        let [has_normals, has_uvs, has_colors, has_triangle_colors] =
            [self.flag()?, self.flag()?, self.flag()?, self.flag()?];
        let mesh = Mesh {
            positions: self.list(count)?,
            indices: self.list::<_, 1>(indices)?.into_flattened(),
            edges: self.list::<_, 1>(edges)?.into_flattened(),
            normals: self.list_if(has_normals, count)?,
            uvs: self.list_if(has_uvs, count)?,
            vertex_colors: self.list_if::<_, 1>(has_colors, count)?.into_flattened(),
            triangle_colors: self
                .list_if::<_, 1>(has_triangle_colors, indices / 3)?
                .into_flattened(),
            color,
            texture,
        };
        let is_there = |index: &u32| (*index as usize) < count;
        sound(mesh.indices.iter().all(is_there) && mesh.edges.iter().all(is_there))?;
        Ok(mesh)
    }
}
