//! How long the frames of a model being turned take: `turn <reader>
//! <file> [<width> <height>] [<picture>]`, the reader being
//! `overterm-model`. Prints a line for each way of drawing.

use std::path::Path;
use std::time::Instant;

use overterm_model3d::Cancel;
use overterm_model3d::process::Reader;
use overterm_platform::process::{Processes, warden::Guard};
use overterm_preview::model::{Camera, Renderer, Scene, Style};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [reader, file, rest @ ..] = &*arguments else { panic!("turn <reader> <file>") };
    let number = |at: usize, or: usize| rest.get(at).map_or(or, |text| text.parse().unwrap());
    let size = (number(0, 1600), number(1, 1200));
    let processes = Processes::new(Guard::Nobody).expect("processes");
    let started = Instant::now();
    let model = Reader::new(processes, reader).file(Path::new(file), &Cancel::new());
    let model = model.unwrap_or_else(|error| panic!("{}", error.sentence));
    let read = started.elapsed();
    let started = Instant::now();
    let scene = Scene::new(model);
    println!(
        "{} triangles: read {read:.1?}, made ready {:.1?}",
        scene.triangles(),
        started.elapsed()
    );

    let mut camera = Camera::default();
    camera.fit(&scene.bounds, size.0 as f64 / size.1 as f64);
    let plain = Style {
        ground: [30, 30, 34],
        is_dark: true,
        edges: false,
        wireframe: false,
        grid: None,
        scale: 2.0,
        hidden: vec![false; scene.parts.len()],
    };
    let step = overterm_preview::model::grid_step(100.0);
    let mut renderer = Renderer::default();
    for (name, style) in [
        ("plain", plain.clone()),
        ("lines and grid", Style { edges: true, grid: Some(step), ..plain.clone() }),
        ("wireframe", Style { wireframe: true, ..plain.clone() }),
    ] {
        let mut times: Vec<f64> = Vec::new();
        for _ in 0..60 {
            camera.orbit(12.0, 2.0, size.1 as f64);
            let started = Instant::now();
            std::hint::black_box(renderer.frame(&scene, &camera, &style, size));
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        // The first of them makes the buffers.
        let mut times = times.split_off(5);
        times.sort_by(f64::total_cmp);
        println!(
            "{name}: {:.1} ms, 95 of 100 within {:.1} ms, longest {:.1} ms",
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times[times.len() - 1]
        );
    }
    camera.look(overterm_preview::model::View::Isometric);
    camera.fit(&scene.bounds, size.0 as f64 / size.1 as f64);
    let style = Style { edges: true, grid: Some(step), ..plain };
    let started = Instant::now();
    for frame in 0..overterm_preview::model::draw::FRAMES {
        renderer.refine(&scene, &camera, &style, size, frame == 0);
    }
    let picture = renderer.picture(size);
    println!("at rest: {:.1?} for all frames", started.elapsed());
    if let Some(path) = rest.get(2) {
        let mut rgba = picture.bgra;
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
        image::save_buffer(path, &rgba, size.0 as u32, size.1 as u32, image::ColorType::Rgba8)
            .expect("the picture");
    }
}
