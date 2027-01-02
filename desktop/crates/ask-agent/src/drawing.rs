use gpui::accesskit::Role;
use gpui::{
    Context, Div, FontWeight, IntoElement, Render, SharedString, Stateful, Window, div, prelude::*,
    px,
};
use overterm_agents::brief::Prompt;
use overterm_window::{push, tick, tip};

use crate::{AskAgent, AskEvent, Goes};

impl AskAgent {
    fn label(&self, words: &'static str) -> Div {
        div()
            .flex_none()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text2)
            .child(words)
    }

    fn line(&self, words: impl Into<SharedString>) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text3).child(words.into())
    }

    fn target(
        &self,
        id: String,
        goes: Goes,
        name: String,
        is: String,
        can: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (theme, is_on) = (self.theme, self.goes == goes);
        let selector = id.clone();
        div()
            .id(SharedString::from(id))
            .debug_selector(move || selector)
            .role(Role::RadioButton)
            .aria_label(format!("{name}, {is}"))
            .aria_selected(is_on)
            .tab_index(0)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(28.0))
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_on, |it| it.bg(theme.accent).text_color(gpui::white()))
            .when(!is_on && can, |it| it.hover(move |it| it.bg(theme.row_hovered)))
            .when(!can, |it| it.opacity(0.5))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(div().flex_none().text_size(px(11.0)).opacity(0.85).child(is))
            .when(can, |it| {
                it.on_click(cx.listener(move |this, _, _, cx| {
                    (this.goes, this.is_chosen) = (goes, true);
                    cx.notify();
                }))
            })
    }

    fn targets(&self, cx: &Context<Self>) -> impl IntoElement {
        let running = self.targets.iter().enumerate().map(|(at, it)| {
            let id = format!("to {}", at + 1);
            self.target(id, Goes::To(it.pane), it.name.clone(), it.is.clone(), !it.asks, cx)
        });
        let folder = self.brief.folder.as_ref().filter(|_| self.brief.is_made);
        let folder = folder.and_then(|it| it.file_name()).map(|it| it.to_string_lossy());
        let news = self.news.iter().enumerate().map(|(at, (agent, is_there))| {
            let id = match at {
                0 => "to a new one".to_owned(),
                _ => format!("to a new {}", agent.command()),
            };
            let name = match &folder {
                Some(folder) => format!("New {} tab in {folder}", agent.name()),
                None => format!("New {} tab in this folder", agent.name()),
            };
            let is = if *is_there { String::new() } else { "not found".into() };
            self.target(id, Goes::New(*agent), name, is, true, cx)
        });
        div()
            .id("whom")
            .role(Role::RadioGroup)
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.0))
            .max_h(px(170.0))
            .overflow_y_scroll()
            .children(running)
            .children(news)
    }

    /// A box of what goes along.
    fn part(
        &self,
        id: &'static str,
        words: impl Into<SharedString>,
        is_on: bool,
        cx: &Context<Self>,
        flips: impl Fn(&mut Self) + 'static,
    ) -> Stateful<Div> {
        tick(id, words, None, is_on, &self.theme).debug_selector(move || id.into()).on_click(
            cx.listener(move |this, _, _, cx| {
                flips(this);
                cx.notify();
            }),
        )
    }

    fn parts(&self, cx: &Context<Self>) -> Div {
        const IDS: [&str; 8] =
            ["part 1", "part 2", "part 3", "part 4", "part 5", "part 6", "part 7", "part 8"];
        let told = self.told();
        let came = told.came.as_ref();
        let command = came.map(|_| {
            self.part("command", "The command", self.with.command, cx, |it| {
                it.with.command = !it.with.command;
            })
        });
        let failed = came.and_then(|it| it.exit).filter(|it| *it != 0 && self.with.command);
        let exit = failed.map(|code| {
            self.part("exit", format!("That it ended with {code}"), self.with.exit, cx, |it| {
                it.with.exit = !it.with.exit;
            })
        });
        let parts = told.parts.iter().zip(IDS).enumerate().map(|(at, (part, id))| {
            self.part(id, part.title.clone(), part.is_on, cx, move |it| {
                it.brief.parts[at].is_on = !it.brief.parts[at].is_on;
            })
        });
        let subject = self.line(self.brief.subject.clone()).truncate();
        let boxes = command.into_iter().chain(exit).chain(parts);
        let boxes = div().flex().flex_wrap().gap_x(px(16.0)).gap_y(px(5.0)).children(boxes);
        div().flex().flex_none().flex_col().gap(px(5.0)).child(subject).child(boxes)
    }

    fn sent(&self, prompt: &Prompt, cx: &Context<Self>) -> Div {
        let shows =
            self.part("shows", "Show what is sent", self.shows, cx, |it| it.shows = !it.shows);
        let lines = prompt.text.lines().map(|it| match it.is_empty() {
            true => div().child("\u{a0}"),
            false => div().child(it.to_owned()),
        });
        let text = self.shows.then(|| {
            div()
                .id("what is sent")
                .debug_selector(|| "what is sent".into())
                .track_scroll(&self.scroll)
                .max_h(px(220.0))
                .overflow_y_scroll()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(self.theme.term)
                .text_size(px(11.0))
                .children(lines)
        });
        let cut = prompt.is_cut.then(|| {
            self.line(match self.brief.is_made {
                true => "It is too long to be sent at once: not all of it goes.",
                false => "It is too long to be sent at once: of the longest only the end goes.",
            })
        });
        let values = match prompt.masked {
            1 => "1 value".to_owned(),
            many => format!("{many} values"),
        };
        let masked = (prompt.masked > 0).then(|| {
            let words = format!("Send unmasked: {values} like a credential");
            self.part("unmasked", words, self.with.unmasked, cx, |it| {
                it.with.unmasked = !it.with.unmasked;
            })
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.0))
            .child(shows)
            .children(text)
            .children(cut)
            .children(masked)
    }
}

