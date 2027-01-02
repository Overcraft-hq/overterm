//! The bound checkout's set of forwards, in the panel.

use std::path::PathBuf;

use gpui::{
    AnyElement, Context as Cx, Div, Entity, Focusable as _, SharedString, Subscription, Window,
    div, prelude::*, px,
};
use overterm_field::{Field, FieldEvent, here};
use overterm_kube_gitops::binding::Binding;
use overterm_window::{color, status, tip};

use super::Rail;
use crate::forwards::{Kept, State};
use crate::offered::{self, Offer};

/// The name of a checkout's set, while it is typed.
pub(super) struct Renames {
    checkout: String,
    pub field: Entity<Field>,
    _hears: Subscription,
}

impl Rail {
    fn rename_set(&mut self, checkout: &str, name: &str, window: &mut Window, cx: &mut Cx<Self>) {
        let field = cx.new(|cx| {
            let mut field = Field::new("Name", cx).stops();
            field.set_text(name, cx);
            field.select_all(cx);
            field
        });
        let hears = |this: &mut Self,
                     field: &Entity<Field>,
                     event: &FieldEvent,
                     window: &mut _,
                     cx: &mut Cx<Self>| {
            match event {
                FieldEvent::Entered(_) => {
                    if let Some(it) = &this.renames {
                        let (of, name) = (it.checkout.clone(), field.read(cx).text().to_owned());
                        this.clusters.update(cx, |it, cx| it.rename_forward_set(&of, &name, cx));
                    }
                    this.stop_renaming(window, cx);
                }
                FieldEvent::Escaped => this.stop_renaming(window, cx),
                _ => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
            }
        };
        let _hears = here::subscribe(&field, window, cx, hears);
        window.focus(&field.focus_handle(cx), cx);
        self.renames = Some(Renames { checkout: checkout.to_owned(), field, _hears });
        self.color_form(cx);
        cx.notify();
    }

    fn stop_renaming(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        self.renames = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// What one that runs can be made into.
    fn offer(&self, id: u64, it: Offer, checkout: &str, cx: &mut Cx<Self>) -> Div {
        let (name, words, why) = it.said();
        let (page, checkout) = (self.page.clone(), PathBuf::from(checkout));
        let does = move |_: &mut Self, _: &mut Window, cx: &mut Cx<Self>| {
            let typed = it.clone().typed(checkout.clone());
            page.update(cx, |page, cx| page.opens(typed, cx));
        };
        let pressed = self.pressed(name, words, false, does, cx);
        let pressed = pressed.id(SharedString::from(format!("{name} {id}"))).h(px(20.0));
        div().flex().pt(px(2.0)).child(pressed.tooltip(tip(why, &self.theme)))
    }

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
        let renames = self.renames.as_ref().filter(|it| it.checkout == *checkout);
        drawn.extend(match (renames, stands.set) {
            (Some(it), _) => {
                let field = div().h(px(24.0)).px(px(6.0)).rounded(px(5.0)).border_1();
                let field = field.border_color(theme.accent).flex().items_center();
                let field = field.child(it.field.clone());
                Some(div().px(px(12.0)).py(px(4.0)).child(field).into_any_element())
            }
            (None, Some(set)) => {
                let name = div().px(px(12.0)).pb(px(2.0)).truncate().child(set.name.clone());
                Some(name.into_any_element())
            }
            (None, None) => None,
        });
        let entries = stands.set.map(|it| &*it.entries).unwrap_or_default();
        let count = entries.len();
        if count > 0 {
            drawn.push(self.quiet(format!("{} of {count} run", stands.up)));
        }
        let row_of = |entry: &Kept| {
            let runs = clusters.forward_of(checkout, entry);
            let is_there = runs.is_some_and(|it| matches!(it.state, State::Goes(_)));
            let (goes, state) = match runs {
                Some(it) => (&it.kept.goes, (!is_there).then(|| it.state.said())),
                None => (&entry.goes, None),
            };
            let offer = runs.and_then(|it| Some((it.id, offered::offers(it, clusters)?)));
            (goes.said(), is_there, state, offer)
        };
        let rows: Vec<_> = entries.iter().map(row_of).collect();
        let mut notes: Vec<_> = stands.notes.iter().map(|it| self.quiet(it.clone())).collect();
        notes.extend(clusters.unkept_sets().map(|it| self.failed(it.to_owned())));
        let named = stands.set.filter(|_| renames.is_none()).map(|it| it.name.clone());
        let (has_set, up, is_more) = (stands.set.is_some(), stands.up, stands.is_more);
        for (said, is_there, state, offer) in rows {
            let ink = if is_there { color(status::DONE) } else { theme.text3 };
            let state = state.map(|it| div().text_size(px(11.0)).text_color(theme.text3).child(it));
            let offer = offer.map(|(id, it)| self.offer(id, it, checkout, cx));
            let body = div().flex_1().min_w_0().child(div().truncate().child(said));
            let body = body.children(state).children(offer);
            let dot = div().flex_none().size(px(6.0)).rounded_full().bg(ink);
            let row = div().px(px(12.0)).py(px(3.0)).flex().items_center().gap(px(6.0));
            drawn.push(row.child(dot).child(body).into_any_element());
        }
        drawn.extend(notes);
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
            let does = move |this: &mut Self, _: &mut Window, cx: &mut Cx<Self>| {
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
        let renames = named.map(|name| {
            let of = checkout.clone();
            let does = move |this: &mut Self, window: &mut Window, cx: &mut Cx<Self>| {
                this.rename_set(&of, &name, window, cx);
            };
            self.pressed("rename forwards", "Rename…", false, does, cx)
        });
        let row = row.children(starts).children(stops).children(keeps);
        let row = row.children(renames).children(forgets);
        drawn.push(row.into_any_element());
        drawn
    }
}
