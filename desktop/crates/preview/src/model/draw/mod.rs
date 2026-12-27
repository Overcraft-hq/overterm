//! A model drawn by the processor, as a picture. The same picture on every
//! system, with no graphics card asked.
//!
//! A frame finds the nearest triangle of each pixel first ([`raster`]), then
//! lights each pixel once ([`shade`]). At rest the same frame is drawn again
//! and again a fraction of a pixel aside, and the mean of them shown: its
//! sides are smooth then.

mod raster;
mod shade;

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use rayon::prelude::*;

use super::camera::{Axes, Camera};
use super::scene::{Instance, Mesh, Scene, TRIANGLES};
use super::vector::f32s::{add, dot, scale};
use super::vector::f64s;
use super::vector::{F3, V3, narrow};
use crate::bitmap::Bitmap;
use crate::threads::on_threads;
use raster::{Corner, Large, Seen};

/// What of a scene is drawn, and on what.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// The theme's background, as the screen has it.
    pub ground: [u8; 3],
    pub is_dark: bool,
    pub edges: bool,
    pub wireframe: bool,
    /// The step of the ground's lines, if they are shown.
    pub grid: Option<f64>,
    /// Pixels for each of the interface's: how wide a line is.
    pub scale: f32,
    /// One a part.
    pub hidden: Vec<bool>,
}

/// A model of so many triangles is turned as it is, unless it is a wireframe:
/// that costs several times as much.
const SMOOTH: usize = 1_000_000;

/// From so many triangles a wireframe that moves has each side once.
const MANY_WIRES: usize = 50_000;

/// The rough one is shown while it moves where it is off by less than this,
/// in pixels.
const COARSE: f32 = 5.0;

/// Frames at rest, each a little aside; the picture is good from the fourth.
pub const FRAMES: usize = 16;

/// Its buffers are kept from frame to frame: 12 bytes a pixel, and as much
/// again while a picture at rest is made.
pub struct Renderer {
    seen: Seen,
    /// What lines cover of a pixel, above; whose they are, below.
    lines: Vec<AtomicU32>,
    sum: Vec<F3>,
    summed: usize,
}

impl Default for Renderer {
    fn default() -> Self {
        Self { seen: Seen::new(), lines: Vec::new(), sum: Vec::new(), summed: 0 }
    }
}

impl Renderer {
    /// One frame, while it moves.
    pub fn frame(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        style: &Style,
        (width, height): (usize, usize),
    ) -> Bitmap {
        self.sum = Vec::new();
        self.summed = 0;
        on_threads(|| {
            let frame = self.look(scene, camera, style, (width, height), [0.0; 2], true);
            let mut bgra = vec![0; width * height * 4];
            shade::picture(&frame, &self.seen, &self.lines, &mut bgra);
            Bitmap { width, height, bgra }
        })
    }

    /// The next of [`FRAMES`] at rest, put to those before it. `is_first`
    /// begins again: another camera, or another style.
    pub fn refine(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        style: &Style,
        (width, height): (usize, usize),
        is_first: bool,
    ) {
        if is_first || self.sum.len() != width * height {
            self.sum.clear();
            self.sum.resize(width * height, [0.0; 3]);
            self.summed = 0;
        }
        let aside = halton(self.summed + 1);
        on_threads(|| {
            let frame = self.look(scene, camera, style, (width, height), aside, false);
            shade::add_to(&frame, &self.seen, &self.lines, &mut self.sum);
        });
        self.summed += 1;
    }

    /// Nothing moves any more: the buffers are let go.
    pub fn rest(&mut self) {
        *self = Self::default();
    }

    /// The mean of what [`Renderer::refine`] drew.
    pub fn picture(&self, (width, height): (usize, usize)) -> Bitmap {
        let mut bgra = vec![0; width * height * 4];
        on_threads(|| shade::mean(&self.sum, self.summed, &mut bgra));
        Bitmap { width, height, bgra }
    }

    /// Finds what each pixel shows.
    fn look<'a>(
        &mut self,
        scene: &'a Scene,
        camera: &Camera,
        style: &'a Style,
        (width, height): (usize, usize),
        aside: [f32; 2],
        is_moving: bool,
    ) -> Frame<'a> {
        self.seen.resize(width, height);
        if self.lines.len() != width * height {
            self.lines = Vec::new();
            self.lines.resize_with(width * height, AtomicU32::default);
        }
        let frame = Frame::new(scene, camera, style, (width, height), aside, is_moving);
        if style.wireframe {
            frame.wires(&self.seen);
        } else {
            let large: Vec<Vec<Large>> = frame
                .drawn
                .par_iter()
                .enumerate()
                .fold(Vec::new, |mut large, (at, drawn)| {
                    frame.cluster(at, *drawn, &self.seen, &mut large);
                    large
                })
                .collect();
            self.seen.large(&large.into_iter().flatten().collect::<Vec<_>>());
            if style.edges {
                frame.edges(&self.seen, &self.lines);
            }
        }
        frame
    }
}

