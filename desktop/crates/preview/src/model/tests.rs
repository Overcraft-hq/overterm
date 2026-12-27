//! Models as they are drawn, looked at and spoken of. The files are read in
//! this process: they are the tests' own.

use std::fmt::Write as _;
use std::sync::Arc;

use overterm_model3d::{Bounds, Cancel, Color, Job, Limits, Model, NoSiblings, Unit, Up, read};

use super::*;
use crate::bitmap::Bitmap;

pub(crate) type Box3 = ([f32; 3], [f32; 3], &'static str);

pub(crate) fn boxes(all: &[Box3]) -> Model {
    let mut text = String::new();
    for (number, (min, max, name)) in all.iter().enumerate() {
        let _ = writeln!(text, "o {name}");
        for corner in 0..8 {
            let at =
                [0, 1, 2].map(|axis| if corner >> axis & 1 == 0 { min[axis] } else { max[axis] });
            let _ = writeln!(text, "v {} {} {}", at[0], at[1], at[2]);
        }
        // Seen from outside, each goes round against the clock.
        for face in
            [[1, 3, 4, 2], [5, 6, 8, 7], [1, 2, 6, 5], [3, 7, 8, 4], [1, 5, 7, 3], [2, 4, 8, 6]]
        {
            let [a, b, c, d] = face.map(|corner| corner + number * 8);
            let _ = writeln!(text, "f {a} {b} {c} {d}");
        }
    }
    let job = Job { limits: &Limits::default(), siblings: &NoSiblings, cancel: &Cancel::new() };
    let mut model = read("boxes.obj", text.as_bytes(), &job).unwrap();
    // OBJ is of another opinion about what is up.
    model.up = Up::Z;
    model
}

/// Three on one another.
pub(crate) fn tower() -> Model {
    boxes(&[
        ([0.0, 0.0, 0.0], [60.0, 40.0, 10.0], "Foot"),
        ([10.0, 10.0, 10.0], [50.0, 30.0, 20.0], "Middle"),
        ([20.0, 15.0, 20.0], [40.0, 25.0, 28.0], "Top"),
    ])
}

fn rgb([red, green, blue]: [u8; 3]) -> Color {
    Color(u32::from_le_bytes([red, green, blue, 255]))
}

pub(crate) fn painted(mut model: Model, color: [u8; 3]) -> Model {
    for mesh in &mut model.meshes {
        mesh.color = Some(rgb(color));
    }
    model
}

fn scene(model: Model) -> Arc<Scene> {
    Arc::new(Scene::new(model))
}

const GROUND: [u8; 3] = [30, 30, 34];

fn plain(scene: &Scene) -> Style {
    Style {
        ground: GROUND,
        is_dark: true,
        edges: false,
        wireframe: false,
        grid: None,
        scale: 1.0,
        hidden: vec![false; scene.parts.len()],
    }
}

fn at(picture: &Bitmap, x: usize, y: usize) -> [u8; 3] {
    let pixel = &picture.bgra[(y * picture.width + x) * 4..][..4];
    [pixel[2], pixel[1], pixel[0]]
}

fn is_ground(color: [u8; 3]) -> bool {
    color.iter().zip(GROUND).all(|(a, b)| a.abs_diff(b) <= 1)
}

fn covered(picture: &Bitmap) -> usize {
    let pixels = picture.bgra.as_chunks::<4>().0;
    pixels.iter().filter(|pixel| !is_ground([pixel[2], pixel[1], pixel[0]])).count()
}

const SIZE: (usize, usize) = (300, 200);

/// While it moves, and at rest.
fn drawn(scene: &Scene, camera: &Camera, style: &Style) -> [Bitmap; 2] {
    let mut renderer = Renderer::default();
    let frame = renderer.frame(scene, camera, style, SIZE);
    for step in 0..draw::FRAMES {
        renderer.refine(scene, camera, style, SIZE, step == 0);
    }
    [frame, renderer.picture(SIZE)]
}

fn fitted(scene: &Scene) -> Camera {
    let mut camera = Camera::default();
    camera.fit(&scene.bounds, SIZE.0 as f64 / SIZE.1 as f64);
    camera
}

#[test]
fn a_fitted_model_shows_whole_from_everywhere() {
    let bounds = Bounds { min: [-3.0, 10.0, 0.0], max: [57.0, 12.0, 28.0] };
    for is_orthographic in [false, true] {
        for turn in 0..12 {
            for rise in [-1.5, -0.6, 0.0, 0.6, 1.5] {
                for aspect in [0.5, 1.0, 2.5] {
                    let mut camera = Camera {
                        turn: f64::from(turn) * 0.5,
                        rise,
                        is_orthographic,
                        ..Camera::default()
                    };
                    camera.fit(&bounds, aspect);
                    let axes = camera.axes();
                    let eye = camera.eye();
                    let mut widest = 0f64;
                    for corner in scene::box_corners(&bounds) {
                        let to = [0, 1, 2].map(|axis| corner[axis] - eye[axis]);
                        let along = |axis: [f64; 3]| (0..3).map(|i| axis[i] * to[i]).sum::<f64>();
                        let by = if is_orthographic {
                            camera.half
                        } else {
                            -along(axes.back) * Camera::slope()
                        };
                        widest = widest
                            .max((along(axes.right) / by / aspect).abs())
                            .max((along(axes.up) / by).abs());
                    }
                    assert!((0.5..1.0).contains(&widest), "{widest} at {turn} {rise} {aspect}");
                }
            }
        }
    }
}

#[test]
fn the_standard_views_look_where_they_say() {
    let near = |a: [f64; 3], b: [f64; 3]| {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9), "{a:?} is not {b:?}");
    };
    let mut camera = Camera::default();
    camera.look(View::Front);
    near(camera.axes().back, [0.0, -1.0, 0.0]);
    near(camera.axes().right, [1.0, 0.0, 0.0]);
    camera.look(View::Top);
    near(camera.axes().back, [0.0, 0.0, 1.0]);
    near(camera.axes().up, [0.0, 1.0, 0.0]);
    camera.look(View::Right);
    near(camera.axes().back, [1.0, 0.0, 0.0]);
    for view in View::ALL {
        camera.look(view);
        assert_eq!(camera.view(), Some(view));
    }
    camera.orbit(30.0, 10.0, 400.0);
    assert_eq!((camera.view(), &*camera.words()), (None, "seen at an angle"));
}

