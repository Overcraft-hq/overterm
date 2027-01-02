//! What a preview's keys do, in one list, as the editor's is: the shortcuts
//! of the whole app will read it. They are those of the app people have now,
//! the same on every system: a preview has no text for letters to go to.

use std::rc::Rc;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, actions};
use overterm_field::edit::words;
// The Edit menu has these too.
pub use overterm_field::edit::{Copy, Find, SelectAll};

actions!(
    preview,
    [
        Fit,
        ActualSize,
        Isometric,
        Front,
        Top,
        Right,
        ToggleEdges,
        ToggleWireframe,
        ToggleGrid,
        ToggleProjection,
        ToggleParts,
        TogglePlaying,
        ZoomIn,
        ZoomOut,
        TurnLeft,
        TurnRight,
        TurnUp,
        TurnDown,
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        PageUp,
        PageDown,
        GoToStart,
        GoToEnd,
        ExtendUp,
        ExtendDown,
        ExtendPageUp,
        ExtendPageDown,
        ExtendToStart,
        ExtendToEnd,
        Leave,
        FitWidth,
        FindNext,
        FindPrevious,
        GoToPage,
        OpenOutside,
        Reveal,
    ]
);

/// The names the previews have for the keyboard.
pub(crate) const MODEL: &str = "OvertermModel";
pub(crate) const PICTURE: &str = "OvertermPicture";
pub(crate) const TABLE: &str = "OvertermTable";
pub(crate) const PAGES: &str = "OvertermPages";
/// The pages and what is around them: the bar to find words with.
pub(crate) const DOCUMENT: &str = "OvertermDocument";
/// What only another app shows whole.
pub(crate) const OFFICE: &str = "OvertermOffice";

pub struct Command {
    pub id: &'static str,
    /// As a menu would have it.
    pub title: &'static str,
    /// The preview it is for.
    pub place: &'static str,
    pub keys: &'static [&'static str],
    action: fn() -> Box<dyn Action>,
}

impl Command {
    pub fn action(&self) -> Box<dyn Action> {
        (self.action)()
    }

    pub fn all() -> &'static [Self] {
        ALL
    }
}

/// The keys of every command. The app calls it again after it has cleared its
/// own: GPUI only clears all of them at once.
pub fn bind_keys(cx: &mut App) {
    let mut bindings = Vec::new();
    for command in ALL {
        let place = KeyBindingContextPredicate::parse(command.place).map(Rc::new).expect("a name");
        for keys in command.keys {
            match KeyBinding::load(keys, command.action(), Some(place.clone()), false, None, cx) {
                Ok(binding) => bindings.push(binding),
                Err(error) => debug_assert!(false, "{keys}: {error}"),
            }
        }
    }
    cx.bind_keys(bindings);
}

macro_rules! commands {
    ($($id:literal, $title:expr, $place:ident, $action:ident, $keys:expr;)*) => {
        &[$(Command {
            id: $id,
            title: $title,
            place: $place,
            keys: &$keys,
            action: || Box::new($action),
        }),*]
    };
}

