//! The sidebar: whether it is there, which of its panels shows, and how wide
//! that is. The rail of icons beside the panel stays when the panel goes.

/// The panel's width, without the rail's.
pub const NARROWEST: f32 = 176.0;
const USUAL: f32 = 216.0;
const WIDEST: f32 = 520.0;
/// What a panel leaves of the window to what is beside it.
const BESIDE: f32 = 260.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Sidebar {
    pub is_open: bool,
    /// The panel shown last, by its name in the program. None: the first.
    pub panel: Option<String>,
    /// Put away by its own icon; only the rail is left.
    pub is_put_away: bool,
    /// As the person dragged it. [`width`](Self::width) is what it is.
    pub wanted: f32,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self { is_open: true, panel: None, is_put_away: false, wanted: USUAL }
    }
}

impl Sidebar {
    /// The panel on screen, out of those there are. One that is remembered and
    /// isn't there any more is the first.
    pub fn shown<'a>(&self, panels: &[&'a str]) -> Option<&'a str> {
        let is_shown = self.is_open && !self.is_put_away;
        self.chosen(panels).filter(|_| is_shown)
    }

    fn chosen<'a>(&self, panels: &[&'a str]) -> Option<&'a str> {
        let known = panels.iter().find(|it| Some(**it) == self.panel.as_deref());
        known.or(panels.first()).copied()
    }

    /// Whatever put it away.
    pub fn show(&mut self, panel: &str) {
        self.panel = Some(panel.to_owned());
        (self.is_open, self.is_put_away) = (true, false);
    }

    /// Another needs its room. One that was put away already stays so.
    pub fn put_away(&mut self, panels: &[&str]) {
        self.is_put_away |= self.shown(panels).is_some();
    }

    /// The panel's icon was pressed: that of the one shown puts it away.
    pub fn press(&mut self, panel: &str, panels: &[&str]) {
        if self.shown(panels) == Some(panel) {
            self.is_put_away = true;
        } else {
            self.show(panel);
        }
    }

    /// The panel's key: it puts away what has the keyboard, else it shows.
    pub fn key(&mut self, panel: &str, has_keyboard: bool, panels: &[&str]) {
        if has_keyboard {
            self.press(panel, panels);
        } else {
            self.show(panel);
        }
    }

    pub fn toggle(&mut self) {
        self.is_open = !self.is_open;
    }

    /// Dragged this wide, with room for as much between the two.
    pub fn drag(&mut self, to: f32, room: f32) {
        self.wanted = clamp(to, room);
    }

    pub fn reset_width(&mut self) {
        self.wanted = USUAL;
    }

    /// In a window that got narrower the panel does too, and has its width
    /// back when there is room again.
    pub fn width(&self, room: f32) -> f32 {
        clamp(self.wanted, room)
    }
}

fn clamp(width: f32, room: f32) -> f32 {
    let most = (room - BESIDE).clamp(NARROWEST, WIDEST);
    // A file may say anything.
    if width.is_finite() { width.clamp(NARROWEST, most) } else { USUAL.min(most) }
}
