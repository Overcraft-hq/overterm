//! What stands over the pages, and what the other button of the mouse opens.

use gpui::{
    Context, Pixels as Px, Point, Role, SharedString, Window, anchored, deferred, div, prelude::*,
    px,
};
use gpui_base::input::{Enter, Escape, Input};

use super::place::{ACTUAL, Fit};
use super::view::PagesView;
use crate::look::{control, edited, menu, menu_item, rule, toolbar};

type Act = Box<dyn Fn(&mut PagesView, &mut Window, &mut Context<PagesView>)>;

impl PagesView {
    pub(super) fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let place = self.place();
        let (fit, page) = (place.fit(), place.current() + 1);
        let number: SharedString = format!("{page} / {}", self.pages.len()).into();
        let is_actual = fit == Fit::No && place.scale() == ACTUAL;
        let number = match &self.number {
            Some(field) => div()
                .id("number")
                .w(px(52.))
                .px(px(6.))
                .rounded(px(4.))
                .border_1()
                .border_color(look.border)
                .overflow_hidden()
                .capture_action(cx.listener(|view, _: &Enter, window, cx| {
                    cx.stop_propagation();
                    view.go_to_number(window, cx);
                }))
                .capture_action(cx.listener(|view, _: &Escape, window, cx| {
                    cx.stop_propagation();
                    view.number = None;
                    window.focus(&view.focus, cx);
                    cx.notify();
                }))
                .map(|it| edited(it, false))
                .child(Input::new(field)),
            None => control("page", number.clone())
                .help("Go to Page")
                .press(look, cx.listener(|view, _, window, cx| view.ask_number(window, cx)))
                .aria_label(format!("Page {page} of {}", self.pages.len())),
        };
        toolbar(look, "Document")
            .child(number)
            .child(rule(look))
            .child(
                control("Width", "Width").help("As wide as this (W)").on(fit == Fit::Width).press(
                    look,
                    cx.listener(|view, _, _, cx| {
                        view.change(|place| place.set_fit(Fit::Width), cx)
                    }),
                ),
            )
            .child(control("Page", "Page").help("All of a page (F)").on(fit == Fit::Page).press(
                look,
                cx.listener(|view, _, _, cx| view.change(|place| place.set_fit(Fit::Page), cx)),
            ))
            .child(
                control("Actual Size", "Actual Size")
                    .help("100 % (1)")
                    .on(is_actual)
                    .press(look, cx.listener(|view, _, _, cx| view.actual_size(cx))),
            )
            .child(rule(look))
            .child(
                control("Zoom Out", "−")
                    .help("Zoom Out (-)")
                    .press(look, cx.listener(|view, _, _, cx| view.zoom(0.8, cx))),
            )
            .child(
                div()
                    .id("zoom")
                    .role(Role::Status)
                    .aria_label(place.words())
                    .flex_none()
                    .min_w(px(40.))
                    .text_center()
                    .text_color(look.dim)
                    .child(place.words()),
            )
            .child(
                control("Zoom In", "+")
                    .help("Zoom In (+)")
                    .press(look, cx.listener(|view, _, _, cx| view.zoom(1.25, cx))),
            )
            .child(rule(look))
            .child(
                control("Find", "Find")
                    .help("Words in the document")
                    .on(self.find.is_some())
                    .press(
                        look,
                        cx.listener(|view, _, window, cx| {
                            if !view.close_find(window, cx) {
                                view.find(window, cx);
                            }
                        }),
                    ),
            )
    }

    pub(super) fn menu(&self, at: Point<Px>, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |title: &'static str, act: Act| {
            menu_item(&self.look, title).on_click(cx.listener(move |view, _, window, cx| {
                view.menu = None;
                act(view, window, cx);
                cx.notify();
            }))
        };
        let menu = menu(&self.look)
            .aria_label("Document")
            .when(self.chosen.is_some(), |menu| {
                menu.child(item("Copy", Box::new(|view, _, cx| view.copy(cx))))
            })
            .child(item("Select All", Box::new(|view, _, cx| view.choose_all(cx))))
            .child(item("Find…", Box::new(Self::find)))
            .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                view.menu = None;
                cx.notify();
            }));
        deferred(anchored().position(at).snap_to_window().child(menu))
    }
}
