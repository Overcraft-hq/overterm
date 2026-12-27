//! A model made ready to be drawn: standing with Z up, its triangles in
//! clusters small enough to be left out, or given to a processor, one by one.

use overterm_model3d::{Bounds, Color, Format, Model, Unit, Up};
use rayon::prelude::*;

use super::camera::corners;
use super::names::names;
use super::rough;
use super::vector::f32s::{add, cross, dot, length, scale, sub};
use super::vector::{F3, V3};

/// A cluster's triangles: a triangle's number in a frame is its cluster's
/// times this and its own.
pub(super) const TRIANGLES: usize = 128;
const VERTICES: usize = 255;

/// So few triangles have their edges drawn, whatever their number.
const FEW: usize = 2000;

/// A scene of more than this has a second, rough one to be turned by.
const MANY: usize = 300_000;

pub struct Scene {
    pub format: Format,
    pub unit: Option<Unit>,
    pub shells: Option<usize>,
    pub notes: Vec<String>,
    pub parts: Vec<Part>,
    /// Which of the file's axes points up. The scene is Z up always.
    pub up: Up,
    /// Around all of it, as it stands in the scene.
    pub bounds: Bounds,
    pub(super) meshes: Vec<Mesh>,
    pub(super) instances: Vec<Instance>,
    pub(super) textures: Vec<Texture>,
}

#[derive(Debug, Clone)]
pub struct Part {
    /// As a list shows it: no two alike, none empty.
    pub name: String,
    /// In the file's own axes: what is said of it. [`Scene::standing`] is
    /// where it is seen.
    pub bounds: Option<Bounds>,
    pub triangles: usize,
}

/// One of a cluster's vertices, or triangles, after the other, cluster by
/// cluster.
#[derive(Default)]
pub(super) struct Mesh {
    pub clusters: Vec<Cluster>,
    pub positions: Vec<F3>,
    pub corners: Vec<[u8; 3]>,
    /// One a position each, or none.
    pub normals: Vec<F3>,
    pub uvs: Vec<[f32; 2]>,
    pub vertex_colors: Vec<Color>,
    /// One a triangle, or none.
    pub triangle_colors: Vec<Color>,
    pub edges: Vec<[F3; 2]>,
    pub texture: Option<usize>,
    /// The same with fewer triangles, and no edges of its own.
    pub rough: Option<Box<Rough>>,
}

pub(super) struct Rough {
    pub mesh: Mesh,
    /// About as far as it may be off.
    pub cell: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Cluster {
    pub vertices: u32,
    pub triangles: u32,
    pub vertex_count: u16,
    pub triangle_count: u16,
    /// A ball around it, in the mesh's own coordinates.
    pub center: F3,
    pub radius: f32,
}

impl Cluster {
    pub fn vertices(&self) -> std::ops::Range<usize> {
        let first = self.vertices as usize;
        first..first + usize::from(self.vertex_count)
    }

    pub fn triangles(&self) -> std::ops::Range<usize> {
        let first = self.triangles as usize;
        first..first + usize::from(self.triangle_count)
    }
}

pub(super) struct Instance {
    pub mesh: usize,
    pub part: usize,
    pub place: Place,
    /// A normal's own transform, by columns.
    pub turn: [F3; 3],
    /// Linear light.
    pub color: F3,
    /// Lines over it are light ones.
    pub is_dark: bool,
}

/// Three columns and where the origin goes.
#[derive(Clone, Copy)]
pub(super) struct Place(pub [V3; 4]);

impl Place {
    fn of(model: &Model, transform: &overterm_model3d::Transform) -> Self {
        let m = transform.0.map(f64::from);
        let columns = [0, 1, 2, 3].map(|column| [0, 1, 2].map(|row| m[column * 4 + row]));
        Self(match model.up {
            Up::Z => columns,
            Up::Y => columns.map(|[x, y, z]| [x, -z, y]),
        })
    }

    /// The three columns alone.
    pub fn linear(&self) -> [F3; 3] {
        [0, 1, 2].map(|column| self.0[column].map(|value| value as f32))
    }
}

/// A picture and its halves, down to one pixel; linear light.
pub(super) struct Texture {
    pub levels: Vec<Level>,
}

pub(super) struct Level {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f32; 3]>,
}

