//! STEP (ISO 10303: AP203, AP214 and AP242): products, where each stands in
//! the others, and their bodies' faces.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::Drawing;
use super::geom::{Curve, Frame, Place, Surface, V3, distance, mul, unit};
use super::mesh::{Body, Edge, Face, Loop};
use super::nurbs::{Nurbs1, Nurbs2, weighted};
use super::part21::{File, Record, Value};
use crate::error::{Error, Result};
use crate::format::Format;
use crate::limits::Job;
use crate::model::{Color, Model, Unit, Up};

/// How far one entity leads to another: a curve of a curve of a curve.
const CHAIN: usize = 16;

pub(super) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    if !super::looks_like_step(bytes) {
        return Err(Error::damaged("This isn't a STEP file, whatever its name says."));
    }
    let file = File::new(bytes, job)?;
    let step = Step::new(&file, job);
    // In millimetres where the file's own unit is one nobody measures in.
    let length = step.units_of(None).length;
    let (unit, file_unit) =
        Unit::of(length).map_or((Unit::Millimeter, 1e-3), |unit| (unit, length));
    let drawing = Drawing::new(Model::new(Format::Step, Some(unit), Up::Z), job);
    let mut assembly = Assembly { step, drawing, file_unit, bodies: HashMap::new(), steps: 0 };
    assembly.build()?;
    assembly.drawing.finish()
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Units {
    /// Metres to one of the file's lengths, radians to one of its angles.
    length: f64,
    angle: f64,
}

/// Entities as shapes.
struct Step<'a> {
    file: &'a File<'a>,
    job: &'a Job<'a>,
    units: Units,
    colors: HashMap<u64, Color>,
}

impl<'a> Step<'a> {
    fn new(file: &'a File<'a>, job: &'a Job<'a>) -> Self {
        let mut step =
            Self { file, job, units: Units { length: 1e-3, angle: 1.0 }, colors: HashMap::new() };
        for name in ["STYLED_ITEM", "OVER_RIDING_STYLED_ITEM"] {
            for id in file.of_name(name) {
                let Some(record) = file.record(*id) else { continue };
                let said = record.part(name).unwrap_or(&[]);
                if let (Some(styles), Some(item)) =
                    (said.get(1), said.get(2).and_then(Value::entity))
                    && let Some(color) = styles.entities().iter().find_map(|id| step.color(*id, 0))
                {
                    step.colors.insert(item, color);
                }
            }
        }
        step
    }

