//! Which pods, containers and lines of a merged log are read: a form above it.

use gpui::{Context, Div, Entity, Focusable, Subscription, div, prelude::*, px};
use overterm_field::{Field, FieldEvent};
use overterm_kube_detail::detail::Logs;
use overterm_kube_detail::log::{Filter, PARTS};
use overterm_window::{ChromeTheme, Icon, color, push, status};

use super::super::view::bar;
use crate::page::Page;

pub struct Form {
    pub fields: [Entity<Field>; 5],
    _hears: [Subscription; 5],
}

impl Form {
    /// What is typed, or what is wrong with it.
    fn filter(&self, cx: &gpui::App) -> Result<Filter, String> {
        Filter::new(self.fields.each_ref().map(|it| it.read(cx).text().to_owned()))
    }
}

impl Page {
    pub fn turn_form(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.opened_detail().is_some_and(|it| it.form.is_some()) {
            return self.close_form(cx);
        }
        let words = self.opened_detail().and_then(|opened| {
            opened.kept.read(|it| match it.logs() {
                Logs::Many(merged) => Some(merged.filter().words().clone()),
                _ => None,
            })
        });
        let Some(words) = words else { return };
        let mut words = words.into_iter();
        let fields = PARTS.map(|(_, example)| {
            let text = words.next().unwrap_or_default();
            let field = cx.new(|cx| {
                let mut field = Field::new(example, cx);
                field.set_text(&text, cx);
                field
            });
            self.color(&field, cx);
            field
        });
        let _hears = fields.each_ref().map(|field| {
            cx.subscribe(field, |this, field, event, cx| match event {
                FieldEvent::Entered(_) => this.apply_form(cx),
                FieldEvent::Escaped => this.close_form(cx),
                FieldEvent::Changed => cx.notify(),
                _ => this.clipboard(&field, event, cx),
            })
        });
        window.focus(&fields[0].focus_handle(cx), cx);
        if let Some(opened) = self.opened_detail_mut() {
            opened.form = Some(Form { fields, _hears });
        }
        cx.notify();
    }

    fn close_form(&mut self, cx: &mut Context<Self>) {
        if let Some(opened) = self.opened_detail_mut() {
            opened.form = None;
        }
        let focus = self.focus.clone();
        let _ = self.own.update(cx, |_, window, cx| window.focus(&focus, cx));
        cx.notify();
    }

    /// Every container is read again from its start.
    pub fn apply_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.opened_detail().and_then(|it| it.form.as_ref()) else { return };
        let Ok(filter) = form.filter(cx) else { return };
        if let Some(opened) = self.opened_detail() {
            opened.kept.with(|it, _| {
                if let Logs::Many(merged) = it.logs() {
                    merged.pick(filter);
                }
            });
        }
        // The keyboard may be a field's that is told of right now.
        let page = cx.weak_entity();
        cx.defer(move |cx| drop(page.update(cx, |it, cx| it.close_form(cx))));
    }

    pub(super) fn form_drawn(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let theme: &ChromeTheme = &self.theme;
        let problem = form.filter(cx).err();
        let is_wrong = problem.is_some();
        let field = |(at, (title, _)): (usize, &(&str, &str))| {
            let title = div().flex_none().w(px(92.0)).text_right().child((*title).to_owned());
            let field = overterm_resource_list::filter_box(&form.fields[at], Icon::SEARCH, theme);
            let line = div().flex().items_center().gap(px(8.0)).child(title);
            line.child(field.flex_1().min_w_0())
        };
        let clear = push("Clear", false, theme).on_click(cx.listener(|this, _, _, cx| {
            let form = this.opened_detail().and_then(|it| it.form.as_ref());
            for field in form.into_iter().flat_map(|it| it.fields.clone()) {
                field.update(cx, |it, cx| it.set_text("", cx));
            }
            cx.notify();
        }));
        let cancel = push("Cancel", false, theme)
            .on_click(cx.listener(|this, _, _, cx| this.close_form(cx)));
        let apply = push("Apply", !is_wrong, theme)
            .when(is_wrong, |it| it.opacity(0.4))
            .on_click(cx.listener(|this, _, _, cx| this.apply_form(cx)));
        let ends = div().flex().gap(px(8.0)).child(clear).child(div().flex_1());
        let problem = problem.map(|it| div().text_color(color(status::FAILED)).child(it));
        bar(theme)
            .flex_col()
            .items_stretch()
            .py(px(8.0))
            .child("Regular expressions, case aside; empty picks everything")
            .children(PARTS.iter().enumerate().map(field))
            .children(problem)
            .child(ends.child(cancel).child(apply))
    }
}