#[rustfmt::skip]
const ALL: &[Command] = commands![
    "model.fit", "Fit", MODEL, Fit, ["f"];
    "model.isometric", "Isometric", MODEL, Isometric, ["0"];
    "model.front", "Front", MODEL, Front, ["1"];
    "model.top", "Top", MODEL, Top, ["2"];
    "model.right", "Right", MODEL, Right, ["3"];
    "model.edges", "Edges", MODEL, ToggleEdges, ["e"];
    "model.wireframe", "Wireframe", MODEL, ToggleWireframe, ["w"];
    "model.grid", "Grid", MODEL, ToggleGrid, ["g"];
    "model.projection", "Perspective or Orthographic", MODEL, ToggleProjection, ["o"];
    "model.parts", "Parts", MODEL, ToggleParts, ["l"];
    "model.zoomIn", "Zoom In", MODEL, ZoomIn, ["=", "+"];
    "model.zoomOut", "Zoom Out", MODEL, ZoomOut, ["-", "_"];
    "model.turnLeft", "Turn Left", MODEL, TurnLeft, ["left"];
    "model.turnRight", "Turn Right", MODEL, TurnRight, ["right"];
    "model.turnUp", "Turn Up", MODEL, TurnUp, ["up"];
    "model.turnDown", "Turn Down", MODEL, TurnDown, ["down"];
    "model.moveLeft", "Move Left", MODEL, MoveLeft, ["shift-left"];
    "model.moveRight", "Move Right", MODEL, MoveRight, ["shift-right"];
    "model.moveUp", "Move Up", MODEL, MoveUp, ["shift-up"];
    "model.moveDown", "Move Down", MODEL, MoveDown, ["shift-down"];

    "picture.fit", "Fit", PICTURE, Fit, ["f"];
    "picture.actualSize", "Actual Size", PICTURE, ActualSize, ["1"];
    "picture.play", "Play or Pause", PICTURE, TogglePlaying, ["space"];
    "picture.zoomIn", "Zoom In", PICTURE, ZoomIn, ["=", "+"];
    "picture.zoomOut", "Zoom Out", PICTURE, ZoomOut, ["-", "_"];
    "picture.moveLeft", "Move Left", PICTURE, MoveLeft, ["left"];
    "picture.moveRight", "Move Right", PICTURE, MoveRight, ["right"];
    "picture.moveUp", "Move Up", PICTURE, MoveUp, ["up"];
    "picture.moveDown", "Move Down", PICTURE, MoveDown, ["down"];

    "table.up", "Row Above", TABLE, MoveUp, ["up"];
    "table.down", "Row Below", TABLE, MoveDown, ["down"];
    "table.left", "Column Before", TABLE, MoveLeft, ["left"];
    "table.right", "Column After", TABLE, MoveRight, ["right"];
    "table.pageUp", "Page Up", TABLE, PageUp, ["pageup"];
    "table.pageDown", "Page Down", TABLE, PageDown, ["pagedown"];
    "table.first", "First Row", TABLE, GoToStart, ["home", "secondary-up"];
    "table.last", "Last Row", TABLE, GoToEnd, ["end", "secondary-down"];
    "table.extendUp", "Extend Up", TABLE, ExtendUp, ["shift-up"];
    "table.extendDown", "Extend Down", TABLE, ExtendDown, ["shift-down"];
    "table.extendPageUp", "Extend a Page Up", TABLE, ExtendPageUp, ["shift-pageup"];
    "table.extendPageDown", "Extend a Page Down", TABLE, ExtendPageDown, ["shift-pagedown"];
    "table.extendToFirst", "Extend to the First Row", TABLE, ExtendToStart, ["shift-home", "secondary-shift-up"];
    "table.extendToLast", "Extend to the Last Row", TABLE, ExtendToEnd, ["shift-end", "secondary-shift-down"];
    "table.selectAll", words::SELECT_ALL, TABLE, SelectAll, ["secondary-a"];
    "table.copy", words::COPY, TABLE, Copy, ["secondary-c"];
    "table.leave", "Select Nothing", TABLE, Leave, ["escape"];

    "pages.fitWidth", "Fit Width", PAGES, FitWidth, ["w"];
    "pages.fit", "Fit Page", PAGES, Fit, ["f"];
    "pages.actualSize", "Actual Size", PAGES, ActualSize, ["1"];
    "pages.zoomIn", "Zoom In", PAGES, ZoomIn, ["=", "+"];
    "pages.zoomOut", "Zoom Out", PAGES, ZoomOut, ["-", "_"];
    "pages.up", "Move Up", PAGES, MoveUp, ["up"];
    "pages.down", "Move Down", PAGES, MoveDown, ["down"];
    "pages.left", "Move Left, or to the Page Before", PAGES, MoveLeft, ["left"];
    "pages.right", "Move Right, or to the Next Page", PAGES, MoveRight, ["right"];
    "pages.pageUp", "Page Up", PAGES, PageUp, ["pageup", "shift-space"];
    "pages.pageDown", "Page Down", PAGES, PageDown, ["pagedown", "space"];
    "pages.first", "First Page", PAGES, GoToStart, ["home", "secondary-up"];
    "pages.last", "Last Page", PAGES, GoToEnd, ["end", "secondary-down"];
    "pages.goTo", "Go to Page", DOCUMENT, GoToPage, ["secondary-alt-g"];
    "pages.selectAll", words::SELECT_ALL, PAGES, SelectAll, ["secondary-a"];
    "pages.copy", words::COPY, PAGES, Copy, ["secondary-c"];
    "pages.find", words::FIND, DOCUMENT, Find, ["secondary-f"];
    "pages.findNext", "Find Next", DOCUMENT, FindNext, ["secondary-g"];
    "pages.findPrevious", "Find Previous", DOCUMENT, FindPrevious, ["secondary-shift-g"];
    "pages.leave", "Select Nothing", DOCUMENT, Leave, ["escape"];

    "office.open", "Open in Its Own App", OFFICE, OpenOutside, ["o"];
    "office.reveal", "Show Where It Is", OFFICE, Reveal, ["r"];
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[gpui::test]
    fn every_key_can_be_bound(cx: &mut gpui::TestAppContext) {
        cx.update(bind_keys);
        let mut seen = HashSet::new();
        for command in Command::all() {
            for keys in command.keys {
                assert!(seen.insert((command.place, *keys)), "{keys} is bound twice");
            }
        }
    }
}
