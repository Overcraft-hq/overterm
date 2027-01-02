//! The pictures of the window, drawn for it: lines on a square of 24, in one
//! colour that whoever shows them picks. None is anybody's logo.

use gpui::{Hsla, Pixels, Styled as _, Svg, svg};
use overterm_layout::Symbol;

/// Lines with round ends; `bold` for a small one that has to be seen.
macro_rules! line {
    ($body:literal) => {
        concat!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' ",
            "stroke='black' stroke-width='1.8' stroke-linecap='round' stroke-linejoin='round'>",
            $body,
            "</svg>"
        )
    };
    (bold $body:literal) => {
        concat!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' ",
            "stroke='black' stroke-width='3' stroke-linecap='round' stroke-linejoin='round'>",
            $body,
            "</svg>"
        )
    };
}

/// A shape filled, with what is cut out of it.
macro_rules! solid {
    ($body:literal) => {
        concat!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' ",
            "fill='black' fill-rule='evenodd'>",
            $body,
            "</svg>"
        )
    };
}

/// A picture as its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon(&'static str);

impl Icon {
    // The sidebar, and what its panels have in common.
    pub const FILES: Self = Self(line!(
        "<path d='M8 7V4.5A1.5 1.5 0 0 1 9.5 3H15l4.5 4.5v8A1.5 1.5 0 0 1 18 17h-2'/><path d='M15 3v4.5h4.5'/><path d='M4.5 8.5A1.5 1.5 0 0 1 6 7h5.5l4.5 4.5v8a1.5 1.5 0 0 1-1.5 1.5H6a1.5 1.5 0 0 1-1.5-1.5z'/>"
    ));
    pub const SIDEBAR: Self = Self(line!(
        "<rect x='3' y='5' width='18' height='14' rx='2.5'/><path d='M9 5v14M5.5 8.5h1M5.5 11.5h1'/>"
    ));
    pub const FOLDER: Self = Self(line!(
        "<path d='M3 7.5A1.5 1.5 0 0 1 4.5 6h4l2 2.5h9A1.5 1.5 0 0 1 21 10v7.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z'/>"
    ));
    pub const FILE: Self = Self(line!(
        "<path d='M6 4.5A1.5 1.5 0 0 1 7.5 3H14l4.5 4.5v12A1.5 1.5 0 0 1 17 21H7.5A1.5 1.5 0 0 1 6 19.5z'/><path d='M14 3v4.5h4.5'/>"
    ));
    pub const REFRESH: Self =
        Self(line!("<path d='M19.5 12a7.5 7.5 0 1 1-2.2-5.3L19.5 9M19.5 4.5V9H15'/>"));
    /// Every folder closed.
    pub const COLLAPSE: Self = Self(line!(
        "<path d='M4 12h16M12 3v5.5M9.5 6.2L12 8.7l2.5-2.5M12 21v-5.5M9.5 17.8L12 15.3l2.5 2.5'/>"
    ));

