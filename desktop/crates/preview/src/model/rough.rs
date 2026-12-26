//! A mesh with fewer triangles, for a large model that is being turned: its
//! vertices are drawn together in the cells of a grid, and the triangles that
//! lie in one cell or two are gone. It is shown only where a cell is a few
//! pixels, and never at rest.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{BuildHasherDefault, Hasher};

use overterm_model3d::Mesh;

use super::vector::F3;

/// A mesh has as many cells along its longest side.
pub const CELLS: f32 = 400.0;

/// Smaller meshes stay as they are.
const LEAST: usize = 20_000;

/// The mesh and how large a cell of it is; none if little would be won.
pub fn rough(mesh: &Mesh, cells: f32) -> Option<(Mesh, f32)> {
    if mesh.triangles() < LEAST {
        return None;
    }
    let ends = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    let (min, max) = mesh.positions.iter().fold(ends, |(min, max), at| {
        ([0, 1, 2].map(|i| min[i].min(at[i])), [0, 1, 2].map(|i| max[i].max(at[i])))
    });
    let longest = [0, 1, 2].map(|axis| max[axis] - min[axis]).into_iter().fold(0.0, f32::max);
    let cell = longest / cells;
    if !(cell.is_finite() && cell > 0.0) {
        return None;
    }
    let mut out = Mesh { color: mesh.color, texture: mesh.texture, ..Mesh::default() };
    let mut places: HashMap<u64, u32, Quick> = HashMap::default();
    let mut numbers: HashMap<u64, u32, Quick> = HashMap::default();
    let mut renamed = Vec::with_capacity(mesh.positions.len());
    for (vertex, at) in mesh.positions.iter().enumerate() {
        let of = [0, 1, 2].map(|axis| ((at[axis] - min[axis]) / cell) as u64);
        let key = of[0] << 40 | of[1] << 20 | of[2];
        // The first vertex of a cell stands for all of them, so that what
        // meets there still does.
        let place = *places.entry(key).or_insert(vertex as u32);
        // But a sharp corner keeps its sides' own light.
        let side = mesh.normals.get(vertex).map_or(0, |normal| side(*normal));
        renamed.push(match numbers.entry(key << 3 | side) {
            Entry::Occupied(number) => *number.get(),
            Entry::Vacant(entry) => {
                let number = out.positions.len() as u32;
                out.positions.push(mesh.positions[place as usize]);
                out.normals.extend(mesh.normals.get(vertex));
                out.uvs.extend(mesh.uvs.get(vertex));
                out.vertex_colors.extend(mesh.vertex_colors.get(vertex));
                *entry.insert(number)
            }
        });
    }
    for (triangle, corners) in mesh.corners().iter().enumerate() {
        let [a, b, c] = corners.map(|corner| renamed[corner as usize]);
        let place = |vertex: u32| out.positions[vertex as usize];
        if place(a) != place(b) && place(b) != place(c) && place(c) != place(a) {
            out.indices.extend([a, b, c]);
            out.triangle_colors.extend(mesh.triangle_colors.get(triangle));
        }
    }
    (out.indices.len() * 2 < mesh.indices.len()).then_some((out, cell))
}

/// Which way a normal points, of six.
fn side(normal: F3) -> u64 {
    let [x, y, z] = normal.map(f32::abs);
    let axis = if x >= y && x >= z {
        0
    } else if y >= z {
        1
    } else {
        2
    };
    (axis as u64) << 1 | u64::from(normal[axis] < 0.0)
}

/// Numbers of our own making need no hash that withstands anybody.
type Quick = BuildHasherDefault<Mixed>;

#[derive(Default)]
struct Mixed(u64);

impl Hasher for Mixed {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u64(u64::from(*byte));
        }
    }

    fn write_u64(&mut self, number: u64) {
        let mixed = (self.0 ^ number).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ mixed >> 32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of so many by so many little ones, waving.
    fn sheet(side: u32) -> Mesh {
        let mut mesh = Mesh::default();
        for y in 0..=side {
            for x in 0..=side {
                let at = [x, y].map(|value| value as f32 / side as f32);
                mesh.positions.push([at[0], at[1], (at[0] * 6.0).sin() * 0.1]);
                mesh.normals.push([0.0, 0.0, 1.0]);
            }
        }
        let row = side + 1;
        for y in 0..side {
            for x in 0..side {
                let a = y * row + x;
                mesh.indices.extend([a, a + 1, a + row, a + 1, a + row + 1, a + row]);
            }
        }
        mesh.triangle_colors = vec![overterm_model3d::Color::NONE; mesh.triangles()];
        mesh
    }

    #[test]
    fn a_fine_mesh_becomes_a_coarse_one_of_the_same_shape() {
        let mesh = sheet(1200);
        let (rough, cell) = rough(&mesh, CELLS).unwrap();
        assert!((cell - 1.0 / 400.0).abs() < 1e-6);
        assert!(rough.triangles() < mesh.triangles() / 5, "{}", rough.triangles());
        assert_eq!(rough.triangle_colors.len(), rough.triangles());
        assert_eq!(rough.normals.len(), rough.positions.len());
        // It still covers the square: a hole would take something away.
        let area = |mesh: &Mesh| -> f32 {
            let flat = |corner: u32| mesh.positions[corner as usize];
            mesh.corners()
                .iter()
                .map(|corners| {
                    let [a, b, c] = corners.map(flat);
                    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0
                })
                .sum()
        };
        assert!((area(&rough) - 1.0).abs() < 0.02, "{}", area(&rough));
    }

    #[test]
    fn a_mesh_that_is_coarse_already_stays() {
        assert!(rough(&sheet(20), CELLS).is_none());
        assert!(rough(&sheet(150), CELLS).is_none());
    }
}