#[test]
fn it_turns_round_and_stops_at_the_poles() {
    let mut camera = Camera::default();
    camera.look(View::Front);
    camera.orbit(0.0, 1e6, 400.0);
    assert_eq!(camera.rise, std::f64::consts::FRAC_PI_2);
    camera.orbit(0.0, -2e6, 400.0);
    assert_eq!(camera.rise, -std::f64::consts::FRAC_PI_2);
    let before = camera.turn;
    camera.orbit(800.0, 0.0, 400.0);
    assert!((camera.turn - before).abs() < 1e-9, "once round");
    camera.orbit(f64::NAN, 0.0, 400.0);
    assert!(camera.turn.is_finite());
}

#[test]
fn zooming_keeps_what_is_under_the_pointer_and_has_ends() {
    let mut camera = Camera { half: 50.0, is_orthographic: true, ..Camera::default() };
    let place = [0.7, -0.4];
    let before = camera.ray(place).0;
    camera.zoom(3.0, place, 50.0);
    let after = camera.ray(place).0;
    // Along the line of sight the eye may come nearer.
    let back = camera.axes().back;
    let off = [0, 1, 2].map(|axis| after[axis] - before[axis]);
    let away = (0..3).map(|axis| off[axis] * back[axis]).sum::<f64>();
    let aside = (0..3).map(|axis| (off[axis] - away * back[axis]).powi(2)).sum::<f64>();
    assert!(aside < 1e-12, "{aside}");
    for _ in 0..100 {
        camera.zoom(0.5, [0.0; 2], 50.0);
    }
    assert!(camera.half <= 1000.1);
    for _ in 0..200 {
        camera.zoom(2.0, [0.0; 2], 50.0);
    }
    assert!(camera.half > 0.0);
}

#[test]
fn the_grounds_lines_are_round_numbers() {
    for (size, step) in [(100.0, 10.0), (0.23, 0.02), (60.0, 5.0), (f64::NAN, 1.0), (0.0, 1.0)] {
        assert!((grid_step(size) - step).abs() < 1e-12, "{size}: {}", grid_step(size));
    }
}

