//! glTF 2.0, as JSON beside its buffers or as one GLB: the scene's nodes,
//! their meshes' triangles, base colours and pictures. As it stands: no
//! animation, no skin moved. In metres, Y up, always.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use overterm_reader::size;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::format::Format;
use crate::limits::{Job, grouped};
use crate::model::{Color, Instance, Mesh, Model, Part, Transform, Unit, Up};
use crate::obj::PICTURE_BYTES;
use crate::pictures::Shelf;
use crate::siblings::{Counted, Refusal, plain_name};
use crate::text::{array, u32_at};

/// How deep nodes hold nodes.
const DEPTH: usize = 256;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Asset {
    version: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Scene {
    nodes: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Node {
    name: Option<String>,
    children: Vec<usize>,
    mesh: Option<usize>,
    matrix: Option<Vec<f64>>,
    translation: Option<Vec<f64>>,
    rotation: Option<Vec<f64>>,
    scale: Option<Vec<f64>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MeshInfo {
    name: Option<String>,
    primitives: Vec<Primitive>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Primitive {
    attributes: HashMap<String, usize>,
    indices: Option<usize>,
    material: Option<usize>,
    mode: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    #[serde(default)]
    normalized: bool,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
    sparse: Option<Sparse>,
}

#[derive(Deserialize)]
struct Sparse {
    count: usize,
    indices: SparseIndices,
    values: SparseValues,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SparseIndices {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SparseValues {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BufferView {
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Buffer {
    uri: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Material {
    pbr_metallic_roughness: Option<Metallic>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Metallic {
    base_color_factor: Option<Vec<f64>>,
    base_color_texture: Option<TextureInfo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TextureInfo {
    index: usize,
    #[serde(default)]
    tex_coord: usize,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TextureSource {
    source: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Image {
    uri: Option<String>,
    buffer_view: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Document {
    asset: Asset,
    scene: usize,
    scenes: Vec<Scene>,
    nodes: Vec<Node>,
    meshes: Vec<MeshInfo>,
    accessors: Vec<Accessor>,
    buffer_views: Vec<BufferView>,
    buffers: Vec<Buffer>,
    materials: Vec<Material>,
    textures: Vec<TextureSource>,
    images: Vec<Image>,
    extensions_required: Vec<String>,
}

/// Extensions a file may need that change nothing we draw, or little.
const FINE: [&str; 11] = [
    "KHR_mesh_quantization",
    "KHR_materials_unlit",
    "KHR_texture_transform",
    "KHR_lights_punctual",
    "KHR_materials_emissive_strength",
    "KHR_materials_clearcoat",
    "KHR_materials_transmission",
    "KHR_materials_ior",
    "KHR_materials_specular",
    "KHR_materials_sheen",
    "KHR_materials_volume",
];

fn damaged(what: &str) -> Error {
    Error::damaged(format!("This glTF file is damaged: {what}."))
}

fn ends_early() -> Error {
    damaged("a buffer ends too early")
}

pub(crate) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    let is_binary = bytes.starts_with(b"glTF");
    let (json, binary) = if is_binary { chunks(bytes)? } else { (bytes, None) };
    let json = json.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(json);
    let document: Document = serde_json::from_slice(json).map_err(|_| {
        if is_binary || json.trim_ascii_start().starts_with(b"{") {
            damaged("its JSON can't be read")
        } else {
            Error::unsupported("This isn't a glTF file: it isn't JSON.")
        }
    })?;
    match &document.asset.version {
        None => {
            return Err(Error::unsupported("This isn't a glTF file: it doesn't say its version."));
        }
        Some(version) if !version.starts_with('2') => return Err(other_version(version)),
        Some(_) => {}
    }
    if let Some(name) = document.extensions_required.iter().find(|name| !FINE.contains(&&***name)) {
        let short: String = name.chars().take(60).collect();
        return Err(Error::unsupported(
            if name == "KHR_draco_mesh_compression" || name.contains("meshopt") {
                format!("This glTF file's shapes are compressed ({short}), which isn't read here.")
            } else {
                format!("This glTF file needs {short}, which isn't read here.")
            },
        ));
    }
    let format = if is_binary { Format::Glb } else { Format::Gltf };
    let mut reader = Reader {
        document: &document,
        binary,
        job: *job,
        siblings: Counted::new(job),
        shelf: Shelf::new(job.limits),
        model: Model::new(format, Some(Unit::Meter), Up::Y),
        buffers: HashMap::new(),
        read: HashMap::new(),
        visited: 0,
        triangles: 0,
        read_triangles: 0,
        vertices: 0,
    };
    reader.read_scene()?;
    let mut model = reader.model;
    model.textures = reader.shelf.textures;
    model.finished(job, false)
}

fn other_version(version: &str) -> Error {
    let short: String = version.chars().take(8).collect();
    Error::unsupported(format!("Only glTF 2.0 is shown; this file is glTF {short}."))
}

/// A GLB's JSON and its binary part.
fn chunks(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>)> {
    let (Some(version), Some(length)) = (u32_at(bytes, 4), u32_at(bytes, 8)) else {
        return Err(damaged("it ends in its header"));
    };
    if version != 2 {
        return Err(other_version(&format!("{version}.0")));
    }
    if length as usize > bytes.len() {
        return Err(damaged("it is cut short"));
    }
    let (mut json, mut binary) = (None, None);
    let mut at = 12;
    while let (Some(size), Some(kind)) = (u32_at(bytes, at), u32_at(bytes, at + 4)) {
        let part =
            bytes.get(at + 8..at + 8 + size as usize).ok_or_else(|| damaged("it is cut short"))?;
        match kind {
            0x4E4F_534A if json.is_none() => json = Some(part),
            0x004E_4942 if binary.is_none() => binary = Some(part),
            _ => {}
        }
        at += 8 + size as usize;
    }
    Ok((json.ok_or_else(|| damaged("it holds no scene"))?, binary))
}

struct Reader<'a> {
    document: &'a Document,
    binary: Option<&'a [u8]>,
    job: Job<'a>,
    siblings: Counted<'a>,
    shelf: Shelf<'a>,
    model: Model,
    buffers: HashMap<usize, Rc<Cow<'a, [u8]>>>,
    /// A mesh's primitives, once read: many nodes may hold one.
    read: HashMap<usize, Vec<usize>>,
    visited: usize,
    triangles: usize,
    read_triangles: usize,
    vertices: usize,
}

/// A part of a buffer.
struct View<'a> {
    buffer: Rc<Cow<'a, [u8]>>,
    start: usize,
    length: usize,
}

impl View<'_> {
    fn bytes(&self) -> &[u8] {
        &self.buffer[self.start..self.start + self.length]
    }
}

impl<'a> Reader<'a> {
    fn read_scene(&mut self) -> Result<()> {
        let document = self.document;
        let roots: Vec<usize> = if document.scenes.is_empty() {
            let children: HashSet<usize> =
                document.nodes.iter().flat_map(|node| node.children.iter().copied()).collect();
            (0..document.nodes.len()).filter(|node| !children.contains(node)).collect()
        } else {
            let scene = document.scenes.get(document.scene);
            scene.ok_or_else(|| damaged("its scene isn't there"))?.nodes.clone()
        };
        for root in roots {
            self.visit(root, &Transform::IDENTITY, 0)?;
        }
        Ok(())
    }

    fn visit(&mut self, index: usize, outer: &Transform, depth: usize) -> Result<()> {
        self.job.check()?;
        let limits = self.job.limits;
        let document = self.document;
        let node = document.nodes.get(index).ok_or_else(|| damaged("a node isn't there"))?;
        self.visited += 1;
        // A tree in the format; one that comes back to itself is not.
        if depth > DEPTH || self.visited > limits.instances.saturating_mul(4) {
            return Err(Error::too_large(
                "This glTF file nests its nodes too deep to show, or in a circle.",
            ));
        }
        let place = place(node).ok_or_else(|| damaged("a node's place can't be read"))?;
        let transform = outer.after(&place);
        if let Some(number) = node.mesh {
            let mesh = document.meshes.get(number).ok_or_else(|| damaged("a mesh isn't there"))?;
            let pieces = self.primitives(number, mesh)?;
            if !pieces.is_empty() {
                let part = self.model.parts.len();
                if part >= limits.parts {
                    return Err(Error::too_large(format!(
                        "Too many parts to show here: more than {}.",
                        grouped(limits.parts)
                    )));
                }
                let name = node.name.as_ref().or(mesh.name.as_ref());
                self.model.parts.push(Part::named(name.cloned().unwrap_or_default()));
                for mesh in pieces {
                    limits.check_instances(self.model.instances.len() + 1)?;
                    self.triangles += self.model.meshes[mesh].triangles();
                    limits.check_triangles(self.triangles)?;
                    self.model.instances.push(Instance { mesh, part, transform, color: None });
                }
            }
        }
        for child in &node.children {
            self.visit(*child, &transform, depth + 1)?;
        }
        Ok(())
    }

    fn primitives(&mut self, number: usize, mesh: &'a MeshInfo) -> Result<Vec<usize>> {
        if let Some(known) = self.read.get(&number) {
            return Ok(known.clone());
        }
        let mut out = Vec::new();
        for primitive in &mesh.primitives {
            self.job.check()?;
            let mode = primitive.mode.unwrap_or(4);
            if !(4..=6).contains(&mode) {
                self.model.note("Its lines and points aren't shown.");
                continue;
            }
            let Some(position) = primitive.attributes.get("POSITION") else { continue };
            let mut mesh =
                Mesh { positions: self.numbers(*position, "a shape's points")?, ..Mesh::default() };
            let count = mesh.positions.len();
            self.vertices += count;
            self.job.limits.check_vertices(self.vertices)?;
            if let Some(normal) = self.attribute(primitive, "NORMAL", count) {
                mesh.normals = self.numbers(normal, "a shape's normals")?;
            }
            let corners = match primitive.indices {
                Some(indices) => self.indices(indices)?,
                None => (0..count as u32).collect(),
            };
            mesh.indices = match mode {
                5 => (0..corners.len().saturating_sub(2))
                    .flat_map(|at| {
                        let (first, second) = if at % 2 == 0 { (at, at + 1) } else { (at + 1, at) };
                        [corners[first], corners[second], corners[at + 2]]
                    })
                    .collect(),
                6 => (1..corners.len().saturating_sub(1))
                    .flat_map(|at| [corners[0], corners[at], corners[at + 1]])
                    .collect(),
                _ => {
                    let mut corners = corners;
                    corners.truncate(corners.len() / 3 * 3);
                    corners
                }
            };
            self.read_triangles += mesh.triangles();
            self.job.limits.check_triangles(self.read_triangles)?;
            self.paint(&mut mesh, primitive)?;
            out.push(self.model.meshes.len());
            self.model.meshes.push(mesh);
        }
        self.read.insert(number, out.clone());
        Ok(out)
    }

    /// An attribute that has a value for each of the shape's `count` points.
    fn attribute(&self, primitive: &Primitive, name: &str, count: usize) -> Option<usize> {
        let number = *primitive.attributes.get(name)?;
        let accessor = self.document.accessors.get(number);
        accessor.is_none_or(|accessor| accessor.count == count).then_some(number)
    }

    fn paint(&mut self, mesh: &mut Mesh, primitive: &Primitive) -> Result<()> {
        let document = self.document;
        let count = mesh.positions.len();
        if let Some(colors) = self.attribute(primitive, "COLOR_0", count) {
            let what = "a shape's colours";
            let wide = document.accessors.get(colors).is_some_and(|known| known.kind == "VEC4");
            let pack = |red: f32, green: f32, blue: f32| {
                Color::linear([red.into(), green.into(), blue.into(), 1.0])
            };
            mesh.vertex_colors = if wide {
                let colors = self.numbers::<4>(colors, what)?;
                colors.iter().map(|[red, green, blue, _]| pack(*red, *green, *blue)).collect()
            } else {
                let colors = self.numbers::<3>(colors, what)?;
                colors.iter().map(|[red, green, blue]| pack(*red, *green, *blue)).collect()
            };
        }
        let Some(metallic) = primitive
            .material
            .and_then(|number| document.materials.get(number))
            .and_then(|material| material.pbr_metallic_roughness.as_ref())
        else {
            return Ok(());
        };
        if let Some(info) = &metallic.base_color_texture
            && let Some(source) = document.textures.get(info.index).and_then(|known| known.source)
            && let Some(image) = document.images.get(source)
            && let Some(uvs) =
                self.attribute(primitive, &format!("TEXCOORD_{}", info.tex_coord), count)
        {
            mesh.uvs = self.numbers(uvs, "a shape's picture")?;
            let view = match image.buffer_view {
                Some(view) => Some(self.view(view)?),
                None => None,
            };
            let siblings = &self.siblings;
            mesh.texture = self.shelf.add(&source.to_string(), || match (&view, &image.uri) {
                (Some(view), _) => Some(view.bytes().to_vec()),
                (None, Some(uri)) if uri.starts_with("data:") => inline(uri),
                (None, Some(uri)) => {
                    siblings.read(&plain_name(&unescaped(uri))?, PICTURE_BYTES).ok()
                }
                (None, None) => None,
            });
            if mesh.texture.is_none() {
                self.model.note("A picture it is covered with couldn't be read.");
            }
        }
        if let Some(&[red, green, blue, alpha]) = metallic.base_color_factor.as_deref()
            // White over a picture changes nothing.
            && (mesh.texture.is_none() || [red, green, blue].iter().any(|value| *value < 0.999))
        {
            mesh.color = Some(Color::linear([red, green, blue, alpha]));
        }
        Ok(())
    }

    // Buffers.

    fn buffer(&mut self, number: usize) -> Result<Rc<Cow<'a, [u8]>>> {
        if let Some(known) = self.buffers.get(&number) {
            return Ok(known.clone());
        }
        let not_there = || damaged("a buffer isn't there");
        let buffer = self.document.buffers.get(number).ok_or_else(not_there)?;
        let bytes = match &buffer.uri {
            Some(uri) if uri.starts_with("data:") => Cow::Owned(
                inline(uri).ok_or_else(|| damaged("a buffer written inside it can't be read"))?,
            ),
            Some(uri) => Cow::Owned(self.beside(&unescaped(uri))?),
            None => Cow::Borrowed(self.binary.filter(|_| number == 0).ok_or_else(not_there)?),
        };
        let bytes = Rc::new(bytes);
        self.buffers.insert(number, bytes.clone());
        Ok(bytes)
    }

    fn beside(&self, name: &str) -> Result<Vec<u8>> {
        let limit = self.job.limits.file_bytes;
        let read = plain_name(name)
            .ok_or(Refusal::Outside)
            .and_then(|name| self.siblings.read(&name, limit));
        read.map_err(|refusal| match refusal {
            Refusal::Outside => Error::unsupported(
                "This glTF file keeps its shapes outside its own folder, so they weren't read.",
            ),
            Refusal::TooLarge => Error::too_large(format!(
                "This glTF file's shapes are too large to show here: more than {}.",
                size(limit)
            )),
            Refusal::Missing => {
                let name: String = name.chars().take(80).collect();
                damaged_beside(&name)
            }
        })
    }

    fn view(&mut self, number: usize) -> Result<View<'a>> {
        let view = self
            .document
            .buffer_views
            .get(number)
            .ok_or_else(|| damaged("a part of a buffer isn't there"))?;
        let buffer = self.buffer(view.buffer)?;
        let (start, length) = (view.byte_offset, view.byte_length);
        if start.checked_add(length).is_none_or(|end| end > buffer.len()) {
            return Err(ends_early());
        }
        Ok(View { buffer, start, length })
    }

    /// Every value of an accessor, `N` a time, once their bytes are known to
    /// be there.
    fn numbers<const N: usize>(&mut self, number: usize, what: &str) -> Result<Vec<[f32; N]>> {
        let unreadable = || damaged(&format!("{what} can't be read"));
        let accessor = self
            .document
            .accessors
            .get(number)
            .ok_or_else(|| damaged(&format!("{what} aren't there")))?;
        let width = match &*accessor.kind {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => 0,
        };
        let kind = accessor.component_type;
        let size = component_size(kind).filter(|_| width == N).ok_or_else(unreadable)?;
        self.job.limits.check_vertices(accessor.count)?;
        let count = accessor.count;
        let mut out = vec![[0f32; N]; count];
        let value =
            |item: &[u8], part: usize| component(&item[part * size..], kind, accessor.normalized);
        if let Some(at) = accessor.buffer_view.filter(|_| count > 0) {
            let view = self.view(at)?;
            let stride = self.document.buffer_views[at].byte_stride.unwrap_or(N * size);
            if !(1..=4096).contains(&stride) {
                return Err(ends_early());
            }
            let needed = (count - 1) * stride + N * size;
            let bytes = accessor
                .byte_offset
                .checked_add(needed)
                .and_then(|end| view.bytes().get(accessor.byte_offset..end))
                .ok_or_else(ends_early)?;
            for (item, place) in out.iter_mut().enumerate() {
                self.job.every(item)?;
                *place = std::array::from_fn(|part| value(&bytes[item * stride..], part));
            }
        }
        if let Some(sparse) = &accessor.sparse {
            let index_kind = sparse.indices.component_type;
            let index_size = component_size(index_kind)
                .filter(|_| sparse.count <= count && matches!(index_kind, 5121 | 5123 | 5125))
                .ok_or_else(unreadable)?;
            let places = self.view(sparse.indices.buffer_view)?;
            let values = self.view(sparse.values.buffer_view)?;
            let places = places
                .bytes()
                .get(sparse.indices.byte_offset..)
                .and_then(|bytes| bytes.get(..sparse.count * index_size))
                .ok_or_else(ends_early)?;
            let values = values
                .bytes()
                .get(sparse.values.byte_offset..)
                .and_then(|bytes| bytes.get(..sparse.count * N * size))
                .ok_or_else(ends_early)?;
            for item in 0..sparse.count {
                let place = whole(&places[item * index_size..], index_kind) as usize;
                *out.get_mut(place).ok_or_else(unreadable)? =
                    std::array::from_fn(|part| value(&values[item * N * size..], part));
            }
        }
        Ok(out)
    }

    fn indices(&mut self, number: usize) -> Result<Vec<u32>> {
        let accessor = self
            .document
            .accessors
            .get(number)
            .ok_or_else(|| damaged("a shape's triangles aren't there"))?;
        let kind = accessor.component_type;
        let unreadable = || damaged("a shape's triangles can't be read");
        let at = accessor
            .buffer_view
            .filter(|_| accessor.kind == "SCALAR" && matches!(kind, 5121 | 5123 | 5125))
            .ok_or_else(unreadable)?;
        self.job.limits.check_triangles(accessor.count / 3)?;
        let size = component_size(kind).ok_or_else(unreadable)?;
        let view = self.view(at)?;
        let bytes = view
            .bytes()
            .get(accessor.byte_offset..)
            .and_then(|bytes| bytes.get(..accessor.count.checked_mul(size)?))
            .ok_or_else(ends_early)?;
        Ok(bytes.chunks_exact(size).map(|item| whole(item, kind)).collect())
    }
}

fn damaged_beside(name: &str) -> Error {
    Error::damaged(format!("This glTF file keeps its shapes in {name}, which isn't beside it."))
}

fn component_size(kind: u32) -> Option<usize> {
    match kind {
        5120 | 5121 => Some(1),
        5122 | 5123 => Some(2),
        5125 | 5126 => Some(4),
        _ => None,
    }
}

/// `bytes` holds one: every caller has counted.
fn component(bytes: &[u8], kind: u32, normalized: bool) -> f32 {
    let of = |value: f32, most: f32| if normalized { (value / most).max(-1.0) } else { value };
    match kind {
        5120 => of(f32::from(bytes[0] as i8), 127.0),
        5121 => of(f32::from(bytes[0]), 255.0),
        5122 => of(f32::from(i16::from_le_bytes(array(bytes, 0).unwrap_or_default())), 32767.0),
        5123 => of(f32::from(u16::from_le_bytes(array(bytes, 0).unwrap_or_default())), 65535.0),
        5125 => u32_at(bytes, 0).unwrap_or_default() as f32,
        _ => f32::from_bits(u32_at(bytes, 0).unwrap_or_default()),
    }
}

fn whole(bytes: &[u8], kind: u32) -> u32 {
    match kind {
        5121 => bytes[0].into(),
        5123 => u16::from_le_bytes(array(bytes, 0).unwrap_or_default()).into(),
        _ => u32_at(bytes, 0).unwrap_or(u32::MAX),
    }
}

fn place(node: &Node) -> Option<Transform> {
    if let Some(matrix) = &node.matrix {
        let columns: [f64; 16] = matrix.as_slice().try_into().ok()?;
        return Some(Transform(columns.map(|value| value as f32)));
    }
    let three = |values: &Option<Vec<f64>>, none: f64| match values {
        None => Some([none; 3]),
        Some(values) => values.as_slice().try_into().ok(),
    };
    let moved = three(&node.translation, 0.0)?;
    let scale = three(&node.scale, 1.0)?;
    let turn: [f64; 4] = match &node.rotation {
        None => [0.0, 0.0, 0.0, 1.0],
        Some(values) => values.as_slice().try_into().ok()?,
    };
    Some(placed(moved, turn, scale))
}

/// A move, a turn (x, y, z, w) and a scale as one transform.
pub(crate) fn placed(moved: [f64; 3], [x, y, z, w]: [f64; 4], scale: [f64; 3]) -> Transform {
    let columns = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
        moved,
    ];
    let mut out = Transform::IDENTITY;
    for (column, values) in columns.iter().enumerate() {
        let by = scale.get(column).copied().unwrap_or(1.0);
        for (row, value) in values.iter().enumerate() {
            out.0[column * 4 + row] = (value * by) as f32;
        }
    }
    out
}

/// `%20` and its like; what isn't one stays as it is.
fn unescaped(uri: &str) -> String {
    let bytes = uri.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |place: usize| (*bytes.get(place)? as char).to_digit(16);
        if bytes[at] == b'%'
            && let (Some(high), Some(low)) = (hex(at + 1), hex(at + 2))
        {
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| uri.to_string())
}

/// A `data:` address's bytes.
fn inline(uri: &str) -> Option<Vec<u8>> {
    let (head, text) = uri.split_once(',')?;
    if !head.ends_with(";base64") {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_unescaped() {
        assert_eq!(unescaped("a%20b%2e%2E%2fc%"), "a b../c%");
        assert_eq!(inline("data:a/b;base64,TWFuIGlz\nIG8=").as_deref(), Some(&b"Man is o"[..]));
        assert_eq!(inline("data:a/b,hello"), None);
    }
}
