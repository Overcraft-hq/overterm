//! The bound checkout's set of forwards, in the panel.

use gpui::{AnyElement, Context as Cx, div, prelude::*, px};
use overterm_kube_gitops::binding::Binding;
use overterm_window::{color, status, tip};

use super::Rail;
use crate::forwards::State;

impl Rail {
    pub(super) fn forwards(&self, binding: &Binding, cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let clusters = self.clusters.clone();
        let clusters = clusters.read(cx);
        let (checkout, context) = (&binding.checkout, &binding.context);
        let stands = clusters.forward_set(checkout, context);
        if stands.set.is_none() && !stands.is_more {
            return Vec::new();
        }
        let mut drawn = vec![self.heading("Forwards")];
        let entries = stands.set.map(|it| &*it.entries).unwrap_or_default();
        let count = entries.len();
        if count > 0 {
            drawn.push(self.quiet(format!("{} of {count} run", stands.up)));
        }
        drawn.extend(entries.iter().map(|entry| {
            let runs = clusters.forward_of(checkout, entry);
            let is_there = runs.is_some_and(|it| matches!(it.state, State::Goes(_)));
            let (goes, state) = match runs {
                Some(it) => (&it.kept.goes, (!is_there).then(|| it.state.said())),
                None => (&entry.goes, None),
            };
            let ink = if is_there { color(status::DONE) } else { theme.text3 };
            let small = || div().text_size(px(11.0)).text_color(theme.text3);
            div()
                .px(px(12.0))
                .py(px(3.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_none().size(px(6.0)).rounded_full().bg(ink))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(goes.said()))
                        .children(state.map(|it| small().child(it))),
                )
                .into_any_element()
        }));
        drawn.extend(stands.notes.iter().map(|it| self.quiet(it.clone())));
        drawn.extend(clusters.unkept_sets().map(|it| self.failed(it.to_owned())));
        let (has_set, up, is_more) = (stands.set.is_some(), stands.up, stands.is_more);
        let row = div().px(px(12.0)).py(px(6.0)).flex().flex_wrap().gap(px(6.0));
        let starts = (up < count).then(|| {
            let of = checkout.clone();
            let why = "Forwards each of them: one whose port here is taken goes to a free one";
            self.pressed(
                "start forwards",
                "Start",
                false,
                move |this, _, cx| {
                    let front = this
                        .workspace
                        .read_with(cx, |it, _| it.front_terminal().map(|it| it.entity_id()));
                    let from = front.ok().flatten();
                    this.clusters.update(cx, |it, cx| it.start_forward_set(&of, from, cx));
                },
                cx,
            )
            .tooltip(tip(why, &theme))
        });
        let stops = (up > 0).then(|| {
            let of = checkout.clone();
            self.pressed(
                "stop forwards",
                "Stop",
                false,
                move |this, _, cx| this.clusters.update(cx, |it, cx| it.stop_forward_set(&of, cx)),
                cx,
            )
        });
        let keeps = is_more.then(|| {
            let (of, context) = (checkout.clone(), context.clone());
            let words = if has_set { "Add What Runs" } else { "Keep as a Set" };
            let why = "Keeps what is forwarded from this context as this checkout's own, in \
                       Overterm's folder and not in the repository";
            let does = move |this: &mut Self, _: &mut gpui::Window, cx: &mut Cx<Self>| {
                this.clusters.update(cx, |it, cx| it.keep_forward_set(&of, &context, cx));
            };
            self.pressed("keep forwards", words, false, does, cx).tooltip(tip(why, &theme))
        });
        let forgets = has_set.then(|| {
            let of = checkout.clone();
            self.pressed(
                "forget forwards",
                "Forget",
                false,
                move |this, _, cx| {
                    this.clusters.update(cx, |it, cx| it.forget_forward_set(&of, cx));
                },
                cx,
            )
            .tooltip(tip("Stops them, and the set is no more", &theme))
        });
        let row = row.children(starts).children(stops).children(keeps).children(forgets);
        drawn.push(row.into_any_element());
        drawn
    }
}
