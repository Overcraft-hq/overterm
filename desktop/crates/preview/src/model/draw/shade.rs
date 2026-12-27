//! The light on what each pixel shows. The same sums as the shaders of the
//! app people have now.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use overterm_model3d::Color;
use rayon::prelude::*;

use super::super::scene::{Instance, Mesh, TRIANGLES, Texture, byte_to_linear, linear, luma};
use super::super::vector::f32s::{add, cross, dot, scale, sub};
use super::super::vector::{F3, V3, f64s, narrow, unit};
use super::raster::{ROWS, Seen};
use super::{Frame, put};

/// A frame at once.
pub(super) fn picture(frame: &Frame, seen: &Seen, lines: &[AtomicU32], bgra: &mut [u8]) {
    let width = frame.size.0;
    let light = Light::new(frame);
    bgra.par_chunks_mut(width * 4 * ROWS).enumerate().for_each(|(band, bytes)| {
        let mut row = vec![[0.0; 3]; width];
        for (at, bytes) in bytes.chunks_exact_mut(width * 4).enumerate() {
            light.row(seen, lines, band * ROWS + at, &mut row);
            write(&row, 1.0, bytes);
        }
    });
}

/// A frame put to others.
pub(super) fn add_to(frame: &Frame, seen: &Seen, lines: &[AtomicU32], sum: &mut [F3]) {
    let width = frame.size.0;
    let light = Light::new(frame);
    sum.par_chunks_mut(width * ROWS).enumerate().for_each(|(band, pixels)| {
        let mut row = vec![[0.0; 3]; width];
        for (at, pixels) in pixels.chunks_exact_mut(width).enumerate() {
            light.row(seen, lines, band * ROWS + at, &mut row);
            for (pixel, one) in pixels.iter_mut().zip(&row) {
                *pixel = add(*pixel, *one);
            }
        }
    });
}

pub(super) fn mean(sum: &[F3], count: usize, bgra: &mut [u8]) {
    let by = 1.0 / count.max(1) as f32;
    let bytes = bgra.par_chunks_mut(4 << 14);
    bytes.zip(sum.par_chunks(1 << 14)).for_each(|(bytes, sum)| write(sum, by, bytes));
}

const LEVELS: usize = 4095;

/// As the screen has it.
fn write(pixels: &[F3], by: f32, bgra: &mut [u8]) {
    static TABLE: LazyLock<[u8; LEVELS + 1]> = LazyLock::new(|| {
        std::array::from_fn(|at| {
            let value = at as f32 / LEVELS as f32;
            let screen = if value <= 0.003_130_8 {
                value * 12.92
            } else {
                1.055 * value.powf(1.0 / 2.4) - 0.055
            };
            (screen * 255.0).round() as u8
        })
    });
    let table = &*TABLE;
    let level =
        |value: f32| table[(value * by * LEVELS as f32 + 0.5).clamp(0.0, LEVELS as f32) as usize];
    for (pixel, bytes) in pixels.iter().zip(bgra.as_chunks_mut::<4>().0) {
        *bytes = [level(pixel[2]), level(pixel[1]), level(pixel[0]), 255];
    }
}

/// A colour and how much of it.
type Ink = (F3, f32);

/// The lights and colours of a frame.
struct Light<'a> {
    frame: &'a Frame<'a>,
    ground: F3,
    /// The darkest a surface is drawn: black still has a shape.
    floor: f32,
    key: F3,
    fill: F3,
    right: F3,
    up: F3,
    back: F3,
    ink: Ink,
    ink_over_dark: Ink,
    grid: Option<Grid>,
}

struct Grid {
    step: f32,
    /// From where lines cross near the middle of the model, on the ground.
    eye: F3,
    middle: [f32; 2],
    reach: f32,
    color: Ink,
}

/// What a pixel's triangle needs to be lit: kept from one pixel to the next.
struct Lit<'a> {
    number: u32,
    instance: &'a Instance,
    mesh: &'a Mesh,
    /// Where in the mesh its corners are.
    corners: [usize; 3],
    flat: F3,
    base: F3,
    /// A corner's share at a pixel: three numbers for right, up and one.
    shares: [F3; 3],
    /// Its corners' own colours count.
    is_tinted: bool,
}

