//! The detail's frame: what shows, its tabs, and why there is nothing yet.

use gpui::accesskit::{Role, Toggled};
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use overterm_kube::change::Act;
use overterm_kube_detail::detail::State;
use overterm_kube_detail::follow::has_rollout;
use overterm_kube_detail::tab::Tab;
use overterm_window::{ChromeTheme, Icon, button, color, icon, push, status, tip};

use super::Opened;
use crate::follows;
use crate::keys;
use crate::leading::{Here, has_containers};
use crate::page::Page;

const WITHHELD: &str = "A Secret's keys and values come only with the object itself, and one GET \
     of it returns every value at once — so the detail doesn't ask for it. The list shows its \
     type and how many keys it has.";
const NO_SHOWING: &str = "Showing a Secret's values isn't in this version yet.";

pub fn key_of(tab: Tab) -> Option<&'static str> {
    match tab {
        Tab::Logs => Some("l"),
        Tab::Yaml => Some("i"),
        Tab::Events => Some("v"),
        Tab::History => Some("h"),
        Tab::Metrics => Some("m"),
        Tab::Overview | Tab::Runs | Tab::Network | Tab::Files => None,
    }
}

/// In small letters above a part.
pub fn caption(words: impl Into<SharedString>, theme: &ChromeTheme) -> Div {
    let words: SharedString = words.into().to_uppercase().into();
    let caption = div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD);
    caption.text_color(theme.text3).child(words)
}

/// A line under the tabs: what the tab says, and what there is to press.
pub fn bar(theme: &ChromeTheme) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.0))
        .min_h(px(32.0))
        .px(px(12.0))
        .py(px(4.0))
        .border_b_1()
        .border_color(theme.border)
        .text_size(px(11.0))
        .text_color(theme.text3)
}

