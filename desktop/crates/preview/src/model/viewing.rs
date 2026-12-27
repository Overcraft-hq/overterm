//! What a person has done to a model that is shown: where they look from,
//! what they hid, what is drawn over it. Kept when the file is written again.

use std::sync::Arc;

use super::camera::{Camera, View};
use super::draw::Style;
use super::facts;
use super::scene::Scene;

#[derive(Clone)]
pub struct Viewing {
    pub scene: Arc<Scene>,
    pub camera: Camera,
    /// One a part.
    pub hidden: Vec<bool>,
    pub edges: bool,
    pub wireframe: bool,
    pub grid: bool,
    pub shows_parts: bool,
    /// The file's size.
    pub bytes: u64,
    /// As it was fitted: it is again when the view changes its shape.
    is_fitted: bool,
    /// A person looks from where they chose. Written again, the file is seen
    /// from there: a camera that moved would hide what changed.
    is_touched: bool,
    /// The view's width for one of its height.
    aspect: f64,
}

impl Viewing {
    pub fn new(scene: Arc<Scene>, bytes: u64) -> Self {
        let mut viewing = Self {
            camera: Camera::default(),
            hidden: vec![false; scene.parts.len()],
            edges: scene.is_plainly_edged(),
            wireframe: false,
            grid: true,
            shows_parts: scene.parts.len() > 1,
            bytes,
            is_fitted: true,
            is_touched: false,
            aspect: 1.0,
            scene,
        };
        viewing.fit_quietly();
        viewing
    }

    /// The file was written again: from the same place, with the same parts
    /// hidden as far as they are still there.
    pub fn replace(&mut self, scene: Arc<Scene>, bytes: u64) {
        let before = std::mem::replace(&mut self.scene, scene);
        let was_hidden = |at: usize, name: &str| {
            self.hidden.get(at) == Some(&true) && before.parts[at].name == name
        };
        let hidden: Vec<bool> = self
            .scene
            .parts
            .iter()
            .enumerate()
            .map(|(at, part)| was_hidden(at, &part.name))
            .collect();
        self.hidden = hidden;
        self.bytes = bytes;
        if before.parts.len() <= 1 && self.scene.parts.len() > 1 {
            self.shows_parts = true;
        }
        if !self.is_touched {
            self.fit_quietly();
        }
    }

    /// All that isn't hidden, whole.
    pub fn fit(&mut self) {
        self.fit_quietly();
        self.is_touched = true;
    }

    fn fit_quietly(&mut self) {
        let shown = facts::shown(&self.scene, &self.hidden);
        let bounds = shown.map_or(self.scene.bounds, |bounds| self.scene.standing(bounds));
        self.camera.fit(&bounds, self.aspect);
        self.is_fitted = true;
    }

    /// The view has another shape. Whether that changed what is looked at.
    pub fn set_aspect(&mut self, aspect: f64) -> bool {
        if !(aspect.is_finite() && aspect > 0.0) || aspect == self.aspect {
            return false;
        }
        self.aspect = aspect;
        if self.is_fitted {
            self.fit_quietly();
        }
        self.is_fitted
    }

    pub fn look(&mut self, view: View) {
        self.camera.look(view);
        self.fit();
    }

    pub fn toggle_projection(&mut self) {
        self.camera.is_orthographic = !self.camera.is_orthographic;
        self.is_touched = true;
    }

    /// By a drag of so many pixels in a view so high.
    pub fn orbit(&mut self, x: f64, y: f64, height: f64) {
        self.camera.orbit(x, y, height);
        self.moved();
    }

    pub fn pan(&mut self, x: f64, y: f64, height: f64) {
        self.camera.pan(x, y, height);
        self.moved();
    }

    /// `at` stays where it is: [`Camera::zoom`]'s.
    pub fn zoom(&mut self, factor: f64, at: [f64; 2]) {
        self.camera.zoom(factor, at, self.scene.radius());
        self.moved();
    }

    fn moved(&mut self) {
        self.is_fitted = false;
        self.is_touched = true;
    }

    pub fn is_edged(&self) -> bool {
        self.edges && !self.wireframe
    }

    /// The edges aren't drawn over a wireframe: asked for them, it goes.
    pub fn toggle_edges(&mut self) {
        if self.wireframe {
            self.wireframe = false;
            self.edges = true;
        } else {
            self.edges = !self.edges;
        }
    }

    pub fn toggle_part(&mut self, part: usize) {
        if let Some(hidden) = self.hidden.get_mut(part) {
            *hidden = !*hidden;
        }
    }

    /// This part and no other; all of them if it was alone already.
    pub fn show_only(&mut self, part: usize) {
        let is_alone = self.hidden.iter().enumerate().all(|(at, hidden)| *hidden != (at == part));
        for (at, hidden) in self.hidden.iter_mut().enumerate() {
            *hidden = !is_alone && at != part;
        }
    }

    pub fn show_all(&mut self) {
        self.hidden.fill(false);
    }

    pub fn has_hidden(&self) -> bool {
        self.hidden.contains(&true)
    }

    /// The part at a place of the view, given as [`Camera::zoom`]'s.
    pub fn part_at(&self, at: [f64; 2]) -> Option<usize> {
        self.scene.part_at(self.camera.ray(at), &self.hidden)
    }

    pub fn style(&self, ground: [u8; 3], is_dark: bool, scale: f32) -> Style {
        Style {
            ground,
            is_dark,
            edges: self.is_edged(),
            wireframe: self.wireframe,
            grid: self.grid.then(|| facts::grid(&self.scene)),
            scale,
            hidden: self.hidden.clone(),
        }
    }

    pub fn line(&self) -> String {
        facts::line(&self.scene, &self.hidden, self.grid, self.bytes)
    }

    pub fn spoken(&self, name: &str) -> String {
        facts::spoken(name, &self.scene, &self.hidden, &self.camera)
    }
}