#[test]
fn a_length_has_no_more_digits_than_mean_something() {
    for (value, text) in [
        (12345.6, "12,346"),
        (1234.5, "1234"),
        (12.5, "12.5"),
        (0.0125, "0.0125"),
        (40.0, "40"),
        (0.0, "0"),
        (f64::NAN, "–"),
    ] {
        assert_eq!(facts::measure(value), text);
    }
}

#[test]
fn the_line_says_what_is_shown() {
    let mut model = tower();
    model.unit = Some(Unit::Millimeter);
    let mut viewing = Viewing::new(scene(model), 2048);
    assert_eq!(viewing.line(), "60 × 40 × 28 mm — 36 triangles — 3 bodies — grid 5 mm — 2 KB");
    viewing.toggle_part(0);
    viewing.grid = false;
    assert_eq!(viewing.line(), "40 × 20 × 18 mm — 24 triangles — 2 of 3 bodies shown — 2 KB");
    let spoken = viewing.spoken("tower.obj");
    assert!(spoken.starts_with("3D model tower.obj, 40 by 20 by 18 millimeters"), "{spoken}");
    assert!(spoken.ends_with("seen from a corner"), "{spoken}");

    // As an STL of two bodies says it: neither a unit nor parts.
    let mut model =
        boxes(&[([0.0; 3], [20.0, 20.0, 30.0], "a"), ([40.0, 0.0, 0.0], [60.0, 20.0, 30.0], "a")]);
    (model.unit, model.shells) = (None, Some(2));
    let line = Viewing::new(scene(model), 1).line();
    assert!(line.contains("no unit: taken as mm) — 24 triangles — 2 separate bodies"), "{line}");
}

#[test]
fn a_box_is_drawn_in_its_colour_with_the_ground_around_it() {
    let scene = scene(painted(boxes(&[([0.0; 3], [10.0; 3], "Box")]), [255, 0, 0]));
    for picture in drawn(&scene, &fitted(&scene), &plain(&scene)) {
        for (x, y) in [(0, 0), (299, 0), (0, 199), (299, 199)] {
            assert!(is_ground(at(&picture, x, y)), "{:?}", at(&picture, x, y));
        }
        let [red, green, blue] = at(&picture, 150, 100);
        assert!(red > 90 && green < red / 2 && blue < red / 2, "{red} {green} {blue}");
        // Three faces, each in a light of its own: left, right and above.
        let shades = [(125, 120), (175, 120), (150, 60)].map(|(x, y)| at(&picture, x, y)[0]);
        let [a, b, c] = shades;
        assert!(a.abs_diff(b) > 5 && b.abs_diff(c) > 5 && a.abs_diff(c) > 5, "{shades:?}");
    }
}

#[test]
fn at_rest_its_sides_are_smooth() {
    let scene = scene(painted(boxes(&[([0.0; 3], [10.0; 3], "Box")]), [255, 255, 255]));
    let [frame, rest] = drawn(&scene, &fitted(&scene), &plain(&scene));
    // The pixels a side goes through are something between.
    let between = |picture: &Bitmap| {
        let pixels = picture.bgra.as_chunks::<4>().0;
        pixels.iter().filter(|pixel| (45..90).contains(&pixel[2])).count()
    };
    assert_eq!(between(&frame), 0);
    assert!(between(&rest) > 60, "{}", between(&rest));
}

#[test]
fn a_wireframe_is_seen_through_and_lines_change_the_picture() {
    let scene = scene(tower());
    let camera = fitted(&scene);
    let style = plain(&scene);
    let [solid, edges, grid, wires] = [
        style.clone(),
        Style { edges: true, ..style.clone() },
        Style { grid: Some(5.0), ..style.clone() },
        Style { wireframe: true, ..style.clone() },
    ]
    .map(|style| drawn(&scene, &camera, &style));
    for (((solid, edges), grid), wires) in solid.iter().zip(&edges).zip(&grid).zip(&wires) {
        assert_ne!(solid, edges);
        let [solid, grid, wires] = [solid, grid, wires].map(covered);
        assert!(grid > solid + 500, "{grid} {solid}");
        assert!(wires > 300 && wires * 2 < solid, "{wires} {solid}");
    }
}

