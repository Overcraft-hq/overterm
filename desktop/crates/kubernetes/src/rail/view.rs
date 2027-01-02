//! The panel, drawn: one column of lines that lead to the page.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context as Cx, Div, FontWeight, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Point, Render, SharedString, Stateful, Window, div, prelude::*, px,
};
use overterm_git::review::Source;
use overterm_kube_gitops::ladder::State;
use overterm_kube_rows::health::Tone;
use overterm_kube_rows::overview::Warning;
use overterm_kube_rows::problem::Problem;
use overterm_kube_rows::time;
use overterm_window::{Entry, Icon, MenuItem, button, color, panel_header, push, status, tip};

use super::form::PARTS;
use super::reach::Says;
use super::rows::Line;
use super::{Here, Looks, Rail};
use crate::clusters::wall;
use crate::going::To;

/// What a line is told by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Name {
    /// Of this kind.
    Object(String, String),
    Deploys(String),
    /// By what warned of what.
    Warning(String),
}

/// So many warnings are shown; the page has more.
const WARNINGS: usize = 8;

const NO_CHECKOUT: &str = "No checkout here: a tab in a repository shows what it deploys.";
const OFF: &str = "Kubernetes is off in Settings.";
const WHY_PRESSED: &str = "This context is marked as production, or its mark can't be read: the \
                           whole cluster is listed only when you ask for it.";

fn of_warning(it: &Warning) -> Name {
    Name::Warning(format!("{} {}", it.reason, it.object))
}

/// A menu's line does it to the panel, while there is one.
fn listens(
    does: impl Fn(&mut Rail, &mut Window, &mut Cx<Rail>) + 'static,
    cx: &Cx<Rail>,
) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
    let this = cx.weak_entity();
    move |window, cx| {
        let _ = this.update(cx, |it, cx| does(it, window, cx));
    }
}

impl Rail {
    /// The keyboard is on the line of that name.
    #[cfg(test)]
    pub fn stand_on(&mut self, line: &str, window: &mut Window, cx: &mut Cx<Self>) {
        let named = |it: &Name| match it {
            Name::Object(_, name) | Name::Deploys(name) | Name::Warning(name) => name == line,
        };
        self.keyed = Some(self.names().into_iter().find(named).expect("it is there"));
        window.focus(&self.focus, cx);
    }

    /// The lines that the keyboard walks, in the order drawn.
    pub(super) fn names(&self) -> Vec<Name> {
        let object = |it: &Line| Name::Object(it.kind.clone(), it.name.clone());
        let objects = self.lines.workloads.iter().chain(&self.lines.pods).map(object);
        let deploys = self.deploys.lines.iter().filter(|it| it.goes.is_some());
        let warnings = self.lines.warnings.iter().take(WARNINGS).map(of_warning);
        let deploys = deploys.map(|it| Name::Deploys(it.name.clone()));
        deploys.chain(objects).chain(warnings).collect()
    }