impl Scene {
    /// Takes a while for millions of triangles: not on the interface's thread.
    pub fn new(mut model: Model) -> Self {
        let names = names(model.parts.iter().map(|part| &*part.name));
        let parts: Vec<Part> = model
            .parts
            .iter()
            .zip(names)
            .map(|(part, name)| Part { name, bounds: part.bounds, triangles: part.triangles })
            .collect();
        let bounds = parts
            .iter()
            .filter_map(|part| part.bounds)
            .reduce(|a, b| a.union(&b))
            .unwrap_or(Bounds { min: [0.0; 3], max: [0.0; 3] });
        let instances = model.instances.iter().map(|instance| {
            let mesh = &model.meshes[instance.mesh];
            let place = Place::of(&model, &instance.transform);
            let own = instance.color.or(mesh.color).filter(|color| *color != Color::NONE);
            let is_painted = mesh.texture.is_some() || !mesh.vertex_colors.is_empty();
            let color = match own {
                Some(color) => linear(color),
                None if is_painted => [1.0; 3],
                None => [0.66, 0.70, 0.76].map(to_linear),
            };
            Instance {
                mesh: instance.mesh,
                part: instance.part,
                turn: normals_of(place.linear()),
                place,
                color,
                is_dark: !is_painted && luma(color) < 0.06,
            }
        });
        let instances = instances.collect();
        let textures = model.textures.par_iter().map(Texture::new).collect();
        let meshes = std::mem::take(&mut model.meshes);
        let is_large = parts.iter().map(|part| part.triangles).sum::<usize>() > MANY;
        let ready = |mesh: overterm_model3d::Mesh| {
            let rough = if is_large { rough::rough(&mesh, rough::CELLS) } else { None };
            let rough = rough.map(|(mesh, cell)| Box::new(Rough { mesh: Mesh::new(mesh), cell }));
            Mesh { rough, ..Mesh::new(mesh) }
        };
        Self {
            format: model.format,
            unit: model.unit,
            up: model.up,
            shells: model.shells,
            notes: model.notes,
            parts,
            bounds: standing(model.up, bounds),
            meshes: meshes.into_par_iter().map(ready).collect(),
            instances,
            textures,
        }
    }

    pub fn triangles(&self) -> usize {
        self.parts.iter().map(|part| part.triangles).sum()
    }

    /// A box in the file's axes, as it stands in the scene.
    pub fn standing(&self, bounds: Bounds) -> Bounds {
        standing(self.up, bounds)
    }

    pub fn center(&self) -> V3 {
        [0, 1, 2]
            .map(|axis| (f64::from(self.bounds.min[axis]) + f64::from(self.bounds.max[axis])) / 2.0)
    }

    /// Around all of it, hidden parts too.
    pub fn radius(&self) -> f64 {
        let half = [0, 1, 2].map(|axis| {
            (f64::from(self.bounds.max[axis]) - f64::from(self.bounds.min[axis])) / 2.0
        });
        super::vector::f64s::length(half).max(1e-20)
    }

    /// Of flat faces, or of few: its edges say more than they hide.
    pub fn is_plainly_edged(&self) -> bool {
        let edges: usize = self.meshes.iter().map(|mesh| mesh.edges.len()).sum();
        let triangles: usize = self.meshes.iter().map(|mesh| mesh.corners.len()).sum();
        triangles < FEW || edges > 0 && (edges as f64) < 0.6 * triangles as f64
    }

    /// Whether there is anything the edges' button could show.
    pub fn has_edges(&self) -> bool {
        self.meshes.iter().any(|mesh| !mesh.edges.is_empty())
    }

    /// The part a line meets first, of those that aren't hidden: a point of
    /// the line, and its way ([`super::Camera::ray`]).
    pub fn part_at(&self, ray: (V3, V3), hidden: &[bool]) -> Option<usize> {
        let met =
            self.instances.par_iter().filter(|one| !hidden[one.part]).filter_map(|instance| {
                let (from, way) = instance.place.inside(ray)?;
                let mesh = &self.meshes[instance.mesh];
                let first = mesh
                    .clusters
                    .iter()
                    .filter(|cluster| cluster.is_met(from, way))
                    .filter_map(|cluster| mesh.met(cluster, from, way))
                    .reduce(f32::min)?;
                Some((first, instance.part))
            });
        met.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, part)| part)
    }
}