#[test]
fn a_hidden_part_is_not_drawn_nor_met() {
    let mut viewing = Viewing::new(scene(tower()), 0);
    viewing.set_aspect(1.5);
    viewing.look(View::Top);
    assert_eq!(viewing.part_at([0.0; 2]), Some(2));
    viewing.toggle_part(2);
    assert_eq!(viewing.part_at([0.0; 2]), Some(1));
    assert_eq!(viewing.part_at([5.0, 5.0]), None);
    for part in [0, 1] {
        viewing.toggle_part(part);
    }
    assert_eq!(viewing.part_at([0.0; 2]), None);
    let style = Style { grid: None, ..viewing.style(GROUND, true, 1.0) };
    for picture in drawn(&viewing.scene, &viewing.camera, &style) {
        assert_eq!(covered(&picture), 0);
    }
}

/// What a click meets is what is drawn there: both go their own way.
#[test]
fn what_is_met_is_what_is_seen() {
    let mut model = tower();
    let colors = [[255, 0, 0], [0, 255, 0], [0, 0, 255]];
    let parts: Vec<usize> = model.instances.iter().map(|instance| instance.part).collect();
    for (instance, part) in model.instances.iter_mut().zip(parts) {
        instance.color = Some(rgb(colors[part]));
    }
    let mut viewing = Viewing::new(scene(model), 0);
    viewing.set_aspect(1.5);
    for (is_orthographic, turn) in [(false, 40.0), (true, -70.0)] {
        viewing.camera.is_orthographic = is_orthographic;
        viewing.orbit(turn, 10.0, 200.0);
        viewing.fit();
        let [picture, _] = drawn(&viewing.scene, &viewing.camera, &plain(&viewing.scene));
        let (mut same, mut all) = (0, 0);
        for y in (2..200).step_by(5) {
            for x in (2..300).step_by(5) {
                let place = [(x as f64 + 0.5 - 150.0) / 100.0, (100.0 - y as f64 - 0.5) / 100.0];
                let color = at(&picture, x, y);
                let seen =
                    (!is_ground(color)).then(|| (0..3).max_by_key(|part| color[*part]).unwrap());
                all += 1;
                same += usize::from(viewing.part_at(place) == seen);
            }
        }
        assert!(same * 1000 >= all * 995, "{same} of {all}");
    }
}

#[test]
fn close_up_what_reaches_past_the_eye_is_cut_and_nothing_breaks() {
    let scene = scene(tower());
    for is_orthographic in [false, true] {
        let mut camera = Camera { is_orthographic, ..fitted(&scene) };
        for _ in 0..60 {
            camera.zoom(1.3, [0.05, 0.02], scene.radius());
            for wireframe in [false, true] {
                let style = Style { wireframe, edges: true, grid: Some(5.0), ..plain(&scene) };
                Renderer::default().frame(&scene, &camera, &style, (40, 30));
            }
        }
        let picture = Renderer::default().frame(&scene, &camera, &plain(&scene), (40, 30));
        assert!(covered(&picture) > 0);
    }
}

#[test]
fn a_flat_or_empty_scene_is_no_danger() {
    let flat = scene(boxes(&[([0.0; 3], [10.0, 10.0, 0.0], "Sheet")]));
    let point = scene(boxes(&[([1.0; 3], [1.0; 3], "Point")]));
    for scene in [flat, point] {
        let mut viewing = Viewing::new(Arc::clone(&scene), 0);
        for view in View::ALL {
            viewing.look(view);
            let style = viewing.style(GROUND, true, 1.0);
            drawn(&scene, &viewing.camera, &style);
            viewing.part_at([0.0; 2]);
        }
    }
}

#[test]
fn written_again_it_is_seen_from_where_somebody_looked() {
    let mut viewing = Viewing::new(scene(tower()), 10);
    let untouched = viewing.camera;
    let grown = || boxes(&[([0.0; 3], [90.0; 3], "Foot"), ([0.0; 3], [5.0; 3], "Other")]);
    viewing.replace(scene(grown()), 11);
    assert_ne!(viewing.camera, untouched, "fitted again: nobody chose");

    let mut viewing = Viewing::new(scene(tower()), 10);
    viewing.orbit(50.0, 0.0, 300.0);
    viewing.toggle_part(0);
    viewing.toggle_part(1);
    let chosen = viewing.camera;
    viewing.replace(scene(grown()), 11);
    assert_eq!(viewing.camera, chosen);
    assert_eq!(viewing.hidden, [true, false], "the same part by name, not by number");
}