    // The islands, and the list of what is in them.
    pub const LIST: Self =
        Self(line!("<path d='M9 6h11M9 12h11M9 18h11M4 6h.1M4 12h.1M4 18h.1'/>"));
    /// Cards beside each other.
    pub const GRID: Self = Self(line!(
        "<path d='M4.5 4.5h6v6h-6zM13.5 4.5h6v6h-6zM4.5 13.5h6v6h-6zM13.5 13.5h6v6h-6z'/>"
    ));
    /// How much of something is used.
    pub const GAUGE: Self =
        Self(line!("<path d='M5.2 18a9 9 0 1 1 13.6 0M12 13l4-4.5M12 13h.1'/>"));
    /// What was said.
    pub const SPEECH: Self = Self(line!(
        "<path d='M5.5 5h13A1.5 1.5 0 0 1 20 6.5v8a1.5 1.5 0 0 1-1.5 1.5H11l-4 3.5V16H5.5A1.5 1.5 0 0 1 4 14.5v-8A1.5 1.5 0 0 1 5.5 5zM8 9h8M8 12h5'/>"
    ));
    /// A tray, for what waits.
    pub const INBOX: Self = Self(line!(
        "<path d='M3.5 13.5l3-7A1.5 1.5 0 0 1 7.9 5.5h8.2a1.5 1.5 0 0 1 1.4 1l3 7v4a1.5 1.5 0 0 1-1.5 1.5H5a1.5 1.5 0 0 1-1.5-1.5z'/><path d='M3.5 13.5h4.8a3.8 3.8 0 0 0 7.4 0h4.8'/>"
    ));
    /// A ship's wheel, as the symbol of the tabs that have to do with it.
    pub const KUBERNETES: Self = Self(line!(
        "<circle cx='12' cy='12' r='6'/><circle cx='12' cy='12' r='1.5'/><path d='M12 2.5v8M12 13.5v8M2.5 12h8M13.5 12h8M5.3 5.3l5.6 5.6M13.1 13.1l5.6 5.6M18.7 5.3l-5.6 5.6M10.9 13.1l-5.6 5.6'/>"
    ));
    pub const FOCUS: Self = Self(line!(
        "<circle cx='12' cy='12' r='6.5'/><path d='M12 2.5v5M12 16.5v5M2.5 12h5M16.5 12h5'/>"
    ));
    /// One that is heard by all.
    pub const BROADCAST: Self = Self(line!(
        "<circle cx='12' cy='12' r='1.6'/><path d='M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.5 5.5a9.2 9.2 0 0 0 0 13M18.5 5.5a9.2 9.2 0 0 1 0 13'/>"
    ));
    /// What runs on the computer, as a pulse.
    pub const ACTIVITY: Self = Self(line!("<path d='M2.5 12.5h4l3-8 5 15 3-7h4'/>"));
    /// A disk drive, with its light.
    pub const DISK: Self = Self(line!(
        "<path d='M6.2 5h11.6l3.7 8.5V18a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 18v-4.5zM2.5 13.5h19M17.5 16.5h.1'/>"
    ));
    pub const KEYS: Self = Self(line!(
        "<rect x='2.5' y='6' width='19' height='12' rx='2'/><path d='M6 9.8h.1M9 9.8h.1M12 9.8h.1M15 9.8h.1M18 9.8h.1M8 14.2h8'/>"
    ));
    /// Settings: three sliders.
    pub const SETTINGS: Self = Self(line!(
        "<path d='M4 6.5h9M17 6.5h3M4 12h3M11 12h9M4 17.5h11M19 17.5h1'/><circle cx='15' cy='6.5' r='2'/><circle cx='9' cy='12' r='2'/><circle cx='17' cy='17.5' r='2'/>"
    ));
    /// Things joined by lines.
    pub const GRAPH: Self = Self(line!(
        "<circle cx='6' cy='17' r='2.5'/><circle cx='11.5' cy='6' r='2.5'/><circle cx='18.5' cy='15.5' r='2.5'/><path d='M7.1 14.8l3.3-6.6M12.9 8.1l4.1 5.4M8.5 16.7l7.5-.8'/>"
    ));
    pub const SEARCH: Self =
        Self(line!("<circle cx='10.5' cy='10.5' r='6.5'/><path d='M15.5 15.5l5 5'/>"));

    // A pane's bar.
    pub const SPLIT_RIGHT: Self =
        Self(line!("<rect x='3' y='5' width='18' height='14' rx='2.5'/><path d='M12 5v14'/>"));
    pub const SPLIT_DOWN: Self =
        Self(line!("<rect x='3' y='5' width='18' height='14' rx='2.5'/><path d='M3 12h18'/>"));
    pub const ZOOM: Self =
        Self(line!("<path d='M13.5 10.5L20 4M14.5 4H20v5.5M10.5 13.5L4 20M9.5 20H4v-5.5'/>"));
    pub const UNZOOM: Self =
        Self(line!("<path d='M20 4l-6.5 6.5M19 10.5h-5.5V5M4 20l6.5-6.5M5 13.5h5.5V19'/>"));

