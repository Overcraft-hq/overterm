//! 3MF: a zip whose model is XML. The core specification (units, objects,
//! components, the build's items with their transforms, base materials), its
//! materials extension's colour groups, its production extension's models in
//! several files (Bambu Studio's and OrcaSlicer's), and what those slicers
//! and PrusaSlicer say beside it: parts' names, filaments' colours, which
//! parts are only modifiers.

use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;

use crate::error::{Error, Result};
use crate::format::Format;
use crate::limits::{Job, grouped};
use crate::model::{Color, Instance, Mesh, Model, Part, Transform, Unit, Up};
use crate::text::coordinate;
use crate::xml::{Event, Xml, utf8};
use crate::zip::{Zip, normal};

/// How deep objects are made of objects.
const DEPTH: usize = 32;

#[derive(Default)]
struct Object {
    name: String,
    mesh: Option<usize>,
    components: Vec<Component>,
    /// Its default property: a group and a colour in it.
    color: Option<Color>,
    /// Not a part of the model: a support.
    is_support: bool,
}

#[derive(Clone)]
struct Component {
    key: Key,
    transform: Transform,
}

/// An object: the file it is in and its number there.
type Key = (String, i64);

/// What a slicer's own settings say of an object or a part of it.
#[derive(Default, Clone)]
struct Named {
    name: Option<String>,
    extruder: Option<i64>,
    is_modifier: bool,
    /// Prusa's: the triangles of the object's one mesh that are this part.
    triangles: Option<RangeInclusive<usize>>,
}

struct Reader<'a> {
    zip: Zip<'a>,
    job: Job<'a>,
    model: Model,
    objects: HashMap<Key, std::rc::Rc<Object>>,
    read: HashSet<String>,
    items: Vec<Component>,
    vertices: usize,
    triangles: usize,
    drawn: usize,
    filaments: Vec<Color>,
    /// By object, and by object and part.
    settings: HashMap<i64, Named>,
    part_settings: HashMap<(i64, i64), Named>,
    volumes: HashMap<i64, Vec<Named>>,
    skipped: usize,
}

pub(crate) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    if !bytes.starts_with(b"PK") {
        return Err(Error::unsupported("This isn't a 3MF file: it isn't a zip."));
    }
    let mut reader = Reader {
        zip: Zip::new(bytes, Format::ThreeMf, job)?,
        job: *job,
        model: Model::new(Format::ThreeMf, Some(Unit::Millimeter), Up::Z),
        objects: HashMap::new(),
        read: HashSet::new(),
        items: Vec::new(),
        vertices: 0,
        triangles: 0,
        drawn: 0,
        filaments: Vec::new(),
        settings: HashMap::new(),
        part_settings: HashMap::new(),
        volumes: HashMap::new(),
        skipped: 0,
    };
    reader.read_all()?;
    reader.model.finished(job, false)
}

fn no_object() -> Error {
    Error::damaged("This 3MF file is damaged: it builds an object that isn't there.")
}

fn no_component() -> Error {
    Error::damaged("This 3MF file is damaged: an object is made of one that isn't there.")
}

fn no_point() -> Error {
    Error::damaged("This 3MF file is damaged: a triangle names a point that isn't there.")
}

fn short(name: String) -> String {
    if name.len() <= 200 { name } else { name.chars().take(200).collect() }
}