#[test]
fn one_part_alone_and_all_of_them_again() {
    let mut viewing = Viewing::new(scene(tower()), 0);
    viewing.show_only(1);
    assert_eq!(viewing.hidden, [true, false, true]);
    viewing.show_only(1);
    assert!(!viewing.has_hidden());
    viewing.toggle_part(9);
    viewing.wireframe = true;
    viewing.toggle_edges();
    assert!(viewing.is_edged() && !viewing.wireframe);
}

/// A unit that was mistaken, or a place on the globe in millimetres.
#[test]
fn the_size_and_the_place_of_a_model_do_not_matter() {
    let shares: Vec<usize> = [(1e-9, 0.0), (1.0, 0.0), (1.0, 5000.0), (1e9, 0.0), (1e14, 0.0)]
        .map(|(size, off): (f32, f32)| {
            let scene = scene(boxes(&[([off; 3], [off + size; 3], "Box")]));
            let mut viewing = Viewing::new(Arc::clone(&scene), 0);
            viewing.set_aspect(1.5);
            viewing.fit();
            assert_eq!(viewing.part_at([0.0; 2]), Some(0), "{size} {off}");
            let style = Style { grid: None, ..viewing.style(GROUND, true, 1.0) };
            covered(&drawn(&scene, &viewing.camera, &style)[1])
        })
        .into();
    let [least, most] = [shares.iter().min().unwrap(), shares.iter().max().unwrap()];
    assert!(*least > 5000 && most - least < most / 50, "{shares:?}");
}

/// A model of many triangles is turned as a rough one, which must not look
/// like another.
#[test]
fn the_rough_one_covers_what_the_fine_one_does() {
    let side = 300u32;
    let mut model = boxes(&[([0.0; 3], [1.0; 3], "Ball")]);
    let mesh = &mut model.meshes[0];
    *mesh = overterm_model3d::Mesh::default();
    for ring in 0..=side {
        for step in 0..=side {
            let (a, b) = (
                f64::from(ring) / f64::from(side) * std::f64::consts::PI,
                f64::from(step) / f64::from(side) * std::f64::consts::TAU,
            );
            let at = [a.sin() * b.cos(), a.sin() * b.sin(), a.cos()].map(|value| value as f32);
            mesh.positions.push(at);
            mesh.normals.push(at);
        }
    }
    for ring in 0..side {
        for step in 0..side {
            let a = ring * (side + 1) + step;
            let below = a + side + 1;
            mesh.indices.extend([a, below, a + 1, a + 1, below, below + 1]);
        }
    }
    model.parts[0].bounds = Some(Bounds { min: [-1.0; 3], max: [1.0; 3] });
    // As if there were so many of them that it matters.
    model.parts[0].triangles = 2_000_000;
    let (mesh, cell) = rough::rough(&model.meshes[0], 60.0).unwrap();
    let fine = Scene::new(model.clone());
    let mut rough = Scene::new(model);
    rough.meshes[0].rough = Some(Box::new(scene::Rough { mesh: scene::Mesh::new(mesh), cell }));
    let camera = fitted(&fine);
    let frames = [&rough, &fine].map(|scene| drawn(scene, &camera, &plain(scene)));
    let [[rough, rough_rest], [fine, fine_rest]] = frames;
    assert_ne!(rough, fine);
    assert_eq!(rough_rest, fine_rest, "at rest nothing is rough");
    let share = covered(&rough) as f64 / covered(&fine) as f64;
    assert!((share - 1.0).abs() < 0.03, "{share}");
    // Its light is the same too, but for what a cell is off.
    let off: usize =
        rough.bgra.iter().zip(&fine.bgra).map(|(a, b)| usize::from(a.abs_diff(*b))).sum();
    assert!(off < rough.bgra.len() * 4, "{off}");
}