impl<'a> Light<'a> {
    fn new(frame: &'a Frame) -> Self {
        let style = frame.style;
        let axes = &frame.axes;
        let toward = |right: f64, up: f64, back: f64| {
            let sum = f64s::add(f64s::scale(axes.right, right), f64s::scale(axes.up, up));
            unit(narrow(f64s::add(sum, f64s::scale(axes.back, back))))
        };
        let grid = style.grid.map(|step| {
            let (center, radius) = (frame.scene.center(), frame.scene.radius());
            let ground = f64::from(frame.scene.bounds.min[2]) - radius * 0.0015;
            // Whole steps from the origin, so that numbers stay small.
            let near = |at: f64| (at / (step * 10.0)).round() * step * 10.0;
            let from: V3 = [near(center[0]), near(center[1]), ground];
            Grid {
                step: step as f32,
                eye: narrow(f64s::sub(frame.eye, from)),
                middle: [0, 1].map(|axis| (center[axis] - from[axis]) as f32),
                reach: (radius * 4.0) as f32,
                color: if style.is_dark {
                    ([0.55, 0.60, 0.68], 0.13)
                } else {
                    ([0.12, 0.14, 0.18], 0.4)
                },
            }
        });
        Self {
            frame,
            ground: style.ground.map(byte_to_linear),
            floor: if style.is_dark { 0.035 } else { 0.012 },
            key: toward(-0.48, 0.62, 0.62),
            fill: toward(0.8, -0.25, 0.5),
            right: narrow(axes.right),
            up: narrow(axes.up),
            back: narrow(axes.back),
            ink: match (style.wireframe, style.is_dark) {
                (true, true) => ([0.8, 0.84, 0.9], 1.0),
                (_, true) => ([0.012, 0.014, 0.018], 0.92),
                (_, false) => ([0.03, 0.035, 0.045], 0.85),
            },
            ink_over_dark: ([0.5, 0.54, 0.6], 0.55),
            grid,
        }
    }

    /// A row's pixels, in linear light. Empties what it reads, for the next
    /// frame.
    fn row(&self, seen: &Seen, lines: &[AtomicU32], y: usize, out: &mut [F3]) {
        let frame = self.frame;
        let width = frame.size.0;
        let up = (frame.middle[1] - (y as f32 + 0.5)) / frame.zoom;
        let ground = self.grid.as_ref().and_then(|grid| self.ground_row(grid, up));
        let mut kept: Option<Lit> = None;
        let lines = frame.style.edges.then(|| &lines[y * width..(y + 1) * width]);
        for (x, (cell, pixel)) in seen.row(y).iter().zip(out).enumerate() {
            let value = cell.load(Relaxed);
            let right = (x as f32 + 0.5 - frame.middle[0]) / frame.zoom;
            let mut color = self.ground;
            let near = f32::from_bits((value >> 32) as u32);
            if value != 0 {
                cell.store(0, Relaxed);
                let number = value as u32;
                if kept.as_ref().is_none_or(|kept| kept.number != number) {
                    kept = Some(self.triangle(number));
                }
                let lit = kept.as_ref().expect("just made");
                if frame.style.wireframe {
                    let line = scale(add(lit.base, self.ink.0), 0.5);
                    color = mix(color, (line, 1.0), near);
                } else {
                    color = self.surface(lit, [right, up, 1.0]);
                }
            }
            // Before what is there; a wireframe hides nothing.
            if let Some(ground) = &ground
                && (value == 0 || frame.style.wireframe || ground.near > near)
            {
                let cover = ground.cover(right);
                if cover > 0.0 {
                    color = mix(color, ground.grid.color, cover);
                }
            }
            if let Some(lines) = lines {
                let line = lines[x].load(Relaxed);
                if line != 0 {
                    lines[x].store(0, Relaxed);
                    let instance = &frame.scene.instances[(line & 0xFF_FFFF) as usize];
                    let ink = if instance.is_dark { self.ink_over_dark } else { self.ink };
                    color = mix(color, ink, (line >> 24) as f32 / 255.0);
                }
            }
            *pixel = color;
        }
    }

