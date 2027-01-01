//! The page's list as the shared list sees it: a row's look and cells, and
//! what a press or a key on it does.

use gpui::{Context, FocusHandle, FontWeight, Hsla, Pixels, Point, Window, div, prelude::*, px};
use overterm_resource_list::{Cell, Listing, Lists, Look};
use overterm_window::{ChromeTheme, Entry, color, status, status_dot};

use crate::page::DockerPage;
use crate::rows::{Col, Made, Name, Row, Tone};

pub fn tone_color(tone: Tone, theme: &ChromeTheme) -> Hsla {
    match tone {
        Tone::Running => color(status::DONE),
        Tone::Waiting => theme.orange_text,
        Tone::Failed => color(status::FAILED),
        Tone::Stopped => theme.text3,
    }
}

/// The tone's status dot: its colour, and a shape besides where the theme asks
/// (Settings ▸ Accessibility ▸ Status shapes).
pub fn tone_dot(tone: Tone, theme: &ChromeTheme) -> gpui::Div {
    status_dot(tone.dot_kind(), tone_color(tone, theme), px(7.0), theme)
}

/// A dot of the tone, and words.
pub fn dotted(
    words: impl Into<gpui::SharedString>,
    tone: Tone,
    ink: Hsla,
    theme: &ChromeTheme,
) -> gpui::Div {
    let weight = if tone == Tone::Failed { FontWeight::MEDIUM } else { FontWeight::NORMAL };
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(6.0))
        .child(tone_dot(tone, theme))
        .child(div().min_w_0().truncate().font_weight(weight).text_color(ink).child(words.into()))
}

impl DockerPage {
    pub(crate) fn made(&self, cx: &gpui::App) -> Made {
        let hub = self.hub.read(cx);
        Made {
            usages: hub.usages.clone(),
            remote_host: hub.snapshot.published_host.clone(),
            planned: self.planned.clone(),
            builds: self.extra.builds.clone(),
            models: self.extra.models.clone(),
            apple: self.extra.apple.clone(),
        }
    }
}

impl Lists for DockerPage {
    type Name = Name;
    type Column = Col;

    fn listing(&self) -> &Listing<Name, Col> {
        &self.part().listing
    }

    fn listing_mut(&mut self) -> &mut Listing<Name, Col> {
        &mut self.part_mut().listing
    }

    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn count(&self) -> usize {
        self.rows().len()
    }

    fn name(&self, at: usize) -> Option<Name> {
        self.rows().get(at).map(Row::name)
    }

    fn place(&self, name: &Name) -> Option<usize> {
        self.rows().iter().position(|it| it.name() == *name)
    }

    fn look(&self, at: usize, cx: &Context<Self>) -> Look {
        let Some(row) = self.rows().get(at) else { return Look::default() };
        let made = self.made(cx);
        let spoken = row.spoken(&made).into();
        let Row::Group(group) = row else {
            let is_dim = self.busy.contains(&row.name());
            return Look { depth: row.depth(), spoken, is_dim, ..Look::default() };
        };
        let theme = &self.theme;
        let across = div()
            .h_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                dotted(group.title.clone(), group.tone, theme.text, theme)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(div().min_w_0().truncate().text_color(theme.text3).child(group.said.clone()));
        Look {
            is_open: Some(!self.folded.contains(&group.id)),
            spoken,
            across: Some(across.into_any_element()),
            ..Look::default()
        }
    }

    fn cell(&self, at: usize, column: &Col, cx: &Context<Self>) -> Cell {
        let theme = &self.theme;
        let Some(row) = self.rows().get(at) else { return Cell::words("") };
        let made = self.made(cx);
        let words = row.text(*column, &made);
        if let (Row::Container { container, .. }, Col::State) = (row, column) {
            let tone = Tone::of(container);
            let ink = if tone == Tone::Failed { tone_color(tone, theme) } else { theme.text2 };
            return Cell::drawn(dotted(words.clone(), tone, ink, theme)).help(words);
        }
        if let (Row::Image { image, .. }, Col::Name) = (row, column) {
            let hub = self.hub.read(cx);
            let chip = crate::updates::badge(image, self, cx);
            let scanned = hub
                .scans
                .of(&image.id)
                .and_then(|it| it.state.report())
                .map(|it| it.short_summary());
            if chip.is_some() || scanned.as_ref().is_some_and(|it| !it.is_empty()) {
                let pill = |said: String, ink: gpui::Hsla| {
                    div()
                        .flex_none()
                        .px(px(5.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(10.0))
                        .text_color(ink)
                        .child(said)
                };
                let drawn = div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .min_w_0()
                    .child(div().min_w_0().truncate().text_color(theme.text).child(words.clone()))
                    .children(chip.map(|(said, _)| pill(said.into(), theme.green_text)))
                    .children(scanned.filter(|it| !it.is_empty()).map(|it| pill(it, theme.text2)));
                let help =
                    chip.map_or_else(|| words.clone(), |(_, help)| format!("{words} — {help}"));
                return Cell::drawn(drawn).help(help);
            }
        }
        let ink = if *column == Col::Name { theme.text } else { theme.text2 };
        let help = (words.chars().count() > 18).then(|| words.clone());
        let cell = Cell::words(words).color(ink);
        match help {
            Some(help) => cell.help(help),
            None => cell,
        }
    }

    fn sorted(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.make(cx);
    }

    /// The detail, once open, follows a plain press.
    fn pressed(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        if self.opened.is_some()
            && let Some(name) = self.name(at)
        {
            self.open_detail(name, cx);
        }
    }

    fn opened(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(name) = self.name(at) {
            self.open_detail(name, cx);
        }
    }

    /// Space shows the detail, or hides it.
    fn peeked(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        if self.opened.is_some() {
            self.close_detail(cx);
        } else if let Some(name) = self.name(at) {
            self.open_detail(name, cx);
        }
    }

    fn folded(&mut self, at: usize, is_open: bool, cx: &mut Context<Self>) {
        if let Some(Row::Group(group)) = self.rows().get(at) {
            let id = group.id.clone();
            self.fold(&id, is_open, cx);
        }
    }

    fn menu(&self, chosen: &[Name], cx: &Context<Self>) -> Vec<Entry> {
        self.verbs_menu(chosen, cx)
    }

    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return;
        }
        let _ = self.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
    }
}