    pub const PAUSED: Self =
        Self(line!("<circle cx='12' cy='12' r='8.5'/><path d='M9.8 8.8v6.4M14.2 8.8v6.4'/>"));
    /// The branch something is on.
    pub const BRANCH: Self = Self(line!(
        "<circle cx='6.5' cy='5.5' r='2.2'/><circle cx='6.5' cy='18.5' r='2.2'/><circle cx='17.5' cy='8' r='2.2'/><path d='M6.5 7.7v8.6M17.5 10.2c0 3.6-3.4 4-6.5 4.4-2.6.4-4.5.8-4.5 1.7'/>"
    ));
    /// What changed: a plus over a minus.
    pub const CHANGES: Self = Self(line!(
        "<path d='M12 4.5v7M8.5 8h7M8.5 16.5h7'/><rect x='4' y='3' width='16' height='18' rx='2.5'/>"
    ));
    /// A pull request: a branch's commits going into another.
    pub const PULL_REQUEST: Self = Self(line!(
        "<circle cx='6.5' cy='5.5' r='2.2'/><circle cx='6.5' cy='18.5' r='2.2'/><circle cx='17.5' cy='18.5' r='2.2'/><path d='M6.5 7.7v8.6M17.5 16.3V9.5a3 3 0 0 0-3-3H11M13 4l-2.5 2.5L13 9'/>"
    ));
    /// Where the groups are that were put away.
    pub const SHELF: Self = Self(line!(
        "<path d='M3.5 5h17v4h-17zM5 9v9.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V9M10 12.5h4'/>"
    ));
    /// All the menus as one.
    pub const MENU: Self = Self(line!("<path d='M4.5 7h15M4.5 12h15M4.5 17h15'/>"));
    pub const PLUS: Self = Self(line!("<path d='M12 4.5v15M4.5 12h15'/>"));
    pub const CLOSE: Self = Self(line!(bold "<path d='M6 6l12 12M18 6L6 18'/>"));
    pub const CHECK: Self = Self(line!(bold "<path d='M5 12.5l4.5 4.5L19 7.5'/>"));
    pub const MORE: Self = Self(line!(bold "<path d='M9 5l7 7-7 7'/>"));
    pub const BACK: Self = Self(line!(bold "<path d='M15 5l-7 7 7 7'/>"));
    pub const LOCK: Self = Self(line!(
        "<rect x='5' y='10.5' width='14' height='9.5' rx='2'/><path d='M8 10.5V8a4 4 0 0 1 8 0v2.5'/>"
    ));
    pub const UP: Self = Self(line!("<path d='M6 15l6-6 6 6'/>"));
    pub const DOWN: Self = Self(line!("<path d='M6 9l6 6 6-6'/>"));
    /// A tab closed a moment ago, still there.
    pub const BACK_IN_TIME: Self =
        Self(line!("<path d='M4 12a8 8 0 1 0 2.6-5.9L4 8.5M4 4v4.5h4.5M12 8v4.5l3 2'/>"));
    /// What was kept by a name.
    pub const BOOKMARK: Self = Self(line!("<path d='M7 4.5h10v15.5l-5-4-5 4z'/>"));
    pub const BELL: Self =
        Self(line!("<path d='M6 16v-5a6 6 0 0 1 12 0v5l1.5 2h-15zM10.5 21h3'/>"));
    pub const MUTED: Self =
        Self(line!("<path d='M6 16V11a6 6 0 0 1 9.5-4.9M18 11v5l1.5 2H8M10.5 21h3M4 4l16 16'/>"));