/// Evenly spread in a pixel, from its middle: -0.5 to 0.5.
fn halton(number: usize) -> [f32; 2] {
    [2, 3].map(|base| {
        let (mut value, mut by, mut left) = (0.0, 1.0, number);
        while left > 0 {
            by /= base as f32;
            value += by * (left % base) as f32;
            left /= base;
        }
        value - 0.5
    })
}

/// A cluster of an instance: which, and whether it reaches past what the
/// rasterizer takes.
#[derive(Clone, Copy)]
struct Drawn {
    instance: u32,
    cluster: u32,
    is_cut: bool,
}

/// What is the same for every pixel of a frame.
struct Frame<'a> {
    scene: &'a Scene,
    style: &'a Style,
    size: (usize, usize),
    is_moving: bool,
    is_orthographic: bool,
    /// Pixels for one unit: at a distance of one in perspective.
    zoom: f32,
    /// Where the camera looks, in pixels.
    middle: [f32; 2],
    /// Nothing nearer than this, in perspective.
    nearest: f32,
    /// Straight on: the nearest and the depth of the scene behind it.
    depth: (f32, f32),
    /// Each instance's place seen by the camera: x to the right, y up, z away.
    places: Vec<[F3; 4]>,
    /// Each instance's, the fine one or the rough.
    meshes: Vec<&'a Mesh>,
    drawn: Vec<Drawn>,
    axes: Axes,
    eye: V3,
}

/// Corners further out than this many pixels are cut off: the numbers of the
/// rasterizer end somewhere.
const GUARD: f32 = 16_000.0;

impl<'a> Frame<'a> {
    fn new(
        scene: &'a Scene,
        camera: &Camera,
        style: &'a Style,
        (width, height): (usize, usize),
        aside: [f32; 2],
        is_moving: bool,
    ) -> Self {
        let axes = camera.axes();
        let (eye, distance) = (camera.eye(), camera.distance());
        let (center, radius) = (scene.center(), scene.radius());
        let away = f64s::dot(f64s::sub(eye, center), axes.back);
        let far = (away + radius).max(distance * 0.01);
        // Inside the part the nearest still comes before what is looked at.
        let nearest = (away - radius).max((distance * 0.02).min(far * 0.5)).max(far * 1e-5);
        let half = height as f64 / 2.0;
        let zoom = if camera.is_orthographic { half / camera.half } else { half / Camera::slope() };
        let seen = |vector: V3| {
            [
                f64s::dot(vector, axes.right),
                f64s::dot(vector, axes.up),
                -f64s::dot(vector, axes.back),
            ]
        };
        let places = scene.instances.iter().map(|instance| {
            let [x, y, z, origin] = instance.place.0;
            [seen(x), seen(y), seen(z), seen(f64s::sub(origin, eye))].map(narrow)
        });
        let places: Vec<[F3; 4]> = places.collect();
        // Pixels for one unit where the scene is nearest.
        let largest = if camera.is_orthographic { zoom as f32 } else { (zoom / nearest) as f32 };
        let triangles = if style.wireframe { 0 } else { SMOOTH };
        let is_rough = is_moving && scene.triangles() > triangles;
        let mesh = |(instance, place): (&Instance, &[F3; 4])| {
            let mesh = &scene.meshes[instance.mesh];
            match &mesh.rough {
                Some(rough) if is_rough && rough.cell * stretch(place) * largest < COARSE => {
                    &rough.mesh
                }
                _ => mesh,
            }
        };
        let meshes = scene.instances.iter().zip(&places).map(mesh).collect();
        let mut frame = Self {
            scene,
            meshes,
            style,
            size: (width, height),
            is_moving,
            is_orthographic: camera.is_orthographic,
            zoom: zoom as f32,
            middle: [width as f32 / 2.0 + aside[0], height as f32 / 2.0 + aside[1]],
            nearest: nearest as f32,
            depth: ((away - radius * 1.01) as f32, (radius * 2.02) as f32),
            places,
            drawn: Vec::new(),
            axes,
            eye,
        };
        frame.drawn = frame.clusters();
        frame
    }

    fn is_shown(&self, instance: &Instance) -> bool {
        !self.style.hidden.get(instance.part).copied().unwrap_or(false)
    }

    /// Those with something in the view.
    fn clusters(&self) -> Vec<Drawn> {
        let shown =
            self.scene.instances.par_iter().enumerate().filter(|(_, one)| self.is_shown(one));
        let clusters = shown.flat_map(|(number, _)| {
            let place = self.places[number];
            let grown = stretch(&place);
            let clusters = &self.meshes[number].clusters;
            clusters.par_iter().enumerate().filter_map(move |(cluster, one)| {
                let center = put(&place, one.center);
                let is_cut = self.reach(center, one.radius * grown)?;
                Some(Drawn { instance: number as u32, cluster: cluster as u32, is_cut })
            })
        });
        clusters.collect()
    }