    fn record(&self, id: u64) -> Option<Record<'a>> {
        self.file.record(id)
    }

    /// A style's surface colour, wherever in it that is said.
    fn color(&self, id: u64, depth: usize) -> Option<Color> {
        let record = self.record(id)?;
        match record.name() {
            b"COLOUR_RGB" => {
                let part = |at| record.number(at).unwrap_or(0.0);
                Some(Color::srgb([part(1), part(2), part(3), 1.0]))
            }
            b"DRAUGHTING_PRE_DEFINED_COLOUR" | b"PRE_DEFINED_COLOUR" => {
                let color = match &*record.at(0).text()?.to_ascii_lowercase() {
                    "red" => [1.0, 0.0, 0.0, 1.0],
                    "green" => [0.0, 1.0, 0.0, 1.0],
                    "blue" => [0.0, 0.0, 1.0, 1.0],
                    "yellow" => [1.0, 1.0, 0.0, 1.0],
                    "magenta" => [1.0, 0.0, 1.0, 1.0],
                    "cyan" => [0.0, 1.0, 1.0, 1.0],
                    "black" => [0.0, 0.0, 0.0, 1.0],
                    "white" => [1.0; 4],
                    _ => return None,
                };
                Some(Color::srgb(color))
            }
            // A line's colour, not a face's.
            b"CURVE_STYLE"
            | b"POINT_STYLE"
            | b"SURFACE_STYLE_BOUNDARY"
            | b"SURFACE_STYLE_PARAMETER_LINE"
            | b"SURFACE_STYLE_SILHOUETTE" => None,
            _ if depth < CHAIN => (0..8)
                .flat_map(|at| record.at(at).entities())
                .find_map(|id| self.color(id, depth + 1)),
            _ => None,
        }
    }

    /// What a representation's numbers are in: its own context's units, else
    /// the file's first.
    fn units_of(&self, representation: Option<u64>) -> Units {
        let context = representation
            .and_then(|id| self.record(id))
            .and_then(|record| record.entity(2))
            .and_then(|id| self.units_in(id));
        context
            .or_else(|| {
                let all = self.file.of_name("GLOBAL_UNIT_ASSIGNED_CONTEXT");
                all.iter().find_map(|id| self.units_in(*id))
            })
            .unwrap_or(Units { length: 1e-3, angle: 1.0 })
    }

    fn units_in(&self, context: u64) -> Option<Units> {
        let record = self.record(context)?;
        let mut length = None;
        let mut angle = 1.0;
        for id in record.part("GLOBAL_UNIT_ASSIGNED_CONTEXT")?.first()?.entities() {
            let Some(unit) = self.record(id) else { continue };
            let Some(size) = self.unit_size(&unit, 0) else { continue };
            if unit.has("LENGTH_UNIT") {
                length = Some(size);
            } else if unit.has("PLANE_ANGLE_UNIT") {
                angle = size;
            }
        }
        length.map(|length| Units { length, angle })
    }

    /// A unit in metres or radians.
    fn unit_size(&self, unit: &Record, depth: usize) -> Option<f64> {
        if let Some(si) = unit.part("SI_UNIT") {
            let words: Vec<&[u8]> = si
                .iter()
                .filter_map(|value| if let Value::Word(word) = value { Some(*word) } else { None })
                .collect();
            let prefix = match words.len() {
                2 => words[0],
                _ => b"",
            };
            return Some(match prefix {
                b"KILO" => 1e3,
                b"HECTO" => 1e2,
                b"DECA" => 1e1,
                b"DECI" => 1e-1,
                b"CENTI" => 1e-2,
                b"MILLI" => 1e-3,
                b"MICRO" => 1e-6,
                b"NANO" => 1e-9,
                _ => 1.0,
            });
        }
        let converted = unit.part("CONVERSION_BASED_UNIT")?;
        let by = converted.get(1).and_then(Value::entity).and_then(|id| self.record(id));
        let size = by.filter(|_| depth < CHAIN).and_then(|by| {
            // A measure with a unit, plain or a part of a longer entity.
            let names =
                ["LENGTH_MEASURE_WITH_UNIT", "PLANE_ANGLE_MEASURE_WITH_UNIT", "MEASURE_WITH_UNIT"];
            let said = names.iter().find_map(|name| by.part(name))?;
            let inner = self.record(said.get(1)?.entity()?)?;
            Some(said.first()?.number()? * self.unit_size(&inner, depth + 1)?)
        });
        let named = || {
            Some(match &*converted.first()?.text()?.to_ascii_uppercase() {
                "INCH" => 0.0254,
                "FOOT" | "FEET" => 0.3048,
                "DEGREE" | "DEGREES" => std::f64::consts::PI / 180.0,
                _ => return None,
            })
        };
        size.filter(|size| size.is_finite() && *size > 0.0).or_else(named)
    }

    fn triple(&self, id: u64, name: &str) -> Option<V3> {
        let record = self.record(id)?;
        let list = record.part(name)?;
        let list = if record.name().is_empty() { list.first()? } else { list.get(1)? }.list()?;
        let at = |at: usize| list.get(at).and_then(Value::number).unwrap_or(0.0);
        let triple = [at(0), at(1), at(2)];
        triple.iter().all(|value| value.is_finite()).then_some(triple)
    }

    fn point(&self, id: u64) -> Option<V3> {
        self.triple(id, "CARTESIAN_POINT")
    }

    fn direction(&self, id: u64) -> Option<V3> {
        self.triple(id, "DIRECTION")
    }

    fn vector(&self, id: u64) -> Option<V3> {
        let record = self.record(id)?;
        let size = record.number(2).unwrap_or(1.0);
        Some(mul(unit(self.direction(record.entity(1)?)?)?, size))
    }

    /// An AXIS2_PLACEMENT_3D, or an axis with no x of its own.
    fn frame(&self, id: u64) -> Option<Frame> {
        let record = self.record(id)?;
        let o = self.point(record.entity(1)?)?;
        let direction = |at| record.entity(at).and_then(|id| self.direction(id));
        Some(Frame::new(o, direction(2).unwrap_or([0.0, 0.0, 1.0]), direction(3)))
    }

    fn points(&self, value: &Value) -> Option<Vec<V3>> {
        value.list()?.iter().map(|value| self.point(value.entity()?)).collect()
    }

    fn curve(&self, id: u64, depth: usize) -> Option<Curve> {
        if depth > CHAIN {
            return None;
        }
        let record = self.record(id)?;
        let size = |at: usize| record.number(at).filter(|size| *size > 0.0 && size.is_finite());
        Some(match record.name() {
            b"LINE" => Curve::Line {
                o: self.point(record.entity(1)?)?,
                d: self.vector(record.entity(2)?)?,
            },
            b"CIRCLE" => Curve::Circle { f: self.frame(record.entity(1)?)?, r: size(2)? },
            b"ELLIPSE" => {
                Curve::Ellipse { f: self.frame(record.entity(1)?)?, a: size(2)?, b: size(3)? }
            }
            b"HYPERBOLA" => {
                Curve::Hyperbola { f: self.frame(record.entity(1)?)?, a: size(2)?, b: size(3)? }
            }
            b"PARABOLA" => Curve::Parabola { f: self.frame(record.entity(1)?)?, focal: size(2)? },
            b"POLYLINE" => {
                let points = self.points(record.at(1))?;
                (points.len() > 1).then_some(Curve::Polyline(points))?
            }
            b"SURFACE_CURVE" | b"SEAM_CURVE" | b"INTERSECTION_CURVE" => {
                self.curve(record.entity(1)?, depth + 1)?
            }
            b"TRIMMED_CURVE" => {
                let basis = self.curve(record.entity(1)?, depth + 1)?;
                self.trimmed(basis, &record)?
            }
            b"COMPOSITE_CURVE"
            | b"BOUNDARY_CURVE"
            | b"OUTER_BOUNDARY_CURVE"
            | b"COMPOSITE_CURVE_ON_SURFACE" => {
                let mut pieces = Vec::new();
                for id in record.at(1).entities() {
                    let segment = self.record(id)?;
                    let own = self.curve(segment.entity(2)?, depth + 1)?;
                    let [a, b] = own.domain();
                    if !(b - a).is_finite() {
                        return None;
                    }
                    let (a, b) = if segment.at(1).is_true() { (a, b) } else { (b, a) };
                    pieces.push(Curve::Piece { of: Rc::new(own), a, b });
                }
                (!pieces.is_empty()).then_some(Curve::Chain(pieces))?
            }
            b"OFFSET_CURVE_3D" => Curve::Offset {
                of: Rc::new(self.curve(record.entity(1)?, depth + 1)?),
                by: record.number(2)?,
                about: self.direction(record.entity(4)?)?,
            },
            b"CURVE_REPLICA" => {
                let place = self.operator(record.entity(2)?)?;
                self.curve(record.entity(1)?, depth + 1)?.placed(&place)
            }
            _ => Curve::Nurbs(self.spline(&record)?),
        })
    }

    /// Between two of its parameters or two points of it.
    fn trimmed(&self, basis: Curve, record: &Record) -> Option<Curve> {
        let scale = match &basis {
            Curve::Circle { .. } | Curve::Ellipse { .. } => self.units.angle,
            _ => 1.0,
        };
        let end = |at: usize| {
            let list = record.at(at).list()?;
            let point = list.iter().find_map(|value| self.point(value.entity()?));
            let number = list.iter().find_map(Value::number).map(|number| number * scale);
            match (point, number) {
                (Some(point), None) => Some(basis.nearest(point)),
                (_, number) => number,
            }
        };
        let (mut a, mut b) = (end(2)?, end(3)?);
        let along = record.at(4).is_true();
        if let Some(period) = basis.period() {
            let far = if along { (b - a).rem_euclid(period) } else { -(a - b).rem_euclid(period) };
            let far =
                if far.abs() < 1e-9 * period { if along { period } else { -period } } else { far };
            b = a + far;
        } else if (b < a) == along {
            (a, b) = (b, a);
        }
        Some(Curve::Piece { of: Rc::new(basis), a, b })
    }

    /// A B-spline however its knots and weights are said.
    fn spline(&self, record: &Record) -> Option<Nurbs1> {
        // Where a plain entity has its name first, a part of a longer one
        // doesn't.
        let (said, skip) = match record.part("B_SPLINE_CURVE") {
            Some(said) => (said, 0),
            None => {
                let name = std::str::from_utf8(record.name()).ok()?;
                let is_one = name.starts_with("B_SPLINE_CURVE")
                    || matches!(name, "BEZIER_CURVE" | "UNIFORM_CURVE" | "QUASI_UNIFORM_CURVE");
                (record.part(name).filter(|_| is_one)?, 1)
            }
        };
        let degree = said.get(skip)?.number()? as usize;
        let points = self.points(said.get(skip + 1)?)?;
        let weights = match record.part("RATIONAL_B_SPLINE_CURVE") {
            Some(weights) => numbers(weights.first()?)?,
            None => vec![1.0; points.len()],
        };
        if weights.len() != points.len() {
            return None;
        }
        let knots = match record.part("B_SPLINE_CURVE_WITH_KNOTS") {
            Some(knots) => {
                let at = if skip == 1 { 6 } else { 0 };
                repeated(knots.get(at)?, knots.get(at + 1)?, points.len(), degree)?
            }
            None => even_knots(
                degree,
                points.len(),
                record.has("BEZIER_CURVE"),
                record.has("UNIFORM_CURVE"),
            )?,
        };
        let points = points.iter().zip(&weights).map(|(point, weight)| weighted(*point, *weight));
        Nurbs1::new(degree, knots, points.collect())
    }

    /// A move that may scale or mirror.
    fn operator(&self, id: u64) -> Option<Place> {
        let record = self.record(id)?;
        let name = "CARTESIAN_TRANSFORMATION_OPERATOR_3D";
        let said = record.part(name)?;
        // name, axis1, axis2, origin, scale, axis3: with `description`, or
        // without its name in a longer entity.
        let ids: Vec<u64> = said.iter().filter_map(Value::entity).collect();
        let origin = ids.iter().find_map(|id| self.point(*id))?;
        let axes: Vec<V3> = ids.iter().filter_map(|id| self.direction(*id)).collect();
        let scale = said.iter().find_map(Value::number).unwrap_or(1.0);
        let x = axes.first().copied().unwrap_or([1.0, 0.0, 0.0]);
        let y = axes.get(1).copied().unwrap_or([0.0, 1.0, 0.0]);
        let z = axes.get(2).copied().unwrap_or_else(|| super::geom::cross(x, y));
        let frame = Frame::new(origin, z, Some(x));
        let mirrored = super::geom::dot(frame.y, y) < 0.0;
        let place = Place::of(&frame);
        let [x, y, z] = place.columns.map(|column| mul(column, scale));
        Some(Place { columns: [x, if mirrored { mul(y, -1.0) } else { y }, z], o: origin })
    }

    /// A surface, and the part of it that is meant, where it says one.
    fn surface(&self, id: u64, depth: usize) -> Option<(Surface, Option<[[f64; 2]; 2]>)> {
        if depth > CHAIN {
            return None;
        }
        let record = self.record(id)?;
        let frame = || self.frame(record.entity(1)?);
        let size = |at: usize| record.number(at).filter(|size| size.is_finite());
        let surface = match record.name() {
            b"PLANE" => Surface::Plane(frame()?),
            b"CYLINDRICAL_SURFACE" => Surface::Cylinder { f: frame()?, r: size(2)? },
            b"CONICAL_SURFACE" => {
                let angle = size(3)? * self.units.angle;
                Surface::Cone { f: frame()?, r: size(2)?, slope: angle.tan() }
            }
            b"SPHERICAL_SURFACE" => Surface::Sphere { f: frame()?, r: size(2)? },
            b"TOROIDAL_SURFACE" | b"DEGENERATE_TOROIDAL_SURFACE" => {
                // The degenerate one says which skin it means.
                let inner = record.has("DEGENERATE_TOROIDAL_SURFACE") && !record.at(4).is_true();
                Surface::Torus { f: frame()?, r: size(2)?.abs(), tube: size(3)?, inner }
            }
            b"SURFACE_OF_LINEAR_EXTRUSION" => Surface::Extrusion {
                of: Rc::new(self.curve(record.entity(1)?, depth + 1)?),
                d: self.vector(record.entity(2)?)?,
            },
            b"SURFACE_OF_REVOLUTION" => Surface::Revolution {
                of: Rc::new(self.curve(record.entity(1)?, depth + 1)?),
                f: self.frame(record.entity(2)?)?,
            },
            b"OFFSET_SURFACE" => {
                let (of, window) = self.surface(record.entity(1)?, depth + 1)?;
                return Some((Surface::Offset { of: Rc::new(of), by: size(2)? }, window));
            }
            b"SURFACE_REPLICA" => {
                let (of, window) = self.surface(record.entity(1)?, depth + 1)?;
                let place = self.operator(record.entity(2)?)?;
                return Some((Surface::Placed { of: Rc::new(of), place }, window));
            }
            b"RECTANGULAR_TRIMMED_SURFACE" => {
                let (of, _) = self.surface(record.entity(1)?, depth + 1)?;
                let mut window = [[size(2)?, size(3)?], [size(4)?, size(5)?]];
                let angles = match &of {
                    Surface::Cylinder { .. }
                    | Surface::Cone { .. }
                    | Surface::Revolution { .. } => [self.units.angle, 1.0],
                    Surface::Sphere { .. } | Surface::Torus { .. } => [self.units.angle; 2],
                    _ => [1.0; 2],
                };
                for axis in 0..2 {
                    let [low, high] = window[axis].map(|value| value * angles[axis]);
                    window[axis] = match of.periods()[axis] {
                        Some(period) if high <= low => [low, high + period],
                        _ => [low.min(high), low.max(high)],
                    };
                }
                return Some((of, Some(window)));
            }
            _ => self.spline_surface(&record)?,
        };
        Some((surface, None))
    }

    fn spline_surface(&self, record: &Record) -> Option<Surface> {
        let (said, skip) = match record.part("B_SPLINE_SURFACE") {
            Some(said) => (said, 0),
            None => {
                let name = std::str::from_utf8(record.name()).ok()?;
                let is_one = name.starts_with("B_SPLINE_SURFACE")
                    || matches!(
                        name,
                        "BEZIER_SURFACE" | "UNIFORM_SURFACE" | "QUASI_UNIFORM_SURFACE"
                    );
                (record.part(name).filter(|_| is_one)?, 1)
            }
        };
        let degrees = [said.get(skip)?.number()? as usize, said.get(skip + 1)?.number()? as usize];
        let rows: Vec<Vec<V3>> = said
            .get(skip + 2)?
            .list()?
            .iter()
            .map(|row| self.points(row))
            .collect::<Option<_>>()?;
        let across = rows.first()?.len();
        if rows.iter().any(|row| row.len() != across) {
            return None;
        }
        let counts = [rows.len(), across];
        let weights: Vec<f64> = match record.part("RATIONAL_B_SPLINE_SURFACE") {
            Some(weights) => {
                let rows = weights.first()?.list()?.iter().map(numbers);
                rows.collect::<Option<Vec<_>>>()?.concat()
            }
            None => vec![1.0; counts[0] * across],
        };
        if weights.len() != counts[0] * across {
            return None;
        }
        let knots = match record.part("B_SPLINE_SURFACE_WITH_KNOTS") {
            Some(knots) => {
                let at = if skip == 1 { 8 } else { 0 };
                [
                    repeated(knots.get(at)?, knots.get(at + 2)?, counts[0], degrees[0])?,
                    repeated(knots.get(at + 1)?, knots.get(at + 3)?, counts[1], degrees[1])?,
                ]
            }
            None => {
                let (bezier, uniform) =
                    (record.has("BEZIER_SURFACE"), record.has("UNIFORM_SURFACE"));
                [
                    even_knots(degrees[0], counts[0], bezier, uniform)?,
                    even_knots(degrees[1], counts[1], bezier, uniform)?,
                ]
            }
        };
        let points =
            rows.iter().flatten().zip(&weights).map(|(point, weight)| weighted(*point, *weight));
        Nurbs2::new(degrees, knots, points.collect(), across).map(Surface::Nurbs)
    }

    /// Faces of a solid, a shell, a set of shells or a set of surfaces.
    fn body(&self, id: u64) -> Result<(Body, usize)> {
        let mut shaping =
            Shaping { step: self, body: Body::default(), edges: HashMap::new(), missing: 0 };
        shaping.item(id, true, 0)?;
        Ok((shaping.body, shaping.missing))
    }
}