impl Place {
    /// A line of the scene in the mesh's coordinates; none for a mesh pressed
    /// flat.
    fn inside(&self, (from, way): (V3, V3)) -> Option<(F3, F3)> {
        use super::vector::f64s::{cross, dot, scale, sub};
        let [x, y, z, origin] = self.0;
        let volume = dot(x, cross(y, z));
        if volume == 0.0 || !volume.is_finite() {
            return None;
        }
        let rows = [cross(y, z), cross(z, x), cross(x, y)].map(|row| scale(row, 1.0 / volume));
        let from = sub(from, origin);
        Some((rows.map(|row| dot(row, from) as f32), rows.map(|row| dot(row, way) as f32)))
    }
}

impl Cluster {
    fn is_met(&self, from: F3, way: F3) -> bool {
        let to = sub(self.center, from);
        let off = cross(to, way);
        dot(off, off) <= self.radius * self.radius * dot(way, way) * 1.001
    }
}

impl Mesh {
    /// How far along a line this cluster is first met.
    fn met(&self, cluster: &Cluster, from: F3, way: F3) -> Option<f32> {
        let positions = &self.positions[cluster.vertices()];
        let distances = self.corners[cluster.triangles()].iter().filter_map(|corners| {
            let [a, b, c] = corners.map(|corner| positions[usize::from(corner)]);
            let (ab, ac) = (sub(b, a), sub(c, a));
            let side = cross(way, ac);
            let volume = dot(ab, side);
            let to = sub(from, a);
            let u = dot(to, side) / volume;
            let other = cross(to, ab);
            let v = dot(way, other) / volume;
            let distance = dot(ac, other) / volume;
            (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance > 0.0).then_some(distance)
        });
        distances.reduce(f32::min)
    }

    pub fn new(mesh: overterm_model3d::Mesh) -> Self {
        let mut out = Self {
            corners: Vec::with_capacity(mesh.triangles()),
            positions: Vec::with_capacity(mesh.positions.len() + mesh.positions.len() / 4),
            triangle_colors: mesh.triangle_colors.clone(),
            texture: mesh.texture,
            ..Self::default()
        };
        // The vertex's number in the cluster that is being filled, where it is
        // in it: 0 for none, else one more and the cluster's above it.
        let mut numbers = vec![0u64; mesh.positions.len()];
        let mut vertices: Vec<u32> = Vec::with_capacity(out.positions.capacity());
        let mut first = (0, 0);
        let mut cluster = 1u64;
        for corners in mesh.corners() {
            let is_full =
                out.corners.len() - first.1 == TRIANGLES || vertices.len() - first.0 + 3 > VERTICES;
            if is_full {
                out.clusters.push(cluster_of(&mesh, &vertices, first, out.corners.len()));
                first = (vertices.len(), out.corners.len());
                cluster += 1;
            }
            out.corners.push(corners.map(|vertex| {
                let number = &mut numbers[vertex as usize];
                if *number >> 8 != cluster {
                    *number = cluster << 8 | (vertices.len() - first.0) as u64;
                    vertices.push(vertex);
                }
                (*number & 0xFF) as u8
            }));
        }
        if out.corners.len() > first.1 {
            out.clusters.push(cluster_of(&mesh, &vertices, first, out.corners.len()));
        }
        drop(numbers);
        fn picked<T: Copy>(of: &[T], vertices: &[u32]) -> Vec<T> {
            if of.is_empty() {
                Vec::new()
            } else {
                vertices.iter().map(|vertex| of[*vertex as usize]).collect()
            }
        }
        out.positions = picked(&mesh.positions, &vertices);
        out.normals = picked(&mesh.normals, &vertices);
        out.uvs = picked(&mesh.uvs, &vertices);
        out.vertex_colors = picked(&mesh.vertex_colors, &vertices);
        let ends = mesh.edges.as_chunks().0.iter();
        out.edges =
            ends.map(|ends: &[u32; 2]| ends.map(|end| mesh.positions[end as usize])).collect();
        out
    }
}

