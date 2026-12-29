//! The page drawn.

use std::collections::HashSet;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, MouseButton, Render, SharedString, Stateful,
    Window, div, prelude::*, px,
};
use overterm_kube::settings::Class;
use overterm_kube::{Auth, Heading, Stand};
use overterm_kube_rows::export::{self, Format};
use overterm_kube_rows::filter::WORDS;
use overterm_kube_rows::health::says_what_is_wrong;
use overterm_kube_rows::problem::SignIn;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::shown::Layout;
use overterm_resource_list::{at_side, beside_side, filter_box, head, list, with_detail};
use overterm_window::commands::AskSelection;
use overterm_window::{ChromeTheme, Entry, Icon, MenuItem, button, color, icon, push, status, tip};

use crate::catalog::{Offered, Section};
use crate::clusters::wall;
use crate::page::{Page, Shows};
use crate::panel::Typed;
use crate::picker::{Of, class_said, class_title};
use crate::setting::NO_SETTINGS;
use crate::template;

const SIDE: f32 = 230.0;

/// One word of how a context is: a dot's colour.
pub fn class_color(class: Class, theme: &ChromeTheme) -> Hsla {
    match class {
        Class::Production => color(status::FAILED),
        Class::Remote => theme.accent,
        Class::Local => color(status::DONE),
    }
}