impl Render for AskAgent {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, size, prompt) = (self.theme, window.viewport_size(), self.prompt(cx));
        let lacks = self.lacks(&prompt);
        let field = div()
            .debug_selector(|| "question".into())
            .flex_none()
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .child(self.question.clone());
        let stays = matches!(self.goes, Goes::To(_))
            .then(|| self.part("stays", "Stay here", self.stays, cx, |it| it.stays = !it.stays));
        let cancel = push("Cancel", false, &theme)
            .debug_selector(|| "cancel".into())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(AskEvent::Closed)));
        let copy = push("Copy", false, &theme)
            .debug_selector(|| "copy what is sent".into())
            .tooltip(tip("Copy what would be sent, and send nothing", &theme))
            .on_click(cx.listener(|this, _, _, cx| {
                let text = this.prompt(cx).text;
                cx.emit(AskEvent::Copies(text));
            }));
        let send = push("Send", lacks.is_none(), &theme)
            .debug_selector(|| "send".into())
            .when_some(lacks, |it, lacks| it.opacity(0.5).tooltip(tip(lacks, &theme)))
            .on_click(cx.listener(|this, _, _, cx| this.send(cx)));
        let content = div()
            .id("what is asked")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.0))
            .overflow_y_scroll()
            .child(self.label("Send to"))
            .child(self.targets(cx))
            .child(self.label("What goes with it"))
            .child(self.parts(cx))
            .child(self.sent(&prompt, cx));
        div()
            .id("ask an agent")
            .debug_selector(|| "ask an agent".into())
            .role(Role::Dialog)
            .aria_label("Ask an Agent")
            .tab_group()
            .on_key_down(cx.listener(Self::key))
            .w(px(520.0))
            .max_w(size.width - px(48.0))
            .max_h(size.height - px(64.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(content)
            .child(field)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .children(stays)
                    .child(div().flex_1())
                    .child(copy)
                    .child(cancel)
                    .child(send),
            )
    }
}
