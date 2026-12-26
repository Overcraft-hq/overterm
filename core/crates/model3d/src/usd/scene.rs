//! A stage's prims as meshes: where each stands, its triangles, and the
//! colour or picture its material gives it. As it stands: no animation, no
//! skins, no subdivision, no curves.

use std::collections::HashMap;
use std::f64::consts::TAU;
use std::rc::Rc;

use super::stage::{Object, Stage};
use super::value::{Numbers, Value};
use crate::error::{Error, Kind, Result};
use crate::format::Format;
use crate::limits::{Job, grouped};
use crate::model::{Color, Instance, Mesh, Model, Part, Transform, Unit, Up};
use crate::obj::PICTURE_BYTES;
use crate::pictures::Shelf;
use crate::tools::triangulate;

/// The deepest a prim is.
const DEPTH: usize = 256;
/// How many connections are followed from a material to its colour.
const LINKS: usize = 16;
/// Sides of a ball or a cylinder the file only names.
const SIDES: usize = 48;

pub(crate) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    let mut stage = Stage::open(bytes, job)?;
    let root = stage.root()?;
    let number = |value: Option<Value>| value.and_then(|value| value.number());
    let meters = number(stage.field(&root, "metersPerUnit")?).unwrap_or(0.01);
    let up = match stage.field(&root, "upAxis")?.and_then(Value::text).as_deref() {
        Some("Z" | "z") => Up::Z,
        _ => Up::Y,
    };
    let mut scene = Scene {
        root,
        model: Model::new(Format::Usd, Unit::of(meters), up),
        shelf: Shelf::new(job.limits),
        looks: HashMap::new(),
        made: HashMap::new(),
        shows_hidden: false,
        hidden: 0,
        unread: 0,
        visited: 0,
        triangles: 0,
        read_triangles: 0,
        vertices: 0,
        stage: &mut stage,
    };
    scene.walk()?;
    if scene.model.instances.is_empty() && scene.hidden > 0 {
        // All it has is hidden: that, then.
        scene.shows_hidden = true;
        scene.hidden = 0;
        scene.walk()?;
    }
    let Scene { mut model, shelf, hidden, unread, .. } = scene;
    let shapes = |count: usize| match count {
        1 => ("1 shape".to_string(), "isn't"),
        count => (format!("{} shapes", grouped(count)), "aren't"),
    };
    if unread > 0 {
        let (count, are) = shapes(unread);
        model.note(format!("{count} couldn't be read and {are} shown."));
    }
    if hidden > 0 {
        let (count, are) = shapes(hidden);
        model.note(format!("{count} it hides {are} shown."));
    }
    model.textures = shelf.textures;
    std::mem::take(&mut stage.notes).into_iter().for_each(|note| model.note(note));
    let is_apart = stage.has_outside && model.instances.is_empty();
    model.finished(job, false).map_err(|error| match error.kind {
        Kind::Nothing if is_apart => Error::new(
            Kind::Nothing,
            "Nothing to show: this USD file's shapes are in files outside its folder.",
        ),
        _ => error,
    })
}

/// Columns one after another, as [`Transform`]'s; a drawing's numbers are
/// made small only at the end.
type Matrix = [f64; 16];

const HERE: Matrix = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

/// `a` after `b`.
fn after(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|at| {
        let (column, row) = (at / 4, at % 4);
        (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum()
    })
}

fn moved([x, y, z]: [f64; 3]) -> Matrix {
    let mut out = HERE;
    (out[12], out[13], out[14]) = (x, y, z);
    out
}

fn scaled([x, y, z]: [f64; 3]) -> Matrix {
    let mut out = HERE;
    (out[0], out[5], out[10]) = (x, y, z);
    out
}

/// Turned about an axis, in degrees.
fn turned(axis: usize, angle: f64) -> Matrix {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut out = HERE;
    out[a * 4 + a] = cos;
    out[b * 4 + b] = cos;
    out[a * 4 + b] = sin;
    out[b * 4 + a] = -sin;
    out
}