    // The corner of a tab's tile.
    pub const WAITS: Self = Self(solid!(
        "<path d='M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM10.6 6h2.8l-.5 8h-1.8zM10.5 16h3v2.6h-3z'/>"
    ));
    pub const FAILED: Self = Self(solid!(
        "<path d='M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM8.9 7l3.1 3.1L15.1 7 17 8.9 13.9 12l3.1 3.1-1.9 1.9-3.1-3.1L8.9 17 7 15.1l3.1-3.1L7 8.9z'/>"
    ));
    pub const DONE: Self = Self(solid!(
        "<path d='M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM10.6 17.1l-4.5-4.4 1.9-1.9 2.6 2.5 5.5-5.7 1.9 1.9z'/>"
    ));
    pub const DISC: Self = Self(solid!("<circle cx='12' cy='12' r='12'/>"));
    /// A quarter of a ring, which turns.
    pub const ARC: Self = Self(concat!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' ",
        "stroke='black' stroke-width='4' stroke-linecap='round'>",
        "<path d='M12 2a10 10 0 0 1 10 10'/></svg>"
    ));
    pub const RING: Self = Self(concat!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' ",
        "stroke='black' stroke-width='4'><circle cx='12' cy='12' r='10'/></svg>"
    ));
    pub const BAR: Self = Self(concat!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 2' ",
        "preserveAspectRatio='none'><rect width='100' height='2' rx='1'/></svg>"
    ));

    /// Containers: boxes stacked on a deck.
    /// The browser.
    pub const GLOBE: Self = Self(line!(
        "<circle cx='12' cy='12' r='9'/><path d='M3 12h18M12 3c-5 5.5-5 12.5 0 18M12 3c5 5.5 5 12.5 0 18'/>"
    ));
    /// The iOS simulator: a phone.
    pub const PHONE: Self = Self(line!(
        "<rect x='6.5' y='2.5' width='11' height='19' rx='2.5'/><path d='M10.5 5.5h3M11 18.5h2'/>"
    ));
    pub const DOCKER: Self = Self(line!(
        "<path d='M3.5 12.5h17l-1.5 5.5a2 2 0 01-2 1.5h-10a2 2 0 01-2-1.5zM6.5 12.5v-4h4v4M10.5 12.5v-4h4v4M8.5 8.5v-4h4v4'/>"
    ));
    /// Databases: a cylinder of three discs.
    pub const DATABASE: Self = Self(line!(
        "<ellipse cx='12' cy='5.5' rx='7.5' ry='2.5'/><path d='M4.5 5.5v13c0 1.4 3.4 2.5 7.5 2.5s7.5-1.1 7.5-2.5v-13M4.5 12c0 1.4 3.4 2.5 7.5 2.5s7.5-1.1 7.5-2.5'/>"
    ));
    /// The API client: a pair of braces.
    pub const API: Self = Self(line!(
        "<path d='M8.5 4C6.5 4 5.5 5 5.5 7v2.5c0 1.3-.8 2.2-2 2.5 1.2.3 2 1.2 2 2.5V17c0 2 1 3 3 3M15.5 4c2 0 3 1 3 3v2.5c0 1.3.8 2.2 2 2.5-1.2.3-2 1.2-2 2.5V17c0 2-1 3-3 3'/>"
    ));
    /// The notes: a page with a corner to write on.
    pub const NOTES: Self = Self(line!(
        "<path d='M19.5 11V5.5A1.5 1.5 0 0 0 18 4H6a1.5 1.5 0 0 0-1.5 1.5v13A1.5 1.5 0 0 0 6 20h5M8 8.5h8M8 12h4'/><path d='M14 20l.6-2.6 5.2-5.2 2 2-5.2 5.2z'/>"
    ));
    /// A day's page.
    pub const CALENDAR: Self = Self(line!(
        "<rect x='4' y='5.5' width='16' height='14.5' rx='2'/><path d='M4 10h16M8.5 3.5v4M15.5 3.5v4M12 14h.1'/>"
    ));
    /// A checkout's roots: blocks on one another.
    pub const TERRAFORM: Self = Self(line!(
        "<path d='M9 3.5l6 3.4v6.6l-6-3.4zM3 4v6.4l5 2.9V6.9zM21 7.4l-5 2.9v6.3l5-2.9zM9 12.2v6.4l6 3.4v-6.4z'/>"
    ));
    /// What will be made, changed and taken away.
    pub const PLAN: Self = Self(line!(
        "<path d='M4 7h6M7 4v6M14 7h6M4 17h6M14 15c1-1.6 2-1.6 3 0s2 1.6 3 0M14 19h6'/>"
    ));

    // A window's buttons, where the system leaves them to us.
    pub const MINIMIZE: Self = Self(line!("<path d='M6 12h12'/>"));
    pub const MAXIMIZE: Self = Self(line!("<path d='M6.5 6.5h11v11h-11z'/>"));
    pub const RESTORE: Self = Self(line!("<path d='M6 9h9v9H6zM9 9V6h9v9h-3'/>"));
    pub const CLOSE_WINDOW: Self = Self(line!("<path d='M6.5 6.5l11 11M17.5 6.5l-11 11'/>"));
}

