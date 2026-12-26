//! What the crate reads in files, one line of JSON each: `facts <file>…`, or
//! `facts @<list>`, a file with a path a line. For measuring, and for laying
//! its answers beside another program's.

use std::path::Path;
use std::time::Instant;

use overterm_model3d::{Cancel, Folder, Job, Limits, Model, read};

fn main() {
    let mut files = Vec::new();
    for argument in std::env::args().skip(1) {
        match argument.strip_prefix('@') {
            Some(list) => {
                let list = std::fs::read_to_string(list).expect("the list");
                files.extend(list.lines().map(str::to_owned));
            }
            None => files.push(argument),
        }
    }
    let limits = Limits::default();
    for file in files {
        let bytes = std::fs::read(&file).expect("the file");
        let siblings = Folder::of(Path::new(&file)).expect("its folder");
        let cancel = Cancel::new();
        let started = Instant::now();
        let model =
            read(&file, &bytes, &Job { limits: &limits, siblings: &siblings, cancel: &cancel });
        let ms = started.elapsed().as_millis() as u64;
        let mut line = match model {
            Ok(model) => facts(&model),
            Err(error) => serde_json::json!({ "ok": false, "error": error.sentence }),
        };
        line["file"] = file.into();
        line["bytes"] = bytes.len().into();
        line["ms"] = ms.into();
        println!("{line}");
    }
}

fn facts(model: &Model) -> serde_json::Value {
    let scale = model.unit.map_or(1.0, |unit| unit.meters() * 1000.0);
    let (mut area, mut volume) = (0.0, 0.0);
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for instance in &model.instances {
        let mesh = &model.meshes[instance.mesh];
        for corners in mesh.corners() {
            let [a, b, c] = [0, 1, 2].map(|at| {
                let point = instance.transform.apply(mesh.positions[corners[at] as usize]);
                point.map(|value| f64::from(value) * scale)
            });
            for point in [a, b, c] {
                for axis in 0..3 {
                    low[axis] = low[axis].min(point[axis]);
                    high[axis] = high[axis].max(point[axis]);
                }
            }
            let side = |p: [f64; 3]| [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
            let ([x, y, z], [u, v, w]) = (side(b), side(c));
            let normal = [y * w - z * v, z * u - x * w, x * v - y * u];
            area += normal.iter().map(|value| value * value).sum::<f64>().sqrt() / 2.0;
            volume += (0..3).map(|axis| normal[axis] * a[axis]).sum::<f64>() / 6.0;
        }
    }
    serde_json::json!({
        "ok": true,
        "meshes": model.instances.len(),
        "tris": model.triangles(),
        "area": area,
        "vol": volume,
        "lo": low,
        "hi": high,
        "names": model.parts.iter().map(|part| &part.name).collect::<Vec<_>>(),
        "unit": model.unit.map(|unit| format!("{unit:?}")),
        "up": format!("{:?}", model.up),
        "textures": model.textures.len(),
        "note": model.notes.join(" "),
    })
}
