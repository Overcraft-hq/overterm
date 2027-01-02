//! The sidebar's panel drawn.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, MouseButton, Render, SharedString, Stateful,
    Window, div, prelude::*, px,
};
use overterm_terraform::card::Weight;
use overterm_terraform::list::{Group, Module, Row};
use overterm_terraform::marked::Badge;
use overterm_terraform_run::Scope;
use overterm_window::{ChromeTheme, Icon, button, color, icon, panel_header, push, status, tip};

use crate::panel::{Fold, ROOTS, RootsPanel, Seen};
use crate::plan::PLAN;
use crate::reading::{Opened, Overview, name};

pub(crate) fn small(theme: &ChromeTheme) -> Div {
    div().text_size(px(11.0)).text_color(theme.text3)
}

/// Said in the panel's middle, or where a list would be.
pub(crate) fn said(words: impl Into<SharedString>, theme: &ChromeTheme) -> Div {
    div().px(px(12.0)).py(px(6.0)).text_size(px(12.0)).text_color(theme.text3).child(words.into())
}

pub(crate) fn badge(badge: Badge, theme: &ChromeTheme) -> Div {
    let tone: Hsla = match badge {
        Badge::Production => color(status::FAILED),
        Badge::MayBeProduction | Badge::MarksNotRead => theme.orange_text,
    };
    div()
        .debug_selector(move || format!("badge {badge}"))
        .flex_none()
        .px(px(5.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(tone)
        .text_size(px(9.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tone)
        .child(badge.to_string())
}

impl RootsPanel {
    fn row(&self, id: String, label: String, cx: &Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let hovered = theme.row_hovered;
        let _ = cx;
        let selector = id.clone();
        div()
            .id(SharedString::from(id))
            .debug_selector(move || selector.clone())
            .role(Role::ListItem)
            .aria_label(label)
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(24.0))
            .mx(px(4.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hovered))
    }

    fn root(&self, row: &Row, overview: &Overview, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let is_open = self.open.as_deref() == Some(&*row.path);
        let badge_of = overview.badges.get(&row.path).copied();
        let path = row.path.clone();
        let words = badge_of.map(|it| format!(", {it}")).unwrap_or_default();
        let label = format!("{}{words}", name(&row.path));
        let head = self
            .row(format!("root {}", row.path), label, cx)
            .aria_expanded(is_open)
            .child(icon(if is_open { Icon::DOWN } else { Icon::MORE }, px(10.0), theme.text2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(is_open, |it| it.font_weight(FontWeight::SEMIBOLD))
                    .child(name(&row.name)),
            )
            .children(row.is_touched.then(|| {
                let says = "Something it is made of has changed since the last commit";
                let dot = div().id("changed").flex_none().size(px(6.0)).rounded(px(3.0));
                dot.bg(theme.accent).tooltip(tip(says, theme))
            }))
            .children(badge_of.map(|it| badge(it, theme)))
            .on_click(cx.listener(move |this, _, _, cx| this.press(&path, cx)));
        let card = is_open.then(|| self.card_drawn(cx));
        div().flex().flex_col().child(head).children(card).into_any_element()
    }

    /// Where its state is, what to know, and what can be done.
    fn card_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let frame = div()
            .debug_selector(|| "card".into())
            .flex()
            .flex_col()
            .gap(px(5.0))
            .mx(px(8.0))
            .mb(px(6.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(theme.row_selected)
            .text_size(px(11.5));
        let Some(opened) = self.card.clone() else {
            let words = if self.is_opening() { "Reading…" } else { "It can’t be read." };
            return frame.text_color(theme.text3).child(words).into_any_element();
        };
        let Opened { card, .. } = &*opened;
        let marks = card.marks.as_ref().map(|words| {
            let tone = match card.badge {
                Some(Badge::Production) => color(status::FAILED),
                Some(Badge::MayBeProduction | Badge::MarksNotRead) => theme.orange_text,
                None => theme.text3,
            };
            let said = words.clone();
            div()
                .debug_selector(move || format!("marks {said}"))
                .text_color(tone)
                .child(words.clone())
        });
        let workspace = card.workspace.clone().unwrap_or_else(|| "?".to_owned());
        let hovered = theme.row_hovered;
        let workspace = div()
            .id("workspace")
            .debug_selector(|| "workspace".into())
            .role(Role::Button)
            .aria_label(format!("Workspace {workspace}"))
            .tab_index(0)
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(4.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hovered))
            .child(div().min_w_0().truncate().child(format!("workspace {}", name(&workspace))))
            .child(icon(Icon::DOWN, px(9.0), theme.text2))
            .on_click(cx.listener(|this, event, window, cx| this.workspaces(event, window, cx)));
        let version = opened.version.as_ref().map(|it| {
            let tool = if opened.root.tofu.is_some() { "" } else { "terraform " };
            div().flex_none().text_color(theme.text3).child(format!("{tool}{it}"))
        });
        let notes = card.notes.iter().map(|note| {
            let (sign, tone) = match note.weight() {
                Weight::Danger => ("!", color(status::FAILED)),
                Weight::Careful => ("!", theme.orange_text),
                Weight::Plain => ("", theme.text2),
            };
            div()
                .flex()
                .gap(px(6.0))
                .text_color(tone)
                .child(div().flex_none().w(px(6.0)).child(sign))
                .child(div().flex_1().min_w_0().child(note.to_string()))
        });
        let cannot = self.cannot();
        // The note says it already where it is OpenTofu's.
        let why = cannot.clone().filter(|_| opened.root.tofu.is_none());
        let may = cannot.is_none();
        let plan = push("Plan", may, theme)
            .debug_selector(|| "plan".into())
            .when(!may, |it| it.opacity(0.5))
            .when_some(cannot, |it, why| it.tooltip(tip(why, theme)))
            .on_click(cx.listener(|this, _, window, cx| this.plan(Scope::All, window, cx)));
        let more = push("…", false, theme)
            .debug_selector(|| "more".into())
            .aria_label("More")
            .on_click(cx.listener(|this, event, window, cx| this.more(event, window, cx)));
        frame
            .child(div().text_color(theme.text2).child(card.state.clone()))
            .child(
                div()
                    .flex()
                    // Its name whole, on a line of its own where both don't fit.
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_x(px(8.0))
                    .child(workspace.max_w_full())
                    .children(version),
            )
            .children(self.says.clone().map(|it| {
                let said = it.clone();
                let tone = if self.is_choosing() { theme.text3 } else { theme.orange_text };
                div().debug_selector(move || format!("says {said}")).text_color(tone).child(it)
            }))
            .children(marks)
            .children(notes)
            .children(why.map(|it| div().text_color(theme.orange_text).child(it)))
            .child(div().flex().gap(px(6.0)).pt(px(3.0)).child(plan).child(more))
            .into_any_element()
    }

    fn group(&self, group: &Group, overview: &Overview, cx: &mut Context<Self>) -> Div {
        let title = group.folder.as_ref().map(|it| {
            small(&self.theme).px(px(12.0)).pt(px(8.0)).pb(px(2.0)).child(format!("{}/", name(it)))
        });
        let roots: Vec<_> = group.roots.iter().map(|it| self.root(it, overview, cx)).collect();
        div().flex().flex_col().children(title).children(roots)
    }

    /// A list that folds, below the roots.
    fn others(
        &self,
        fold: Fold,
        title: &str,
        rows: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if rows.is_empty() {
            return None;
        }
        let (theme, is_folded, count) = (&self.theme, self.is_folded(fold), rows.len());
        let label = format!("{title} {count}");
        let head = self
            .row(format!("fold {title}"), label.clone(), cx)
            .aria_expanded(!is_folded)
            .mt(px(6.0))
            .text_size(px(11.0))
            .text_color(theme.text2)
            .child(icon(if is_folded { Icon::MORE } else { Icon::DOWN }, px(10.0), theme.text2))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| this.fold(fold, cx)));
        let rows = if is_folded { Vec::new() } else { rows };
        Some(div().flex().flex_col().child(head).children(rows).into_any_element())
    }

    fn line(&self, path: &str, says: Option<String>, is_touched: bool) -> Div {
        let theme = &self.theme;
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(20.0))
            .pl(px(28.0))
            .pr(px(12.0))
            .text_size(px(11.5))
            .text_color(if is_touched { theme.text } else { theme.text2 })
            .child(div().flex_none().max_w(px(200.0)).truncate().child(name(path)))
            .children(says.map(|it| small(theme).min_w_0().truncate().child(it)))
    }

    fn module(&self, module: &Module) -> AnyElement {
        let count = module.callers.len();
        let says = match count {
            0 => "no root".to_owned(),
            1 => "1 root".to_owned(),
            _ => format!("{count} roots"),
        };
        self.line(&module.path, Some(says), module.is_touched)
            .id(SharedString::from(format!("module {}", module.path)))
            .tooltip(tip(module.called_by(), &self.theme))
            .into_any_element()
    }

    fn list(&self, overview: &Overview, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let list = &overview.list;
        let mut all: Vec<AnyElement> = Vec::new();
        for words in &overview.inherited {
            all.push(said(words.clone(), theme).text_color(theme.orange_text).into_any_element());
        }
        if list.is_cut {
            let words = "More files than Overterm lists: some roots may be missing.";
            all.push(said(words, theme).text_color(theme.orange_text).into_any_element());
        }
        if list.groups.is_empty() {
            all.push(said("No Terraform roots in this checkout.", theme).into_any_element());
        }
        for group in &list.groups {
            all.push(self.group(group, overview, cx).into_any_element());
        }
        let units = list.units.iter().map(|path| {
            let inside = path.clone();
            self.line(path, Some("run it with terragrunt in a terminal".into()), false)
                .id(SharedString::from(format!("unit {path}")))
                .cursor_pointer()
                .on_click(cx.listener(move |this, event, window, cx| {
                    this.unit(&inside, event, window, cx);
                }))
                .into_any_element()
        });
        let units: Vec<_> = units.collect();
        let settings = list.settings.iter().map(|path| {
            self.line(path, Some("Terragrunt’s settings".into()), false).into_any_element()
        });
        let units = units.into_iter().chain(settings).collect();
        let modules = list.modules.iter().map(|it| self.module(it)).collect();
        let examples =
            list.examples.iter().map(|it| self.line(it, None, false).into_any_element()).collect();
        all.extend(self.others(Fold::Terragrunt, "Terragrunt", units, cx));
        all.extend(self.others(Fold::Modules, "Modules", modules, cx));
        all.extend(self.others(Fold::Examples, "Examples", examples, cx));
        for words in &overview.marks {
            all.push(said(words.clone(), theme).text_size(px(11.0)).into_any_element());
        }
        all
    }
}

