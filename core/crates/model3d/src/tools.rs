//! What every reader needs of a heap of triangles.

use crate::error::Result;
use crate::limits::Job;
use crate::model::Mesh;

/// Two faces meeting at more than this many degrees are an edge: a
/// cylinder's facets aren't, a chamfer is.
const CREASE: f32 = 25.0;
/// Past this many triangles a mesh has no outline worked out.
pub(crate) const EDGE_TRIANGLES: usize = 4_000_000;

pub(crate) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Points at the same place made one: an STL writes each triangle's three on
/// their own, so a million triangles are three million points where half a
/// million would do, and only shared ones say which triangles touch.
pub(crate) struct Welder {
    pub positions: Vec<[f32; 3]>,
    /// Open addressing: a vertex's number + 1, or 0.
    table: Vec<u32>,
}

impl Welder {
    pub fn expecting(vertices: usize) -> Self {
        let size = (vertices * 2).clamp(1024, 1 << 26).next_power_of_two();
        Self { positions: Vec::with_capacity(vertices), table: vec![0; size] }
    }

    pub fn index(&mut self, [x, y, z]: [f32; 3]) -> u32 {
        // -0 and 0 are one place.
        let point = [x + 0.0, y + 0.0, z + 0.0];
        let mask = self.table.len() - 1;
        let mut slot = Self::hash(point) & mask;
        loop {
            match self.table[slot] {
                0 => break,
                found if self.positions[found as usize - 1] == point => return found - 1,
                _ => slot = (slot + 1) & mask,
            }
        }
        // Readers count their points first: the limit is far under u32's.
        let new = self.positions.len() as u32;
        self.positions.push(point);
        self.table[slot] = new + 1;
        if self.positions.len() * 3 > self.table.len() * 2 {
            self.grow();
        }
        new
    }

    fn grow(&mut self) {
        self.table = vec![0; self.table.len() * 2];
        let mask = self.table.len() - 1;
        for (vertex, point) in self.positions.iter().enumerate() {
            let mut slot = Self::hash(*point) & mask;
            while self.table[slot] != 0 {
                slot = (slot + 1) & mask;
            }
            self.table[slot] = vertex as u32 + 1;
        }
    }

    fn hash([x, y, z]: [f32; 3]) -> usize {
        let mut h = u64::from(x.to_bits()).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h = (h ^ (h >> 32) ^ u64::from(y.to_bits())).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        h = (h ^ (h >> 29) ^ u64::from(z.to_bits())).wrapping_mul(0x1656_67B1_9E37_79F9);
        (h ^ (h >> 32)) as usize
    }
}

/// For each vertex, the first one at its place; none where all differ
/// already, and `indices` can be used as they are.
pub(crate) fn welded(mesh: &Mesh, job: &Job) -> Result<Option<Vec<u32>>> {
    let count = mesh.positions.len();
    let mut welder = Welder::expecting(count);
    let mut map = Vec::with_capacity(count);
    // Back to a vertex of the mesh's own.
    let mut first = Vec::with_capacity(count);
    for (vertex, point) in mesh.positions.iter().enumerate() {
        job.every(vertex)?;
        let place = welder.index(*point) as usize;
        if place == first.len() {
            first.push(vertex as u32);
        }
        map.push(first[place]);
    }
    Ok((first.len() < count).then_some(map))
}

/// Each triangle's plane; zeroes for a sliver, which has none.
pub(crate) fn face_normals(mesh: &Mesh) -> Vec<[f32; 3]> {
    mesh.corners()
        .iter()
        .map(|corners| {
            let [a, b, c] = [0, 1, 2].map(|corner| mesh.positions[corners[corner] as usize]);
            let normal = cross(sub(b, a), sub(c, a));
            let length = dot(normal, normal).sqrt();
            if length > 0.0 && length.is_finite() {
                normal.map(|value| value / length)
            } else {
                [0.0; 3]
            }
        })
        .collect()
}