impl Icon {
    pub(crate) fn text(self) -> &'static str {
        self.0
    }
}

impl From<Symbol> for Icon {
    fn from(symbol: Symbol) -> Self {
        Self(match symbol {
            Symbol::Branch => line!(
                "<circle cx='7' cy='5' r='2'/><circle cx='7' cy='19' r='2'/><circle cx='17' cy='8' r='2'/><path d='M7 7v10M17 10c0 4-10 2.5-10 7'/>"
            ),
            Symbol::Braces => line!(
                "<path d='M9 4c-3 0-3 1.5-3 4s0 3-2.5 4C6 13 6 13.5 6 16s0 4 3 4M15 4c3 0 3 1.5 3 4s0 3 2.5 4c-2.5 1-2.5 1.5-2.5 4s0 4-3 4'/>"
            ),
            Symbol::Chevron => line!(bold "<path d='M8.5 5l7 7-7 7'/>"),
            Symbol::Code => line!("<path d='M8 6.5L2.5 12 8 17.5M16 6.5l5.5 5.5-5.5 5.5'/>"),
            Symbol::Columns => line!(
                "<rect x='3.5' y='4.5' width='17' height='15' rx='2'/><path d='M9.2 4.5v15M14.8 4.5v15'/>"
            ),
            Symbol::Container => line!(
                "<rect x='3' y='6' width='18' height='12' rx='1.5'/><path d='M7.5 9.5v5M12 9.5v5M16.5 9.5v5'/>"
            ),
            Symbol::Cube => {
                line!("<path d='M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9'/>")
            }
            Symbol::Database => line!(
                "<ellipse cx='12' cy='5.5' rx='7.5' ry='2.8'/><path d='M4.5 5.5v13c0 1.5 3.3 2.8 7.5 2.8s7.5-1.3 7.5-2.8v-13M4.5 12c0 1.5 3.3 2.8 7.5 2.8s7.5-1.3 7.5-2.8'/>"
            ),
            Symbol::Diamond => line!(
                "<path d='M12 2.5c1 5.5 4 8.5 9.5 9.5-5.5 1-8.5 4-9.5 9.5-1-5.5-4-8.5-9.5-9.5 5.5-1 8.5-4 9.5-9.5z'/>"
            ),
            Symbol::Download => line!("<path d='M12 4v11M7 10.5l5 5 5-5M4.5 20h15'/>"),
            Symbol::Flask => line!(
                "<path d='M9.5 3h5M10.5 3v6L5 18.5A1.7 1.7 0 0 0 6.5 21h11a1.7 1.7 0 0 0 1.5-2.5L13.5 9V3M8 14.5h8'/>"
            ),
            Symbol::Globe => line!(
                "<circle cx='12' cy='12' r='9'/><path d='M3 12h18M12 3c-5 5.5-5 12.5 0 18M12 3c5 5.5 5 12.5 0 18'/>"
            ),
            Symbol::Hammer => line!(
                "<path d='M13 9L4.5 17.5l2.5 2.5L15.5 11.5M11 5.5c3-2.5 6-2 8 0l1 3.5-3.5 3.5z'/>"
            ),
            Symbol::Helm => return Self::KUBERNETES,
            Symbol::Page => line!("<path d='M6 3h8l5 5v13H6zM14 3v5h5M9 13h7M9 17h5'/>"),
            Symbol::Pencil => {
                line!("<path d='M4 20l1-4.5L16 4.5l3.5 3.5L8.5 19zM13.5 7l3.5 3.5'/>")
            }
            Symbol::Pi => line!("<path d='M4 7.5C5 6 6 6 8 6h12M9 6v13M15.5 6v10c0 2 1 3 3 3'/>"),
            Symbol::Pod => line!(
                "<path d='M12 2.8l8 4.6v9.2l-8 4.6-8-4.6V7.4z'/><circle cx='12' cy='12' r='3'/>"
            ),
            Symbol::Pulse => line!("<path d='M2.5 12H7l3-7.5 4.5 15L17.5 12h4'/>"),
            Symbol::Spark => {
                line!("<path d='M12 3v18M3 12h18M5.6 5.6l12.8 12.8M18.4 5.6L5.6 18.4'/>")
            }
            Symbol::Stack => line!(
                "<rect x='4' y='4' width='16' height='6.5' rx='1.5'/><rect x='4' y='13.5' width='16' height='6.5' rx='1.5'/><path d='M7.5 7.2h.1M7.5 16.8h.1'/>"
            ),
        })
    }
}

