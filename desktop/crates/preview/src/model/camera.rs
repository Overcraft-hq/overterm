//! Where a model is looked at from: around a point, up staying up. The scene
//! it looks at has Z up, whichever axis the file's is ([`super::Scene`]).

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use overterm_model3d::Bounds;

use super::vector::V3;
use super::vector::f64s::{add, cross, dot, scale};

/// The views a button goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Isometric,
    Front,
    Top,
    Right,
}

impl View {
    pub const ALL: [Self; 4] = [Self::Isometric, Self::Front, Self::Top, Self::Right];

    pub fn title(self) -> &'static str {
        match self {
            Self::Isometric => "Isometric",
            Self::Front => "Front",
            Self::Top => "Top",
            Self::Right => "Right",
        }
    }

    /// What a camera there sees, after "seen".
    pub fn words(self) -> &'static str {
        match self {
            Self::Isometric => "from a corner",
            Self::Front => "from the front",
            Self::Top => "from the top",
            Self::Right => "from the right",
        }
    }

    /// Around the up axis, and up from the ground.
    fn angles(self) -> (f64, f64) {
        match self {
            Self::Isometric => (FRAC_PI_4, isometric_rise()),
            Self::Front => (0.0, 0.0),
            Self::Top => (0.0, FRAC_PI_2),
            Self::Right => (FRAC_PI_2, 0.0),
        }
    }
}

fn isometric_rise() -> f64 {
    (1.0 / 3f64.sqrt()).asin()
}

/// Up to down, in perspective: long enough to look like a photograph of a
/// part.
const ANGLE: f64 = 30.0 * PI / 180.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Radians: around the up axis, 0 from the front; and up from the ground.
    pub turn: f64,
    pub rise: f64,
    pub target: V3,
    /// Half of what the view shows from top to bottom at the target.
    pub half: f64,
    pub is_orthographic: bool,
}

impl Default for Camera {
    fn default() -> Self {
        let (turn, rise) = View::Isometric.angles();
        Self { turn, rise, target: [0.0; 3], half: 1.0, is_orthographic: false }
    }
}

/// To its right, up, and towards whoever looks.
#[derive(Debug, Clone, Copy)]
pub struct Axes {
    pub right: V3,
    pub up: V3,
    pub back: V3,
}

impl Camera {
    /// Half of the view's height for each unit of distance.
    pub fn slope() -> f64 {
        (ANGLE / 2.0).tan()
    }

    pub fn distance(&self) -> f64 {
        self.half / Self::slope()
    }

    pub fn axes(&self) -> Axes {
        let (turn, rise) = (self.turn.sin_cos(), self.rise.sin_cos());
        let back = [turn.0 * rise.1, -turn.1 * rise.1, rise.0];
        let right = [turn.1, turn.0, 0.0];
        Axes { right, up: cross(back, right), back }
    }

    pub fn eye(&self) -> V3 {
        add(self.target, scale(self.axes().back, self.distance()))
    }

    pub fn look(&mut self, view: View) {
        (self.turn, self.rise) = view.angles();
    }

    /// Which of the standard views this is, if one.
    pub fn view(&self) -> Option<View> {
        View::ALL.into_iter().find(|view| {
            let (turn, rise) = view.angles();
            let off = turn - self.turn;
            (rise - self.rise).abs() < 0.002 && off.sin().abs() < 0.002 && off.cos() > 0.0
        })
    }

    /// By a drag of so many pixels in a view so high: its height is half way
    /// round.
    pub fn orbit(&mut self, x: f64, y: f64, height: f64) {
        if height > 0.0 && x.is_finite() && y.is_finite() {
            self.turn = (self.turn - x / height * PI + PI).rem_euclid(2.0 * PI) - PI;
            self.rise = (self.rise + y / height * PI).clamp(-FRAC_PI_2, FRAC_PI_2);
        }
    }