    /// None if a ball isn't in the view; whether it reaches out of what the
    /// rasterizer takes.
    fn reach(&self, center: F3, radius: f32) -> Option<bool> {
        let [x, y, z] = center;
        let half = (self.size.0 as f32 / 2.0 + 1.0, self.size.1 as f32 / 2.0 + 1.0);
        if self.is_orthographic {
            let reach = |at: f32| (at.abs() - radius) * self.zoom;
            if reach(x) > half.0 || reach(y) > half.1 {
                return None;
            }
            let furthest = (x.abs().max(y.abs()) + radius) * self.zoom;
            return Some(furthest > GUARD);
        }
        if z + radius < self.nearest {
            return None;
        }
        // Outside of a side of the pyramid: by its own distance from it.
        let outside = |at: f32, half: f32| {
            let slope = half / self.zoom;
            (at.abs() - z * slope) > radius * slope.hypot(1.0)
        };
        if outside(x, half.0) || outside(y, half.1) {
            return None;
        }
        let closest = z - radius;
        Some(
            closest <= self.nearest
                || (x.abs().max(y.abs()) + radius) * self.zoom > GUARD * closest,
        )
    }

    /// On the picture; for what lies before the camera.
    #[inline(always)]
    fn corner(&self, [x, y, z]: F3) -> Corner {
        if self.is_orthographic {
            Corner {
                x: self.middle[0] + x * self.zoom,
                y: self.middle[1] - y * self.zoom,
                near: self.near(z),
            }
        } else {
            let by = self.zoom / z;
            Corner {
                x: self.middle[0] + x * by,
                y: self.middle[1] - y * by,
                near: self.nearest / z,
            }
        }
    }

    /// 1 at the nearest, less behind it, never 0.
    #[inline(always)]
    fn near(&self, z: f32) -> f32 {
        if self.is_orthographic {
            (1.0 - (z - self.depth.0) / self.depth.1).clamp(1e-6, 1.0)
        } else {
            self.nearest / z
        }
    }

    fn cluster(&self, at: usize, drawn: Drawn, seen: &Seen, large: &mut Vec<Large>) {
        let mesh = self.meshes[drawn.instance as usize];
        let cluster = &mesh.clusters[drawn.cluster as usize];
        let place = self.places[drawn.instance as usize];
        let positions = &mesh.positions[cluster.vertices()];
        let triangles = &mesh.corners[cluster.triangles()];
        let first = (at * TRIANGLES) as u32;
        if drawn.is_cut {
            for (number, corners) in triangles.iter().enumerate() {
                let corners = corners.map(|corner| put(&place, positions[usize::from(corner)]));
                let mut cut = Cut::new(corners);
                self.cut(&mut cut);
                let points = cut.points();
                for next in 2..points.len() {
                    let corners = [points[0], points[next - 1], points[next]];
                    let corners = corners.map(|point| self.corner(point));
                    seen.triangle(corners, first + number as u32, large);
                }
            }
            return;
        }
        let mut corners = [Corner::default(); 256];
        for (corner, position) in corners.iter_mut().zip(positions) {
            *corner = self.corner(put(&place, *position));
        }
        for (number, triangle) in triangles.iter().enumerate() {
            let triangle = triangle.map(|corner| corners[usize::from(corner)]);
            seen.triangle(triangle, first + number as u32, large);
        }
    }

    /// What of it is before the camera, and not too far out.
    fn cut(&self, cut: &mut Cut) {
        if self.is_orthographic {
            let most = GUARD / self.zoom;
            cut.keep(|[x, _, _]| most - x);
            cut.keep(|[x, _, _]| most + x);
            cut.keep(|[_, y, _]| most - y);
            cut.keep(|[_, y, _]| most + y);
        } else {
            let slope = GUARD / self.zoom;
            cut.keep(|[_, _, z]| z - self.nearest);
            cut.keep(|[x, _, z]| z * slope - x);
            cut.keep(|[x, _, z]| z * slope + x);
            cut.keep(|[_, y, z]| z * slope - y);
            cut.keep(|[_, y, z]| z * slope + y);
        }
    }

