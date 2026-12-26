//! Wavefront OBJ, with its MTL's colours and pictures. No units; Y is up, as
//! most programs write it.

use std::collections::HashMap;

use crate::error::{Error, Kind, Result};
use crate::format::Format;
use crate::limits::{Job, grouped};
use crate::model::{Color, Instance, Mesh, Model, Part, Transform, Up};
use crate::pictures::Shelf;
use crate::siblings::{Counted, Refusal, plain_name};
use crate::text::{Text, coordinate, integer, says};
use crate::tools;

const LIBRARIES: usize = 16;
const LIBRARY_BYTES: u64 = 8 << 20;
pub(crate) const PICTURE_BYTES: u64 = 64 << 20;

#[derive(Default)]
struct Material {
    color: Option<Color>,
    picture: Option<String>,
}

/// A corner's place, picture and normal; `NONE` where it has none.
type Corner = [u32; 3];
const NONE: u32 = u32::MAX;

/// One mesh in the making: an object's (`o`, else `g`) faces of one material.
struct Building {
    mesh: Mesh,
    part: usize,
    material: Option<String>,
    /// A corner already written.
    known: HashMap<Corner, u32>,
    has_normals: bool,
    has_uvs: bool,
}

fn index(word: &[u8], count: usize) -> Result<u32> {
    // 1 is the first; -1 the last so far.
    let value = integer(word).filter(|value| *value != 0).ok_or_else(|| {
        Error::damaged("This OBJ file is damaged: a face's corner isn't a number.")
    })?;
    let index = if value > 0 { value - 1 } else { count as i64 + value };
    if !(0..count as i64).contains(&index) {
        return Err(Error::damaged(
            "This OBJ file is damaged: a face names a point that isn't there.",
        ));
    }
    Ok(index as u32)
}