fn cluster_of(
    mesh: &overterm_model3d::Mesh,
    vertices: &[u32],
    first: (usize, usize),
    triangles: usize,
) -> Cluster {
    let points = vertices[first.0..].iter().map(|vertex| mesh.positions[*vertex as usize]);
    let (min, max) =
        points.clone().fold(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]), |ends, at| {
            (
                [0, 1, 2].map(|axis| ends.0[axis].min(at[axis])),
                [0, 1, 2].map(|axis| ends.1[axis].max(at[axis])),
            )
        });
    let center = add(scale(min, 0.5), scale(max, 0.5));
    Cluster {
        vertices: first.0 as u32,
        triangles: first.1 as u32,
        vertex_count: (vertices.len() - first.0) as u16,
        triangle_count: (triangles - first.1) as u16,
        center,
        radius: points.map(|at| length(sub(at, center))).fold(0.0, f32::max) * 1.0001,
    }
}

/// How a normal turns where a mesh is turned and stretched: by the cofactors.
fn normals_of([x, y, z]: [F3; 3]) -> [F3; 3] {
    let columns = [cross(y, z), cross(z, x), cross(x, y)];
    // A mirrored part's normals would point inside.
    let sign = if dot(x, columns[0]) < 0.0 { -1.0 } else { 1.0 };
    let largest = columns.iter().flatten().fold(0f32, |most, value| most.max(value.abs()));
    let by = if largest > 0.0 && largest.is_finite() { sign / largest } else { sign };
    columns.map(|column| scale(column, by))
}

impl Texture {
    fn new(texture: &overterm_model3d::Texture) -> Self {
        let (width, height) = (texture.width as usize, texture.height as usize);
        let pixels = texture.rgba.as_chunks::<4>().0;
        let pixels = pixels.iter().map(|[r, g, b, _]| [*r, *g, *b].map(byte_to_linear)).collect();
        let mut levels = vec![Level { width, height, pixels }];
        while let Some(last) = levels.last()
            && (last.width > 1 || last.height > 1)
        {
            levels.push(last.half());
        }
        Self { levels }
    }

    /// Between four pixels, going round at the ends.
    pub fn at(&self, uv: [f32; 2], level: usize) -> F3 {
        let level = &self.levels[level.min(self.levels.len() - 1)];
        let place = |value: f32, size: usize| {
            let at = (value - value.floor()) * size as f32 - 0.5;
            let first = at.floor();
            let lower = (first as i64).rem_euclid(size as i64) as usize;
            (lower, (lower + 1) % size, at - first)
        };
        let (left, right, across) = place(uv[0], level.width);
        let (upper, lower, down) = place(uv[1], level.height);
        let pixel = |x: usize, y: usize| level.pixels[y * level.width + x];
        let mix = |a: F3, b: F3, by: f32| add(scale(a, 1.0 - by), scale(b, by));
        let above = mix(pixel(left, upper), pixel(right, upper), across);
        mix(above, mix(pixel(left, lower), pixel(right, lower), across), down)
    }
}

impl Level {
    fn half(&self) -> Self {
        let (width, height) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0.0; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let x = (x * 2 + dx).min(self.width - 1);
                    let y = (y * 2 + dy).min(self.height - 1);
                    sum = add(sum, self.pixels[y * self.width + x]);
                }
                pixels.push(scale(sum, 0.25));
            }
        }
        Self { width, height, pixels }
    }
}

pub(super) fn luma(color: F3) -> f32 {
    dot(color, [0.21, 0.72, 0.07])
}

/// A file's colours are the screen's, light is not.
pub fn to_linear(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

pub(super) fn byte_to_linear(value: u8) -> f32 {
    static TABLE: std::sync::LazyLock<[f32; 256]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|value| to_linear(value as f32 / 255.0)));
    TABLE[usize::from(value)]
}

pub(super) fn linear(color: Color) -> F3 {
    let [red, green, blue, _] = color.0.to_le_bytes();
    [red, green, blue].map(byte_to_linear)
}

fn standing(up: Up, Bounds { min, max }: Bounds) -> Bounds {
    match up {
        Up::Z => Bounds { min, max },
        Up::Y => Bounds { min: [min[0], -max[2], min[1]], max: [max[0], -min[2], max[1]] },
    }
}

/// The eight corners of a box, for whoever draws around it.
pub fn box_corners(bounds: &Bounds) -> [V3; 8] {
    corners(bounds)
}