    /// Every side of every triangle, nothing behind another.
    fn wires(&self, seen: &Seen) {
        // Two triangles share a side. Where there are so many of them each is
        // drawn once while it moves: a few at an open border are missing.
        let is_once = self.is_moving && self.drawn.len() * TRIANGLES > MANY_WIRES;
        self.drawn.par_iter().enumerate().for_each(|(at, drawn)| {
            let mesh = self.meshes[drawn.instance as usize];
            let cluster = &mesh.clusters[drawn.cluster as usize];
            let place = self.places[drawn.instance as usize];
            let positions = &mesh.positions[cluster.vertices()];
            let mut corners = [Corner::default(); 256];
            if !drawn.is_cut {
                for (corner, position) in corners.iter_mut().zip(positions) {
                    *corner = self.corner(put(&place, *position));
                }
            }
            for (number, triangle) in mesh.corners[cluster.triangles()].iter().enumerate() {
                let number = (at * TRIANGLES + number) as u32;
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    let [a, b] = [triangle[a], triangle[b]].map(usize::from);
                    if is_once && positions[a] > positions[b] {
                        continue;
                    }
                    let ends = if drawn.is_cut {
                        let [a, b] = [a, b].map(|corner| put(&place, positions[corner]));
                        let Some(ends) = self.ends(a, b) else { continue };
                        ends
                    } else {
                        [corners[a], corners[b]]
                    };
                    raster::line(ends, self.style.scale * 0.75, self.size, |x, y, cover, _| {
                        Seen::put(&seen.row(y)[x], cover, number);
                    });
                }
            }
        });
    }

    /// The outlines, where no surface is before them.
    fn edges(&self, seen: &Seen, lines: &[AtomicU32]) {
        let shown =
            self.scene.instances.par_iter().enumerate().filter(|(_, one)| self.is_shown(one));
        let width = self.size.0;
        // A little nearer than the faces it lies between.
        let nearer = 0.003 * self.depth.1 / 2.02;
        shown.for_each(|(number, instance)| {
            let place = self.places[number];
            let number = number as u32;
            self.scene.meshes[instance.mesh].edges.par_iter().with_min_len(256).for_each(|ends| {
                let [a, b] = ends.map(|end| {
                    let at = put(&place, end);
                    if self.is_orthographic {
                        [at[0], at[1], at[2] - nearer]
                    } else {
                        scale(at, 1.0 - 0.0015)
                    }
                });
                let Some(ends) = self.ends(a, b) else { return };
                raster::line(ends, self.style.scale, self.size, |x, y, cover, near| {
                    if seen.row(y)[x].load(Relaxed) >> 32 <= u64::from(near.to_bits()) {
                        let cell = &lines[y * width + x];
                        let new = ((cover * 255.0) as u32) << 24 | number;
                        if new > cell.load(Relaxed) {
                            cell.fetch_max(new, Relaxed);
                        }
                    }
                });
            });
        });
    }

    fn ends(&self, a: F3, b: F3) -> Option<[Corner; 2]> {
        let mut cut = Cut::new([a, b, b]);
        cut.count = 2;
        self.cut(&mut cut);
        match cut.points() {
            [a, b, ..] => Some([self.corner(*a), self.corner(*b)]),
            _ => None,
        }
    }
}

/// As much as anything grows there, or a little more.
fn stretch([x, y, z, _]: &[F3; 4]) -> f32 {
    let squares = [x, y, z].map(|column| dot(*column, *column));
    let largest = squares.iter().fold(0.0, |most: f32, one| most.max(*one));
    // Columns at right angles, as most are: by the longest of them.
    let is_square =
        [dot(*x, *y), dot(*y, *z), dot(*z, *x)].iter().all(|off| off.abs() < largest * 1e-4);
    if is_square { largest.sqrt() * 1.001 } else { squares.iter().sum::<f32>().sqrt() }
}

#[inline(always)]
fn put([x, y, z, origin]: &[F3; 4], at: F3) -> F3 {
    add(add(scale(*x, at[0]), scale(*y, at[1])), add(scale(*z, at[2]), *origin))
}

/// A triangle, or a line, of which something is cut off.
struct Cut {
    points: [F3; 12],
    count: usize,
}

impl Cut {
    fn new([a, b, c]: [F3; 3]) -> Self {
        let mut points = [[0.0; 3]; 12];
        points[..3].copy_from_slice(&[a, b, c]);
        Self { points, count: 3 }
    }

    fn points(&self) -> &[F3] {
        &self.points[..self.count]
    }

    /// The side of a plane where `inside` isn't below 0.
    fn keep(&mut self, inside: impl Fn(F3) -> f32) {
        let (before, count) = (self.points, self.count);
        self.count = 0;
        for at in 0..count {
            let (from, to) = (before[at], before[(at + 1) % count]);
            let (a, b) = (inside(from), inside(to));
            if a >= 0.0 {
                self.add(from);
            }
            // A line has one side, not two.
            if (a >= 0.0) != (b >= 0.0) && !(count == 2 && at == 1) {
                self.add(add(scale(from, b / (b - a)), scale(to, a / (a - b))));
            }
        }
    }

    fn add(&mut self, point: F3) {
        if self.count < self.points.len() {
            self.points[self.count] = point;
            self.count += 1;
        }
    }
}