/// Words with a border, to be pressed.
pub fn chip(
    id: &'static str,
    words: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let (words, hovered): (SharedString, _) = (words.into(), theme.row_hovered);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(words.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .h(px(24.0))
        .max_w(px(220.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.0))
        .text_color(theme.text2)
        .hover(move |style| style.bg(hovered))
        .child(div().min_w_0().truncate().child(words))
}

/// The same, greyed, with the reason on it.
pub fn greyed(
    id: &'static str,
    words: &'static str,
    why: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let why = why.into();
    chip(id, words, theme)
        .opacity(0.45)
        .cursor_default()
        .tooltip(tip(why.clone(), theme))
        .aria_description(why)
}

fn heading(words: impl Into<SharedString>, theme: &ChromeTheme) -> Div {
    let words: SharedString = words.into().to_uppercase().into();
    div()
        .px(px(10.0))
        .pt(px(10.0))
        .pb(px(3.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text3)
        .child(words)
}

/// In the middle of a page that has nothing to list.
fn note(
    title: impl Into<SharedString>,
    words: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Div {
    let words: SharedString = words.into();
    let lines = words.lines().map(|it| div().child(it.to_owned())).collect::<Vec<_>>();
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .p(px(24.0))
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title.into()),
        )
        .child(
            div()
                .max_w(px(520.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .text_center()
                .text_color(theme.text2)
                .children(lines),
        )
}

/// How a context signs in, in a word or two.
fn auth_said(auth: &Auth) -> String {
    let word = match auth {
        Auth::Program(program) => {
            return match &program.sign_in {
                SignIn::Aws { profile: Some(profile) } => format!("aws ({profile})"),
                SignIn::Aws { profile: None } => "aws".into(),
                SignIn::Browser => "a browser".into(),
                SignIn::Program(name) => name.clone(),
                SignIn::Itself => "a program".into(),
            };
        }
        Auth::Provider(name) => return name.clone(),
        Auth::Token => "token",
        Auth::Certificate => "certificate",
        Auth::Password => "password",
        Auth::Nothing => "no credentials",
    };
    word.into()
}

impl Page {
    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let scroll = div()
            .id("contexts and kinds")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(8.0))
            .child(self.contexts(cx))
            .child(self.kinds(cx));
        at_side(div(), SIDE)
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(theme.border)
            .child(scroll)
            .children(self.card(cx))
    }

    fn line(&self, id: impl Into<gpui::ElementId>, is_chosen: bool) -> Stateful<Div> {
        let hovered = self.theme.row_hovered;
        div()
            .id(id)
            .role(Role::Button)
            .aria_selected(is_chosen)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(px(24.0))
            .mx(px(6.0))
            .px(px(6.0))
            .rounded(px(5.0))
            .when(is_chosen, |it| it.bg(self.theme.row_selected))
            .when(!is_chosen, |it| it.hover(move |style| style.bg(hovered)))
    }

    fn contexts(&self, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        let clusters = self.clusters.read(cx);
        let shown = self.looks.as_ref().map(|it| it.context.name.clone());
        let current = clusters.contexts.current().map(|it| it.name.clone());
        let pinned = &clusters.options().pinned;
        let groups = clusters.contexts.groups(pinned, shown.as_deref(), self.shows_hidden);
        let has_several = groups.groups.len() > 1;
        let mut all = div().flex().flex_col().child(heading("Contexts", &theme));
        for (of, contexts) in &groups.groups {
            let of = match of {
                Heading::Pinned => "Pinned",
                Heading::Of(class) => class_title(*class),
            };
            if has_several {
                let words = div().px(px(12.0)).pt(px(4.0)).text_size(px(11.0));
                all = all.child(words.text_color(theme.text3).child(of));
            }
            for context in contexts {
                let (name, title) = (context.name.clone(), context.title().to_owned());
                let is_shown = shown.as_ref() == Some(&name);
                let is_current = current.as_ref() == Some(&name);
                let mut says = format!("{}\n{}", context.name, class_said(context));
                if let Some(server) = &context.server {
                    says += &format!("\n{server}");
                }
                let beside = if context.settings.is_hidden {
                    Some("hidden")
                } else {
                    is_current.then_some("current")
                };
                let small = div().flex_none().text_size(px(10.0)).text_color(theme.text3);
                let id = SharedString::from(format!("context {name}"));
                let dot = class_color(context.class(), &theme);
                let line = self
                    .line(id.clone(), is_shown)
                    .debug_selector(move || id.to_string())
                    .aria_label(title.clone())
                    .child(div().flex_none().size(px(7.0)).rounded_full().bg(dot))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .children(beside.map(|it| small.child(it)))
                    .tooltip(tip(says, &theme))
                    .on_mouse_down(MouseButton::Right, {
                        let name = name.clone();
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            let entries = this.context_menu(&name, cx);
                            this.open_menu(entries, event.position, cx);
                        })
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_context(&name, cx);
                        window.focus(&this.focus, cx);
                    }));
                all = all.child(line);
            }
        }
        if groups.hidden > 0 {
            let verb = if self.shows_hidden { "Hide" } else { "Show" };
            let words = format!("{verb} {} Hidden", groups.hidden);
            let line = self.line("hidden", false).text_color(theme.text3).child(words);
            all = all.child(line.on_click(cx.listener(|this, _, _, cx| {
                this.shows_hidden = !this.shows_hidden;
                cx.notify();
            })));
        }
        for unread in &clusters.unread {
            let words = div().px(px(12.0)).py(px(3.0)).text_size(px(11.0));
            all = all.child(words.text_color(theme.orange_text).child(unread.to_string()));
        }
        all
    }

    fn kinds(&self, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        let all = div().flex().flex_col();
        let Some(looks) = self.looks.as_ref().filter(|it| !it.catalog.is_empty()) else {
            return all;
        };
        let find = div().px(px(8.0)).pt(px(2.0)).pb(px(4.0));
        let find = find.child(filter_box(&self.finds, Icon::SEARCH, &theme));
        let mut all = all.child(heading("Resources", &theme)).child(find);
        let typed = self.finds.read(cx).text().to_owned();
        if !typed.trim().is_empty() {
            let found = looks.catalog.matches(&typed);
            if found.is_empty() {
                let none = div().px(px(12.0)).text_color(theme.text3).child("No such kind.");
                return all.child(none);
            }
            return all.children(found.iter().map(|it| self.kind_line(it, "found", true, cx)));
        }
        let names = &self.clusters.read(cx).options().favourites;
        let favourites: Vec<_> =
            names.iter().filter_map(|it| looks.catalog.by_full_name(it)).cloned().collect();
        if !favourites.is_empty() {
            all = all.child(heading("Favourites", &theme));
            all = all.children(favourites.iter().map(|it| self.kind_line(it, "star", false, cx)));
        }
        for section in Section::ALL {
            all = all.child(self.section(section, cx));
            if section.lists_kinds() && self.open.contains(&section) {
                let mut group = "";
                for it in looks.catalog.of(section) {
                    if section == Section::Custom && it.kind().group != group {
                        group = &it.kind().group;
                        let words = div().pl(px(26.0)).pr(px(8.0)).pt(px(5.0)).truncate();
                        let words = words.text_size(px(10.5)).text_color(theme.text3);
                        all = all.child(words.child(group.to_owned()));
                    }
                    all = all.child(self.kind_line(it, "kind", false, cx));
                }
            }
        }
        all
    }

    fn section(&self, section: Section, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let count = self.looks.as_ref().map_or(0, |it| it.catalog.of(section).count());
        let is_open = self.open.contains(&section);
        let is_apart = !section.lists_kinds();
        let shows = match section {
            Section::Overview => self.shows == Shows::Overview,
            Section::Helm => self.shows == Shows::Helm,
            Section::GitOps => self.shows == Shows::GitOps,
            Section::Forwards => self.shows == Shows::Forwards,
            _ => false,
        };
        let why = (count == 0 && !is_apart)
            .then(|| format!("This cluster serves nothing under {}.", section.title()));
        let count = match section {
            Section::Forwards => self.clusters.read(cx).forwards().len(),
            _ => count,
        };
        let small = || div().flex_none().text_size(px(10.5)).text_color(theme.text3);
        let fold = if is_open { Icon::DOWN } else { Icon::MORE };
        let line =
            self.line(section.title(), shows)
                .aria_label(section.title())
                .font_weight(FontWeight::MEDIUM)
                .child(div().flex_none().w(px(10.0)).when(why.is_none() && !is_apart, |it| {
                    it.child(icon(fold, px(9.0), theme.text3))
                }))
                .child(div().flex_1().min_w_0().truncate().child(section.title()))
                .when(count > 0, |it| it.child(small().child(count.to_string())))
                .child(small().child(section.key()));
        match why {
            Some(why) => line.opacity(0.45).tooltip(tip(why, theme)),
            None if is_apart => line.on_click(cx.listener(move |this, _, window, cx| {
                this.show_section(section, cx);
                window.focus(&this.focus, cx);
            })),
            None => line.on_click(cx.listener(move |this, _, _, cx| {
                if !this.open.remove(&section) {
                    this.open.insert(section);
                }
                cx.notify();
            })),
        }
    }

    fn kind_line(
        &self,
        it: &Offered,
        list: &'static str,
        says_group: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (theme, name) = (&self.theme, it.kind().to_string());
        let id = SharedString::from(format!("{list} {name}"));
        let short = it.served.short.first().filter(|_| !says_group).cloned();
        let group = it.kind().group.clone();
        let beside = if says_group { Some(group).filter(|it| !it.is_empty()) } else { short };
        let small = div().min_w_0().truncate().text_size(px(10.5)).text_color(theme.text3);
        self.line(id.clone(), self.kind == name && self.shows == Shows::List)
            .debug_selector(move || id.to_string())
            .aria_label(it.title.clone())
            .pl(px(if says_group { 8.0 } else { 20.0 }))
            .text_color(theme.text2)
            .child(div().flex_1().min_w_0().truncate().child(it.title.clone()))
            .children(beside.map(|it| small.child(it)))
            .tooltip(tip(name.clone(), theme))
            .on_mouse_down(MouseButton::Right, {
                let name = name.clone();
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    let entries = this.kind_menu(&name, cx);
                    this.open_menu(entries, event.position, cx);
                })
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.finds.update(cx, |it, cx| it.set_text("", cx));
                this.show_kind(&name, cx);
                window.focus(&this.focus, cx);
            }))
            .into_any_element()
    }

    /// The context that is looked at, at the sidebar's foot.
    fn card(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (theme, context) = (&self.theme, &self.looks.as_ref()?.context);
        let small = || div().truncate().text_size(px(11.0)).text_color(theme.text3);
        let auth = context.auth.as_ref().map(auth_said);
        let place = auth.into_iter().chain(context.server.clone()).collect::<Vec<_>>();
        let ink = if context.is_production() { color(status::FAILED) } else { theme.text2 };
        let class = small().text_color(ink).font_weight(FontWeight::MEDIUM);
        let name = div().truncate().font_weight(FontWeight::SEMIBOLD).text_color(theme.text);
        let access = chip("access", "My Access…", theme)
            .debug_selector(|| "my access".into())
            .tooltip(tip("What you may do here, and who holds which role", theme))
            .on_click(cx.listener(|this, _, window, cx| this.open_access(window, cx)));
        let settings = match self.clusters.read(cx).writes {
            None => greyed("settings", "Context Settings…", NO_SETTINGS, theme),
            Some(_) => chip("settings", "Context Settings…", theme)
                .tooltip(tip("Its class, its name here, and where it opens", theme))
                .on_click(cx.listener(|this, _, window, cx| {
                    let Some(looks) = &this.looks else { return };
                    let name = looks.context.name.clone();
                    this.open_setting(&name, window, cx);
                })),
        };
        let terminal = chip("terminal", "Terminal in This Context", theme)
            .debug_selector(|| "terminal here".into())
            .tooltip(tip("A plain kubectl in it goes to this context", theme))
            .on_click(cx.listener(|this, _, window, cx| {
                let Some(looks) = &this.looks else { return };
                let name = looks.context.name.clone();
                this.ask_for_terminal(&name, window, cx);
            }));
        let card = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .p(px(10.0))
            .border_t_1()
            .border_color(theme.border)
            .child(class.child(class_said(context)))
            .child(name.child(context.title().to_owned()))
            .child(small().child(place.join(" · ")));
        Some(
            card.child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(4.0))
                    .child(terminal)
                    .child(settings)
                    .child(access),
            ),
        )
    }

    pub fn scope_chip(&self, scope: &Scope, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        chip("namespaces", scope.title(), theme)
            .child(icon(Icon::DOWN, px(9.0), theme.text3))
            .tooltip(tip("Namespaces  n", theme))
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_picker(Of::Namespaces, window, cx);
            }))
    }

    pub fn help_chip(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let help = chip("keys", "?", theme).tooltip(tip("The page's keys  ?", theme));
        help.on_click(cx.listener(|this, _, window, cx| {
            this.press("?", window, cx);
        }))
    }

    /// The Overview's: the context, and whether it is as the cluster is now.
    fn glance_header(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (theme, looks) = (&self.theme, self.looks.as_ref()?);
        let is_live = looks.glance.as_ref().is_some_and(|it| it.read(cx).is_whole);
        let (dot, words, help) = match is_live {
            true => (status::DONE, "Live", "Followed while the Overview shows"),
            false => (status::WORKING, "Reading the cluster…", "Some of it isn't here yet"),
        };
        let ink = if looks.context.is_production() { color(status::FAILED) } else { theme.text };
        let name = div().min_w_0().truncate().text_size(px(20.0)).text_color(ink);
        let name = name.font_weight(FontWeight::SEMIBOLD).child(looks.context.title().to_owned());
        let place = div().flex_none().text_size(px(12.0)).text_color(theme.text3);
        let dot = div().flex_none().size(px(7.0)).rounded_full().bg(color(dot));
        let state = div().id("live").flex().flex_none().items_center().gap(px(6.0));
        let state = state.text_size(px(11.0)).text_color(theme.text2).tooltip(tip(help, theme));
        let left = div().min_w_0().flex().items_center().gap(px(10.0));
        let left = left.child(name).child(place.child(looks.scope.title()));
        let state = state.child(dot).child(words).into_any_element();
        let scope = self.scope_chip(&looks.scope, cx).into_any_element();
        Some(head(left, [state, scope], self.help_chip(cx)))
    }

    /// The Overview, or why there is none.
    fn glance_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        let glance = self.looks.as_ref().and_then(|it| it.glance.clone());
        let is_open = matches!(self.stand(cx), Stand::Open | Stand::Closed);
        match glance {
            Some(glance) if is_open || glance.read(cx).is_whole => glance.into_any_element(),
            _ => self.nothing(cx),
        }
    }

    fn gitops_header(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (theme, looks) = (&self.theme, self.looks.as_ref()?);
        let title = div().flex_none().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD);
        let place = div().min_w_0().truncate().text_size(px(12.0)).text_color(theme.text3);
        let place = place.child(format!("{} · {}", looks.context.title(), looks.scope.title()));
        let left = div().min_w_0().flex().items_center().gap(px(10.0));
        let copy = button("kubectl", Icon::LIST, px(24.0), "Copy as argocd or flux  k", theme);
        let words = "What a filter can say: is:failed kind:ks tool:flux repo:fleet image:cart";
        let filter = filter_box(&self.filters, Icon::SEARCH, theme).w(px(240.0));
        let filter = div().id("gitops filter").tooltip(tip(words, theme)).child(filter);
        let copy = copy.on_click(cx.listener(|this, _, window, cx| {
            this.press("k", window, cx);
        }));
        let left = left.child(title.child("GitOps")).child(place);
        let scope = self.scope_chip(&looks.scope, cx).into_any_element();
        let controls = [scope, filter.into_any_element(), copy.into_any_element()];
        Some(head(left, controls, self.help_chip(cx)))
    }

    /// The section, or why there is none.
    fn gitops_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_open = matches!(self.stand(cx), Stand::Open | Stand::Closed);
        match self.gitops().cloned() {
            Some(gitops) if is_open || !gitops.read(cx).made.section.rows.is_empty() => {
                gitops.into_any_element()
            }
            _ => self.nothing(cx),
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = self.theme;
        let looks = self.looks.as_ref()?;
        let offered = self.offered();
        let title = offered.map_or("Kubernetes".to_owned(), |it| it.title.clone());
        let title = div()
            .text_size(px(20.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text)
            .whitespace_nowrap()
            .child(title);
        let (total, wrong, is_cut) = self
            .follow()
            .and_then(|it| {
                it.read(|follow| {
                    let rows = follow.list().rows()?;
                    Some((rows.len(), rows.wrong(), rows.is_cut()))
                })
            })
            .unwrap_or_default();
        let is_namespaced = offered.is_none_or(|it| it.kind().namespaced);
        let place = if is_namespaced { looks.scope.title() } else { "Cluster-wide".into() };
        let shown = self.view.len();
        let more = if is_cut { "+" } else { "" };
        let count = if shown == total {
            format!("{total}{more}")
        } else {
            format!("{shown} of {total}{more}")
        };
        let small = div().min_w_0().truncate().text_size(px(12.0)).text_color(theme.text3);
        let says = offered.is_some_and(|it| says_what_is_wrong(it.kind()));
        let word = if self.kind == "pods" { "failing" } else { "not ready" };
        let is_kept = self.view.filter().terms().iter().any(|it| it.raw == "is:failing");
        let failing = (says && wrong > 0).then(|| {
            let ink = color(status::FAILED);
            chip("failing", format!("{wrong} {word}"), &theme)
                .text_color(ink)
                .border_color(ink.opacity(0.4))
                .when(is_kept, |it| it.bg(ink.opacity(0.16)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_filter(if is_kept { "" } else { "is:failing" }, cx);
                }))
        });
        let scope = is_namespaced.then(|| self.scope_chip(&looks.scope, cx));
        let wide = chip("wide", "Wide", &theme)
            .when(self.layout.wide, |it| it.bg(theme.row_selected).text_color(theme.text))
            .tooltip(tip("Columns of kubectl get -o wide  w", &theme))
            .on_click(cx.listener(|this, _, _, cx| {
                let layout = Layout { wide: !this.layout.wide, ..this.layout.clone() };
                this.set_layout(layout, cx);
            }));
        let words = button(
            "filter words",
            Icon::MORE,
            px(20.0),
            "What a filter can say, and those you kept",
            &theme,
        )
        .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
            let entries = this.filter_words(cx);
            let at = event.position();
            let _ = this.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        }));
        let filter = filter_box(&self.filters, Icon::SEARCH, &theme).w(px(240.0)).child(words);
        let kubectl = button("kubectl", Icon::LIST, px(24.0), "Copy as kubectl  k", &theme)
            .on_click(cx.listener(|this, _, window, cx| {
                this.press("k", window, cx);
            }));
        let export = button("export", Icon::SHELF, px(24.0), "Export CSV…", &theme)
            .on_click(cx.listener(|this, _, _, cx| this.export(cx)));
        let help = self.help_chip(cx);
        let left = div().min_w_0().flex().items_center().gap(px(10.0));
        let star = offered.is_some().then(|| {
            let is_one = self.is_favourite(&self.kind, cx);
            let (sign, words) = match is_one {
                true => ("★", "Remove from Favourites"),
                false => ("☆", "Add to Favourites"),
            };
            let ink = if is_one { theme.accent_text } else { theme.text3 };
            div()
                .id("favourite")
                .debug_selector(|| "favourite".into())
                .role(Role::Button)
                .aria_label(words)
                .flex_none()
                .cursor_pointer()
                .text_color(ink)
                .child(sign)
                .tooltip(tip(words, &theme))
                .on_click(cx.listener(|this, _, _, cx| this.favour(this.kind.clone(), cx)))
        });
        let left = left.child(title).children(star);
        let left = left.child(small.child(format!("{count} · {place}")));
        let has_pinned = offered.is_some() && !self.clusters.read(cx).options().pinned.is_empty();
        let pinned = has_pinned.then(|| {
            let words = "The same list of all pinned contexts  P";
            let pinned = chip("all pinned", "All Pinned", &theme).tooltip(tip(words, &theme));
            pinned.on_click(cx.listener(|this, _, window, cx| {
                this.show_all_pinned(cx);
                window.focus(&this.focus, cx);
            }))
        });
        let mut controls = vec![wide.into_any_element()];
        controls.extend(pinned.map(IntoElement::into_any_element));
        controls.extend(scope.map(IntoElement::into_any_element));
        // Nothing else is made here yet.
        let makes = match &*self.kind {
            "namespaces" => Some("New namespace…  N"),
            template::DEPLOYMENTS => Some("New Deployment from a template: its YAML  T"),
            _ => None,
        };
        if let Some(words) = makes {
            let new = chip("new", "New", &theme).debug_selector(|| "new".into());
            let new = new.tooltip(tip(words, &theme));
            let new = new.on_click(cx.listener(|this, _, window, cx| match &*this.kind {
                "namespaces" => this.open_new(window, cx),
                _ => this.new_deployment(cx),
            }));
            controls.push(new.into_any_element());
        }
        let more = [filter.into_any_element(), kubectl.into_any_element()];
        controls.extend(more.into_iter().chain([export.into_any_element()]));
        Some(head(left.children(failing), controls, help))
    }

    fn filter_words(&self, cx: &mut Context<Self>) -> Vec<Entry> {
        let this = cx.weak_entity();
        let entry = |word: &'static overterm_kube_rows::filter::Word| {
            let (this, name) = (this.clone(), word.names[0]);
            let item = MenuItem::new(format!("{name}:"), move |window, cx| {
                let _ = this.update(cx, |it, cx| {
                    let had = it.filters.read(cx).text().trim_end().to_owned();
                    let space = if had.is_empty() { "" } else { " " };
                    let text = format!("{had}{space}{name}:");
                    it.filters.update(cx, |field, cx| field.set_text(&text, cx));
                    window.focus(&gpui::Focusable::focus_handle(&it.filters, cx), cx);
                });
            });
            Entry::from(item.detail(Some(word.takes.into())))
        };
        let words = WORDS.iter().map(entry).chain([Entry::Line]);
        words.chain(self.filters_kept(cx)).collect()
    }

    /// The list as it is shown, into a file that the person names.
    /// Those rows as they are drawn, for the clipboard.
    pub fn rows_as(
        &self,
        format: Format,
        chosen: &[RowId],
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let list = self.looks.as_ref()?.list.as_ref()?;
        let hidden = &self.layout.hidden;
        let shown = self.columns.iter().filter(|it| !hidden.contains(&it.id.to_string()));
        let shown: Vec<_> = shown.cloned().collect();
        let used = self.used_words(&shown, cx);
        let chosen: HashSet<_> = chosen.iter().map(RowId::as_ref).collect();
        list.follow.read(|follow| {
            let rows = follow.list().rows()?;
            let is_one =
                |at: &usize| self.view.row(rows, *at).is_some_and(|row| chosen.contains(&row.id()));
            let places = (0..self.view.len()).filter(is_one);
            Some(format.write(rows, &self.view, places, &shown, wall(), &used))
        })
    }

    pub fn export(&mut self, cx: &mut Context<Self>) {
        let Some((looks, list)) = self.looks.as_ref().and_then(|it| Some((it, it.list.as_ref()?)))
        else {
            return self.say("There is nothing to export yet.", cx);
        };
        let hidden = &self.layout.hidden;
        let shown = self.columns.iter().filter(|it| !hidden.contains(&it.id.to_string()));
        let shown: Vec<_> = shown.cloned().collect();
        // Said before the list is held: it is one lock.
        let used = self.used_words(&shown, cx);
        let text = list.follow.read(|follow| {
            let rows = follow.list().rows()?;
            Some(Format::Commas.write(rows, &self.view, 0..self.view.len(), &shown, wall(), &used))
        });
        let Some(text) = text else { return self.say("There is nothing to export yet.", cx) };
        let name = export::file_name(&looks.context.name, &list.kind, &looks.scope);
        self.save(name, text, cx);
    }

    /// Lines under the header: what is asked of the server, what was wrong with the
    /// filter, and what the last key came to.
    fn lines(&self) -> Vec<Div> {
        let theme = &self.theme;
        let line = |words: String, ink: Hsla| {
            let line = div().flex_none().px(px(16.0)).pb(px(5.0)).text_size(px(11.5));
            line.text_color(ink).child(words)
        };
        let mut lines = Vec::new();
        let asked = [
            self.selectors.label.as_ref().map(|it| format!("label {it}")),
            self.selectors.field.as_ref().map(|it| format!("field {it}")),
        ];
        let asked: Vec<_> = asked.into_iter().flatten().collect();
        if !asked.is_empty() {
            lines.push(line(format!("Asked of the server: {}", asked.join(" · ")), theme.text3));
        }
        if !self.refused.is_empty() {
            let words = format!("Not a selector: {}", self.refused.join(" "));
            lines.push(line(words, theme.orange_text));
        }
        let Some(looks) = &self.looks else { return lines };
        if let Some(list) = &looks.list {
            if looks.scope.is_kept_from_all(&list.kind) {
                let words = format!(
                    "{} namespaces — more than 10: listed across the cluster, kept to them here",
                    looks.scope.names().len()
                );
                lines.push(line(words, theme.text3));
            }
            list.follow.read(|follow| {
                let of = follow.list();
                if !of.is_refused() {
                    for (namespace, why) in of.refused() {
                        let place = namespace.unwrap_or("the cluster");
                        lines.push(line(format!("{place}: {}", why.message), theme.orange_text));
                    }
                }
                if let Some(why) = of.busy().filter(|_| of.rows().is_some()) {
                    lines.push(line(format!("Trying again: {}", why.message), theme.orange_text));
                } else if let Some(why) = follow.stopped().filter(|_| of.rows().is_some()) {
                    lines.push(line(format!("Not followed: {}", why.message), theme.orange_text));
                }
            });
        }
        if let Some(discovery) = looks.discovery.as_ref().filter(|it| !it.failed().is_empty()) {
            let failed: Vec<_> = discovery.failed().iter().map(|it| &*it.group).collect();
            let words = format!("Groups that didn't answer: {}", failed.join(", "));
            lines.push(line(words, theme.text3));
        }
        lines.extend(self.says.clone().map(|says| line(says, theme.text)));
        lines
    }

    /// Why there are no rows.
    pub fn nothing(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let presses = cx.weak_entity();
        let again = move || {
            let page = presses.clone();
            push("Try Again", false, theme)
                .on_click(move |_, _, cx| drop(page.update(cx, |it, cx| it.try_again(cx))))
        };
        let stand = self.stand(cx);
        let Some(looks) = &self.looks else { return div().into_any_element() };
        let name = &looks.context.name;
        let title = looks.context.title();
        let couldnt = format!("{title} couldn't be read");
        match &stand {
            Stand::Failed(problem) => {
                let said = note(couldnt, problem.said(name), theme);
                let run = problem.command(name).map(|command| self.run_button(command, cx));
                let buttons = div().flex().gap(px(8.0)).children(run).child(again());
                return said.child(buttons).into_any_element();
            }
            Stand::Behind(other) => {
                let words = format!("It waits for {other}'s sign-in to be over.");
                return note("Waiting", words, theme).into_any_element();
            }
            Stand::NeedsSignIn => {
                let words = "Finish the sign-in in the browser. The page goes on by itself.";
                return note("Sign-in needed", words, theme).into_any_element();
            }
            Stand::Opens => {
                let words = format!("kubectl proxy starts for {title}.");
                return note("Connecting…", words, theme).into_any_element();
            }
            Stand::Open | Stand::Closed => {}
        }
        if let Some(why) = looks.problem.as_ref().filter(|_| looks.discovery.is_none()) {
            return note(couldnt, why.message.clone(), theme).child(again()).into_any_element();
        }
        if self.shows == Shows::Helm {
            return note("Reading Helm's release records…", "", theme).into_any_element();
        }
        let Some(list) = &looks.list else {
            return note("Reading what the cluster serves…", "", theme).into_any_element();
        };
        let what = self.offered().map_or("objects".into(), |it| it.title.clone());
        let small = match what.chars().nth(1).is_some_and(char::is_uppercase) {
            true => what.clone(),
            false => what.to_lowercase(),
        };
        let (refused, stopped, has_rows, total) = list.follow.read(|follow| {
            let of = follow.list();
            let refused = of.refused().next().filter(|_| of.is_refused());
            (
                refused.map(|it| it.1.message.clone()),
                follow.stopped().map(|it| it.message.clone()),
                of.rows().is_some(),
                of.rows().map_or(0, |rows| rows.len()),
            )
        });
        if let Some(why) = refused.or(stopped) {
            let said = note(format!("{what} can't be listed"), why, theme);
            return said.child(again()).into_any_element();
        }
        if !has_rows {
            return note(format!("Reading {small}…"), "", theme).into_any_element();
        }
        let all = (list.kind.namespaced && !looks.scope.is_all()).then(|| {
            push("All Namespaces", false, theme).on_click(cx.listener(|this, _, _, cx| {
                this.show_namespaces(Scope::all(), cx);
            }))
        });
        let place = if list.kind.namespaced { format!(" in {}", looks.scope) } else { "".into() };
        let text = self.filters.read(cx).text().trim().to_owned();
        let (title, clear) = if text.is_empty() {
            (format!("No {small}{place}."), None)
        } else {
            let clear = push("Clear Filter", false, theme);
            let clear = clear.on_click(cx.listener(|this, _, _, cx| this.set_filter("", cx)));
            (format!("Nothing matches “{text}”."), Some(clear))
        };
        let words = if total > 0 { format!("{total} {small} are there.") } else { String::new() };
        let buttons = div().flex().gap(px(8.0)).children(clear).children(all);
        note(title, words, theme).child(buttons).into_any_element()
    }

    fn run_button(&self, command: String, cx: &mut Context<Self>) -> Stateful<Div> {
        push(format!("Run {command}"), true, &self.theme).on_click(cx.listener(
            move |this, _, window, cx| {
                let (types, command) = (this.types.clone(), command.clone());
                let window_of = this.window.clone();
                // The tab that comes puts the page away: not while it is at work.
                window.defer(cx, move |window, cx| {
                    let _ =
                        window_of.update(cx, |it, cx| types(it, Typed::Line(command), window, cx));
                });
            },
        ))
    }

    /// How it stands with the cluster, along the page's foot.
    fn foot(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (theme, looks) = (&self.theme, self.looks.as_ref()?);
        let version = looks.version.as_ref().map(|it| format!(" · Kubernetes {it}"));
        let (dot, words) = match self.stand(cx) {
            Stand::Open => {
                let words = "Connected through kubectl proxy".to_owned();
                (color(status::DONE), words + &version.unwrap_or_default())
            }
            Stand::Opens => (color(status::WORKING), "Connecting…".into()),
            Stand::Behind(_) | Stand::NeedsSignIn => {
                (color(status::WAITING), "Sign-in needed".into())
            }
            Stand::Closed => (theme.text3, "Not connected".into()),
            Stand::Failed(_) => (color(status::FAILED), "Not connected".into()),
        };
        let context = &looks.context;
        let class = div().flex_none().text_color(class_color(context.class(), theme));
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.0))
                .h(px(30.0))
                .px(px(16.0))
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.0))
                .text_color(theme.text3)
                .child(div().flex_none().size(px(7.0)).rounded_full().bg(dot))
                .child(div().flex_1().min_w_0().truncate().child(words))
                .child(class.child(class_title(context.class()))),
        )
    }

    /// Red across the top, for as long as production is looked at.
    fn band(&self) -> Option<Div> {
        let context = &self.looks.as_ref().filter(|it| it.context.is_production())?.context;
        let rest = if context.is_writable() {
            "each change asked"
        } else {
            "read-only: Overterm changes nothing here (its writable setting)"
        };
        let words = format!("PRODUCTION · {} · {rest}", context.title());
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .h(px(28.0))
                .px(px(16.0))
                .bg(color(overterm_window::Tone(0.70, 0.13, 0.12)))
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(gpui::white())
                .child(div().min_w_0().truncate().child(words)),
        )
    }

    /// Where there is no cluster to look at, why.
    fn without(&self, cx: &gpui::App) -> Option<Div> {
        let (theme, clusters) = (&self.theme, self.clusters.read(cx));
        if !clusters.options().is_on {
            let words = "Settings ▸ Kubernetes turns it on. Nothing reads a kubeconfig or \
                         reaches a cluster while it is off.";
            return Some(note("Kubernetes is off", words, theme));
        }
        if let Some(why) = &clusters.failed {
            return Some(note("The page can't ask anything", why.clone(), theme));
        }
        if !clusters.is_read {
            return Some(note("Reading your kubeconfigs…", "", theme));
        }
        if clusters.contexts.is_empty() {
            let words = "No context in KUBECONFIG's files (else ~/.kube/config), or in \
                         Settings ▸ Kubernetes ▸ More kubeconfig files.";
            return Some(note("No kubeconfig", words, theme));
        }
        let was = self.moved(cx)?;
        let words = format!("{}\nPick it again, or another, on the left or with c.", was.moved());
        Some(note(format!("{} isn't what it was", was.title()), words, theme))
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let without = self.without(cx);
        let middle = beside_side(div()).h_full().flex().flex_col();
        let middle = match without {
            Some(without) => middle.child(without),
            None => {
                let (header, rows) = match self.shows {
                    Shows::Overview => (self.glance_header(cx), self.glance_drawn(cx)),
                    Shows::Helm => (self.helm_header(cx), self.helm_drawn(cx)),
                    Shows::GitOps => (self.gitops_header(cx), self.gitops_drawn(cx)),
                    Shows::Pinned => (self.pinned_header(cx), self.all_pinned_drawn(cx)),
                    Shows::Forwards => (self.forwards_header(cx), self.forwards_drawn(cx)),
                    Shows::List => {
                        let empty = (self.view.is_empty()).then(|| self.nothing(cx));
                        let rows = list(self, "objects", empty, window, cx).into_any_element();
                        (self.header(cx), rows)
                    }
                };
                let detail = self.detail_drawn(cx).or_else(|| match self.shows {
                    Shows::List => self.new_here().map(|it| self.new_drawn(it, cx)),
                    Shows::Helm => self.helm_detail(cx),
                    Shows::GitOps => {
                        let gitops = self.gitops().cloned();
                        gitops.and_then(|it| it.update(cx, |it, cx| it.app_drawn(cx)))
                    }
                    _ => None,
                });
                let body = with_detail(self, |it| &mut it.pane, rows, detail, &theme, cx);
                middle
                    .children(header)
                    .children(self.lines())
                    .child(div().flex_1().min_h_0().child(body))
                    .children(self.foot(cx))
            }
        };
        let has_contexts = !self.clusters.read(cx).contexts.is_empty();
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .when(has_contexts, |it| it.child(self.sidebar(cx)))
            .child(middle);
        div()
            .id("kubernetes")
            .key_context("Kubernetes")
            .on_action(cx.listener(|this, _: &AskSelection, _, cx| this.ask_about_lines(cx)))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::over_key_down))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_move(cx.listener(|this, _, _, cx| this.touched(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if this.over.is_none() && !this.focus.contains_focused(window, cx) {
                        window.focus(&this.focus, cx);
                    }
                }),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.card)
            .text_size(px(12.5))
            .text_color(theme.text)
            .children(self.band())
            .child(body)
            .children(self.over_drawn(cx))
    }
}
