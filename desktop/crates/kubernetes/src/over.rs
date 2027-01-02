//! What lies over the page: the pickers, the command bar, and the keys.

use gpui::accesskit::Role;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, SharedString, div, prelude::*, px};
use overterm_kube::change::spoken;
use overterm_window::{ChromeTheme, Icon, color, icon, status};

use crate::catalog::Section;
use crate::keys::KEYS;
use crate::page::{Over, Page};
use crate::picker::{Of, Picker};

fn hint(words: &'static str, theme: &ChromeTheme) -> Div {
    let hint = div().flex_none().px(px(12.0)).py(px(7.0)).border_t_1().border_color(theme.border);
    hint.text_size(px(11.0)).text_color(theme.text3).child(words)
}

impl Page {
    pub fn over_drawn(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = &self.theme;
        let (wide, content) = match self.over.as_ref()? {
            Over::Picker { picker, field, .. } => {
                let asks = div().px(px(12.0)).py(px(10.0)).child(field.clone());
                (
                    440.0,
                    div().flex().flex_col().min_h_0().child(asks).children(self.items(picker, cx)),
                )
            }
            Over::Command { field, chosen, .. } => {
                let colon = div().text_color(theme.text3).child(":");
                let asks = div().flex().gap(px(6.0)).px(px(12.0)).py(px(10.0)).child(colon);
                let asks = asks.child(div().flex_1().min_w_0().child(field.clone()));
                let all = self.completions(cx);
                let lines = all.into_iter().enumerate().map(|(at, it)| {
                    let small = div().min_w_0().truncate().text_color(theme.text3);
                    self.choice(at, at == *chosen)
                        .child(div().flex_none().child(it.text))
                        .child(small.text_size(px(11.0)).child(it.detail))
                });
                let hint = hint("↩ go · Tab complete · Esc close", theme);
                (480.0, div().flex().flex_col().child(asks).children(lines).child(hint))
            }
            Over::Scale { place, has, field, why, .. } => {
                let title = div().px(px(12.0)).pt(px(10.0)).font_weight(FontWeight::SEMIBOLD);
                let title = title.child(format!("Scale {}", spoken(place)));
                let small = div().px(px(12.0)).pt(px(2.0)).text_size(px(11.0));
                let small = match why {
                    Some(why) => small.text_color(color(status::FAILED)).child(why.clone()),
                    None => small.text_color(theme.text3).child(format!("Replicas now: {has}")),
                };
                let asks = div().px(px(12.0)).py(px(10.0)).child(field.clone());
                let all = div().flex().flex_col().child(title).child(small).child(asks);
                (400.0, all.child(hint("↩ goes on to the question · Esc close", theme)))
            }
            Over::Asks { asks, field, why, .. } => {
                let title = div().px(px(12.0)).pt(px(10.0)).font_weight(FontWeight::SEMIBOLD);
                let small = div().px(px(12.0)).pt(px(2.0)).text_size(px(11.0));
                let small = match why {
                    Some(why) => small.text_color(color(status::FAILED)).child(why.clone()),
                    None => small.text_color(theme.text3).child(asks.says()),
                };
                let typed = div().px(px(12.0)).py(px(10.0)).child(field.clone());
                let all = div().flex().flex_col().child(title.child(asks.title()));
                let hint = hint("↩ goes on to the question · Esc close", theme);
                (440.0, all.child(small).child(typed).child(hint))
            }
            Over::Forward { asks, field, why, .. } => {
                let title = div().px(px(12.0)).pt(px(10.0)).font_weight(FontWeight::SEMIBOLD);
                let edit = if asks.is_edit() { "Edit the Forward to" } else { "Forward" };
                let title = title.child(format!("{edit} {}", asks.target));
                let small = div().px(px(12.0)).pt(px(2.0)).text_size(px(11.0));
                let small = match (why, &asks.note) {
                    (Some(why), _) => small.text_color(color(status::FAILED)).child(why.clone()),
                    (_, Some(note)) => small.text_color(theme.orange_text).child(note.clone()),
                    _ if asks.offered.is_empty() => {
                        small.text_color(theme.text3).child("It names no port: type one.")
                    }
                    _ => small.text_color(theme.text3).child("127.0.0.1 only: local:remote"),
                };
                let ports = asks.offered.iter().enumerate().map(|(at, (it, _))| {
                    self.choice(at, at == asks.chosen).child(it.to_string()).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Some(Over::Forward { asks, .. }) = &this.over {
                                let by = at as isize - asks.chosen as isize;
                                this.step_port(by, cx);
                            }
                        },
                    ))
                });
                let ports = div().id("ports").min_h_0().overflow_y_scroll().children(ports);
                let asks = div().px(px(12.0)).py(px(10.0)).child(field.clone());
                let all = div().flex().flex_col().min_h_0().child(title).child(small).child(asks);
                (400.0, all.child(ports).child(hint("↩ forwards · ↑↓ another port · Esc", theme)))
            }
            Over::Left { title, lines } => {
                let head = div().flex_none().px(px(14.0)).pt(px(10.0)).child(title.clone());
                let lines = lines.iter().map(|it| div().flex_none().child(it.clone()));
                let all = div().id("left").min_h_0().overflow_y_scroll().flex().flex_col();
                let all = all.gap(px(6.0)).px(px(14.0)).py(px(8.0)).text_color(theme.text2);
                let head = head.font_weight(FontWeight::SEMIBOLD);
                let card = div().flex().flex_col().min_h_0().child(head).child(all.children(lines));
                (560.0, card.child(hint("Esc closes this", theme)))
            }
            Over::Keys => (560.0, self.keys()),
            Over::Compared(it) => (900.0, self.compared_drawn(it, cx)),
            Over::Namespaces(it) => (720.0, self.namespaces_drawn(it, cx)),
            Over::Access(it) => (780.0, self.access_drawn(it, cx)),
            Over::Setting(it) => (620.0, self.setting_drawn(it, cx)),
            Over::Resize(it) => (640.0, self.resize_drawn(it, cx)),
            Over::Quick(card) => (640.0, self.quick_drawn(card)),
        };
        let shadow = gpui::BoxShadow::new(px(0.), px(8.), gpui::black().opacity(0.3));
        let card = div()
            .id("over")
            .occlude()
            .w(px(wide))
            .max_h(gpui::relative(0.75))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(10.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .shadow(vec![shadow.blur_radius(px(24.))])
            .child(content);
        let ground = div()
            .id("around")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(72.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_over(window, cx)),
            )
            .child(card.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
        Some(ground.into_any_element())
    }

    fn choice(&self, at: usize, is_chosen: bool) -> gpui::Stateful<Div> {
        div()
            .id(("choice", at))
            .role(Role::ListBoxOption)
            .aria_selected(is_chosen)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(26.0))
            .px(px(12.0))
            .when(is_chosen, |it| it.bg(self.theme.row_selected))
    }

    fn items(&self, picker: &Picker, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let results = picker.results();
        let is_empty = results.is_empty();
        let lines = results.into_iter().enumerate().map(|(at, item)| {
            let checked = picker.is_checked(&item);
            let tick = checked.map(|is_on| {
                div()
                    .id(("box", at))
                    .role(Role::CheckBox)
                    .flex_none()
                    .size(px(14.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(theme.menu_edge)
                    .when(is_on, |it| {
                        it.bg(theme.accent).child(icon(Icon::CHECK, px(12.0), gpui::white()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Over::Picker { picker, .. }) = &mut this.over {
                            picker.index = at;
                        }
                        this.tick(cx);
                        cx.stop_propagation();
                    }))
            });
            let ink = if item.is_production { color(status::FAILED) } else { theme.text };
            let choice = item.choice.clone();
            let detail = div().min_w_0().truncate().text_size(px(11.0)).text_color(theme.text3);
            self.choice(at, at == picker.index)
                .aria_label(item.title.clone())
                .children(tick)
                .child(div().flex_1().min_w_0().truncate().text_color(ink).child(item.title))
                .child(detail.child(item.detail))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.picked(choice.clone(), window, cx);
                }))
        });
        let list = div().id("choices").min_h_0().overflow_y_scroll().children(lines);
        let said = |words: SharedString| {
            div().flex_none().px(px(12.0)).py(px(6.0)).text_color(theme.text2).child(words)
        };
        let words = match picker.of {
            Of::Namespaces => "↩ this one alone · ⌥↩ or its box ticks it · Esc done",
            Of::Contexts => "↩ look at it · Esc close",
            Of::Elsewhere { .. } => "↩ compare with it · Esc close",
            Of::Containers => "↩ into it · Esc close",
            Of::Revisions => "↩ asks first · Esc close",
            Of::Templates => "↩ opens its text, and nothing is sent yet · Esc close",
        };
        let note = picker.note.clone().map(|it| said(it.into()).into_any_element());
        let none = (is_empty).then(|| said("Nothing is called so.".into()).into_any_element());
        let all = note.into_iter().chain(none);
        all.chain([list.into_any_element(), hint(words, theme).into_any_element()]).collect()
    }

    fn keys(&self) -> Div {
        let theme = &self.theme;
        let line = |sign: &'static str, title: &'static str| {
            let sign = div().flex_none().w(px(44.0)).font_weight(FontWeight::SEMIBOLD).child(sign);
            let words = div().flex_1().min_w_0().child(title);
            div().flex().gap(px(8.0)).px(px(14.0)).py(px(3.0)).child(sign).child(words)
        };
        let sections = Section::ALL.map(|it| line(it.key(), it.title()));
        let keys = KEYS.iter().map(|it| line(it.sign, it.title));
        let all = div().id("keys").min_h_0().overflow_y_scroll().py(px(8.0));
        let all = all.children(sections).children(keys);
        div().flex().flex_col().min_h_0().child(all).child(hint("Any key closes this", theme))
    }
}