impl Render for RootsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let is_on = self.app.read(cx).is_on;
        let refresh = button("refresh", Icon::REFRESH, px(22.0), "Read Again", &theme)
            .on_click(cx.listener(|this, _, _, cx| this.read(cx)));
        let (title, says, all) = match &self.seen {
            _ if !is_on => {
                let words = said("Terraform is off in Settings.", &theme).into_any_element();
                (ROOTS.name.to_owned(), String::new(), vec![words])
            }
            Seen::Nothing => (ROOTS.name.to_owned(), String::new(), Vec::new()),
            Seen::NoCheckout => {
                let words = "No checkout here: a tab in a repository shows its Terraform roots.";
                let words = said(words, &theme).into_any_element();
                (ROOTS.name.to_owned(), String::new(), vec![words])
            }
            Seen::NotListed => {
                let words = said("This checkout can’t be listed.", &theme).into_any_element();
                (ROOTS.name.to_owned(), String::new(), vec![words])
            }
            Seen::Is(overview) => {
                let overview = overview.clone();
                let top = overview.checkout.top().display().to_string();
                let title = overview.at.clone().unwrap_or_else(|| ROOTS.name.to_owned());
                (title, top, self.list(&overview, cx))
            }
        };
        let deaf = self.deaf.clone().map(|why| {
            said(format!("Changes aren’t followed here: {why}"), &theme).text_size(px(11.0))
        });
        // Whichever checkout it is of: nobody should miss how it ended.
        let applies = self.app.read(cx).session().applies().len();
        let applies = (applies > 0).then(|| {
            let words = match applies {
                1 => "An apply goes on, or its end isn’t seen yet".to_owned(),
                _ => format!("{applies} applies go on, or their ends aren’t seen yet"),
            };
            let show = push("Show", false, &theme).on_click(cx.listener(|this, _, window, cx| {
                this.ask(window, cx, |it, window, cx| {
                    it.show_aside_from(ROOTS.id, PLAN.id, window, cx)
                });
            }));
            said("", &theme)
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_color(theme.orange_text)
                .child(div().flex_1().min_w_0().child(words))
                .child(show)
        });
        let has_roots = matches!(&self.seen, Seen::Is(it) if !it.list.groups.is_empty());
        let foot = (is_on && has_roots).then(|| {
            let words = "Overterm checks what it runs. What you or an agent type in a terminal is \
                         your own terraform, with your credentials.";
            said(words, &theme).flex_none().text_size(px(10.5))
        });
        let list = div()
            .id("roots")
            .role(Role::List)
            .aria_label("Terraform roots")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(all);
        let press = cx.listener(|this, _: &gpui::MouseDownEvent, window: &mut Window, cx| {
            window.focus(&this.focus, cx);
            window.prevent_default();
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("Terraform")
            .text_size(px(12.5))
            .text_color(theme.text)
            .on_mouse_down(MouseButton::Left, press)
            .child(panel_header(title, says, &theme).child(refresh))
            .children(applies)
            .child(list)
            .children(deaf)
            .children(foot)
    }
}