fn numbers(value: &Value) -> Option<Vec<f64>> {
    value.list()?.iter().map(Value::number).collect()
}

/// Knots said once each with how often they count.
fn repeated(times: &Value, knots: &Value, points: usize, degree: usize) -> Option<Vec<f64>> {
    let (times, knots) = (numbers(times)?, numbers(knots)?);
    let count = points.checked_add(degree)?.checked_add(1)?;
    let mut out = Vec::with_capacity(count.min(1 << 20));
    for (times, knot) in times.iter().zip(&knots) {
        if out.len() + *times as usize > count {
            return None;
        }
        out.extend(std::iter::repeat_n(*knot, *times as usize));
    }
    (times.len() == knots.len()).then_some(out)
}

fn even_knots(degree: usize, points: usize, bezier: bool, uniform: bool) -> Option<Vec<f64>> {
    if degree == 0 || points <= degree || degree > 100 {
        return None;
    }
    let last = points - degree;
    Some(
        (0..points + degree + 1)
            .map(|at| {
                if uniform {
                    at as f64 - degree as f64
                } else if bezier {
                    (at.saturating_sub(1) / degree).min((points - 1) / degree) as f64
                } else {
                    at.saturating_sub(degree).min(last) as f64
                }
            })
            .collect(),
    )
}

