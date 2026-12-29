//! The part under the tree: a button for each of the sides, and the lines of the
//! one that is open.

use gpui::accesskit::{Role, Toggled};
use gpui::{
    AnyElement, Context, Div, FontWeight, SharedString, Stateful, Window, div, prelude::*, px,
};
use overterm_window::{Icon, button, icon, push, tip};

use crate::panel::Shown;
use crate::sides::{Side, SideLine, TaskLine};

const INDENT: f32 = 12.0;

fn picture(side: Side) -> Icon {
    match side {
        Side::Links => Icon::BRANCH,
        Side::Outline => Icon::LIST,
        Side::Tags => Icon::BOOKMARK,
        Side::Tasks => Icon::CHECK,
    }
}

impl Shown {
    pub fn show_side(&mut self, side: Option<Side>, cx: &mut Context<Self>) {
        self.side = side;
        self.lay(cx);
    }

    pub fn lower(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let mut bar = div().flex().flex_none().items_center().gap(px(2.0)).h(px(30.0)).px(px(8.0));
        for side in Side::ALL {
            let is_open = self.side == Some(side);
            let shown = (!is_open).then_some(side);
            let press = button(side.name(), picture(side), px(22.0), side.name(), theme)
                .aria_toggled(if is_open { Toggled::True } else { Toggled::False })
                .when(is_open, |it| it.bg(theme.row_selected))
                .on_click(cx.listener(move |this, _, _, cx| this.show_side(shown, cx)));
            bar = bar.child(press);
        }
        let high = (window.viewport_size().height * 0.35).max(px(140.0));
        let open = self.side.map(|side| {
            let rows = self.side_lines.iter().enumerate();
            let rows: Vec<AnyElement> = rows.map(|(at, it)| self.side_line(at, it, cx)).collect();
            let list = div()
                .id("side")
                .role(Role::List)
                .aria_label(side.name())
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pb(px(4.0))
                .children(rows);
            let tasks = (side == Side::Tasks).then(|| self.which_tasks(cx));
            div().h(high).flex().flex_col().children(tasks).child(list)
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(theme.border)
            .child(bar)
            .children(open)
    }

    /// The note's tasks or the vault's, and of those the ones with these words.
    fn which_tasks(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let mut which = div().flex().gap(px(4.0));
        for (words, is_vaults) in [("This Note", false), ("Vault", true)] {
            let press = push(words, self.is_vaults == is_vaults, theme)
                .h(px(20.0))
                .text_size(px(11.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.is_vaults = is_vaults;
                    this.lay(cx);
                }));
            which = which.child(press);
        }
        let is_listed = self.is_vaults || self.current.is_none() && self.subject.is_none();
        let filter = is_listed.then(|| {
            div()
                .px(px(8.0))
                .h(px(22.0))
                .flex()
                .items_center()
                .rounded(px(6.0))
                .bg(theme.icon)
                .text_size(px(11.5))
                .child(self.task_filter.clone())
        });
        div()
            .flex_none()
            .px(px(10.0))
            .pb(px(4.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(which)
            .children(filter)
    }

    fn line(&self, at: usize, words: impl Into<SharedString>) -> Stateful<Div> {
        let hovered = self.theme.row_hovered;
        div()
            .id(("side line", at))
            .role(Role::Button)
            .aria_label(words)
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(4.0))
            .mx(px(4.0))
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .text_size(px(11.5))
            .text_color(self.theme.text2)
            .hover(move |style| style.bg(hovered))
    }

    fn side_line(&self, at: usize, line: &SideLine, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let dim = |words: SharedString| {
            div().min_w_0().truncate().text_size(px(10.5)).text_color(theme.text3).child(words)
        };
        let title = |words: &str| div().min_w_0().truncate().child(words.to_owned());
        match line {
            SideLine::Says(words) => div()
                .px(px(12.0))
                .py(px(6.0))
                .text_size(px(11.5))
                .text_color(theme.text3)
                .child(*words)
                .into_any_element(),
            SideLine::Title(words) => div()
                .px(px(12.0))
                .pt(px(6.0))
                .pb(px(2.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text3)
                .child(*words)
                .into_any_element(),
            SideLine::Subject(path) => {
                let (name, path) = (overterm_notes::vault::title(path).to_owned(), path.clone());
                self.line(at, format!("{name}, the last note open"))
                    .child(icon(Icon::BACK_IN_TIME, px(10.0), theme.text3))
                    .child(title(&name).text_size(px(10.5)))
                    .child(dim("— the last note open".into()))
                    .tooltip(tip(path.clone(), theme))
                    .on_click(cx.listener(move |this, _, window, cx| this.open(&path, window, cx)))
                    .into_any_element()
            }
            SideLine::From { path, title: name, says, line } => {
                let (path, line) = (path.clone(), *line);
                let words = div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(title(name).text_color(theme.text))
                    .child(
                        div()
                            .line_clamp(2)
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(says.clone()),
                    );
                self.line(at, format!("{name}: {says}"))
                    .child(words)
                    .tooltip(tip(path.clone(), theme))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_at(&path, line, window, cx);
                    }))
                    .into_any_element()
            }
            SideLine::To { path, title: name } => {
                let path = path.clone();
                self.line(at, name.clone())
                    .child(title(name).text_color(theme.text))
                    .tooltip(tip(path.clone(), theme))
                    .on_click(cx.listener(move |this, _, window, cx| this.open(&path, window, cx)))
                    .into_any_element()
            }
            SideLine::Unwritten(name) => {
                let written = name.clone();
                self.line(at, format!("Create “{name}”, not written yet"))
                    .child(title(name).text_color(theme.text3))
                    .child(dim("not written yet".into()))
                    .child(div().flex_1())
                    .child(div().flex_none().text_size(px(10.5)).child("Create"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.write_linked(&written, window, cx);
                    }))
                    .into_any_element()
            }
            SideLine::Heading { text, depth, line } => {
                let line = *line;
                self.line(at, text.clone())
                    .pl(px(8.0 + INDENT * *depth as f32))
                    .child(title(text))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let path = this.current.clone().or(this.subject.clone());
                        if let Some(path) = path {
                            this.open_at(&path, line, window, cx);
                        }
                    }))
                    .into_any_element()
            }
            SideLine::Tag { tag, depth, count, is_picked } => {
                let (is_picked, picked) = (*is_picked, tag.clone());
                let name = tag.rsplit('/').next().unwrap_or(tag);
                self.line(at, format!("#{tag}, {count}"))
                    .pl(px(8.0 + INDENT * *depth as f32))
                    .aria_selected(is_picked)
                    .when(is_picked, |it| it.bg(theme.row_selected))
                    .child(title(&format!("#{name}")).flex_1())
                    .child(dim(count.to_string().into()).flex_none())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tag = (!is_picked).then(|| picked.clone());
                        this.lay(cx);
                    }))
                    .into_any_element()
            }
            SideLine::Group { path, title: name, folder, count, is_open } => {
                let (folded, path) = (path.clone(), path.clone());
                let chevron = if *is_open { Icon::DOWN } else { Icon::MORE };
                let says = if *is_open { "Close" } else { "Open" };
                let fold = button(("fold", at), chevron, px(14.0), says, theme).on_click(
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if !this.folded.remove(&folded) {
                            this.folded.insert(folded.clone());
                        }
                        this.lay(cx);
                    }),
                );
                self.line(at, format!("{name}, {count}"))
                    .child(fold)
                    .child(title(name).font_weight(FontWeight::SEMIBOLD))
                    .child(dim(folder.clone().into()).flex_1())
                    .child(dim(count.to_string().into()).flex_none())
                    .tooltip(tip(path.clone(), theme))
                    .on_click(cx.listener(move |this, _, window, cx| this.open(&path, window, cx)))
                    .into_any_element()
            }
            SideLine::Task(task) => self.task(at, task, cx),
            SideLine::More(words) => {
                let all = push("Show All", false, theme).h(px(20.0)).text_size(px(11.0)).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.all_tasks = true;
                        this.lay(cx);
                    }),
                );
                let line = div().flex().items_center().gap(px(6.0)).px(px(12.0)).py(px(6.0));
                line.child(dim(words.clone().into())).child(all).into_any_element()
            }
        }
    }

    fn task(&self, at: usize, task: &TaskLine, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let (ticked, opened) = (task.clone(), task.clone());
        let is_done = task.is_done;
        let square = div()
            .id(("tick", at))
            .role(Role::CheckBox)
            .aria_label(task.text.clone())
            .aria_toggled(if is_done { Toggled::True } else { Toggled::False })
            .debug_selector(|| format!("tick {}", task.words))
            .tab_index(0)
            .flex_none()
            .mt(px(2.0))
            .size(px(12.0))
            .rounded(px(3.0))
            .border_1()
            .border_color(theme.text3)
            .when(is_done, |it| it.bg(theme.accent))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.tick(&ticked, window, cx);
            }));
        let late = if task.is_overdue { theme.orange_text } else { theme.text3 };
        let date = task
            .date
            .clone()
            .map(|it| div().flex_none().text_size(px(10.0)).text_color(late).child(it));
        self.line(at, task.text.clone())
            .items_start()
            .gap(px(6.0))
            .child(square)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_clamp(2)
                    .when(is_done, |it| it.line_through().text_color(theme.text3))
                    .child(task.text.clone()),
            )
            .children(date)
            .tooltip(tip(task.path.clone(), theme))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_at(&opened.path, opened.line, window, cx);
            }))
            .into_any_element()
    }
}