    fn triangle(&self, number: u32) -> Lit<'a> {
        let frame = self.frame;
        let drawn = frame.drawn[number as usize / TRIANGLES];
        let own = number as usize % TRIANGLES;
        let instance = &frame.scene.instances[drawn.instance as usize];
        let mesh = frame.meshes[drawn.instance as usize];
        let cluster = &mesh.clusters[drawn.cluster as usize];
        let triangle = cluster.triangles as usize + own;
        let corners =
            mesh.corners[triangle].map(|corner| cluster.vertices as usize + usize::from(corner));
        let [a, b, c] = corners.map(|corner| mesh.positions[corner]);
        let flat = turned(instance, cross(sub(b, a), sub(c, a)));
        let painted = mesh.triangle_colors.get(triangle).filter(|color| **color != Color::NONE);
        let needs_shares =
            !mesh.normals.is_empty() || !mesh.vertex_colors.is_empty() || mesh.texture.is_some();
        let shares = if needs_shares {
            let place = &frame.places[drawn.instance as usize];
            self.shares([a, b, c].map(|corner| put(place, corner)))
        } else {
            [[0.0; 3]; 3]
        };
        Lit {
            number,
            instance,
            mesh,
            corners,
            flat: unit(flat),
            base: painted.map_or(instance.color, |color| linear(*color)),
            shares,
            is_tinted: painted.is_none() && !mesh.vertex_colors.is_empty(),
        }
    }

    /// The shares are even across the picture, up to one number that they are
    /// divided by: their sum.
    fn shares(&self, [a, b, c]: [F3; 3]) -> [F3; 3] {
        if self.frame.is_orthographic {
            let of = |b: F3, c: F3| [b[1] - c[1], c[0] - b[0], b[0] * c[1] - b[1] * c[0]];
            [of(b, c), of(c, a), of(a, b)]
        } else {
            [cross(b, c), cross(c, a), cross(a, b)]
        }
    }

    #[inline(always)]
    fn surface(&self, lit: &Lit, at: F3) -> F3 {
        let mesh = lit.mesh;
        let away = if self.frame.is_orthographic {
            self.back
        } else {
            unit(sub(self.back, add(scale(self.right, at[0]), scale(self.up, at[1]))))
        };
        let (mut normal, mut base) = (lit.flat, lit.base);
        if !mesh.normals.is_empty() || lit.is_tinted || mesh.texture.is_some() {
            let shares = part(&lit.shares, at);
            if !mesh.normals.is_empty() {
                let [a, b, c] = lit.corners.map(|corner| mesh.normals[corner]);
                let smooth =
                    add(add(scale(a, shares[0]), scale(b, shares[1])), scale(c, shares[2]));
                let smooth = unit(turned(lit.instance, smooth));
                if dot(smooth, smooth) > 0.0 {
                    normal = smooth;
                }
            }
            if lit.is_tinted {
                let [a, b, c] = lit.corners.map(|corner| linear(mesh.vertex_colors[corner]));
                let tint = add(add(scale(a, shares[0]), scale(b, shares[1])), scale(c, shares[2]));
                base = [0, 1, 2].map(|one| base[one] * tint[one]);
            }
            if let Some(texture) = mesh.texture {
                let picture = self.painted(lit, &self.frame.scene.textures[texture], at, shares);
                base = [0, 1, 2].map(|one| base[one] * picture[one]);
            }
        }
        base = add(base, [(self.floor - luma(base)).max(0.0); 3]);
        if dot(normal, normal) == 0.0 {
            normal = away;
        }
        // Files disagree on which side is out: whichever is looked at is lit.
        if dot(normal, away) < 0.0 {
            normal = scale(normal, -1.0);
        }
        let sky = normal[2] * 0.5 + 0.5;
        let light = 0.20
            + 0.22 * sky
            + 0.72 * dot(normal, self.key).max(0.0)
            + 0.16 * dot(normal, self.fill).max(0.0);
        let shine = dot(normal, unit(add(self.key, away))).max(0.0);
        let shine = if shine > 0.8 { shine.powi(40) * 0.10 } else { 0.0 };
        add(scale(base, light), [shine; 3])
    }

    fn painted(&self, lit: &Lit, texture: &Texture, at: F3, shares: F3) -> F3 {
        let corners = lit.corners.map(|corner| lit.mesh.uvs[corner]);
        let place = |shares: F3| {
            [0, 1].map(|axis| (0..3).map(|corner| corners[corner][axis] * shares[corner]).sum())
        };
        let uv: [f32; 2] = place(shares);
        // How far the picture moves from this pixel to its neighbours.
        let pixel = 1.0 / self.frame.zoom;
        let moved = |at: F3| {
            let next = place(part(&lit.shares, at));
            let first = &texture.levels[0];
            let off =
                [(next[0] - uv[0]) * first.width as f32, (next[1] - uv[1]) * first.height as f32];
            off[0].hypot(off[1])
        };
        let (a, b) = (moved([at[0] + pixel, at[1], 1.0]), moved([at[0], at[1] + pixel, 1.0]));
        // Seen flat along, it is as sharp as its better side, within reason.
        let wide = a.min(b).max(a.max(b) / 8.0).max(1e-6);
        texture.at(uv, wide.log2().max(0.0).round().min(16.0) as usize)
    }

    /// The ground's lines in a row of the picture; none if it doesn't reach
    /// there.
    fn ground_row<'g>(&self, grid: &'g Grid, up: f32) -> Option<GroundRow<'g>> {
        let aside = scale(self.up, up);
        let frame = self.frame;
        let (from, way) = if frame.is_orthographic {
            (add(grid.eye, aside), scale(self.back, -1.0))
        } else {
            (grid.eye, sub(aside, self.back))
        };
        // Right along the picture never goes up or down.
        let away = -from[2] / way[2];
        let is_seen = away.is_finite() && (frame.is_orthographic || away > frame.nearest);
        if !is_seen {
            return None;
        }
        // The way has a length of one along the camera's: `away` is a depth.
        let near = frame.near(away);
        let step = if frame.is_orthographic { 1.0 } else { away };
        let start = [0, 1].map(|axis| from[axis] + way[axis] * away - grid.middle[axis]);
        // How much ground a pixel takes, along the lines and across.
        let pixel = 1.0 / frame.zoom;
        let wide = [0, 1].map(|axis| {
            let of = |vector: F3| (vector[axis] - way[axis] / way[2] * vector[2]) * step;
            (of(self.right).abs() + of(self.up).abs()) * pixel
        });
        let of = |step: f32| {
            let one = |axis: usize| {
                let wide = (wide[axis] / step).max(1e-6);
                // Closer than their own width they are a fog, not a grid.
                Lines { step: 1.0 / step, wide: 1.0 / wide, thin: 1.0 - smooth(0.15, 0.5, wide) }
            };
            [one(0), one(1)]
        };
        let lines = [of(grid.step), of(grid.step * 10.0)];
        let is_fog = lines.iter().flatten().all(|line| line.thin <= 0.0);
        let right = [self.right[0] * step, self.right[1] * step];
        (!is_fog).then_some(GroundRow { grid, near, start, right, lines })
    }
}