/// One body's faces and edges in the making.
struct Shaping<'a> {
    step: &'a Step<'a>,
    body: Body,
    edges: HashMap<u64, usize>,
    missing: usize,
}

impl Shaping<'_> {
    /// Whatever `id` is that has faces. `same`: whether they face out.
    fn item(&mut self, id: u64, same: bool, depth: usize) -> Result<()> {
        self.step.job.check()?;
        let Some(record) = self.step.record(id).filter(|_| depth < CHAIN) else {
            self.missing += 1;
            return Ok(());
        };
        match record.name() {
            b"MANIFOLD_SOLID_BREP" | b"FACETED_BREP" => self.each(record.at(1), same, depth),
            b"BREP_WITH_VOIDS" => {
                self.each(record.at(1), same, depth)?;
                self.each(record.at(2), same, depth)
            }
            b"CLOSED_SHELL"
            | b"OPEN_SHELL"
            | b"CONNECTED_FACE_SET"
            | b"SHELL_BASED_SURFACE_MODEL"
            | b"FACE_BASED_SURFACE_MODEL"
            | b"GEOMETRIC_SET"
            | b"GEOMETRIC_CURVE_SET"
            | b"CONNECTED_FACE_SUB_SET" => self.each(record.at(1), same, depth),
            b"ORIENTED_CLOSED_SHELL" | b"ORIENTED_OPEN_SHELL" => {
                self.each(record.at(2), same == record.at(3).is_true(), depth)
            }
            b"ADVANCED_FACE" | b"FACE_SURFACE" => {
                self.face(id, &record, same);
                Ok(())
            }
            b"ORIENTED_FACE" => self.each(record.at(2), same == record.at(3).is_true(), depth),
            b"" if record.has("MANIFOLD_SOLID_BREP") => {
                // FACETED_BREP and its like as parts of one entity.
                match record.part("MANIFOLD_SOLID_BREP").and_then(|said| said.first()) {
                    Some(shell) => self.each(shell, same, depth),
                    None => Ok(()),
                }
            }
            // Lines and points of a set.
            b"TRIMMED_CURVE"
            | b"COMPOSITE_CURVE"
            | b"POLYLINE"
            | b"CARTESIAN_POINT"
            | b"LINE"
            | b"CIRCLE"
            | b"ELLIPSE"
            | b"B_SPLINE_CURVE_WITH_KNOTS"
            | b"AXIS2_PLACEMENT_3D" => Ok(()),
            b"CURVE_BOUNDED_SURFACE" => {
                self.bounded(id, &record, same);
                Ok(())
            }
            _ => {
                if let Some((surface, window)) = self.step.surface(id, 0) {
                    let color = self.step.colors.get(&id).copied();
                    self.body.faces.push(Face { surface, same, loops: Vec::new(), window, color });
                }
                Ok(())
            }
        }
    }

    fn each(&mut self, value: &Value, same: bool, depth: usize) -> Result<()> {
        for id in value.entities() {
            self.item(id, same, depth + 1)?;
            self.step.job.limits.check_triangles(self.body.faces.len())?;
        }
        Ok(())
    }

    fn face(&mut self, id: u64, record: &Record, same: bool) {
        let surface = record.entity(2).and_then(|id| self.step.surface(id, 0));
        let Some((surface, window)) = surface else {
            self.missing += 1;
            return;
        };
        let mut loops = Vec::new();
        for bound in record.at(1).entities() {
            match self.bound(bound) {
                Some(Some(points)) => loops.push(points),
                Some(None) => {}
                None => {
                    self.missing += 1;
                    return;
                }
            }
        }
        let window = window.filter(|_| loops.is_empty());
        self.body.faces.push(Face {
            surface,
            same: same == record.at(3).is_true(),
            loops,
            window,
            color: self.step.colors.get(&id).copied(),
        });
    }

    /// A bound's loop; `Some(None)` for one that is only a point.
    fn bound(&mut self, id: u64) -> Option<Option<Loop>> {
        let record = self.step.record(id)?;
        let edges = self.step.record(record.entity(1)?)?;
        match edges.name() {
            b"POLY_LOOP" => self.step.points(edges.at(1)).map(|points| Some(Loop::Points(points))),
            b"VERTEX_LOOP" => Some(None),
            _ => {
                let mut out = Vec::new();
                for id in edges.at(1).entities() {
                    let oriented = self.step.record(id)?;
                    let (edge, along) = match oriented.name() {
                        b"ORIENTED_EDGE" => (oriented.entity(3)?, oriented.at(4).is_true()),
                        _ => (id, true),
                    };
                    out.push((self.edge(edge)?, along));
                }
                if !record.at(2).is_true() {
                    out.reverse();
                    out.iter_mut().for_each(|(_, along)| *along = !*along);
                }
                (!out.is_empty()).then_some(Some(Loop::Edges(out)))
            }
        }
    }

    fn vertex(&self, id: u64) -> Option<V3> {
        self.step.point(self.step.record(id)?.entity(1)?)
    }

    fn edge(&mut self, id: u64) -> Option<usize> {
        if let Some(known) = self.edges.get(&id) {
            return Some(*known);
        }
        let record = self.step.record(id)?;
        let (start, end) = (self.vertex(record.entity(1)?)?, self.vertex(record.entity(2)?)?);
        let along = record.at(4).is_true();
        // A curve that can't be read is a straight line, where its ends
        // aren't one.
        let curve = record.entity(3).and_then(|id| self.step.curve(id, 0));
        let curve = match curve {
            Some(curve) => curve,
            None if distance(start, end) > 0.0 => {
                Curve::Line { o: start, d: super::geom::sub(end, start) }
            }
            None => return None,
        };
        let number = self.body.edges.len();
        self.body.edges.push(Edge::between(curve, start, end, along));
        self.edges.insert(id, number);
        Some(number)
    }

    /// CURVE_BOUNDED_SURFACE: a surface within curves on it.
    fn bounded(&mut self, id: u64, record: &Record, same: bool) {
        let step = self.step;
        let Some((surface, window)) = record.entity(1).and_then(|id| step.surface(id, 0)) else {
            self.missing += 1;
            return;
        };
        let mut loops = Vec::new();
        for id in record.at(2).entities() {
            let Some(curve) = step.curve(id, 0) else { continue };
            let range = curve.domain();
            if (range[1] - range[0]).is_finite() {
                loops.push(Loop::Edges(vec![(self.body.edges.len(), true)]));
                self.body.edges.push(Edge { curve, range, ends: None });
            }
        }
        let window = window.filter(|_| loops.is_empty());
        let color = step.colors.get(&id).copied();
        self.body.faces.push(Face { surface, same, loops, window, color });
    }
}