/// Turned by a quaternion, its real part first.
fn oriented([w, x, y, z]: [f64; 4]) -> Matrix {
    let size = (w * w + x * x + y * y + z * z).sqrt();
    if size == 0.0 || !size.is_finite() {
        return HERE;
    }
    let [w, x, y, z] = [w, x, y, z].map(|value| value / size);
    [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
        0.0,
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
        0.0,
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

/// The way back, for a matrix that moves, turns and scales.
fn inverse(m: &Matrix) -> Option<Matrix> {
    let column = |at: usize| [m[at * 4], m[at * 4 + 1], m[at * 4 + 2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let [a, b, c, o] = [0, 1, 2, 3].map(column);
    let size = dot(a, cross(b, c));
    if size == 0.0 || !size.is_finite() {
        return None;
    }
    let rows = [cross(b, c), cross(c, a), cross(a, b)].map(|row| row.map(|part| part / size));
    let mut out = HERE;
    for (at, row) in rows.iter().enumerate() {
        for axis in 0..3 {
            out[axis * 4 + at] = row[axis];
        }
        out[12 + at] = -dot(*row, o);
    }
    Some(out)
}

/// What a prim has from those above it.
#[derive(Clone)]
struct State {
    place: Matrix,
    material: Option<String>,
    /// Whether that material is meant for all below, whatever they say.
    is_strong: bool,
    color: Option<Color>,
    is_hidden: bool,
    purpose: Purpose,
    depth: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Drawn,
    /// A rough shape instead of the real one.
    Proxy,
    /// A helper for the hands of whoever makes it.
    Guide,
}

/// A prim to look at: a child by its name, or one found already.
enum Next {
    Child(Rc<Object>, String),
    Found(Rc<Object>),
}

/// What a material gives a surface.
#[derive(Debug, Clone, Default, PartialEq)]
struct Look {
    color: Option<Color>,
    texture: Option<usize>,
    /// The values that say where on the picture a point is.
    uv: String,
    /// How those are stretched, turned and moved first.
    uv_place: Option<Matrix>,
}

struct Scene<'s, 'a> {
    stage: &'s mut Stage<'a>,
    root: Object,
    model: Model,
    shelf: Shelf<'a>,
    looks: HashMap<String, Rc<Look>>,
    /// Meshes by what they are made of: many places may show one.
    made: HashMap<String, Vec<usize>>,
    shows_hidden: bool,
    hidden: usize,
    unread: usize,
    visited: usize,
    triangles: usize,
    read_triangles: usize,
    vertices: usize,
}

/// Values given for a mesh's points, faces or corners.
struct Spread<const N: usize> {
    values: Vec<[f32; N]>,
    places: Option<Vec<i32>>,
    by: By,
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    Whole,
    Face,
    Point,
    Corner,
}

impl<const N: usize> Spread<N> {
    fn at(&self, face: usize, point: usize, corner: usize) -> Option<[f32; N]> {
        let at = match self.by {
            By::Whole => 0,
            By::Face => face,
            By::Point => point,
            By::Corner => corner,
        };
        let at = match &self.places {
            Some(places) => usize::try_from(*places.get(at)?).ok()?,
            None => at,
        };
        self.values.get(at).copied()
    }
}

fn linear([red, green, blue]: [f64; 3]) -> Color {
    Color::linear([red, green, blue, 1.0])
}

impl Scene<'_, '_> {
    fn walk(&mut self) -> Result<()> {
        let state = State {
            place: HERE,
            material: None,
            is_strong: false,
            color: None,
            is_hidden: false,
            purpose: Purpose::Drawn,
            depth: 0,
        };
        let root = Rc::new(self.stage.root()?);
        // Kept in a list, not in calls: a file may nest without end.
        let mut later: Vec<(Next, State)> = Vec::new();
        let children = |scene: &Self, of: &Rc<Object>, state: &State, later: &mut Vec<_>| {
            let names = scene.stage.names(of);
            later.extend(
                names.into_iter().rev().map(|name| (Next::Child(of.clone(), name), state.clone())),
            );
        };
        children(self, &root, &state, &mut later);
        while let Some((next, mut state)) = later.pop() {
            self.stage.job.check()?;
            self.visited += 1;
            state.depth += 1;
            let most = self.stage.job.limits.instances.saturating_mul(4);
            if state.depth > DEPTH || self.visited > most || later.len() > most {
                return Err(Error::too_large(
                    "This USD file nests its objects too deep to show, or holds too many.",
                ));
            }
            let object = match next {
                Next::Found(object) => object,
                Next::Child(above, name) => match self.stage.child(&above, &name)? {
                    Some(object) => Rc::new(object),
                    None => continue,
                },
            };
            if self.stage.field(&object, "active")? == Some(Value::Bool(false))
                || !self.stage.is_defined(&object)?
            {
                continue;
            }
            let kind = self.stage.field(&object, "typeName")?.and_then(Value::text);
            let kind = kind.unwrap_or_default();
            if let "Material" | "Shader" | "NodeGraph" | "GeomSubset" | "Skeleton"
            | "SkelAnimation" = &*kind
            {
                continue;
            }
            self.enter(&object, &mut state)?;
            if state.purpose == Purpose::Guide {
                continue;
            }
            match &*kind {
                "PointInstancer" => {
                    self.scatter(&object, &state, &mut later)?;
                    continue;
                }
                "Mesh" | "Sphere" | "Cube" | "Cylinder" | "Cone" | "Capsule" | "Plane"
                | "Cylinder_1" | "Capsule_1" => {
                    if (state.is_hidden || state.purpose == Purpose::Proxy) && !self.shows_hidden {
                        self.hidden += 1;
                    } else {
                        self.add(&object, &kind, &state)?;
                    }
                }
                "BasisCurves" | "NurbsCurves" | "HermiteCurves" | "Points" => {
                    self.model.note("Its curves and points aren't shown.");
                }
                "NurbsPatch" | "TetMesh" | "Volume" | "ParticleField3DGaussianSplat" => {
                    self.model.note("Some of its shapes are of a kind that isn't shown.");
                }
                _ => {}
            }
            children(self, &object, &state, &mut later);
        }
        Ok(())
    }

    fn word(&self, object: &Object, name: &str) -> Result<Option<String>> {
        Ok(self.stage.value(object, name)?.and_then(Value::text))
    }

    fn number(&self, object: &Object, name: &str) -> Result<Option<f64>> {
        Ok(self.stage.value(object, name)?.and_then(|value| value.number()))
    }

    fn numbers(&self, object: &Object, name: &str) -> Result<Option<Numbers>> {
        Ok(self.stage.value(object, name)?.and_then(Value::numbers))
    }

    /// `state` as it is for `object` itself.
    fn enter(&mut self, object: &Object, state: &mut State) -> Result<()> {
        self.stand(object, state)?;
        if !state.is_strong
            && let Some(path) = self.material(object)?
        {
            state.material = Some(path);
            let strength = self.stage.about(object, "material:binding", "bindMaterialAs")?;
            state.is_strong =
                strength.and_then(Value::text).as_deref() == Some("strongerThanDescendants");
        }
        if let Some(color) = self.one_color(object)? {
            state.color = Some(color);
        }
        if self.word(object, "visibility")?.as_deref() == Some("invisible") {
            state.is_hidden = true;
        }
        match self.word(object, "purpose")?.as_deref() {
            Some("proxy") => state.purpose = Purpose::Proxy,
            Some("guide") => state.purpose = Purpose::Guide,
            Some("render") => state.purpose = Purpose::Drawn,
            _ => {}
        }
        Ok(())
    }

    fn material(&self, object: &Object) -> Result<Option<String>> {
        for name in ["material:binding", "material:binding:preview", "material:binding:full"] {
            if let Some(path) = self.stage.targets(object, name)?.into_iter().next() {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }

    /// One colour for all of it and what is below.
    fn one_color(&self, object: &Object) -> Result<Option<Color>> {
        let Some(colors) = self.numbers(object, "primvars:displayColor")? else { return Ok(None) };
        let colors = colors.vectors::<3>().unwrap_or_default();
        Ok(match colors[..] {
            [color] => Some(linear(color.map(f64::from))),
            _ => None,
        })
    }

    fn stand(&self, object: &Object, state: &mut State) -> Result<()> {
        let Some(order) = self.stage.value(object, "xformOpOrder")? else { return Ok(()) };
        let mut own = HERE;
        for name in order.words() {
            if name == "!resetXformStack!" {
                own = HERE;
                state.place = HERE;
                continue;
            }
            let (name, is_inverse) = match name.strip_prefix("!invert!") {
                Some(name) => (name, true),
                None => (&*name, false),
            };
            let Some(value) = self.stage.value(object, name)? else { continue };
            let kind = name.split(':').nth(1).unwrap_or_default();
            let step = match kind {
                "translate" => value.tuple().map(moved),
                "scale" => value.tuple().map(scaled),
                "orient" => value.tuple().map(oriented),
                "transform" => value.tuple(),
                "translateX" | "translateY" | "translateZ" | "scaleX" | "scaleY" | "scaleZ" => {
                    let axis = usize::from(kind.as_bytes()[kind.len() - 1] - b'X');
                    value.number().map(|value| {
                        let is_move = kind.starts_with('t');
                        let mut by = [if is_move { 0.0 } else { 1.0 }; 3];
                        by[axis] = value;
                        if is_move { moved(by) } else { scaled(by) }
                    })
                }
                _ => match kind.strip_prefix("rotate").map(str::as_bytes) {
                    Some([axis @ b'X'..=b'Z']) => {
                        value.number().map(|angle| turned(usize::from(axis - b'X'), angle))
                    }
                    // The first axis is turned about first.
                    Some(axes)
                        if axes.len() == 3
                            && axes.iter().all(|axis| (b'X'..=b'Z').contains(axis)) =>
                    {
                        value.tuple::<3>().map(|angles| {
                            axes.iter().fold(HERE, |all, axis| {
                                let axis = usize::from(axis - b'X');
                                after(&turned(axis, angles[axis]), &all)
                            })
                        })
                    }
                    _ => None,
                },
            };
            let step = if is_inverse { step.and_then(|step| inverse(&step)) } else { step };
            if let Some(step) = step {
                own = after(&own, &step);
            }
        }
        state.place = after(&state.place, &own);
        Ok(())
    }

    /// The same few prims in many places.
    fn scatter(
        &mut self,
        object: &Rc<Object>,
        state: &State,
        later: &mut Vec<(Next, State)>,
    ) -> Result<()> {
        let mut prototypes = Vec::new();
        for path in self.stage.targets(object, "prototypes")? {
            prototypes.push(self.stage.at(&self.root, &path)?);
        }
        let which = self.numbers(object, "protoIndices")?.map(Numbers::whole).unwrap_or_default();
        self.stage.job.limits.check_instances(self.model.instances.len() + which.len())?;
        let places = self.vectors::<3>(object, "positions")?;
        let turns = self.vectors::<4>(object, "orientations")?;
        let sizes = self.vectors::<3>(object, "scales")?;
        let wide = |values: &[[f32; 3]], at: usize| values.get(at).map(|own| own.map(f64::from));
        for (at, number) in which.iter().enumerate().rev() {
            let known = usize::try_from(*number).ok().and_then(|number| prototypes.get(number));
            let Some(Some(prototype)) = known else { continue };
            let mut place = moved(wide(&places, at).unwrap_or_default());
            if let Some(turn) = turns.get(at) {
                place = after(&place, &oriented(turn.map(f64::from)));
            }
            if let Some(size) = wide(&sizes, at) {
                place = after(&place, &scaled(size));
            }
            let state = State { place: after(&state.place, &place), ..state.clone() };
            later.push((Next::Found(prototype.clone()), state));
        }
        Ok(())
    }

    fn vectors<const N: usize>(&self, object: &Object, name: &str) -> Result<Vec<[f32; N]>> {
        Ok(self.numbers(object, name)?.and_then(|own| own.vectors()).unwrap_or_default())
    }

    /// A shape, in its place.
    fn add(&mut self, object: &Rc<Object>, kind: &str, state: &State) -> Result<()> {
        let limits = self.stage.job.limits;
        let look = self.look(state.material.as_deref())?;
        // Faces with a material of their own.
        let mut subsets: Vec<(Vec<i32>, Rc<Look>)> = Vec::new();
        if kind == "Mesh" {
            for name in self.stage.names(object) {
                let Some(own) = self.stage.child(object, &name)? else { continue };
                let is_subset = self.stage.field(&own, "typeName")?.and_then(Value::text);
                if is_subset.as_deref() != Some("GeomSubset") {
                    continue;
                }
                let path = self.material(&own)?.filter(|_| !state.is_strong);
                if let Some(path) = path
                    && let Some(faces) = self.numbers(&own, "indices")?
                {
                    subsets.push((faces.whole(), self.look(Some(&path))?));
                }
            }
        }
        let looks: Vec<&Look> = subsets.iter().map(|(_, look)| &**look).collect();
        let key = format!("{:?} {look:?} {looks:?} {:?}", object.sources(), state.color);
        let pieces = match self.made.get(&key) {
            Some(known) => known.clone(),
            None => {
                let meshes = if kind == "Mesh" {
                    self.mesh(object, &look, &subsets, state.color)?
                } else {
                    let mut mesh = self.solid(object, kind)?;
                    mesh.color = look.color.or(state.color);
                    vec![mesh]
                };
                let mut pieces = Vec::new();
                for mesh in meshes {
                    self.vertices += mesh.positions.len();
                    limits.check_vertices(self.vertices)?;
                    self.read_triangles += mesh.triangles();
                    limits.check_triangles(self.read_triangles)?;
                    pieces.push(self.model.meshes.len());
                    self.model.meshes.push(mesh);
                }
                self.made.insert(key, pieces.clone());
                pieces
            }
        };
        if pieces.is_empty() {
            return Ok(());
        }
        let part = self.model.parts.len();
        if part >= limits.parts {
            return Err(Error::too_large(format!(
                "Too many parts to show here: more than {}.",
                grouped(limits.parts)
            )));
        }
        let name = object.path.rsplit('/').next().unwrap_or_default();
        self.model.parts.push(Part::named(name));
        // A turn's rounding isn't a slant.
        let least = state.place[..12].iter().fold(0.0f64, |all, own| all.max(own.abs())) * 1e-12;
        let transform =
            Transform(state.place.map(|own| if own.abs() < least { 0.0 } else { own as f32 }));
        for mesh in pieces {
            limits.check_instances(self.model.instances.len() + 1)?;
            self.triangles += self.model.meshes[mesh].triangles();
            limits.check_triangles(self.triangles)?;
            self.model.instances.push(Instance { mesh, part, transform, color: None });
        }
        Ok(())
    }

    // Meshes.

    fn spread<const N: usize>(
        &self,
        object: &Object,
        name: &str,
        [faces, points, corners]: [usize; 3],
    ) -> Result<Option<Spread<N>>> {
        let Some(values) = self.numbers(object, name)?.and_then(|own| own.vectors::<N>()) else {
            return Ok(None);
        };
        let places = self.numbers(object, &format!("{name}:indices"))?.map(Numbers::whole);
        let count = places.as_ref().map_or(values.len(), Vec::len);
        let said = self.stage.about(object, name, "interpolation")?.and_then(Value::text);
        let by = match said.as_deref() {
            Some("constant") => By::Whole,
            Some("uniform") => By::Face,
            Some("vertex" | "varying") => By::Point,
            Some("faceVarying") => By::Corner,
            // Not said: as many as there are of what?
            _ if count == 1 => By::Whole,
            _ if count == points => By::Point,
            _ if count == corners => By::Corner,
            _ if count == faces => By::Face,
            _ => return Ok(None),
        };
        let enough = match by {
            By::Whole => 1,
            By::Face => faces,
            By::Point => points,
            By::Corner => corners,
        };
        Ok((count >= enough).then_some(Spread { values, places, by }))
    }

    /// A mesh, in a piece for each material its faces have.
    fn mesh(
        &mut self,
        object: &Object,
        look: &Look,
        subsets: &[(Vec<i32>, Rc<Look>)],
        above: Option<Color>,
    ) -> Result<Vec<Mesh>> {
        let limits = self.stage.job.limits;
        let points: Vec<[f32; 3]> = self.vectors(object, "points")?;
        limits.check_vertices(points.len())?;
        let counts = self.numbers(object, "faceVertexCounts")?.map(Numbers::whole);
        let corners = self.numbers(object, "faceVertexIndices")?.map(Numbers::whole);
        let (counts, corners) = (counts.unwrap_or_default(), corners.unwrap_or_default());
        if points.is_empty() || counts.is_empty() {
            return Ok(Vec::new());
        }
        // Where each face's corners begin; nothing where they don't add up.
        let mut starts = Vec::with_capacity(counts.len());
        let mut end = 0usize;
        for count in &counts {
            starts.push(end);
            end = end.saturating_add(usize::try_from(*count).unwrap_or(usize::MAX));
        }
        let is_there = |corner: &i32| usize::try_from(*corner).is_ok_and(|at| at < points.len());
        if end > corners.len() || !corners.iter().all(is_there) {
            self.unread += 1;
            return Ok(Vec::new());
        }
        limits.check_triangles(end.saturating_sub(counts.len() * 2))?;

        let sizes = [counts.len(), points.len(), corners.len()];
        let normals = match self.spread::<3>(object, "primvars:normals", sizes)? {
            Some(normals) => Some(normals),
            None => self.spread::<3>(object, "normals", sizes)?,
        };
        let colors = self.spread::<3>(object, "primvars:displayColor", sizes)?;
        let is_left = self.word(object, "orientation")?.as_deref() == Some("leftHanded");
        // Which piece a face is in: the first is the mesh's own.
        let mut piece_of = vec![0u32; counts.len()];
        for (number, (faces, _)) in subsets.iter().enumerate() {
            for face in faces {
                if let Some(piece) = usize::try_from(*face).ok().and_then(|at| piece_of.get_mut(at))
                {
                    *piece = number as u32 + 1;
                }
            }
        }
        for hole in self.numbers(object, "holeIndices")?.map(Numbers::whole).unwrap_or_default() {
            if let Some(piece) = usize::try_from(hole).ok().and_then(|at| piece_of.get_mut(at)) {
                *piece = u32::MAX;
            }
        }
        let mut faces_of = vec![Vec::new(); subsets.len() + 1];
        for (face, piece) in piece_of.iter().enumerate() {
            if let Some(faces) = faces_of.get_mut(*piece as usize) {
                faces.push(face);
            }
        }

        let looks = std::iter::once(look).chain(subsets.iter().map(|(_, look)| &**look));
        // The first vertex made of each point; the others hang from it.
        let mut first = vec![u32::MAX; points.len()];
        let mut out = Vec::new();
        for (faces, look) in faces_of.iter().zip(looks) {
            if faces.is_empty() {
                continue;
            }
            let uvs = match look.texture {
                Some(_) => self.spread::<2>(object, &format!("primvars:{}", look.uv), sizes)?,
                None => None,
            };
            let texture = look.texture.filter(|_| uvs.is_some());
            let has_own_color = texture.is_some() || look.color.is_some();
            let colors = colors.as_ref().filter(|own| own.by != By::Whole && !has_own_color);
            let mut mesh = Mesh { texture, ..Mesh::default() };
            mesh.color =
                if texture.is_some() || colors.is_some() { None } else { look.color.or(above) };
            let mut next: Vec<u32> = Vec::new();
            let mut of_point: Vec<u32> = Vec::new();
            let mut ring: Vec<u32> = Vec::new();
            let mut places: Vec<[f32; 3]> = Vec::new();
            for (step, &face) in faces.iter().enumerate() {
                self.stage.job.every(step)?;
                ring.clear();
                places.clear();
                let start = starts[face];
                for (at, point) in corners[start..start + counts[face] as usize].iter().enumerate()
                {
                    let (corner, point) = (start + at, *point as usize);
                    let normal =
                        normals.as_ref().map(|own| own.at(face, point, corner).unwrap_or_default());
                    let uv =
                        uvs.as_ref().map(|own| own.at(face, point, corner).unwrap_or_default());
                    let color = colors.map(|own| {
                        linear(own.at(face, point, corner).unwrap_or_default().map(f64::from))
                    });
                    // One made of the point already, with the same of
                    // everything?
                    let mut vertex = first[point];
                    while vertex != u32::MAX {
                        let at = vertex as usize;
                        if normal.is_none_or(|own| mesh.normals[at] == own)
                            && uv.is_none_or(|own| mesh.uvs[at] == own)
                            && color.is_none_or(|own| mesh.vertex_colors[at] == own)
                        {
                            break;
                        }
                        vertex = next[at];
                    }
                    if vertex == u32::MAX {
                        vertex = mesh.positions.len() as u32;
                        mesh.positions.push(points[point]);
                        mesh.normals.extend(normal);
                        mesh.uvs.extend(uv);
                        mesh.vertex_colors.extend(color);
                        next.push(first[point]);
                        of_point.push(point as u32);
                        first[point] = vertex;
                    }
                    ring.push(vertex);
                    places.push(points[point]);
                }
                if mesh.positions.len() > limits.vertices {
                    limits.check_vertices(mesh.positions.len())?;
                }
                triangulate(&places, |[a, b, c]| {
                    let (b, c) = if is_left { (c, b) } else { (b, c) };
                    mesh.indices.extend([ring[a], ring[b], ring[c]]);
                });
            }
            of_point.iter().for_each(|point| first[*point as usize] = u32::MAX);
            for uv in &mut mesh.uvs {
                if let Some(place) = &look.uv_place {
                    let [x, y] = uv.map(f64::from);
                    *uv = [0, 1]
                        .map(|at| (place[at] * x + place[4 + at] * y + place[12 + at]) as f32);
                }
                // Its first line is the picture's bottom one.
                uv[1] = 1.0 - uv[1];
            }
            out.push(mesh);
        }
        Ok(out)
    }

    /// A ball, a box, a cylinder: named by the file, not drawn in it.
    fn solid(&self, object: &Object, kind: &str) -> Result<Mesh> {
        let number = |name: &str, usual: f64| {
            let own = self.number(object, name)?.filter(|own| own.is_finite());
            Ok::<f64, Error>(own.unwrap_or(usual))
        };
        let axis = match self.word(object, "axis")?.as_deref() {
            Some("X") => 0,
            Some("Y") => 1,
            _ => 2,
        };
        // Its profile from bottom to top, as distances from the axis and
        // along it, each with its normal, turned about the axis.
        let mut rows: Vec<Vec<[f64; 4]>> = Vec::new();
        let arc = |center: f64, r: f64, from: f64, to: f64| -> Vec<[f64; 4]> {
            let steps = ((to - from).abs() / TAU * SIDES as f64).ceil() as usize;
            let point = |step| {
                let (sin, cos) = (from + (to - from) * step as f64 / steps as f64).sin_cos();
                // On the axis itself, not beside it.
                let cos = if cos.abs() < 1e-12 { 0.0 } else { cos };
                [r * cos, center + r * sin, cos, sin]
            };
            (0..=steps).map(point).collect()
        };
        let cap = |r: f64, z: f64, up: f64| {
            if up > 0.0 {
                vec![[r, z, 0.0, 1.0], [0.0, z, 0.0, 1.0]]
            } else {
                vec![[0.0, z, 0.0, -1.0], [r, z, 0.0, -1.0]]
            }
        };
        match kind {
            "Cube" => {
                let half = number("size", 2.0)? / 2.0;
                return Ok(slab([half; 3]));
            }
            "Plane" => {
                let (width, length) = (number("width", 2.0)? / 2.0, number("length", 2.0)? / 2.0);
                let mut mesh = slab([width, length, 0.0]);
                // Its top alone.
                mesh.indices.truncate(6);
                mesh.positions.truncate(4);
                mesh.normals.truncate(4);
                turn_to(&mut mesh, axis);
                return Ok(mesh);
            }
            "Sphere" => {
                let r = number("radius", 1.0)?;
                rows.push(arc(0.0, r, -TAU / 4.0, TAU / 4.0));
            }
            "Cone" => {
                let (r, half) = (number("radius", 1.0)?, number("height", 2.0)? / 2.0);
                let slope = (half * 2.0).hypot(r).max(f64::MIN_POSITIVE);
                let (out, up) = (half * 2.0 / slope, r / slope);
                rows.push(cap(r, -half, -1.0));
                rows.push(vec![[r, -half, out, up], [0.0, half, out, up]]);
            }
            _ => {
                let is_capsule = kind.starts_with("Capsule");
                let (r, height) = if is_capsule { (0.5, 1.0) } else { (1.0, 2.0) };
                let r = number("radius", r)?;
                let (bottom, top) = (number("radiusBottom", r)?, number("radiusTop", r)?);
                let half = number("height", height)? / 2.0;
                let slope = (half * 2.0).hypot(bottom - top).max(f64::MIN_POSITIVE);
                let (out, up) = (half * 2.0 / slope, (bottom - top) / slope);
                rows.push(if is_capsule {
                    arc(-half, bottom, -TAU / 4.0, 0.0)
                } else {
                    cap(bottom, -half, -1.0)
                });
                rows.push(vec![[bottom, -half, out, up], [top, half, out, up]]);
                rows.push(if is_capsule {
                    arc(half, top, 0.0, TAU / 4.0)
                } else {
                    cap(top, half, 1.0)
                });
            }
        }
        let mut mesh = Mesh::default();
        for row in rows {
            for pair in row.windows(2) {
                let start = mesh.positions.len() as u32;
                for side in 0..=SIDES {
                    let (sin, cos) = match side {
                        SIDES => (0.0, 1.0),
                        side => (side as f64 / SIDES as f64 * TAU).sin_cos(),
                    };
                    for [r, z, out, up] in pair {
                        mesh.positions.push([r * cos, r * sin, *z].map(|value| value as f32));
                        mesh.normals.push([out * cos, out * sin, *up].map(|value| value as f32));
                    }
                }
                for side in 0..SIDES as u32 {
                    let [a, b, c, d] = [0, 2, 1, 3].map(|corner| start + side * 2 + corner);
                    if pair[0][0] != 0.0 {
                        mesh.indices.extend([a, b, d]);
                    }
                    if pair[1][0] != 0.0 {
                        mesh.indices.extend([a, d, c]);
                    }
                    if pair[1][0] == 0.0 && pair[0][0] != 0.0 {
                        // The tip: one triangle a side.
                        continue;
                    }
                }
            }
        }
        turn_to(&mut mesh, axis);
        Ok(mesh)
    }

    // Materials.

    fn look(&mut self, path: Option<&str>) -> Result<Rc<Look>> {
        let Some(path) = path else { return Ok(Rc::default()) };
        if let Some(known) = self.looks.get(path) {
            return Ok(known.clone());
        }
        let look = Rc::new(self.read_look(path)?);
        self.looks.insert(path.to_string(), look.clone());
        Ok(look)
    }

    fn read_look(&mut self, path: &str) -> Result<Look> {
        let mut look = Look::default();
        let Some(material) = self.stage.at(&self.root, path)? else { return Ok(look) };
        let outputs = ["outputs:surface", "outputs:mtlx:surface", "outputs:mdl:surface"];
        let mut shader = None;
        for output in outputs {
            if let Source::Shader(found) = self.source(&material, output)? {
                shader = Some(found);
                break;
            }
        }
        let Some(shader) = shader else { return Ok(look) };
        let inputs = [
            "inputs:diffuseColor",
            "inputs:baseColor",
            "inputs:base_color",
            "inputs:diffuse_color_constant",
        ];
        for input in inputs {
            match self.source(&shader, input)? {
                Source::Value(value, _) => {
                    if let Some(color) = value.tuple::<3>() {
                        look.color = Some(linear(color));
                        break;
                    }
                }
                Source::Shader(picture) => {
                    self.read_picture(&picture, &mut look)?;
                    break;
                }
                Source::Nothing => {}
            }
        }
        Ok(look)
    }

    fn read_picture(&mut self, shader: &Object, look: &mut Look) -> Result<()> {
        let Source::Value(Value::Asset(file), layer) = self.source(shader, "inputs:file")? else {
            // What it is while there is no picture.
            if let Source::Value(value, _) = self.source(shader, "inputs:fallback")? {
                look.color =
                    value.tuple::<4>().map(|[red, green, blue, _]| linear([red, green, blue]));
            }
            return Ok(());
        };
        look.uv = "st".into();
        let mut at = "inputs:st";
        let mut from = None;
        for _ in 0..LINKS {
            let Source::Shader(next) = self.source(from.as_deref().unwrap_or(shader), at)? else {
                break;
            };
            if let Source::Value(value, _) = self.source(&next, "inputs:varname")? {
                look.uv = value.text().filter(|name| !name.is_empty()).unwrap_or(look.uv.clone());
                break;
            }
            let id = self.word(&next, "info:id")?;
            if id.as_deref() != Some("UsdTransform2d") {
                break;
            }
            let mut value = |name: &str| self.source(&next, name);
            let mut place = HERE;
            if let Source::Value(value, _) = value("inputs:scale")?
                && let Some([x, y]) = value.tuple()
            {
                place = scaled([x, y, 1.0]);
            }
            if let Source::Value(value, _) = value("inputs:rotation")?
                && let Some(angle) = value.number()
            {
                place = after(&turned(2, angle), &place);
            }
            if let Source::Value(value, _) = value("inputs:translation")?
                && let Some([x, y]) = value.tuple()
            {
                place = after(&moved([x, y, 0.0]), &place);
            }
            look.uv_place = Some(look.uv_place.map_or(place, |later| after(&later, &place)));
            at = "inputs:in";
            from = Some(next);
        }
        let key = self.stage.picture_key(layer, &file);
        let stage = &mut *self.stage;
        look.texture = self.shelf.add(&key, || stage.picture(layer, &file, PICTURE_BYTES).ok());
        if look.texture.is_none() {
            self.model.note("A picture it is covered with couldn't be read.");
        }
        Ok(())
    }

    /// What feeds an input or an output: a value, or the shader that makes
    /// it, past the groups between them.
    fn source(&mut self, object: &Object, name: &str) -> Result<Source> {
        let mut at: Option<(Rc<Object>, String)> = None;
        for _ in 0..LINKS {
            let (object, name) = at.as_ref().map_or((object, name), |(own, name)| (own, name));
            let target = self.stage.targets(object, name)?.into_iter().next();
            let Some((path, property)) =
                target.as_deref().and_then(|target| target.rsplit_once('.'))
            else {
                let value = self.stage.attribute(object, name)?;
                return Ok(
                    value.map_or(Source::Nothing, |(value, layer)| Source::Value(value, layer))
                );
            };
            let Some(next) = self.stage.at(&self.root, path)? else { break };
            let kind = self.stage.field(&next, "typeName")?.and_then(Value::text);
            if property.starts_with("outputs:") && kind.as_deref() == Some("Shader") {
                return Ok(Source::Shader(next));
            }
            at = Some((next, property.to_string()));
        }
        Ok(Source::Nothing)
    }
}

enum Source {
    Nothing,
    /// With the layer that says it.
    Value(Value, usize),
    Shader(Rc<Object>),
}

/// A shape that stands along z made to stand along `axis`.
fn turn_to(mesh: &mut Mesh, axis: usize) {
    if axis != 2 {
        let turn = |[x, y, z]: [f32; 3]| if axis == 0 { [z, x, y] } else { [y, z, x] };
        for value in mesh.positions.iter_mut().chain(&mut mesh.normals) {
            *value = turn(*value);
        }
    }
}

/// A box about the middle, its top first.
fn slab(half: [f64; 3]) -> Mesh {
    let mut mesh = Mesh::default();
    for (axis, side) in [(2, 1.0), (2, -1.0), (0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)] {
        let start = mesh.positions.len() as u32;
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let mut point = [0.0; 3];
            let mut normal = [0.0; 3];
            point[axis] = side * half[axis];
            normal[axis] = side as f32;
            point[(axis + 1) % 3] = a * side * half[(axis + 1) % 3];
            point[(axis + 2) % 3] = b * half[(axis + 2) % 3];
            mesh.positions.push(point.map(|value| value as f32));
            mesh.normals.push(normal);
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|corner| start + corner));
    }
    mesh
}