/// The ground along a row: as far away everywhere, since the camera never
/// leans to a side.
struct GroundRow<'a> {
    grid: &'a Grid,
    near: f32,
    /// In the middle of the row, from the middle of the model.
    start: [f32; 2],
    /// What a step to the right adds.
    right: [f32; 2],
    /// The lines across and along, and every tenth of them.
    lines: [[Lines; 2]; 2],
}

struct Lines {
    step: f32,
    wide: f32,
    thin: f32,
}

impl Lines {
    #[inline(always)]
    fn cover(&self, at: f32) -> f32 {
        let at = at * self.step;
        (1.0 - (at - at.round_ties_even()).abs() * self.wide).max(0.0) * self.thin
    }
}

impl GroundRow<'_> {
    #[inline(always)]
    fn cover(&self, right: f32) -> f32 {
        let at = [0, 1].map(|axis| self.start[axis] + self.right[axis] * right);
        let line = |[x, y]: &[Lines; 2]| {
            let [from_x, from_y] = self.grid.middle;
            x.cover(at[0] + from_x).max(y.cover(at[1] + from_y))
        };
        let cover = (line(&self.lines[0]) * 0.55).max(line(&self.lines[1]));
        if cover <= 0.0 {
            return 0.0;
        }
        let off = (at[0] * at[0] + at[1] * at[1]).sqrt() / self.grid.reach;
        cover * (1.0 - smooth(0.25, 1.0, off))
    }
}

fn turned(instance: &Instance, normal: F3) -> F3 {
    let [x, y, z] = instance.turn;
    add(add(scale(x, normal[0]), scale(y, normal[1])), scale(z, normal[2]))
}

/// Each corner's share, together one.
#[inline(always)]
fn part(shares: &[F3; 3], at: F3) -> F3 {
    let shares = shares.map(|share| dot(share, at));
    let sum = shares[0] + shares[1] + shares[2];
    // Only their signs may differ from that: seen from behind.
    let shares = shares.map(|share| (share / sum).clamp(0.0, 1.0));
    let sum = shares[0] + shares[1] + shares[2];
    if sum > 0.0 { scale(shares, 1.0 / sum) } else { [1.0 / 3.0; 3] }
}

fn mix(under: F3, (over, strength): Ink, cover: f32) -> F3 {
    let by = strength * cover;
    add(scale(under, 1.0 - by), scale(over, by))
}

fn smooth(from: f32, to: f32, at: f32) -> f32 {
    let at = ((at - from) / (to - from)).clamp(0.0, 1.0);
    at * at * (3.0 - 2.0 * at)
}