/// The lines a drawing of it has: where two faces meet at an angle, and
/// where a face has no neighbour, or more than one.
pub(crate) fn edges(mesh: &Mesh, map: Option<&[u32]>, job: &Job) -> Result<Vec<u32>> {
    const ONE_FACE: u8 = 1;
    const FLAT: u8 = 2;
    const EDGE: u8 = 3;
    let triangles = mesh.triangles();
    if triangles == 0 || triangles > EDGE_TRIANGLES {
        return Ok(Vec::new());
    }
    let normals = face_normals(mesh);
    let size = (triangles * 3).max(1024).next_power_of_two();
    let mask = size - 1;
    let mut keys = vec![0u64; size];
    let mut owner = vec![0u32; size];
    let mut state = vec![0u8; size];
    let limit = CREASE.to_radians().cos();
    for (triangle, corners) in mesh.corners().iter().enumerate() {
        job.every(triangle)?;
        let normal = normals[triangle];
        for side in 0..3 {
            let place = |corner: usize| match map {
                Some(map) => map[corners[corner] as usize],
                None => corners[corner],
            };
            let (a, b) = (place(side), place((side + 1) % 3));
            if a == b {
                continue;
            }
            let key = u64::from(a.min(b)) << 32 | u64::from(a.max(b));
            let mut slot = (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20) as usize & mask;
            while state[slot] != 0 && keys[slot] != key {
                slot = (slot + 1) & mask;
            }
            state[slot] = match state[slot] {
                0 => {
                    keys[slot] = key;
                    owner[slot] = triangle as u32;
                    ONE_FACE
                }
                ONE_FACE => {
                    let other = normals[owner[slot] as usize];
                    let sliver = normal == [0.0; 3] || other == [0.0; 3];
                    if sliver || dot(normal, other) >= limit { FLAT } else { EDGE }
                }
                _ => EDGE,
            };
        }
    }
    let mut lines = Vec::new();
    for slot in 0..size {
        if state[slot] == ONE_FACE || state[slot] == EDGE {
            lines.extend([(keys[slot] >> 32) as u32, keys[slot] as u32]);
        }
    }
    Ok(lines)
}

/// How many surfaces that don't touch one another it is made of.
pub(crate) fn shells(mesh: &Mesh, map: Option<&[u32]>, job: &Job) -> Result<usize> {
    fn root(parent: &mut [u32], mut vertex: u32) -> u32 {
        while parent[vertex as usize] != vertex {
            let up = parent[parent[vertex as usize] as usize];
            parent[vertex as usize] = up;
            vertex = up;
        }
        vertex
    }
    let mut parent: Vec<u32> = (0..mesh.positions.len() as u32).collect();
    let mut used = vec![false; mesh.positions.len()];
    for (triangle, corners) in mesh.corners().iter().enumerate() {
        job.every(triangle)?;
        let mut first = None;
        for corner in corners {
            let place = map.map_or(*corner, |map| map[*corner as usize]);
            used[place as usize] = true;
            let here = root(&mut parent, place);
            match first {
                None => first = Some(here),
                Some(first) => parent[here as usize] = first,
            }
        }
    }
    let count = (0..parent.len()).filter(|&vertex| used[vertex] && parent[vertex] == vertex as u32);
    Ok(count.count())
}

/// A polygon's corners as triangles: cut where it doesn't fold over itself,
/// so an L-shaped face stays an L. A plain fan where that finds nothing (a
/// polygon crossing itself).
pub(crate) fn triangulate(corners: &[[f32; 3]], mut each: impl FnMut([usize; 3])) {
    let count = corners.len();
    if count == 3 {
        return each([0, 1, 2]);
    }
    if count < 3 {
        return;
    }
    let ears = ears(corners);
    match ears {
        Some(ears) => ears.into_iter().for_each(each),
        None => (1..count - 1).for_each(|at| each([0, at, at + 1])),
    }
}

fn ears(corners: &[[f32; 3]]) -> Option<Vec<[usize; 3]>> {
    let count = corners.len();
    // Past this a polygon is a disc's rim, which a fan does well.
    if count > 256 {
        return None;
    }
    let mut normal = [0f32; 3];
    for index in 0..count {
        let (a, b) = (corners[index], corners[(index + 1) % count]);
        for (axis, sum) in normal.iter_mut().enumerate() {
            let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
            *sum += (a[next] - b[next]) * (a[last] + b[last]);
        }
    }
    // Seen along its normal's largest part.
    let size = normal.map(f32::abs);
    let axis = if size[0] >= size[1] && size[0] >= size[2] {
        0
    } else if size[1] >= size[2] {
        1
    } else {
        2
    };
    let turn = normal[axis];
    if turn == 0.0 || !turn.is_finite() {
        return None;
    }
    let flat: Vec<[f32; 2]> =
        corners.iter().map(|corner| [corner[(axis + 1) % 3], corner[(axis + 2) % 3]]).collect();
    let area = |a: usize, b: usize, c: usize| {
        let (a, b, c) = (flat[a], flat[b], flat[c]);
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * turn.signum()
    };
    let mut left: Vec<usize> = (0..count).collect();
    let mut out = Vec::with_capacity(count - 2);
    while left.len() > 3 {
        let around = |at: usize| {
            [left[(at + left.len() - 1) % left.len()], left[at], left[(at + 1) % left.len()]]
        };
        let ear = (0..left.len()).find(|&at| {
            let [a, b, c] = around(at);
            area(a, b, c) > 0.0
                && !left.iter().any(|&other| {
                    other != a
                        && other != b
                        && other != c
                        && area(a, b, other) >= 0.0
                        && area(b, c, other) >= 0.0
                        && area(c, a, other) >= 0.0
                })
        })?;
        out.push(around(ear));
        left.remove(ear);
    }
    out.push([left[0], left[1], left[2]]);
    Some(out)
}