/// What a product's shapes are made of, and what stands in it.
#[derive(Debug, Clone, Default)]
struct Product {
    name: String,
    /// Its shape representations, those they are said to be the same as too.
    shapes: Vec<u64>,
    children: Vec<(u64, Place, Option<Color>)>,
}

struct Assembly<'a> {
    step: Step<'a>,
    drawing: Drawing<'a>,
    file_unit: f64,
    /// Bodies already made, by entity: the mesh, and its own name and colour.
    bodies: HashMap<u64, Option<(usize, String, Option<Color>)>>,
    /// Products and representations visited: a file may name each other over
    /// and over.
    steps: usize,
}

const BODIES: [&[u8]; 6] = [
    b"MANIFOLD_SOLID_BREP",
    b"BREP_WITH_VOIDS",
    b"FACETED_BREP",
    b"SHELL_BASED_SURFACE_MODEL",
    b"FACE_BASED_SURFACE_MODEL",
    b"GEOMETRIC_SET",
];

impl Assembly<'_> {
    fn build(&mut self) -> Result<()> {
        let products = self.products();
        let children: HashSet<u64> = products
            .values()
            .flat_map(|product| product.children.iter().map(|child| child.0))
            .collect();
        let mut roots: Vec<u64> =
            products.keys().filter(|id| !children.contains(id)).copied().collect();
        roots.sort_unstable();
        for root in roots {
            self.product(&products, root, &Place::NONE, None, 0)?;
        }
        if !self.drawing.is_empty() {
            return Ok(());
        }
        // Shapes no product names: each representation, then each body.
        for name in [
            "ADVANCED_BREP_SHAPE_REPRESENTATION",
            "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
            "FACETED_BREP_SHAPE_REPRESENTATION",
            "GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION",
            "SHAPE_REPRESENTATION",
        ] {
            for id in self.step.file.of_name(name) {
                self.representation(*id, "", &Place::NONE, None, 0)?;
            }
        }
        if !self.drawing.is_empty() {
            return Ok(());
        }
        for name in BODIES.iter().chain(&[&b"CLOSED_SHELL"[..], b"OPEN_SHELL"]) {
            for id in self.step.file.of_name(std::str::from_utf8(name).unwrap_or_default()) {
                self.place(*id, "", &Place::NONE, None)?;
            }
            if !self.drawing.is_empty() {
                return Ok(());
            }
        }
        Ok(())
    }

    fn products(&self) -> HashMap<u64, Product> {
        let file = self.step.file;
        let mut out: HashMap<u64, Product> = HashMap::new();
        for name in ["PRODUCT_DEFINITION", "PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS"] {
            for id in file.of_name(name) {
                out.insert(*id, Product { name: self.product_name(*id), ..Product::default() });
            }
        }
        // Representations that are one another: a product's shape and its
        // solids' own.
        let mut same: HashMap<u64, Vec<u64>> = HashMap::new();
        for name in ["SHAPE_REPRESENTATION_RELATIONSHIP", "REPRESENTATION_RELATIONSHIP"] {
            for id in file.of_name(name) {
                let Some(record) = file.record(*id) else { continue };
                if let (Some(a), Some(b)) = (record.entity(2), record.entity(3)) {
                    same.entry(a).or_default().push(b);
                    same.entry(b).or_default().push(a);
                }
            }
        }
        // What each definition's shape is of: a product, or its use in another.
        let shape_of: HashMap<u64, u64> = ["PRODUCT_DEFINITION_SHAPE", "PROPERTY_DEFINITION"]
            .iter()
            .flat_map(|name| file.of_name(name))
            .filter_map(|id| Some((*id, file.record(*id)?.entity(2)?)))
            .collect();
        for id in file.of_name("SHAPE_DEFINITION_REPRESENTATION") {
            let Some(record) = file.record(*id) else { continue };
            let product = record.entity(0).and_then(|shape| shape_of.get(&shape));
            if let (Some(product), Some(shape)) =
                (product.and_then(|id| out.get_mut(id)), record.entity(1))
            {
                let mut all = vec![shape];
                let mut at = 0;
                while at < all.len() && all.len() < 1000 {
                    for other in same.get(&all[at]).map_or(&[][..], Vec::as_slice) {
                        if !all.contains(other) {
                            all.push(*other);
                        }
                    }
                    at += 1;
                }
                product.shapes.extend(all);
            }
        }
        // Where each use stands.
        let mut stands: HashMap<u64, (u64, Option<u64>)> = HashMap::new();
        for id in file.of_name("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION") {
            let Some(record) = file.record(*id) else { continue };
            if let (Some(relation), Some(shape)) = (record.entity(0), record.entity(1))
                && let Some(usage) = shape_of.get(&shape)
            {
                stands.insert(*usage, (relation, Some(shape)));
            }
        }
        for id in file.of_name("NEXT_ASSEMBLY_USAGE_OCCURRENCE") {
            let Some(record) = file.record(*id) else { continue };
            let (Some(parent), Some(child)) = (record.entity(3), record.entity(4)) else {
                continue;
            };
            let shapes = |id: u64| out.get(&id).map_or(&[][..], |product| &product.shapes);
            let place = stands
                .get(id)
                .and_then(|(relation, _)| self.stand(*relation, shapes(child), shapes(parent)));
            let color = stands
                .get(id)
                .and_then(|(_, shape)| *shape)
                .and_then(|shape| self.step.colors.get(&shape))
                .copied();
            if out.contains_key(&child)
                && let Some(parent) = out.get_mut(&parent)
            {
                parent.children.push((child, place.unwrap_or(Place::NONE), color));
            }
        }
        out
    }

    /// The product a definition is of, by its name or its number.
    fn product_name(&self, definition: u64) -> String {
        let file = self.step.file;
        let follow = |id: u64| file.record(id)?.entity(2);
        let product = follow(definition).and_then(follow).and_then(|product| file.record(product));
        let Some(product) = product else { return String::new() };
        let said = |at: usize| product.at(at).text().map(|text| text.trim().to_owned());
        said(1).filter(|name| !name.is_empty()).or_else(|| said(0)).unwrap_or_default()
    }

    /// Where a relation puts the child: from its representation's axes to
    /// those in the parent's.
    fn stand(&self, relation: u64, child: &[u64], parent: &[u64]) -> Option<Place> {
        let file = self.step.file;
        let record = file.record(relation)?;
        let related = record.part("REPRESENTATION_RELATIONSHIP")?;
        let ends = [related.get(2)?.entity()?, related.get(3)?.entity()?];
        let moved = "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION";
        let by_id = record.part(moved)?.first()?.entity()?;
        let by = file.record(by_id)?;
        // Which end is the child's: by what the file says it is, else the
        // first.
        let turned = child.contains(&ends[1]) && !child.contains(&ends[0])
            || parent.contains(&ends[0]) && !parent.contains(&ends[1]);
        let scales = ends.map(|end| self.step.units_of(Some(end)).length / self.file_unit);
        if by.name() != b"ITEM_DEFINED_TRANSFORMATION" {
            let operator = self.step.operator(by_id)?;
            return if turned { operator.inverse() } else { Some(operator) };
        }
        let frames = [by.entity(2)?, by.entity(3)?].map(|id| self.step.frame(id));
        let place = |at: usize| {
            let frame = frames[at]?;
            let place = Place::of(&frame);
            Some(Place { o: mul(place.o, scales[at]), ..place })
        };
        let (from, to) = (place(0)?, place(1)?);
        if turned { Some(from.after(&to.inverse()?)) } else { Some(to.after(&from.inverse()?)) }
    }

    fn count(&mut self, depth: usize) -> Result<()> {
        self.steps += 1;
        self.drawing.job.every(self.steps)?;
        let limits = self.drawing.job.limits;
        if depth > limits.depth {
            return Err(Error::too_large(
                "This STEP file is damaged: its assemblies are too deep, or stand in themselves.",
            ));
        }
        limits.check_instances(self.steps / 10)
    }

    fn product(
        &mut self,
        products: &HashMap<u64, Product>,
        id: u64,
        place: &Place,
        color: Option<Color>,
        depth: usize,
    ) -> Result<()> {
        self.count(depth)?;
        let Some(product) = products.get(&id) else { return Ok(()) };
        for shape in &product.shapes {
            self.representation(*shape, &product.name, place, color, depth)?;
        }
        for (child, stands, own) in &product.children {
            self.product(products, *child, &place.after(stands), color.or(*own), depth + 1)?;
        }
        Ok(())
    }

    fn representation(
        &mut self,
        id: u64,
        name: &str,
        place: &Place,
        color: Option<Color>,
        depth: usize,
    ) -> Result<()> {
        self.count(depth)?;
        let Some(record) = self.step.record(id) else { return Ok(()) };
        // A representation as parts of one entity has its items in one.
        let items = match record.part("REPRESENTATION") {
            Some(said) => said.get(1).map(Value::entities),
            None => Some(record.at(1).entities()),
        };
        let units = self.step.units_of(Some(id));
        self.step.units = units;
        let scale = units.length / self.file_unit;
        let place = if (scale - 1.0).abs() > 1e-9 {
            let scaled = Place { columns: Place::NONE.columns.map(|c| mul(c, scale)), o: [0.0; 3] };
            place.after(&scaled)
        } else {
            *place
        };
        let color = color.or_else(|| self.step.colors.get(&id).copied());
        for item in items.unwrap_or_default() {
            let Some(record) = self.step.record(item) else { continue };
            if record.name() == b"MAPPED_ITEM" {
                let map = record.entity(1).and_then(|id| self.step.record(id));
                let (Some(map), Some(target)) = (map, record.entity(2)) else { continue };
                let origin = map.entity(0).and_then(|id| self.step.frame(id));
                let to = match self.step.frame(target) {
                    Some(frame) => Some(Place::of(&frame)),
                    None => self.step.operator(target),
                };
                let from = origin.and_then(|frame| Place::of(&frame).inverse());
                let (Some(to), Some(from), Some(mapped)) = (to, from, map.entity(1)) else {
                    continue;
                };
                let own = color.or_else(|| self.step.colors.get(&item).copied());
                self.representation(mapped, name, &place.after(&to.after(&from)), own, depth + 1)?;
                self.step.units = units;
            } else if BODIES.contains(&record.name()) || record.has("MANIFOLD_SOLID_BREP") {
                self.place(item, name, &place, color)?;
            }
        }
        Ok(())
    }

    fn place(&mut self, id: u64, product: &str, place: &Place, color: Option<Color>) -> Result<()> {
        if !self.bodies.contains_key(&id) {
            let made = self.make(id)?;
            self.bodies.insert(id, made);
        }
        let Some(Some((mesh, own, own_color))) = self.bodies.get(&id) else { return Ok(()) };
        let name = if product.is_empty() { own.clone() } else { product.to_owned() };
        self.drawing.place(*mesh, &name, own, place, color.or(*own_color));
        Ok(())
    }

    fn make(&mut self, id: u64) -> Result<Option<(usize, String, Option<Color>)>> {
        let (body, missing) = self.step.body(id)?;
        self.drawing.missing += missing;
        let Some(mesh) = self.drawing.body(&body)? else { return Ok(None) };
        let record = self.step.record(id).unwrap_or_default();
        let name = record.at(0).text().unwrap_or_default().trim().to_owned();
        let name = if name.eq_ignore_ascii_case("none") { String::new() } else { name };
        // A solid's colour may be on its shell.
        let shells = record.at(1).entities();
        let color = std::iter::once(&id).chain(&shells).find_map(|id| self.step.colors.get(id));
        Ok(Some((mesh, name, color.copied())))
    }
}