/// One of those over a detail.
pub fn tab(
    title: &'static str,
    help: impl Into<SharedString>,
    is_shown: bool,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let hovered = theme.row_hovered;
    div()
        .id(title)
        .debug_selector(move || format!("tab {title}"))
        .role(Role::Tab)
        .aria_label(title)
        .aria_selected(is_shown)
        .flex()
        .flex_none()
        .items_center()
        .h(px(24.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .text_color(theme.text2)
        .hover(move |style| style.bg(hovered))
        .when(is_shown, |it| {
            it.bg(theme.row_selected).text_color(theme.text).font_weight(FontWeight::SEMIBOLD)
        })
        .tooltip(tip(help, theme))
        .child(title)
}

/// Words in the middle of a tab that has nothing else.
pub fn alone(words: impl Into<SharedString>, theme: &ChromeTheme) -> Div {
    let words = div().max_w(px(380.0)).text_center().text_color(theme.text2).child(words.into());
    div().size_full().flex().flex_col().items_center().justify_center().gap(px(10.0)).child(words)
}

impl Page {
    pub fn detail_drawn(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let opened = self.opened_detail()?;
        let theme = self.theme;
        let (state, problem) =
            opened.kept.read(|it| (it.state().clone(), it.problem().map(ToOwned::to_owned)));
        let content = self.tab_drawn(&state, cx);
        let line = |words: String, ink| {
            let line = div().flex_none().px(px(12.0)).pb(px(6.0)).text_size(px(11.0));
            line.text_color(ink).child(words)
        };
        let gone = (state == State::Gone)
            .then(|| line("It is gone: this is how it was last.".into(), theme.orange_text));
        let problem = problem.map(|it| line(format!("Not followed now: {it}"), theme.orange_text));
        let opened = self.opened_detail()?;
        let drawn = div()
            .id("detail")
            .debug_selector(|| "detail".into())
            .size_full()
            .flex()
            .flex_col()
            .child(self.detail_header(opened, cx))
            .child(self.tabs(opened, cx))
            .children(gone)
            .children(problem)
            .child(div().flex_1().min_h_0().child(content));
        Some(drawn.into_any_element())
    }

    fn detail_header(&self, opened: &Opened, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let place = &opened.place;
        let goes = self.visits().map(|it| (it.can_go_back(), it.can_go_forward()));
        let (back, forward) = goes.unwrap_or_default();
        let context = self.looks.as_ref().map(|it| it.context.name.clone()).unwrap_or_default();
        let namespace = place.namespace.clone().unwrap_or_else(|| "cluster-wide".into());
        let version = match &*place.kind.group {
            "" => place.kind.version.clone(),
            group => format!("{group}/{}", place.kind.version),
        };
        let kubectl = self.detail_as_kubectl().unwrap_or_default();
        let turned = |it: Div| it.flex_none().size(px(22.0));
        let back = turned(div()).child(
            button("back", Icon::BACK, px(22.0), "Back  [", theme)
                .when(!back && !self.is_over_its_app(cx), |it| it.opacity(0.35))
                .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
        );
        let forward = turned(div()).child(
            button("forward", Icon::MORE, px(22.0), "Forward  ]", theme)
                .when(!forward, |it| it.opacity(0.35))
                .on_click(cx.listener(|this, _, _, cx| this.go_forward(cx))),
        );
        let kind = div().pl(px(4.0)).flex_1().min_w_0().truncate();
        let kind = kind.text_size(px(11.0)).font_weight(FontWeight::MEDIUM);
        let copy = button(
            "copy kubectl",
            Icon::LIST,
            px(22.0),
            format!("Copy as kubectl — {kubectl}"),
            theme,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(line) = this.detail_as_kubectl() {
                this.copy(line, cx);
                this.say("Copied as kubectl.", cx);
            }
        }));
        let refresh = button("read again", Icon::REFRESH, px(22.0), "Read it again", theme)
            .on_click(cx.listener(|this, _, _, cx| this.read_again(cx)));
        let close = button("close detail", Icon::CLOSE, px(22.0), "Close  Esc", theme).on_click(
            cx.listener(|this, _, window, cx| {
                this.close_detail(window, cx);
            }),
        );
        let top = div().flex().items_center().gap(px(4.0));
        let top = top.child(back).child(forward);
        let top = top.child(kind.text_color(theme.text3).child(place.title.clone()));
        let of = place.kind.to_string();
        let verbs = keys::verbs(&of).map(|(label, sign)| {
            let why = self.why_not_by(sign, std::slice::from_ref(place), cx);
            let verb = match why {
                Some(why) => crate::view::greyed(label, label, why, theme),
                None if sign == "a" => crate::view::chip(label, label, theme)
                    .debug_selector(move || label.into())
                    .on_click(cx.listener(|this, _, _, cx| this.ask_about_shown(cx))),
                None => crate::view::chip(label, label, theme)
                    .debug_selector(move || format!("verb {label}"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.press(sign, window, cx);
                    })),
            };
            verb.h(px(22.0)).text_size(px(11.0))
        });
        let follow = has_rollout(&place.kind).then(|| {
            let (title, of) = (follows::title(self.is_followed(place, cx)), place.clone());
            crate::view::chip("follow", title, theme)
                .debug_selector(|| "follow the rollout".into())
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_follow(&of, cx)))
                .h(px(22.0))
                .text_size(px(11.0))
        });
        let here = Here::ALL.into_iter().filter(|_| has_containers(place)).map(|what| {
            let (label, of) = (what.title(), place.clone());
            let verb = match self.why_not_here(std::slice::from_ref(place), cx) {
                Some(why) => crate::view::greyed(label, label, why, theme),
                None => crate::view::chip(label, label, theme)
                    .debug_selector(move || format!("verb {label}"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.here(what, std::slice::from_ref(&of), window, cx);
                    })),
            };
            verb.h(px(22.0)).text_size(px(11.0))
        });
        let verbs = verbs.chain(here).chain(follow);
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(12.0))
            .child(top.child(refresh).child(copy).child(close))
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .child(place.name.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(11.0))
                    .text_color(theme.text2)
                    .child([namespace, version, context].join(" · ")),
            )
            .child(div().pt(px(4.0)).flex().flex_wrap().gap(px(4.0)).children(verbs))
    }

    fn tabs(&self, opened: &Opened, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let tabs = Tab::of(&opened.place).map(|tab| {
            let (is_shown, title) = (tab == self.tab, tab.title());
            let key = key_of(tab).map(|it| format!(" ({it})")).unwrap_or_default();
            let help = format!("{title}{key} — {{ and }} step through the tabs");
            self::tab(title, help, is_shown, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.show_tab(tab, cx)))
        });
        let row = div().flex_none().flex().flex_wrap().gap(px(4.0)).px(px(12.0)).pb(px(8.0));
        row.border_b_1().border_color(theme.border).children(tabs)
    }

    fn tab_drawn(&mut self, state: &State, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        // Whatever became of the object, what was typed is there.
        if self.tab == Tab::Yaml
            && let Some(edit) = self.edit_here()
        {
            return match self.is_text_apart() {
                true => self.text_is_apart(cx),
                false => self.edit_drawn(edit, cx),
            };
        }
        // What a Secret's events say isn't in it.
        match state {
            State::Withheld if self.tab != Tab::Events => return self.withheld(),
            State::Failed(why) if self.tab != Tab::Events => {
                let again = push("Try Again", false, &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.read_again(cx)));
                return alone(why.clone(), &theme).child(again).into_any_element();
            }
            State::Loading => return alone("Reading it…", &theme).into_any_element(),
            _ => {}
        }
        match self.tab {
            Tab::Overview => self.overview(cx),
            Tab::Logs => self.logs_drawn(cx),
            Tab::Yaml => self.yaml(cx),
            Tab::Events => self.events_drawn(cx),
            Tab::History => match self.opened_detail() {
                Some(it) if it.place.is("", "namespaces") => self.changes_drawn(cx),
                _ => self.history_drawn(cx),
            },
            Tab::Runs => self.runs_drawn(cx),
            Tab::Network => self.reach_drawn(cx),
            Tab::Files => self.files_drawn(cx),
            Tab::Metrics => self.metrics_drawn(cx),
        }
    }

    fn withheld(&self) -> AnyElement {
        let theme = &self.theme;
        let title = div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child("Not read");
        let show = crate::view::greyed("show values", "Show Values", NO_SHOWING, theme);
        let lock = icon(Icon::LOCK, px(13.0), theme.text3);
        div()
            .p(px(16.0))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.0))
            .child(div().flex().items_center().gap(px(8.0)).child(lock).child(title))
            .child(div().text_color(theme.text2).child(WITHHELD))
            .child(show)
            .into_any_element()
    }

    /// Everything of it anew, the lists of its tree too.
    pub fn read_again(&mut self, cx: &mut Context<Self>) {
        if let Some(opened) = self.opened_detail() {
            opened.kept.with(|it, _| it.refresh());
        }
        if self.opened_detail().is_some_and(|it| it.served.is_some()) {
            self.read_served(cx);
        }
        cx.notify();
    }

    fn yaml(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(opened) = self.opened_detail_mut() else { return div().into_any_element() };
        let had = opened.yaml.as_ref().map(|it| it.of);
        let made = opened.kept.read(|it| {
            let (of, object) = (it.news.object, it.object()?);
            (had != Some(of))
                .then(|| super::text::Text::new(of, &overterm_kube_detail::yaml::shown(object)))
        });
        opened.yaml = made.or(opened.yaml.take());
        let has_more = opened.kept.read(|it| it.object().is_some_and(|it| it.has_more));
        let text = match opened.served.as_ref().map(|it| &it.came) {
            None => opened.yaml.as_ref().ok_or("There is nothing to show."),
            Some(None) => Err("Reading it…"),
            Some(Some(came)) => came.as_ref().map_err(|why| &**why),
        };
        let is_served = opened.served.is_some();
        let lines = match text {
            Ok(text) => super::text::yaml(text, &opened.lines, &theme),
            Err(why) => alone(why.to_owned(), &theme).into_any_element(),
        };
        let says = match is_served {
            true => "As the server sent it · secret-looking env values hidden",
            false => {
                "Without managedFields and the last-applied annotation · secret-looking env values \
                 hidden"
            }
        };
        let words = if is_served { "✓ As served" } else { "As served" };
        // Whole it has `kubectl`'s copy of a ConfigMap's values too.
        let is_values = opened.place.is("", "configmaps");
        let served = ((has_more && !is_values) || is_served).then(|| {
            push(words, false, &theme)
                .id("as served")
                .debug_selector(|| "as served".into())
                .role(Role::CheckBox)
                .aria_label("As served")
                .aria_toggled(if is_served { Toggled::True } else { Toggled::False })
                .tooltip(tip("With who wrote which field, and kubectl's copy of it", &theme))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_served(cx)))
        });
        let copy = push("Copy", false, &theme).on_click(cx.listener(|this, _, _, cx| {
            let text = this.opened_detail().and_then(|it| match &it.served {
                Some(served) => Some(served.came.as_ref()?.as_ref().ok()?.whole()),
                None => Some(it.yaml.as_ref()?.whole()),
            });
            if let Some(text) = text {
                this.copy(text, cx);
                this.say("Copied.", cx);
            }
        }));
        let place = self.opened_detail().map(|it| it.place.clone());
        let why = place.and_then(|it| self.why_not(Act::Apply, &[it], cx));
        let edit = match why {
            Some(why) => crate::view::greyed("edit the text", "Edit", why, &theme),
            None => push("Edit", false, &theme)
                .debug_selector(|| "edit the text".into())
                .tooltip(tip("Edit the YAML  y", &theme))
                .on_click(cx.listener(|this, _, _, cx| this.edit_chosen(cx))),
        };
        let says = div().flex_1().min_w_0().truncate().child(says);
        let bar = bar(&theme).child(says).children(served).child(copy).child(edit);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(div().flex_1().min_h_0().py(px(6.0)).child(lines))
            .into_any_element()
    }
}

/// `read just now`, `read 12 s ago`.
pub fn read_ago(read: i64, now: i64) -> String {
    match (now - read).max(0) / 1_000 {
        ..10 => "read just now".into(),
        it @ ..60 => format!("read {it} s ago"),
        it @ ..3_600 => format!("read {} min ago", it / 60),
        it => format!("read {} h ago", it / 3_600),
    }
}

pub fn failed() -> gpui::Hsla {
    color(status::FAILED)
}

/// What is wrong, in a tab that has more to say.
pub fn wrong(why: impl Into<SharedString>) -> Div {
    div().text_color(failed()).child(why.into())
}