pub(crate) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    // A binary object file is a `.obj` too.
    if bytes[..bytes.len().min(1024)].contains(&0) {
        return Err(Error::unsupported("This isn't a Wavefront OBJ file: it isn't text."));
    }
    let limits = job.limits;
    let siblings = Counted::new(job);
    let mut model = Model::new(Format::Obj, None, Up::Y);
    model.parts.push(Part::named(""));
    let mut part_numbers = HashMap::from([(String::new(), 0)]);
    let mut places: Vec<[f32; 3]> = Vec::new();
    let mut colors: Vec<Color> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut materials: HashMap<String, Material> = HashMap::new();
    let mut libraries = 0;
    let mut building: Vec<Building> = Vec::new();
    let mut numbers: HashMap<(usize, Option<String>), usize> = HashMap::new();
    // The mesh faces go to now, by part and material.
    let mut current: Option<usize> = None;
    let mut part = 0;
    let mut material: Option<String> = None;
    let mut has_objects = false;
    let mut total = 0;
    let mut corners: Vec<Corner> = Vec::new();
    let mut written: Vec<u32> = Vec::new();
    let mut text = Text::new(bytes);
    let mut lines = 0;
    let grey = Color::srgb([0.8, 0.8, 0.8, 1.0]);
    while !text.is_at_end() {
        lines += 1;
        job.every(lines)?;
        let word = text.word().unwrap_or(b"#");
        if says(word, "v") {
            places.push(text.point().ok_or_else(|| {
                Error::damaged("This OBJ file is damaged: a point's place isn't a number.")
            })?);
            limits.check_vertices(places.len())?;
            // x y z r g b, as scanners write it (x y z w has one more, not three).
            let own = [text.number(), text.number(), text.number()];
            if let [Some(red), Some(green), Some(blue)] = own {
                colors.resize(places.len() - 1, grey);
                colors.push(Color::srgb([red, green, blue, 1.0]));
            }
        } else if says(word, "vn") {
            let mut value = || text.number().and_then(coordinate).unwrap_or(0.0);
            normals.push([value(), value(), value()]);
            limits.check_vertices(normals.len())?;
        } else if says(word, "vt") {
            // Its first row is the picture's bottom one.
            let mut value = || text.number().and_then(coordinate).unwrap_or(0.0);
            uvs.push([value(), 1.0 - value()]);
            limits.check_vertices(uvs.len())?;
        } else if says(word, "f") {
            corners.clear();
            while let Some(corner) = text.word() {
                match corner {
                    [b'#', ..] => break,
                    // The line goes on below.
                    b"\\" => {
                        text.skip_line();
                        continue;
                    }
                    _ => {}
                }
                let mut fields = corner.split(|byte| *byte == b'/');
                let place = index(fields.next().unwrap_or_default(), places.len())?;
                let mut other = |count: usize| match fields.next() {
                    Some(field) if !field.is_empty() => index(field, count),
                    _ => Ok(NONE),
                };
                corners.push([place, other(uvs.len())?, other(normals.len())?]);
            }
            if corners.len() >= 3 {
                total += corners.len() - 2;
                limits.check_triangles(total)?;
                let at = match current {
                    Some(at) => at,
                    None => {
                        let new = building.len();
                        let at = *numbers.entry((part, material.clone())).or_insert(new);
                        if at == new {
                            limits.check_instances(new + 1)?;
                            building.push(Building {
                                mesh: Mesh::default(),
                                part,
                                material: material.clone(),
                                known: HashMap::new(),
                                has_normals: true,
                                has_uvs: true,
                            });
                        }
                        current = Some(at);
                        at
                    }
                };
                let to = &mut building[at];
                written.clear();
                for corner in &corners {
                    let new = to.mesh.positions.len() as u32;
                    let at = *to.known.entry(*corner).or_insert(new);
                    if at == new {
                        let [v, t, n] = corner.map(|index| index as usize);
                        to.mesh.positions.push(places[v]);
                        to.mesh.uvs.push(uvs.get(t).copied().unwrap_or_default());
                        to.has_uvs &= corner[1] != NONE;
                        to.mesh.normals.push(normals.get(n).copied().unwrap_or_default());
                        to.has_normals &= corner[2] != NONE;
                        if !colors.is_empty() {
                            to.mesh.vertex_colors.push(colors.get(v).copied().unwrap_or(grey));
                        }
                    }
                    written.push(at);
                }
                let polygon: Vec<[f32; 3]> =
                    corners.iter().map(|corner| places[corner[0] as usize]).collect();
                tools::triangulate(&polygon, |triangle| {
                    to.mesh.indices.extend(triangle.map(|at| written[at]));
                });
            }
        } else if says(word, "o") || says(word, "g") {
            // Groups name parts only in a file with no objects.
            let object = says(word, "o");
            has_objects |= object;
            if object || !has_objects {
                let name = text.rest();
                let new = model.parts.len();
                part = *part_numbers.entry(name.clone()).or_insert(new);
                if part == new {
                    if new > limits.parts {
                        return Err(Error::too_large(format!(
                            "Too many parts to show here: more than {}.",
                            grouped(limits.parts)
                        )));
                    }
                    model.parts.push(Part::named(name));
                }
                current = None;
            }
        } else if says(word, "usemtl") {
            material = Some(text.rest());
            current = None;
        } else if says(word, "mtllib") {
            let name = text.rest();
            libraries += 1;
            if libraries <= LIBRARIES {
                let read = plain_name(&name)
                    .ok_or(Refusal::Outside)
                    .and_then(|name| siblings.read(&name, LIBRARY_BYTES));
                match read {
                    Ok(bytes) => read_materials(&bytes, &mut materials),
                    Err(Refusal::Outside) => {
                        model.note("Its materials are outside its folder, so they weren't read.");
                    }
                    Err(_) => {
                        let name: String = name.chars().take(80).collect();
                        model.note(format!("Its materials ({name}) weren't found beside it."));
                    }
                }
            }
        }
        text.skip_line();
    }
    if total == 0 {
        return Err(if places.is_empty() {
            Error::unsupported("This isn't a Wavefront OBJ file: it has no points.")
        } else {
            Error::new(Kind::Nothing, "Nothing to show: this OBJ file has points but no faces.")
        });
    }
    let mut shelf = Shelf::new(limits);
    let mut parts_drawn = std::collections::HashSet::new();
    for mut item in building {
        if !item.has_normals {
            item.mesh.normals = Vec::new();
        }
        if !item.has_uvs {
            item.mesh.uvs = Vec::new();
        }
        // Points with colours after some without: those are grey.
        if !item.mesh.vertex_colors.is_empty() {
            item.mesh.vertex_colors.clear();
            let mut own = vec![grey; item.mesh.positions.len()];
            for (corner, at) in &item.known {
                own[*at as usize] = colors.get(corner[0] as usize).copied().unwrap_or(grey);
            }
            item.mesh.vertex_colors = own;
        }
        if let Some(material) = item.material.and_then(|name| materials.get(&name)) {
            item.mesh.color = material.color;
            if let Some(name) = material.picture.as_ref().filter(|_| item.has_uvs) {
                item.mesh.texture =
                    shelf.add(name, || siblings.read(&plain_name(name)?, PICTURE_BYTES).ok());
                if item.mesh.texture.is_some() {
                    item.mesh.color = None;
                } else {
                    model.note("A picture it is covered with couldn't be read.");
                }
            }
        }
        parts_drawn.insert(item.part);
        model.instances.push(Instance {
            mesh: model.meshes.len(),
            part: item.part,
            transform: Transform::IDENTITY,
            color: None,
        });
        model.meshes.push(item.mesh);
    }
    model.textures = shelf.textures;
    model.finished(job, parts_drawn.len() == 1)
}

fn read_materials(bytes: &[u8], materials: &mut HashMap<String, Material>) {
    let mut text = Text::new(bytes);
    let mut name: Option<String> = None;
    while !text.is_at_end() {
        let word = text.word().unwrap_or(b"#");
        if says(word, "newmtl") {
            if materials.len() >= 10_000 {
                return;
            }
            let new = text.rest();
            materials.insert(new.clone(), Material::default());
            name = Some(new);
        } else if let Some(material) = name.as_ref().and_then(|name| materials.get_mut(name)) {
            if says(word, "kd") {
                if let [Some(red), Some(green), Some(blue)] =
                    [text.number(), text.number(), text.number()]
                {
                    material.color = Some(Color::srgb([red, green, blue, 1.0]));
                }
            } else if says(word, "map_kd") {
                // Its options come first; the file's name is the last word.
                let line = text.rest();
                material.picture = if line.starts_with('-') {
                    line.split_whitespace().last().map(str::to_string)
                } else {
                    Some(line)
                };
            }
        }
        text.skip_line();
    }
}