    pub(super) fn heading(&self, title: &'static str) -> AnyElement {
        div()
            .px(px(12.0))
            .pt(px(12.0))
            .pb(px(4.0))
            .text_size(px(10.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text3)
            .child(title.to_uppercase())
            .into_any_element()
    }

    fn said(&self, words: impl Into<SharedString>, ink: Hsla) -> Div {
        div().px(px(12.0)).py(px(4.0)).text_size(px(11.0)).text_color(ink).child(words.into())
    }

    pub(super) fn quiet(&self, words: impl Into<SharedString>) -> AnyElement {
        self.said(words, self.theme.text3).into_any_element()
    }

    pub(super) fn failed(&self, words: impl Into<SharedString>) -> AnyElement {
        self.said(words, color(status::FAILED)).into_any_element()
    }

    /// A button in the column, by the name a test finds it by.
    pub(super) fn pressed(
        &self,
        name: &'static str,
        words: impl Into<SharedString>,
        first: bool,
        does: impl Fn(&mut Self, &mut Window, &mut Cx<Self>) + 'static,
        cx: &mut Cx<Self>,
    ) -> Stateful<Div> {
        push(words, first, &self.theme)
            .debug_selector(move || name.to_owned())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| does(this, window, cx)))
    }

    /// One that leads somewhere, if it does.
    fn line(&self, name: Name, spoken: String, body: Div, cx: &mut Cx<Self>) -> AnyElement {
        let theme = self.theme;
        let is_keyed = self.keyed.as_ref() == Some(&name);
        let leads = self.leads_to(&name).is_some();
        let id = match &name {
            Name::Object(kind, name) => format!("bound {kind} {name}"),
            Name::Deploys(name) => format!("deploys {name}"),
            Name::Warning(name) => format!("warning {name}"),
        };
        let selector = id.clone();
        let edge = if is_keyed { theme.accent.opacity(0.8) } else { gpui::transparent_black() };
        div()
            .id(SharedString::from(id))
            .debug_selector(move || selector)
            .role(Role::ListItem)
            .aria_label(SharedString::from(spoken))
            .aria_selected(is_keyed)
            .mx(px(4.0))
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(edge)
            .child(body)
            .when(leads, |it| {
                it.cursor_pointer()
                    .hover(|it| it.bg(theme.row_hovered))
                    .tooltip(tip("Open on the Kubernetes page", &theme))
                    .on_mouse_down(MouseButton::Right, {
                        let name = name.clone();
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus, cx);
                            this.keyed = Some(name.clone());
                            this.open_line_menu(&name, event.position, window, cx);
                            cx.notify();
                        })
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        this.keyed = Some(name.clone());
                        let to = this.leads_to(&name);
                        this.open(to, window, cx);
                        cx.notify();
                    }))
            })
            .into_any_element()
    }

    /// What the keys do with a line, for the mouse.
    fn open_line_menu(
        &self,
        name: &Name,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let why = self.asks_of(name).map(|_| {
            let name = name.clone();
            let does = move |it: &mut Self, window: &mut Window, cx: &mut Cx<Self>| {
                it.ask_agent(&name, window, cx);
            };
            MenuItem::new("Ask an Agent Why…", listens(does, cx)).detail(Some("a".into()))
        });
        let to = self.leads_to(name);
        let opens = move |it: &mut Self, window: &mut Window, cx: &mut Cx<Self>| {
            it.open(to.clone(), window, cx);
        };
        let open = MenuItem::new("Open on the Kubernetes Page", listens(opens, cx));
        let open = open.detail(Some("↩".into()));
        let entries: Vec<_> = std::iter::once(open).chain(why).map(Entry::from).collect();
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    fn object(&self, it: &Line, cx: &mut Cx<Self>) -> AnyElement {
        let theme = &self.theme;
        let dot = match it.tone {
            Some(Tone::Good) => color(status::DONE),
            Some(Tone::Failed) => color(status::FAILED),
            Some(Tone::Waiting) => color(status::WAITING),
            Some(Tone::Done) | None => theme.text3,
        };
        let ink = match it.tone {
            Some(Tone::Failed) => color(status::FAILED),
            Some(Tone::Waiting) => theme.orange_text,
            _ => theme.text3,
        };
        let body = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_none().size(px(7.0)).rounded_full().bg(dot))
            .child(div().flex_1().min_w_0().truncate().child(it.name.clone()))
            .child(
                div()
                    .flex_none()
                    .max_w(px(150.0))
                    .truncate()
                    .text_size(px(11.0))
                    .text_color(ink)
                    .child(it.said.clone()),
            );
        let spoken = format!("{} {}, {}", it.kind, it.name, it.said);
        self.line(Name::Object(it.kind.clone(), it.name.clone()), spoken, body, cx)
    }

    fn warned(&self, cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let mut drawn = vec![self.heading("Warnings in the last hour")];
        let all = &self.lines.warnings;
        match &self.lines.unwarned {
            Some(why) => drawn.push(self.quiet(why.clone())),
            None if all.is_empty() => drawn.push(self.quiet("None.")),
            None => {}
        }
        drawn.extend(all.iter().take(WARNINGS).map(|it| {
            let small = || div().text_size(px(11.0)).text_color(theme.text3);
            let count = it.count.filter(|it| *it > 1).map(|it| format!(" ×{it}"));
            let reason = it.reason.clone() + &count.unwrap_or_default();
            let ago = it.at.map(|at| time::said((wall() - at).max(0) / 1_000));
            let ago = ago.unwrap_or_default();
            let head = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    small()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.orange_text)
                        .child(reason.clone()),
                )
                .child(small().flex_none().child(ago.clone()));
            let body = div()
                .child(head)
                .child(small().truncate().text_color(theme.text2).child(it.object.clone()))
                .child(small().line_clamp(2).child(it.message.clone()));
            let spoken = format!("{reason}, {}, {ago} ago, {}", it.object, it.message);
            self.line(of_warning(it), spoken, body, cx)
        }));
        let more = all.len().saturating_sub(WARNINGS);
        drawn.extend((more > 0).then(|| self.quiet(format!("and {more} more on the page"))));
        drawn
    }

    fn deploying(&self, cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let lines = self.deploys.lines.clone();
        let line = |it: &overterm_kube_gitops::checkout::deploys::Line, cx: &mut Cx<Self>| {
            let ink = match it.state {
                Some(State::Failed | State::Blocked) => color(status::FAILED),
                Some(State::Stuck | State::Drift | State::Progressing) => theme.orange_text,
                Some(State::Ready) => theme.green_text,
                _ => theme.text3,
            };
            let small = || div().text_size(px(11.0)).text_color(theme.text3);
            let head = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_1().min_w_0().truncate().child(it.name.clone()))
                .child(small().flex_none().text_color(ink).child(it.word.clone()));
            let reached = self.reached(it);
            let has = reached.iter().map(|it| match it.1 {
                Says::Reached => small().text_color(theme.text2).child(it.0.clone()),
                Says::Failed => small().text_color(color(status::FAILED)).child(it.0.clone()),
                Says::Besides => small().child(it.0.clone()),
            });
            let body = div()
                .child(head)
                .child(small().child(it.whys.clone()))
                .children(it.more.iter().map(|it| small().child(it.clone())))
                .children(has);
            let first = reached.first().map(|it| format!(", {}", it.0)).unwrap_or_default();
            let spoken = format!("{}, {}, {}{first}", it.name, it.word, it.whys);
            let line = self.line(Name::Deploys(it.name.clone()), spoken, body, cx);
            [Some(line), self.buttons_of(it, cx), self.tells(it, cx)]
        };
        let mut drawn: Vec<_> = lines.iter().flat_map(|it| line(it, cx)).flatten().collect();
        drawn.extend(
            self.says.clone().into_iter().chain(self.passes_over()).map(|it| self.quiet(it)),
        );
        drawn
    }

    /// Which commit runs, and what is here and not there.
    fn running(&self, cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let answer = self.reaches.runs.answer.as_ref();
        let Some(it) = answer.filter(|_| !self.lines.workloads.is_empty()) else {
            return Vec::new();
        };
        let mut drawn = vec![self.heading("What runs")];
        if it.source.is_some() {
            drawn.push(self.said(it.words.clone(), self.theme.text2).into_any_element());
        } else {
            drawn.push(self.quiet(it.words.clone()));
        }
        drawn.extend(it.source.clone().map(|it| self.quiet(it)));
        drawn.extend(it.is_of_last_fetch.then(|| self.quiet("as of the last fetch")));
        let differs = it.differs_from.clone().filter(|_| self.reviews.is_some());
        drawn.extend(differs.map(|it| {
            let does = move |this: &mut Self, window: &mut Window, cx: &mut Cx<Self>| {
                let source = Source::Range { base: it.to_string(), head: "HEAD".into() };
                this.review(source, window, cx);
            };
            let why = "Review what is checked out and isn't in what runs";
            let review = self.pressed("review what runs", "Diff Deployed…Current", false, does, cx);
            let review = review.tooltip(tip(why, &self.theme));
            div().px(px(12.0)).py(px(6.0)).flex().child(review).into_any_element()
        }));
        drawn
    }

    /// Under the one they are about: what of the checkout can be read as a review, and that
    /// it is told once what is checked out has got there.
    fn buttons_of(
        &self,
        of: &overterm_kube_gitops::checkout::deploys::Line,
        cx: &mut Cx<Self>,
    ) -> Option<AnyElement> {
        let answer = self.reaches.of(&of.name)?.clone();
        let awaits = self.awaits(of, &answer, cx).map(|(words, is_awaited)| {
            let does = {
                let of = of.clone();
                move |this: &mut Self, _: &mut Window, cx: &mut Cx<Self>| this.toggle_await(&of, cx)
            };
            let why = match is_awaited {
                true => "This tab isn't marked any more when it is there",
                false => "This tab is marked once it has applied what is checked out, or failed",
            };
            self.pressed("await commit", &words, false, does, cx).tooltip(tip(why, &self.theme))
        });
        let has_reviews = self.reviews.is_some();
        let changed =
            answer.changed.filter(|_| has_reviews).filter(|it| !it.files.is_empty()).map(|it| {
                let words = it.to_string();
                let why = format!("Review these files, from where this branch left {}", it.against);
                let source = Source::Paths {
                    base: it.base.to_string(),
                    head: it.head.to_string(),
                    paths: it.files,
                };
                ("review changed", words, why, source)
            });
        let differs = answer.differs_from.filter(|_| has_reviews).map(|it| {
            let why = "Review what is checked out and isn't in the manifests' commit";
            let source = Source::Range { base: it.to_string(), head: "HEAD".into() };
            ("review deployed", "Diff Deployed…Current".to_owned(), why.to_owned(), source)
        });
        let both: Vec<_> = changed.into_iter().chain(differs).collect();
        if both.is_empty() && awaits.is_none() {
            return None;
        }
        let row = div().id(SharedString::from(format!("reviews of {}", of.name)));
        let row = row.px(px(12.0)).pt(px(2.0)).pb(px(6.0)).flex().flex_wrap().gap(px(6.0));
        let buttons = both.into_iter().map(|(name, words, why, source)| {
            let does = move |this: &mut Self, window: &mut Window, cx: &mut Cx<Self>| {
                this.review(source.clone(), window, cx);
            };
            self.pressed(name, words, false, does, cx).tooltip(tip(why, &self.theme))
        });
        Some(row.children(buttons).children(awaits).into_any_element())
    }

    /// Nothing is bound: what is offered, and why nothing is.
    fn unbound(&self, cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let Some(place) = self.checkout().cloned() else { return Vec::new() };
        let mut drawn = Vec::new();
        let page = self.page.read(cx);
        let point = page.points_at(cx);
        let row = || div().px(px(12.0)).py(px(6.0)).flex().flex_wrap().gap(px(8.0));
        let offered = match &point {
            Some(point) => {
                drawn.push(self.said(point.to_string(), theme.text2).into_any_element());
                let known = page.known_namespaces(&point.context);
                Some(point.suggested(&place.guess.namespaces, known.as_deref()))
            }
            None => {
                let words = if self.clusters.read(cx).is_read {
                    "Not bound — no kubeconfig names a context."
                } else {
                    "Reading the kubeconfig…"
                };
                drawn.push(self.quiet(words));
                None
            }
        };
        let from = match (&place.unlisted, &*place.guess.from) {
            (Some(why), _) => why.clone(),
            (None, "") => "No chart, kustomization or manifest found in it.".into(),
            (None, from) => format!("From its files: {from}."),
        };
        drawn.push(self.quiet(from));
        match offered {
            Some(Ok(namespace)) => {
                let point = point.unwrap();
                let end = if point.is_production { " (production)" } else { "" };
                let words = format!("Bind to {} · {namespace}{end}", point.context);
                let binds = self.pressed(
                    "bind",
                    words,
                    true,
                    move |this, _, cx| {
                        let offered = this.suggested(Some(namespace.clone()), cx);
                        match offered.map(|it| it.cleaned()) {
                            Some(Ok(binding)) => this.bind(binding, cx),
                            _ => cx.notify(),
                        }
                    },
                    cx,
                );
                let binds = binds.when(point.is_production, |it| {
                    it.border_1().border_color(color(status::FAILED))
                });
                let other =
                    self.pressed("bind another", "Choose Another…", false, Self::open_form, cx);
                drawn.push(row().child(binds).child(other).into_any_element());
            }
            Some(Err(why)) => {
                drawn.push(self.said(why, theme.text2).into_any_element());
                let words = "Bind to a Context and Namespace…";
                let other = self.pressed("bind another", words, true, Self::open_form, cx);
                drawn.push(row().child(other).into_any_element());
            }
            None => {}
        }
        drawn
    }

    fn form_drawn(&self, cx: &mut Cx<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let form = self.form.as_ref()?;
        let field = |(at, (title, _)): (usize, &(&'static str, &str))| {
            let title = div().text_size(px(11.0)).text_color(theme.text3).child(*title);
            let field = overterm_resource_list::filter_box(&form.fields[at], Icon::SEARCH, &theme);
            div().flex().flex_col().gap(px(2.0)).child(title).child(field.w_full())
        };
        let cancel = self.pressed("bind cancel", "Cancel", false, Self::close_form, cx);
        let keep = self.pressed("bind keep", "Bind", true, Self::keep_form, cx);
        let says = form.says.clone();
        let says = says.map(|it| div().text_color(color(status::FAILED)).child(it));
        Some(
            div()
                .id("binding")
                .role(Role::Form)
                .aria_label("What this checkout deploys")
                .tab_group()
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(PARTS.iter().enumerate().map(field))
                .children(says)
                .child(div().flex().justify_end().gap(px(8.0)).child(cancel).child(keep))
                .into_any_element(),
        )
    }

    /// What it is bound to, and the buttons for that.
    fn bound(&self, said: String, is_production: bool, cx: &mut Cx<Self>) -> AnyElement {
        let theme = self.theme;
        let mark = is_production.then(|| {
            div()
                .flex_none()
                .text_size(px(10.0))
                .text_color(color(status::FAILED))
                .child("production")
        });
        let edit = button("edit binding", Icon::SETTINGS, px(20.0), "Edit the binding", &theme)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_form(window, cx)));
        div()
            .id("bound")
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_1().min_w_0().truncate().child(said))
            .children(mark)
            .child(edit)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let rail = cx.weak_entity();
                    let edits = rail.clone();
                    let entries: Vec<Entry> = vec![
                        MenuItem::new("Edit the Binding…", move |window, cx| {
                            let _ = edits.update(cx, |it, cx| it.open_form(window, cx));
                        })
                        .into(),
                        MenuItem::new("Unbind", move |_, cx| {
                            let _ = rail.update(cx, |it, cx| it.unbind(cx));
                        })
                        .into(),
                    ];
                    let _ = this
                        .workspace
                        .update(cx, |it, cx| it.open_menu(entries, event.position, window, cx));
                }),
            )
            .into_any_element()
    }

    fn body(&self, cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let clusters = self.clusters.read(cx);
        if !clusters.options().is_on {
            return vec![self.quiet(OFF)];
        }
        match self.here {
            Here::Unread => return vec![self.quiet("Reading the checkout…")],
            Here::NoTab | Here::Nowhere => return vec![self.quiet(NO_CHECKOUT)],
            Here::Is(_) => {}
        }
        let mut drawn = Vec::new();
        let failed = clusters.failed.clone().into_iter().chain(clusters.unkept.clone());
        drawn.extend(failed.map(|it| self.failed(it)));
        let is_read = clusters.is_read;
        if let Some(form) = self.form_drawn(cx) {
            drawn.push(form);
            return drawn;
        }
        let Some(binding) = self.binding(cx) else {
            drawn.extend(self.unbound(cx));
            return drawn;
        };
        let context = self.clusters.read(cx).contexts.get(&binding.context).cloned();
        let is_production = context.as_ref().is_some_and(|it| it.is_production());
        drawn.push(self.bound(binding.to_string(), is_production, cx));
        if !is_read {
            drawn.push(self.quiet("Reading the kubeconfig…"));
            return drawn;
        }
        if context.is_none() {
            let name = &binding.context;
            drawn.push(
                self.failed(format!("The kubeconfig has no context “{name}”: edit the binding.")),
            );
            return drawn;
        }
        if let Some(looks) = &self.looks {
            drawn.extend(self.looked_at(looks, cx));
        }
        drawn
    }

    fn looked_at(&self, looks: &Looks, cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let mut drawn = Vec::new();
        let lines = &self.lines;
        let stand = self.clusters.read(cx).ways().map(|it| it.stand(&looks.context.name));
        if let Some(overterm_kube::Stand::Failed(problem)) = &stand {
            let problem: &Problem = problem;
            drawn.push(self.failed(problem.said(&looks.context.name)));
        } else if let Some(problem) = &looks.problem {
            drawn.push(self.failed(problem.message.clone()));
        }
        let watched = self.clusters.read(cx).watches(&looks.binding.checkout).flatten();
        let watched = watched.map(|it| format!("Not watched while you look elsewhere. {it}"));
        drawn.extend(watched.map(|it| self.quiet(it)));
        drawn.extend(self.running(cx));
        drawn.extend(self.forwards(&looks.binding, cx));
        drawn.extend(self.of_release(cx));
        drawn.push(self.heading("What deploys this"));
        let its = self.deploying(cx);
        let is_empty = its.is_empty();
        drawn.extend(its);
        let is_looking = self.is_looking(cx);
        if !Self::may_look_across(looks) {
            let find =
                self.pressed("find", "Find What Deploys This", false, |it, _, cx| it.find(cx), cx);
            let find = find.tooltip(tip(WHY_PRESSED, &self.theme));
            if is_empty && looks.discovery.is_some() {
                drawn.push(self.quiet("No mark on what is bound names one that is here."));
            }
            drawn.push(div().px(px(12.0)).py(px(6.0)).flex().child(find).into_any_element());
        } else if is_looking {
            drawn.push(self.quiet("Looking through the cluster…"));
        }
        if !is_looking {
            drawn.extend(self.deploys.notes.iter().map(|it| self.quiet(it.clone())));
        }
        drawn.push(self.heading("Workloads"));
        drawn.extend(lines.workloads.iter().map(|it| self.object(it, cx)));
        let gone = lines.missing.iter();
        drawn.extend(gone.map(|it| self.failed(format!("{it} isn't in this namespace."))));
        if lines.is_reading {
            drawn.push(self.quiet("Reading…"));
        } else if lines.workloads.is_empty()
            && lines.problems.is_empty()
            && lines.missing.is_empty()
        {
            let of = looks.binding.selector.as_ref();
            let of = of.map(|it| format!(" has {it}")).unwrap_or_default();
            let words = format!("No workload in {}{of}.", looks.binding.namespace);
            drawn.push(self.quiet(words));
        }
        if !lines.pods.is_empty() {
            drawn.push(self.heading("Pods"));
            drawn.extend(lines.pods.iter().map(|it| self.object(it, cx)));
        }
        if lines.more > 0 {
            let words = format!("and {} more on the page…", lines.more);
            let more = self.pressed(
                "more pods",
                words,
                false,
                |it, window, cx| {
                    it.open(Some(To::List("pods")), window, cx);
                },
                cx,
            );
            drawn.push(div().px(px(12.0)).py(px(4.0)).flex().child(more).into_any_element());
        }
        if !lines.problems.is_empty() {
            drawn.extend(lines.problems.iter().map(|it| self.failed(it.clone())));
            let again =
                self.pressed("try again", "Try Again", false, |it, _, cx| it.try_again(cx), cx);
            drawn.push(div().px(px(12.0)).py(px(6.0)).flex().child(again).into_any_element());
        }
        drawn.extend(self.warned(cx));
        drawn
    }
}

