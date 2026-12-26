//! STEP, IGES and OpenCASCADE's BREP: exact surfaces, made triangles here.
//!
//! Each reader makes [`mesh::Body`]s, faces of [`geom::Surface`]s inside
//! loops of [`geom::Curve`]s, and says where they stand; `mesh` makes the
//! triangles.

mod brep;
mod geom;
mod iges;
mod mesh;
mod nurbs;
mod part21;
mod step;

use crate::error::{Error, Kind, Result};
use crate::format::Format;
use crate::limits::Job;
use crate::model::{Color, Instance, Mesh, Model, Part, Transform};

pub(crate) fn looks_like_step(bytes: &[u8]) -> bool {
    holds(&bytes[..bytes.len().min(4096)], b"ISO-10303-21")
}

pub(crate) fn looks_like_brep(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(4096)];
    holds(head, b"DBRep_DrawableShape") || holds(head, b"CASCADE Topology")
}

fn holds(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|part| part == what)
}

pub(crate) fn read(format: Format, bytes: &[u8], job: &Job) -> Result<Model> {
    match format {
        Format::Iges => iges::read(bytes, job),
        Format::Brep => brep::read(bytes, job),
        _ => step::read(bytes, job),
    }
}

/// The model in the making: bodies as meshes, each made once however often
/// it stands somewhere.
struct Drawing<'a> {
    model: Model,
    job: &'a Job<'a>,
    triangles: usize,
    /// Faces that couldn't be made triangles.
    missing: usize,
    /// Each part's body's own name, beside its product's.
    own_names: Vec<String>,
}

impl<'a> Drawing<'a> {
    fn new(model: Model, job: &'a Job<'a>) -> Self {
        Self { model, job, triangles: 0, missing: 0, own_names: Vec::new() }
    }

    fn is_empty(&self) -> bool {
        self.model.instances.is_empty()
    }

    /// A body's mesh by number; none for one with nothing to draw.
    fn body(&mut self, body: &mesh::Body) -> Result<Option<usize>> {
        self.body_with(body, Vec::new())
    }

    /// `body`, with faces the file has as triangles.
    fn body_with(&mut self, body: &mesh::Body, ready: Vec<Mesh>) -> Result<Option<usize>> {
        let (mut mesh, missing) = mesh::mesh(body, self.job, self.triangles)?;
        self.missing += missing;
        for own in ready {
            let start = mesh.positions.len() as u32;
            let normals = crate::tools::face_normals(&own);
            for (corner, index) in own.indices.iter().enumerate() {
                let Some(point) = own.positions.get(*index as usize) else {
                    return Err(Error::damaged(
                        "This BREP file is damaged: a triangle names a point that isn't there.",
                    ));
                };
                mesh.positions.push(*point);
                mesh.normals.push(normals.get(corner / 3).copied().unwrap_or_default());
                mesh.indices.push(start + corner as u32);
            }
        }
        if mesh.indices.is_empty() {
            return Ok(None);
        }
        self.triangles += mesh.triangles();
        self.model.meshes.push(mesh);
        Ok(Some(self.model.meshes.len() - 1))
    }

    fn place(
        &mut self,
        mesh: usize,
        name: &str,
        own_name: &str,
        place: &geom::Place,
        color: Option<Color>,
    ) {
        let [x, y, z] = place.columns;
        let columns = [(x, 0.0), (y, 0.0), (z, 0.0), (place.o, 1.0)];
        let mut transform = [0.0; 16];
        for (column, (values, last)) in transform.as_chunks_mut::<4>().0.iter_mut().zip(columns) {
            for (out, value) in column.iter_mut().zip(values.iter().chain([&last])) {
                *out = *value as f32;
            }
        }
        let part = self.model.parts.len();
        self.model.parts.push(Part::named(name));
        self.own_names.push(own_name.to_owned());
        let transform = Transform(transform);
        self.model.instances.push(Instance { mesh, part, transform, color });
    }

    fn finish(mut self) -> Result<Model> {
        let format = self.model.format.name();
        if self.is_empty() {
            let sentence = if self.missing > 0 {
                format!("This {format} file can't be read: none of its surfaces could be drawn.")
            } else {
                format!("Nothing to show: no shapes could be read from this {format} file.")
            };
            return Err(Error::new(Kind::Nothing, sentence));
        }
        // Several bodies of one product: their own names tell them apart,
        // else a number does.
        let mut counts = std::collections::HashMap::<String, usize>::new();
        for part in &self.model.parts {
            *counts.entry(part.name.clone()).or_default() += 1;
        }
        for (part, own) in self.model.parts.iter_mut().zip(&self.own_names) {
            if counts.get(&part.name).is_some_and(|count| *count > 1) && !own.is_empty() {
                part.name.clone_from(own);
            }
            if part.name.is_empty() {
                part.name = "Body".to_owned();
            }
        }
        match self.missing {
            0 => {}
            1 => self.model.note("1 surface couldn't be read and isn't shown."),
            many => {
                let many = crate::limits::grouped(many);
                self.model.note(format!("{many} surfaces couldn't be read and aren't shown."));
            }
        }
        self.model.finished(self.job, false)
    }
}