/// A picture, square, in a colour.
pub fn icon(icon: impl Into<Icon>, size: Pixels, color: Hsla) -> Svg {
    let Icon(data) = icon.into();
    svg().data(data.as_bytes()).flex_none().size(size).text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GPUI draws nothing for one it can't read, and says so in a log only.
    #[test]
    fn every_picture_is_one() {
        let symbols = [
            Symbol::Branch,
            Symbol::Braces,
            Symbol::Chevron,
            Symbol::Code,
            Symbol::Columns,
            Symbol::Container,
            Symbol::Cube,
            Symbol::Database,
            Symbol::Diamond,
            Symbol::Download,
            Symbol::Flask,
            Symbol::Globe,
            Symbol::Hammer,
            Symbol::Helm,
            Symbol::Page,
            Symbol::Pencil,
            Symbol::Pi,
            Symbol::Pod,
            Symbol::Pulse,
            Symbol::Spark,
            Symbol::Stack,
        ];
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
        for icon in symbols.map(Icon::from).into_iter().chain([
            Icon::LIST,
            Icon::PHONE,
            Icon::FOCUS,
            Icon::BROADCAST,
            Icon::SEARCH,
            Icon::SETTINGS,
            Icon::SPLIT_RIGHT,
            Icon::SPLIT_DOWN,
            Icon::ZOOM,
            Icon::UNZOOM,
            Icon::PLUS,
            Icon::BACK,
            Icon::LOCK,
            Icon::CLOSE,
            Icon::CHECK,
            Icon::MORE,
            Icon::UP,
            Icon::DOWN,
            Icon::BACK_IN_TIME,
            Icon::BOOKMARK,
            Icon::NOTES,
            Icon::CALENDAR,
            Icon::MUTED,
            Icon::WAITS,
            Icon::FAILED,
            Icon::DONE,
            Icon::DISC,
            Icon::ARC,
            Icon::RING,
            Icon::BAR,
            Icon::MINIMIZE,
            Icon::MAXIMIZE,
            Icon::RESTORE,
            Icon::CLOSE_WINDOW,
        ]) {
            let drawn = renderer.render_single_frame(icon.0.as_bytes(), 1.0);
            let drawn = drawn.unwrap_or_else(|error| panic!("{error}: {}", icon.0));
            assert!(drawn.as_bytes(0).unwrap().iter().any(|it| *it != 0), "{}", icon.0);
        }
    }
}