impl Reader<'_> {
    fn too_many(&self) -> Error {
        Error::too_large(format!(
            "Too many bodies to show here: more than {}.",
            grouped(self.job.limits.instances)
        ))
    }

    fn read_all(&mut self) -> Result<()> {
        let root = self.start_part()?;
        self.read_settings();
        self.read_model(&root, true)?;
        // A file with no build still has its objects.
        if self.items.is_empty() {
            let used: HashSet<&Key> = self
                .objects
                .values()
                .flat_map(|object| object.components.iter().map(|component| &component.key))
                .collect();
            let mut free: Vec<Key> =
                self.objects.keys().filter(|key| !used.contains(key)).cloned().collect();
            free.sort();
            self.items = free
                .into_iter()
                .map(|key| Component { key, transform: Transform::IDENTITY })
                .collect();
        }
        for item in std::mem::take(&mut self.items) {
            self.job.check()?;
            self.build(&item)?;
        }
        match self.skipped {
            0 => {}
            1 => self.model.note("1 modifier, which isn't part of the model, isn't shown."),
            count => self
                .model
                .note(format!("{count} modifiers, which aren't part of the model, aren't shown.")),
        }
        Ok(())
    }

    fn build(&mut self, item: &Component) -> Result<()> {
        let object = self.object(&item.key)?.ok_or_else(no_object)?;
        if object.is_support {
            return Ok(());
        }
        let number = item.key.1;
        let settings = self.settings.get(&number).cloned().unwrap_or_default();
        let title = settings.name.unwrap_or_else(|| object.name.clone());
        if let Some(mesh) = object.mesh {
            let color = self.filament(settings.extruder).or(object.color);
            let volumes = self.volumes.get(&number).cloned().unwrap_or_default();
            return self.place(mesh, item.transform, title, color, &volumes);
        }
        // Each of its components a part of its own in the list.
        for component in &object.components {
            let named =
                self.part_settings.get(&(number, component.key.1)).cloned().unwrap_or_default();
            if named.is_modifier {
                self.skipped += 1;
                continue;
            }
            let inner = self.object(&component.key)?;
            let own =
                named.name.or_else(|| inner.map(|inner| inner.name.clone())).unwrap_or_default();
            let name = if own.is_empty() || own == title {
                title.clone()
            } else if title.is_empty() || object.components.len() == 1 {
                own
            } else {
                format!("{title} — {own}")
            };
            let part = self.add_part(name)?;
            let extruder = named.extruder.filter(|extruder| *extruder > 0).or(settings.extruder);
            let color = self.filament(extruder).or(object.color);
            self.expand(component, &item.transform, part, color, 1)?;
        }
        Ok(())
    }

    fn add_part(&mut self, name: String) -> Result<usize> {
        // Counted again, once what draws nothing is gone.
        if self.model.parts.len() > self.job.limits.instances {
            return Err(self.too_many());
        }
        self.model.parts.push(Part::named(name));
        Ok(self.model.parts.len() - 1)
    }

    fn filament(&self, extruder: Option<i64>) -> Option<Color> {
        let number = usize::try_from(extruder?).ok()?.checked_sub(1)?;
        self.filaments.get(number).copied()
    }

    fn place(
        &mut self,
        mesh: usize,
        transform: Transform,
        name: String,
        color: Option<Color>,
        volumes: &[Named],
    ) -> Result<()> {
        // Prusa's parts are runs of one mesh's triangles.
        let count = self.model.meshes[mesh].triangles();
        let ranges: Option<Vec<RangeInclusive<usize>>> = volumes
            .iter()
            .map(|volume| volume.triangles.clone().filter(|range| *range.end() < count))
            .collect();
        let Some(ranges) = ranges.filter(|ranges| ranges.len() > 1) else {
            let name = volumes.first().and_then(|volume| volume.name.clone()).unwrap_or(name);
            let part = self.add_part(name)?;
            return self.draw(mesh, transform, part, color);
        };
        for (volume, range) in volumes.iter().zip(ranges) {
            self.job.check()?;
            if volume.is_modifier {
                self.skipped += 1;
                continue;
            }
            let whole = &self.model.meshes[mesh];
            let mut piece = Mesh { color: whole.color, ..Mesh::default() };
            let mut map: HashMap<u32, u32> = HashMap::new();
            for index in &whole.indices[range.start() * 3..(range.end() + 1) * 3] {
                let new = piece.positions.len() as u32;
                let at = *map.entry(*index).or_insert(new);
                if at == new {
                    piece
                        .positions
                        .push(*whole.positions.get(*index as usize).ok_or_else(no_point)?);
                }
                piece.indices.push(at);
            }
            if !whole.triangle_colors.is_empty() {
                piece.triangle_colors = whole.triangle_colors[range].to_vec();
            }
            let part = self.add_part(volume.name.clone().unwrap_or_else(|| name.clone()))?;
            let extruder = volume.extruder.filter(|extruder| *extruder > 0);
            let color = self.filament(extruder).or(color);
            self.model.meshes.push(piece);
            self.draw(self.model.meshes.len() - 1, transform, part, color)?;
        }
        Ok(())
    }

    /// `component` and what it is made of, at `outer`. An object made of two
    /// of another made of two of another… is small in the file and endless on
    /// the screen: counted as it grows.
    fn expand(
        &mut self,
        component: &Component,
        outer: &Transform,
        part: usize,
        color: Option<Color>,
        depth: usize,
    ) -> Result<()> {
        if depth > DEPTH {
            return Err(Error::too_large(
                "This 3MF file nests its objects too deep to show, or in a circle.",
            ));
        }
        let object = self.object(&component.key)?.ok_or_else(no_component)?;
        if object.is_support {
            return Ok(());
        }
        let transform = outer.after(&component.transform);
        let color = color.or(object.color);
        if let Some(mesh) = object.mesh {
            self.draw(mesh, transform, part, color)?;
        }
        for inner in &object.components {
            self.drawn += 1;
            if self.drawn > self.job.limits.instances.saturating_mul(4) {
                return Err(self.too_many());
            }
            self.expand(inner, &transform, part, color, depth + 1)?;
        }
        Ok(())
    }

    fn draw(
        &mut self,
        mesh: usize,
        transform: Transform,
        part: usize,
        color: Option<Color>,
    ) -> Result<()> {
        self.job.limits.check_instances(self.model.instances.len() + 1)?;
        self.triangles = self.triangles.saturating_add(self.model.meshes[mesh].triangles());
        self.job.limits.check_triangles(self.triangles)?;
        self.model.instances.push(Instance { mesh, part, transform, color });
        Ok(())
    }

    fn object(&mut self, key: &Key) -> Result<Option<std::rc::Rc<Object>>> {
        if !self.read.contains(&key.0) {
            self.read_model(&key.0, false)?;
        }
        Ok(self.objects.get(key).cloned())
    }

    // The package.

    fn start_part(&self) -> Result<String> {
        if let Some(bytes) = self.zip.file("_rels/.rels", 4 << 20)? {
            let bytes = utf8(bytes);
            let mut xml = Xml::new(&bytes, 16);
            loop {
                match xml.next()? {
                    Event::End => break,
                    Event::Open
                        if xml.is("relationship")
                            && xml
                                .string("type")
                                .is_some_and(|kind| kind.ends_with("/3dmodel")) =>
                    {
                        if let Some(target) =
                            xml.string("target").filter(|target| self.zip.contains(target))
                        {
                            return Ok(normal(&target));
                        }
                    }
                    _ => {}
                }
            }
        }
        if self.zip.contains("3D/3dmodel.model") {
            return Ok(normal("3D/3dmodel.model"));
        }
        self.zip
            .names()
            .map(normal)
            .filter(|name| name.ends_with(".model"))
            .min()
            .ok_or_else(|| Error::unsupported("This isn't a 3MF file: its zip holds no model."))
    }

    // A model file.

    fn read_model(&mut self, path: &str, is_root: bool) -> Result<()> {
        self.read.insert(path.to_string());
        let Some(bytes) = self.zip.file(path, u64::MAX)? else { return Ok(()) };
        let bytes = utf8(bytes);
        let mut xml = Xml::new(&bytes, self.job.limits.depth);
        // A property group's colours, by its number.
        let mut groups: HashMap<i64, Vec<Color>> = HashMap::new();
        let mut group = None;
        let mut object: Option<(i64, Object)> = None;
        let mut building = false;
        let mut saw_model = false;
        let mut elements = 0;
        loop {
            elements += 1;
            self.job.every(elements)?;
            match xml.next()? {
                Event::End => break,
                Event::Close if xml.is("object") => {
                    if let Some((number, object)) = object.take() {
                        if self.objects.len() >= 100_000 {
                            return Err(self.too_many());
                        }
                        self.objects.insert((path.to_string(), number), object.into());
                    }
                }
                Event::Close if xml.is("build") => building = false,
                Event::Close => {}
                Event::Open if xml.is("model") => {
                    saw_model = true;
                    if let Some(unit) = xml.string("unit").filter(|_| is_root) {
                        self.model.unit = Some(unit_named(&unit));
                    }
                }
                Event::Open if xml.is("basematerials") || xml.is("colorgroup") => {
                    group = xml.integer("id");
                    if let Some(group) = group {
                        groups.insert(group, Vec::new());
                    }
                }
                Event::Open if xml.is("base") || xml.is("color") => {
                    let named = if xml.is("base") { "displaycolor" } else { "color" };
                    let color = xml.string(named).and_then(|text| Color::hex(&text));
                    if let Some(group) = group.and_then(|group| groups.get_mut(&group)) {
                        group.push(color.unwrap_or(Color::NONE));
                    }
                }
                Event::Open if xml.is("texture2dgroup") => {
                    self.model.note("Its pictures aren't shown.");
                }
                Event::Open if xml.is("beamlattice") => {
                    self.model.note("Its lattice of beams isn't shown.");
                }
                Event::Open if xml.is("object") => {
                    let number = xml.integer("id").ok_or_else(|| {
                        Error::damaged("This 3MF file is damaged: an object has no number.")
                    })?;
                    let kind = xml.string("type").unwrap_or_default().to_lowercase();
                    let made = Object {
                        name: short(xml.string("name").unwrap_or_default()),
                        is_support: kind == "support" || kind == "solidsupport",
                        color: property(&xml, &groups, "pindex"),
                        ..Object::default()
                    };
                    object = Some((number, made));
                }
                Event::Open if xml.is("mesh") => {
                    if let Some((_, object)) = &mut object {
                        object.mesh = Some(self.model.meshes.len());
                        let mesh = self.read_mesh(&mut xml, &groups)?;
                        self.model.meshes.push(mesh);
                    }
                }
                Event::Open if xml.is("component") => {
                    if let Some((_, object)) = &mut object {
                        object.components.push(component(&xml, path).ok_or_else(no_component)??);
                    }
                }
                Event::Open if xml.is("build") => building = is_root,
                Event::Open if xml.is("item") && building => {
                    self.job.limits.check_instances(self.items.len() + 1)?;
                    self.items.push(component(&xml, path).ok_or_else(no_object)??);
                }
                Event::Open => {}
            }
        }
        if !saw_model {
            return Err(Error::unsupported("This isn't a 3MF file: its model isn't one."));
        }
        Ok(())
    }

    fn read_mesh(&mut self, xml: &mut Xml, groups: &HashMap<i64, Vec<Color>>) -> Result<Mesh> {
        let mut mesh = Mesh::default();
        let outside = xml.depth - 1;
        let mut elements = 0;
        while xml.depth > outside {
            elements += 1;
            self.job.every(elements)?;
            if xml.next()? != Event::Open {
                continue;
            }
            if xml.is("vertex") {
                let mut point = [0f32; 3];
                for (value, axis) in point.iter_mut().zip(["x", "y", "z"]) {
                    *value = xml.number(axis).and_then(coordinate).ok_or_else(|| {
                        Error::damaged("This 3MF file is damaged: a point's place isn't a number.")
                    })?;
                }
                mesh.positions.push(point);
                self.vertices += 1;
                self.job.limits.check_vertices(self.vertices)?;
            } else if xml.is("triangle") {
                for corner in ["v1", "v2", "v3"] {
                    let index = xml.integer(corner).and_then(|index| u32::try_from(index).ok());
                    mesh.indices.push(index.ok_or_else(no_point)?);
                }
                self.job.limits.check_triangles(mesh.triangles())?;
                // A colour a corner is drawn as its first: the whole triangle's.
                if let Some(color) = property(xml, groups, "p1") {
                    mesh.triangle_colors.resize(mesh.triangles() - 1, Color::NONE);
                    mesh.triangle_colors.push(color);
                }
            }
        }
        if !mesh.triangle_colors.is_empty() {
            mesh.triangle_colors.resize(mesh.triangles(), Color::NONE);
        }
        Ok(mesh)
    }

    // The slicers' own: names, colours and modifiers. One that can't be read
    // is as if it weren't there.

    fn read_settings(&mut self) {
        let grey = Color::srgb([0.7, 0.7, 0.7, 1.0]);
        // Bambu Studio and OrcaSlicer.
        if let Ok(Some(bytes)) = self.zip.file("Metadata/project_settings.config", 16 << 20) {
            let settings: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            let colors = settings["filament_colour"].as_array().map_or(&[][..], |list| list);
            self.filaments = colors
                .iter()
                .take(256)
                .map(|color| color.as_str().and_then(Color::hex).unwrap_or(grey))
                .collect();
        }
        if self.filaments.is_empty()
            && let Ok(Some(bytes)) = self.zip.file("Metadata/Slic3r_PE.config", 16 << 20)
        {
            // PrusaSlicer: "; extruder_colour = #FF8000;…", a line's own ones empty.
            let text = String::from_utf8_lossy(&bytes);
            let list = |key: &str| -> Vec<Option<Color>> {
                let line = text.lines().find_map(|line| {
                    let (name, value) = line.trim_start_matches([';', ' ']).split_once('=')?;
                    (name.trim() == key).then_some(value)
                });
                line.map_or(Vec::new(), |line| {
                    line.split(';')
                        .map(|color| Color::hex(color.trim_matches(['"', ' ', '\r'])))
                        .collect()
                })
            };
            let (own, filament) = (list("extruder_colour"), list("filament_colour"));
            self.filaments = (0..own.len().max(filament.len()).min(256))
                .map(|at| {
                    let of = |list: &[Option<Color>]| list.get(at).copied().flatten();
                    of(&own).or(of(&filament)).unwrap_or(grey)
                })
                .collect();
        }
        for name in ["Metadata/model_settings.config", "Metadata/Slic3r_PE_model.config"] {
            if let Ok(Some(bytes)) = self.zip.file(name, 64 << 20) {
                // What was read before the damage is still theirs.
                let _ = self.read_object_settings(&utf8(bytes));
            }
        }
    }

    fn read_object_settings(&mut self, bytes: &[u8]) -> Result<()> {
        let mut xml = Xml::new(bytes, 16);
        let mut object = None;
        let mut part = None;
        let mut volume = false;
        loop {
            match xml.next()? {
                Event::End => return Ok(()),
                Event::Close if xml.is("object") => object = None,
                Event::Close if xml.is("part") => part = None,
                Event::Close if xml.is("volume") => volume = false,
                Event::Close => {}
                Event::Open if xml.is("object") => object = xml.integer("id"),
                Event::Open => {
                    let Some(object) = object else { continue };
                    if xml.is("part") {
                        part = xml.integer("id");
                        if let Some(part) = part {
                            let kind = xml.string("subtype");
                            self.part_settings.entry((object, part)).or_default().is_modifier =
                                kind.is_some_and(|kind| kind != "normal_part");
                        }
                    } else if xml.is("volume") {
                        volume = true;
                        let range = [xml.integer("firstid"), xml.integer("lastid")]
                            .map(|number| number.and_then(|number| usize::try_from(number).ok()));
                        let triangles = match range {
                            [Some(first), Some(last)] if first <= last => Some(first..=last),
                            _ => None,
                        };
                        let volumes = self.volumes.entry(object).or_default();
                        if volumes.len() < self.job.limits.parts {
                            volumes.push(Named { triangles, ..Named::default() });
                        }
                    } else if xml.is("metadata")
                        && let (Some(key), Some(value)) = (xml.string("key"), xml.string("value"))
                    {
                        let named = if let Some(part) = part {
                            self.part_settings.entry((object, part)).or_default()
                        } else if volume {
                            match self.volumes.get_mut(&object).and_then(|list| list.last_mut()) {
                                Some(volume) => volume,
                                None => continue,
                            }
                        } else {
                            self.settings.entry(object).or_default()
                        };
                        match &*key {
                            "name" => named.name = Some(short(value)),
                            "extruder" => named.extruder = value.parse().ok(),
                            "modifier" => named.is_modifier |= value == "1",
                            "volume_type" => named.is_modifier |= value != "ModelPart",
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

fn unit_named(name: &str) -> Unit {
    match name {
        "micron" => Unit::Micron,
        "centimeter" => Unit::Centimeter,
        "meter" => Unit::Meter,
        "inch" => Unit::Inch,
        "foot" => Unit::Foot,
        _ => Unit::Millimeter,
    }
}

/// The colour an element's `pid` and `index` name.
fn property(xml: &Xml, groups: &HashMap<i64, Vec<Color>>, index: &str) -> Option<Color> {
    let group = groups.get(&xml.integer("pid")?)?;
    let color = *group.get(usize::try_from(xml.integer(index)?).ok()?)?;
    (color != Color::NONE).then_some(color)
}

fn component(xml: &Xml, path: &str) -> Option<Result<Component>> {
    let number = xml.integer("objectid")?;
    let from = xml.string("path").map_or_else(|| path.to_string(), |path| normal(&path));
    let transform =
        xml.string("transform").map_or(Ok(Transform::IDENTITY), |text| transform(&text));
    Some(transform.map(|transform| Component { key: (from, number), transform }))
}

/// Row vectors in the file (`m00 m01 m02 m10 …`), so its rows are our columns.
fn transform(text: &str) -> Result<Transform> {
    let values: Vec<f32> = text
        .split_whitespace()
        .map_while(|word| crate::text::number(word.as_bytes()).map(|value| value as f32))
        .collect();
    let &[a, b, c, d, e, f, g, h, i, x, y, z] = &values[..] else {
        return Err(Error::damaged("This 3MF file is damaged: a body's place can't be read."));
    };
    Ok(Transform([a, b, c, 0., d, e, f, 0., g, h, i, 0., x, y, z, 1.]))
}
