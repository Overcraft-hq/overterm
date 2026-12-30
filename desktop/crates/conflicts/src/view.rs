//! The panes drawn: a strip over the file while conflicts are left in it,
//! with the sides' switch; and with the sides, ours | the file | theirs.

use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, Render, SharedString, Stateful, Window, div,
    prelude::*, px, uniform_list,
};
use overterm_editor::Look;
use overterm_git::conflict::Side;

use crate::ConflictPanes;

impl ConflictPanes {
    fn strip(&self, look: &Look, cx: &mut Context<Self>) -> Option<Div> {
        if self.left == 0 && self.said.is_none() {
            return None;
        }
        let words: SharedString = match (&self.said, self.left) {
            (Some(said), _) => said.clone(),
            (None, 1) => "1 conflict left".into(),
            (None, many) => format!("{many} conflicts left").into(),
        };
        let switch = (self.left > 0).then(|| {
            let name = if self.shows_sides { "File Alone" } else { "Three Panes" };
            button("conflict panes", name, look)
                .on_click(cx.listener(|panes, _, _, cx| panes.toggle_sides(cx)))
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(24.))
                .flex_none()
                .text_size(px(11.5))
                .text_color(look.dim)
                .bg(look.background.blend(look.note.opacity(0.08)))
                .border_b_1()
                .border_color(look.border)
                .child(div().flex_1().truncate().child(words))
                .children(switch),
        )
    }

    fn side(&self, side: Side, look: &Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sides = self.sides.as_ref()?;
        let text = sides.side(side).clone();
        let current = self.current;
        let shade = if side == Side::Ours { look.added } else { look.note };
        let (font, size, height) = (look.font.clone(), look.font_size, look.line_height);
        let (fore, back) = (look.text, look.background);
        let id = if side == Side::Ours { "conflict ours" } else { "conflict theirs" };
        let name = if side == Side::Ours { "Accept Ours" } else { "Accept Theirs" };
        let scroll = self.scrolls[usize::from(side == Side::Theirs)].clone();
        let count = text.lines.len();
        let lines = uniform_list(id, count, move |range, _, _| {
            range
                .map(|line| {
                    let tone = match text.conflict_at(line) {
                        Some(index) if Some(index) == current => shade.opacity(0.30),
                        Some(_) => shade.opacity(0.12),
                        None => Hsla::transparent_black(),
                    };
                    div()
                        .h(px(size * height))
                        .px_2()
                        .bg(tone)
                        .whitespace_nowrap()
                        .child(text.lines[line].clone())
                        .into_any_element()
                })
                .collect()
        })
        .track_scroll(&scroll)
        .flex_1()
        .font(font)
        .text_size(px(size))
        .text_color(fore);
        let accept = button(name, name, look).on_click(
            cx.listener(move |panes, _, window, cx| panes.accept(Some(side), window, cx)),
        );
        let bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .h(px(26.))
            .flex_none()
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(sides.side(side).title(side)),
            )
            .when(current.is_some() && !self.editor.read(cx).is_read_only(), |bar| {
                bar.child(accept)
            });
        let edge = if side == Side::Ours { div().border_r_1() } else { div().border_l_1() };
        Some(
            edge.id(id)
                .debug_selector(move || id.to_owned())
                .border_color(look.border)
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .bg(back)
                .text_color(fore)
                .child(bar)
                .child(lines)
                .into_any_element(),
        )
    }
}

fn button(id: &'static str, name: &'static str, look: &Look) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .px_2()
        .py(px(1.))
        .rounded_sm()
        .border_1()
        .border_color(look.border)
        .bg(look.raised)
        .text_size(px(11.))
        .text_color(look.text)
        .cursor_pointer()
        .hover(|it| it.bg(look.chosen))
        .child(name)
}

impl Render for ConflictPanes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.editor.read(cx).look().clone();
        let strip = self.strip(&look, cx);
        let editor = div().flex_1().min_w_0().h_full().child(self.editor.clone());
        let body = if self.shows_sides() {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .children(self.side(Side::Ours, &look, cx))
                .child(editor)
                .children(self.side(Side::Theirs, &look, cx))
        } else {
            div().flex().flex_1().min_h_0().child(editor)
        };
        div().size_full().flex().flex_col().children(strip).child(body)
    }
}
