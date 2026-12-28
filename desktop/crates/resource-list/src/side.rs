//! How far the columns behind the first one are scrolled sideways.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Bounds, Pixels, Point, Size, point, px, size};
use gpui_base::ScrollbarHandle;

#[derive(Debug, Default)]
struct State {
    x: f32,
    /// All of them side by side.
    total: f32,
    /// Where they are seen, as it was drawn last.
    view: Bounds<Pixels>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Side(Rc<RefCell<State>>);

impl Side {
    /// `None` before the list was drawn.
    pub fn width(&self) -> Option<f32> {
        Some(f32::from(self.0.borrow().view.size.width)).filter(|it| *it > 0.0)
    }

    pub fn x(&self) -> f32 {
        let state = self.0.borrow();
        let most = (state.total - f32::from(state.view.size.width)).max(0.0);
        state.x.clamp(0.0, most)
    }

    pub fn overflows(&self) -> bool {
        self.width().is_some_and(|width| self.0.borrow().total > width + 0.5)
    }

    pub fn move_by(&self, by: f32) -> bool {
        let before = self.x();
        self.0.borrow_mut().x = before + by;
        let after = self.x();
        self.0.borrow_mut().x = after;
        after != before
    }

    pub fn set_total(&self, total: f32) {
        self.0.borrow_mut().total = total;
    }

    /// Whether it is another width than the last one.
    pub fn set_view(&self, view: Bounds<Pixels>) -> bool {
        let before = std::mem::replace(&mut self.0.borrow_mut().view, view);
        before.size.width != view.size.width
    }
}

impl ScrollbarHandle for Side {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().view
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(-self.x()), px(0.0))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.0.borrow_mut().x = -f32::from(offset.x);
    }

    fn content_size(&self) -> Size<Pixels> {
        let state = self.0.borrow();
        size(px(state.total), state.view.size.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_no_further_than_there_is() {
        let side = Side::default();
        assert!(side.width().is_none() && !side.move_by(10.0));
        side.set_total(300.0);
        let view = |width| Bounds { size: size(px(width), px(50.0)), ..Bounds::default() };
        assert!(side.set_view(view(200.0)) && !side.set_view(view(200.0)));
        assert!(side.overflows() && side.move_by(60.0) && side.x() == 60.0);
        assert!(side.move_by(900.0) && side.x() == 100.0 && !side.move_by(5.0));
        // The window is wider.
        side.set_view(view(280.0));
        assert_eq!(side.x(), 20.0);
        side.set_view(view(400.0));
        assert!(side.x() == 0.0 && !side.overflows());
    }
}
