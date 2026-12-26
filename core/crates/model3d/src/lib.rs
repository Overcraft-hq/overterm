//! 3D files as something to draw: meshes, where each stands, their colours
//! and pictures, and the facts a person reads beside them.
//!
//! [`read`] is the one way in: a file's bytes, its name, and a [`Job`] that
//! says how much is read, which files beside it may be, and when to stop. It
//! answers a [`Model`] or a sentence to show, whatever the bytes are.
//!
//! The files come from anywhere, so the app doesn't call it: it starts
//! [`process`]'s reader, a process with no way to a file, a network or
//! another process, and gets the model back in [`wire`]'s form.
//!
//! Every format is read by code of this crate (docs/rust.md, 3D files, says
//! why); pictures by `image`, deflate by `miniz_oxide`, JSON by `serde_json`,
//! and the triangles of exact surfaces are laid out by `spade`.

mod error;
mod finish;
mod format;
mod gltf;
mod limits;
mod model;
mod obj;
mod pictures;
mod ply;
mod siblings;
mod stl;
mod text;
mod threemf;
mod tools;
mod xml;
mod zip;

pub use error::{Error, Kind, Result};
pub use format::Format;
pub use limits::{Cancel, Job, Limits, grouped, size};
pub use model::{Bounds, Color, Instance, Mesh, Model, Part, Texture, Transform, Unit, Up};
pub use siblings::{Folder, NoSiblings, Refusal, Siblings, plain_name};

/// The model in `bytes`, whose format is found from `name` and themselves.
pub fn read(name: &str, bytes: &[u8], job: &Job) -> Result<Model> {
    if bytes.is_empty() {
        return Err(Error::damaged("This file is empty."));
    }
    let Some(format) = Format::of(name, bytes) else {
        return Err(Error::unsupported("This isn't a 3D file Overterm can read."));
    };
    read_as(format, bytes, job)
}

/// `read`, where the format is known.
pub fn read_as(format: Format, bytes: &[u8], job: &Job) -> Result<Model> {
    if bytes.is_empty() {
        return Err(Error::damaged("This file is empty."));
    }
    let most = if format.is_cad() { job.limits.cad_bytes } else { job.limits.file_bytes };
    if bytes.len() as u64 > most {
        return Err(Error::too_large(format!(
            "Too large to show here: {} files over {} aren't read.",
            format.name(),
            size(most)
        )));
    }
    job.check()?;
    match format {
        Format::Stl => stl::read(bytes, job),
        Format::ThreeMf => threemf::read(bytes, job),
        Format::Step | Format::Iges | Format::Brep => Err(Error::unsupported("Not read yet.")),
        Format::Obj => obj::read(bytes, job),
        Format::Ply => ply::read(bytes, job),
        Format::Gltf | Format::Glb => gltf::read(bytes, job),
        Format::Usd => Err(Error::unsupported("Not read yet.")),
    }
}
