//! The last step of every reader.

use crate::error::{Error, Result};
use crate::limits::{Job, grouped};
use crate::model::{Bounds, Mesh, Model, Part};
use crate::tools;

/// The longest a part's name is kept.
const NAME: usize = 200;

impl Model {
    /// What a reader made, checked (an index past its points, a point that
    /// is no number), what draws nothing dropped, and what the preview says
    /// and draws worked out. Shells are counted where the file has no bodies.
    pub(crate) fn finished(mut self, job: &Job, counting_shells: bool) -> Result<Self> {
        let limits = job.limits;
        let format = self.format.name();
        limits.check_instances(self.instances.len())?;
        limits.check_vertices(self.meshes.iter().map(|mesh| mesh.positions.len()).sum())?;
        for mesh in &mut self.meshes {
            job.check()?;
            let vertices = mesh.positions.len();
            if !mesh.indices.len().is_multiple_of(3)
                || mesh.indices.iter().any(|&index| index as usize >= vertices)
            {
                return Err(Error::damaged(format!(
                    "This {format} file is damaged: a triangle names a point that isn't there."
                )));
            }
            if mesh.positions.iter().flatten().any(|value| !value.is_finite()) {
                return Err(Error::damaged(format!(
                    "This {format} file is damaged: a point's place isn't a number."
                )));
            }
            if mesh.normals.len() != vertices
                || mesh.normals.iter().flatten().any(|value| !value.is_finite())
            {
                mesh.normals = Vec::new();
            }
            if mesh.uvs.len() != vertices
                || mesh.uvs.iter().flatten().any(|value| !value.is_finite())
            {
                mesh.uvs = Vec::new();
            }
            if mesh.vertex_colors.len() != vertices {
                mesh.vertex_colors = Vec::new();
            }
            if mesh.triangle_colors.len() != mesh.triangles() {
                mesh.triangle_colors = Vec::new();
            }
            if mesh.uvs.is_empty()
                || mesh.texture.is_some_and(|texture| texture >= self.textures.len())
            {
                mesh.texture = None;
            }
        }
        let (meshes, parts) = (&self.meshes, self.parts.len());
        self.instances.retain(|instance| {
            meshes.get(instance.mesh).is_some_and(|mesh| mesh.triangles() > 0)
                && instance.part < parts
                && instance.transform.is_finite()
        });
        limits.check_triangles(self.triangles())?;
        if self.instances.is_empty() {
            return Err(Error::new(
                crate::error::Kind::Nothing,
                format!("Nothing to show: this {format} file has no surfaces."),
            ));
        }
        self.drop_unused(job)?;

        let mut shells = 0;
        for mesh in &mut self.meshes {
            let map = tools::welded(mesh, job)?;
            mesh.edges = tools::edges(mesh, map.as_deref(), job)?;
            if counting_shells {
                shells += tools::shells(mesh, map.as_deref(), job)?;
            }
        }
        self.shells = counting_shells.then_some(shells);
        self.measure(job)?;
        Ok(self)
    }

    /// Parts, meshes and pictures nothing shows gone, the rest numbered
    /// again.
    fn drop_unused(&mut self, job: &Job) -> Result<()> {
        let mut parts = vec![usize::MAX; self.parts.len()];
        let mut meshes = vec![usize::MAX; self.meshes.len()];
        for instance in &self.instances {
            parts[instance.part] = 0;
            meshes[instance.mesh] = 0;
        }
        let mut kept: Vec<Part> = Vec::new();
        for (number, part) in parts.iter_mut().zip(std::mem::take(&mut self.parts)) {
            if *number == 0 {
                *number = kept.len();
                kept.push(Part::named(part.name.chars().take(NAME).collect::<String>()));
            }
        }
        if kept.len() > job.limits.parts {
            return Err(Error::too_large(format!(
                "Too many parts to show here: more than {}.",
                grouped(job.limits.parts)
            )));
        }
        let mut drawn: Vec<Mesh> = Vec::new();
        for (number, mesh) in meshes.iter_mut().zip(std::mem::take(&mut self.meshes)) {
            if *number == 0 {
                *number = drawn.len();
                drawn.push(mesh);
            }
        }
        for instance in &mut self.instances {
            instance.part = parts[instance.part];
            instance.mesh = meshes[instance.mesh];
        }
        self.parts = kept;
        let mut numbers = vec![None; self.textures.len()];
        let mut textures = Vec::new();
        for texture in drawn.iter_mut().filter_map(|mesh| mesh.texture.as_mut()) {
            let number = &mut numbers[*texture];
            if number.is_none() {
                *number = Some(textures.len());
                textures.push(*texture);
            }
            *texture = number.unwrap_or_default();
        }
        let mut all: Vec<_> = std::mem::take(&mut self.textures).into_iter().map(Some).collect();
        self.textures = textures.into_iter().filter_map(|number| all[number].take()).collect();
        self.meshes = drawn;
        Ok(())
    }

    /// Where each part stands. Only points a triangle uses count.
    fn measure(&mut self, job: &Job) -> Result<()> {
        for instance in &self.instances {
            job.check()?;
            let mesh = &self.meshes[instance.mesh];
            let mut bounds = Bounds { min: [f32::INFINITY; 3], max: [f32::NEG_INFINITY; 3] };
            for &corner in &mesh.indices {
                let point = instance.transform.apply(mesh.positions[corner as usize]);
                for axis in 0..3 {
                    bounds.min[axis] = bounds.min[axis].min(point[axis]);
                    bounds.max[axis] = bounds.max[axis].max(point[axis]);
                }
            }
            if bounds.size().iter().any(|side| !side.is_finite()) {
                return Err(Error::damaged(format!(
                    "This {} file is damaged: a body stands too far away to draw.",
                    self.format.name()
                )));
            }
            let part = &mut self.parts[instance.part];
            part.bounds = Some(part.bounds.map_or(bounds, |whole| whole.union(&bounds)));
            part.triangles += mesh.triangles();
        }
        Ok(())
    }
}
