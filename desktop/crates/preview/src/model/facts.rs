//! What is said of a model: its size, what it is made of, what is hidden.

use overterm_model3d::{Bounds, Unit, grouped, size};

use super::camera::{Camera, grid_step};
use super::scene::Scene;

/// A length as a person reads it: no more digits than mean something.
pub fn measure(value: f64) -> String {
    let much = value.abs();
    if !value.is_finite() {
        return "–".to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    if !(1e-4..1e7).contains(&much) {
        return shortest(value);
    }
    let places = match much {
        _ if much >= 1000.0 => 0,
        _ if much >= 1.0 => 2,
        _ => 4,
    };
    let text = trimmed(format!("{value:.places$}"));
    match text.parse::<usize>() {
        Ok(whole) if much >= 10_000.0 => grouped(whole),
        _ => text,
    }
}

/// Three digits and a power of ten.
fn shortest(value: f64) -> String {
    let text = format!("{value:.2e}");
    match text.split_once('e') {
        Some((digits, power)) => format!("{}e{power}", trimmed(digits.to_owned())),
        None => text,
    }
}

fn trimmed(text: String) -> String {
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => text,
    }
}

/// Around what isn't hidden.
pub fn shown(scene: &Scene, hidden: &[bool]) -> Option<Bounds> {
    let parts = scene.parts.iter().zip(hidden).filter(|(_, hidden)| !**hidden);
    parts.filter_map(|(part, _)| part.bounds).reduce(|a, b| a.union(&b))
}

/// The ground's lines for all of it: hiding a part doesn't move the ground.
pub fn grid(scene: &Scene) -> f64 {
    let [x, y, z] = scene.bounds.size().map(f64::from);
    grid_step(x.max(y).max(z * 0.5))
}

fn sizes(scene: &Scene, hidden: &[bool]) -> [String; 3] {
    let size = shown(scene, hidden).map_or([0.0; 3], |bounds| bounds.size());
    size.map(|value| measure(f64::from(value)))
}

fn triangles(scene: &Scene, hidden: &[bool]) -> String {
    let shown = scene.parts.iter().zip(hidden).filter(|(_, hidden)| !**hidden);
    match shown.map(|(part, _)| part.triangles).sum() {
        1 => "1 triangle".to_owned(),
        count => format!("{} triangles", grouped(count)),
    }
}

fn bodies(scene: &Scene, hidden: &[bool]) -> String {
    match scene.shells {
        Some(1) => return "1 body".to_owned(),
        Some(count) => return format!("{} separate bodies", grouped(count)),
        None => {}
    }
    let all = scene.parts.len();
    let gone = hidden.iter().filter(|hidden| **hidden).count();
    let bodies = if all == 1 { "body" } else { "bodies" };
    match gone {
        0 => format!("{} {bodies}", grouped(all)),
        gone => format!("{} of {} {bodies} shown", grouped(all - gone), grouped(all)),
    }
}

/// The line under the picture.
pub fn line(scene: &Scene, hidden: &[bool], has_grid: bool, bytes: u64) -> String {
    let unit = scene.unit.unwrap_or(Unit::Millimeter).symbol();
    let [x, y, z] = sizes(scene, hidden);
    let mut facts = vec![format!("{x} × {y} × {z} {unit}")];
    if scene.unit.is_none() {
        facts[0] += &format!(" ({} says no unit: taken as mm)", scene.format.name());
    }
    facts.push(triangles(scene, hidden));
    facts.push(bodies(scene, hidden));
    if has_grid {
        facts.push(format!("grid {} {unit}", measure(grid(scene))));
    }
    facts.push(size(bytes));
    facts.join(" — ")
}

/// The picture for a screen reader.
pub fn spoken(name: &str, scene: &Scene, hidden: &[bool], camera: &Camera) -> String {
    let [x, y, z] = sizes(scene, hidden);
    let unit = plural(scene.unit.unwrap_or(Unit::Millimeter));
    let mut words = vec![format!("3D model {name}"), format!("{x} by {y} by {z} {unit}")];
    if scene.unit.is_none() {
        words.push("the file says no unit".to_owned());
    }
    words.extend([triangles(scene, hidden), bodies(scene, hidden), camera.words()]);
    words.join(", ")
}

fn plural(unit: Unit) -> &'static str {
    match unit {
        Unit::Micron => "microns",
        Unit::Millimeter => "millimeters",
        Unit::Centimeter => "centimeters",
        Unit::Meter => "meters",
        Unit::Kilometer => "kilometers",
        Unit::Inch => "inches",
        Unit::Foot => "feet",
    }
}