impl Render for Rail {
    fn render(&mut self, _: &mut Window, cx: &mut Cx<Self>) -> impl IntoElement {
        let theme = self.theme;
        let says = self.checkout().map(|it| it.name.clone()).unwrap_or_default();
        let again = button("rail again", Icon::REFRESH, px(22.0), "Read it again", &theme)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.try_again(cx)));
        let page = button("rail page", Icon::KUBERNETES, px(22.0), "The Kubernetes page", &theme)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                let to = this.looks.is_some().then_some(To::List("deployments.apps"));
                this.open(to, window, cx);
            }));
        let body = self.body(cx);
        let press = cx.listener(|this, _: &MouseDownEvent, window: &mut Window, cx| {
            if this.form.is_none() {
                window.focus(&this.focus, cx);
            }
        });
        div()
            .id("kubernetes panel")
            .role(Role::Group)
            .aria_label("Kubernetes")
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("KubernetesPanel")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.key(event, window, cx);
            }))
            .on_mouse_down(MouseButton::Left, press)
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(panel_header("Kubernetes", says, &theme).child(again).child(page))
            .child(
                div()
                    .id("kubernetes panel lines")
                    .role(Role::List)
                    .flex_1()
                    .min_h_0()
                    .pb(px(8.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(body),
            )
    }
}