    /// By a drag of so many pixels: what is under the pointer stays there.
    pub fn pan(&mut self, x: f64, y: f64, height: f64) {
        if height > 0.0 && x.is_finite() && y.is_finite() {
            let Axes { right, up, .. } = self.axes();
            let pixel = 2.0 * self.half / height;
            self.target = add(self.target, scale(right, -x * pixel));
            self.target = add(self.target, scale(up, y * pixel));
        }
    }

    /// `factor` above 1 comes nearer. What is at `at` stays there: from the
    /// middle, in halves of the view's height, up being more.
    pub fn zoom(&mut self, factor: f64, at: [f64; 2], radius: f64) {
        if !(factor.is_finite() && factor > 0.0 && radius > 0.0) {
            return;
        }
        let half = (self.half / factor).clamp(radius * 1e-4, radius * 20.0);
        let Axes { right, up, .. } = self.axes();
        let moved = add(scale(right, at[0]), scale(up, at[1]));
        self.target = add(self.target, scale(moved, self.half - half));
        self.half = half;
    }

    /// So that all of `bounds` shows, from where it is looked at now, in a
    /// view `aspect` times as wide as it is high.
    pub fn fit(&mut self, bounds: &Bounds, aspect: f64) {
        let Axes { right, up, back } = self.axes();
        let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 1.0 };
        let seen = corners(bounds).map(|at| [dot(at, right), dot(at, up), dot(at, back)]);
        // The middle of what is seen, not of the box: a corner towards the eye
        // takes more room than one away from it.
        let middle = [0, 1, 2].map(|axis| {
            let ends = seen.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |ends, at| {
                (ends.0.min(at[axis]), ends.1.max(at[axis]))
            });
            (ends.0 + ends.1) / 2.0
        });
        self.target =
            add(add(scale(right, middle[0]), scale(up, middle[1])), scale(back, middle[2]));
        let need = seen.iter().fold(0f64, |need, at| {
            let (x, y) = ((at[0] - middle[0]).abs() / aspect, (at[1] - middle[1]).abs());
            let towards =
                if self.is_orthographic { 0.0 } else { (at[2] - middle[2]) * Self::slope() };
            need.max(x.max(y) + towards)
        });
        self.half = if need > 1e-20 { need * 1.12 } else { 1.0 };
    }

    /// For a screen reader.
    pub fn words(&self) -> String {
        match self.view() {
            Some(view) => format!("seen {}", view.words()),
            None => "seen at an angle".to_owned(),
        }
    }

    /// The line through a place of the view, given as [`Camera::zoom`]'s: a
    /// point of it, and its way into the scene.
    pub fn ray(&self, at: [f64; 2]) -> (V3, V3) {
        let Axes { right, up, back } = self.axes();
        let off = add(scale(right, at[0]), scale(up, at[1]));
        if self.is_orthographic {
            (add(self.eye(), scale(off, self.half)), scale(back, -1.0))
        } else {
            (self.eye(), add(scale(off, Self::slope()), scale(back, -1.0)))
        }
    }
}

pub(super) fn corners(bounds: &Bounds) -> [V3; 8] {
    std::array::from_fn(|corner| {
        [0, 1, 2].map(|axis| {
            let end = if corner >> axis & 1 == 0 { bounds.min } else { bounds.max };
            f64::from(end[axis])
        })
    })
}

/// The ground's lines: 1, 2 or 5 of the file's units, or ten times or a tenth
/// of that, about ten across the part.
pub fn grid_step(size: f64) -> f64 {
    if !(size.is_finite() && size > 0.0) {
        return 1.0;
    }
    let rough = size / 10.0;
    let power = 10f64.powf(rough.log10().floor());
    let first = rough / power;
    let step = match first {
        _ if first < 1.5 => 1.0,
        _ if first < 3.5 => 2.0,
        _ if first < 7.5 => 5.0,
        _ => 10.0,
    };
    step * power
}
