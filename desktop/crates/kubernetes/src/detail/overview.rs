//! What an object is: what is said of it, what hangs on it, and the pods it selects.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, div,
    prelude::*, px,
};
use overterm_kube::forward::Target;
use overterm_kube_detail::gitops::Header;
use overterm_kube_detail::object::Link;
use overterm_kube_detail::overview::{Item, Overview, Section, Tone};
use overterm_kube_detail::rollout::{Rollout, State};
use overterm_kube_detail::tree::{Health, Node, Relation, Tree};
use overterm_kube_rows::health;
use overterm_window::{
    ChromeTheme, Entry, Icon, MenuItem, StatusDotKind, button, color, push, status, status_dot, tip,
};

use super::Tab;
use super::view::caption;
use crate::clusters::wall;
use crate::page::Page;
use crate::view::chip;

/// So many pods are drawn; the list has them all.
const PODS: usize = 50;

struct Pod {
    name: String,
    status: String,
    tone: Option<health::Tone>,
}

fn ink(tone: Tone, theme: &ChromeTheme) -> Hsla {
    match tone {
        Tone::Plain => theme.text,
        Tone::Good => theme.green_text,
        Tone::Waiting => theme.orange_text,
        Tone::Bad => color(status::FAILED),
        Tone::Dim => theme.text3,
    }
}

/// A status dot: with a shape besides its colour where the theme asks (`status_dot`).
fn dot(kind: StatusDotKind, ink: Hsla, theme: &ChromeTheme) -> Div {
    status_dot(kind, ink, px(7.0), theme)
}

fn health_kind(health: Health) -> StatusDotKind {
    match health {
        Health::Good => StatusDotKind::Good,
        Health::Waiting => StatusDotKind::Pending,
        Health::Bad | Health::Missing => StatusDotKind::Failed,
        Health::Unknown | Health::Dim => StatusDotKind::Idle,
    }
}

fn pod_kind(tone: Option<health::Tone>) -> StatusDotKind {
    match tone {
        Some(health::Tone::Good) => StatusDotKind::Good,
        Some(health::Tone::Waiting) => StatusDotKind::Pending,
        Some(health::Tone::Failed) => StatusDotKind::Failed,
        Some(health::Tone::Done) | None => StatusDotKind::Idle,
    }
}

fn health_color(health: Health, theme: &ChromeTheme) -> Hsla {
    match health {
        Health::Good => color(status::DONE),
        Health::Waiting => color(status::WAITING),
        Health::Bad | Health::Missing => color(status::FAILED),
        Health::Unknown | Health::Dim => theme.text3,
    }
}

fn pod_color(tone: Option<health::Tone>, theme: &ChromeTheme) -> Hsla {
    match tone {
        Some(health::Tone::Good) => color(status::DONE),
        Some(health::Tone::Waiting) => color(status::WAITING),
        Some(health::Tone::Failed) => color(status::FAILED),
        Some(health::Tone::Done) | None => theme.text3,
    }
}

impl Page {
    /// Words that lead to another object.
    fn link(
        &self,
        id: impl Into<SharedString>,
        words: String,
        link: Link,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let id: SharedString = id.into();
        let (name, asked) = (id.to_string(), link.clone());
        div()
            .id(id)
            .debug_selector(move || name)
            .role(Role::Link)
            .aria_label(words.clone())
            .min_w_0()
            .cursor_pointer()
            .text_color(self.theme.accent_text)
            .underline()
            .on_click(cx.listener(move |this, _, _, cx| this.follow_link(&link, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let entries = this.link_menu(&asked, cx);
                    this.open_menu(entries, event.position, cx);
                }),
            )
            .child(words)
    }

    /// What can be done with an object that another one names.
    pub fn link_menu(&self, link: &Link, cx: &mut Context<Self>) -> Vec<Entry> {
        let place = self.looks.as_ref().and_then(|it| it.place_of_link(link));
        let tabs = [Tab::Overview, Tab::Logs, Tab::Events, Tab::Yaml];
        let offered = |tab: &Tab| place.as_ref().is_some_and(|it| Tab::of(it).any(|it| it == *tab));
        let opens = tabs.into_iter().filter(offered).map(|tab| {
            let (link, label) = (link.clone(), format!("Open Its {}", tab.title()));
            Self::entry(label, false, cx, move |this, cx| {
                this.tab = tab;
                this.follow_link(&link, cx);
            })
        });
        let mut entries: Vec<_> = opens.collect();
        if !entries.is_empty() {
            entries.push(Entry::Line);
        }
        let name = link.name.clone();
        entries.push(Self::entry("Copy Name", false, cx, move |this, cx| {
            this.copy(name.clone(), cx);
            this.say("Copied.", cx);
        }));
        entries
    }

    /// One thing that is said, with a menu to copy it.
    fn item(&self, id: String, it: &Item, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let mono = |div: Div, is: bool| div.when(is, |it| it.font_family(overterm_fonts::TEXT));
        let value = match &it.link {
            Some(link) => self.link(id, it.value.clone(), link.clone(), cx).into_any_element(),
            None => {
                div().text_color(ink(it.tone, theme)).child(it.value.clone()).into_any_element()
            }
        };
        let forwards = it.port.and_then(|port| self.forwards_port(port, cx));
        let bar = it.fraction.map(|part| {
            let part = part.clamp(0.0, 1.0) as f32;
            let full = if part > 0.9 { color(status::FAILED) } else { theme.accent };
            let filled = div().h_full().w(px(180.0 * part)).rounded_full().bg(full);
            let rail = div().mt(px(3.0)).w(px(180.0)).h(px(5.0)).rounded_full();
            rail.bg(theme.row_selected).child(filled)
        });
        let detail = it.detail.clone().map(|detail| {
            let small = div().text_size(px(11.0)).text_color(theme.text3).child(detail);
            mono(small, it.is_detail_mono)
        });
        let copied = it.value.clone();
        let label = div().flex_none().w(px(128.0)).text_size(px(11.0)).text_color(theme.text3);
        let what = div().flex_1().min_w_0().flex().flex_col().items_start();
        div()
            .flex()
            .gap(px(8.0))
            .text_size(px(12.0))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let (page, text) = (cx.weak_entity(), copied.clone());
                    let copy = MenuItem::new("Copy", move |_, cx| {
                        let _ = page.update(cx, |it, cx| {
                            it.copy(text.clone(), cx);
                            it.say("Copied.", cx);
                        });
                    });
                    let (entries, at) = (vec![Entry::from(copy)], event.position);
                    let _ = this.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
                }),
            )
            .child(label.child(it.label.clone()))
            .child(mono(what, it.is_mono).child(value).children(detail).children(bar))
            .children(forwards)
    }

    /// The button of a port of the object that is open.
    fn forwards_port(&self, port: u16, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        let place = self.opened_detail()?.place.clone();
        Target::of(&place)?;
        let press = push("Forward…", false, &self.theme)
            .debug_selector(move || format!("forward port {port}"))
            .flex_none()
            .tooltip(tip("To a port of this computer", &self.theme));
        let press = press.on_click(cx.listener(move |this, _, window, cx| {
            this.forward_port(place.clone(), port, window, cx);
        }));
        // They all say the same, and a button is told from the others by its words.
        Some(div().id(("forward to", usize::from(port))).child(press))
    }

    fn part(&self, of: &Section, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let is_open = !of.folds || self.unfolded.contains(&of.title);
        let title = of.title.clone();
        let heading = if of.folds {
            let sign = if is_open { "▾" } else { "▸" };
            let words = format!("{sign} {title} ({})", of.items.len());
            caption(words, theme)
                .id(SharedString::from(format!("section {title}")))
                .role(Role::Button)
                .aria_expanded(is_open)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.unfolded.remove(&title) {
                        this.unfolded.insert(title.clone());
                    }
                    cx.notify();
                }))
                .into_any_element()
        } else {
            caption(title, theme).into_any_element()
        };
        let items = of.items.iter().enumerate().filter(|_| is_open);
        let items: Vec<_> =
            items.map(|(at, it)| self.item(format!("{} {at}", of.title), it, cx)).collect();
        div().flex().flex_col().gap(px(5.0)).child(heading).children(items)
    }

    fn node(&self, at: usize, depth: usize, node: &Node, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let small = || div().flex_none().text_size(px(11.0)).text_color(theme.text3);
        let name = match node.link.clone().filter(|_| node.relation != Relation::Root) {
            Some(link) => {
                let id = format!("node {at}");
                self.link(id, node.name.clone(), link, cx)
                    .flex_none()
                    .max_w(px(220.0))
                    .truncate()
                    .into_any_element()
            }
            None => div()
                .flex_none()
                .max_w(px(220.0))
                .truncate()
                .child(node.name.clone())
                .into_any_element(),
        };
        let is_wrong = node.health.is_problem();
        let words = node.status.clone().unwrap_or_else(|| node.health.word().into());
        let words = small()
            .flex_shrink(1.0)
            .min_w(px(40.0))
            .truncate()
            .when(is_wrong, |it| it.text_color(color(status::FAILED)))
            .child(words);
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(20.0))
            .pl(px(16.0 * depth as f32))
            .text_size(px(12.0))
            .when(node.relation != Relation::Root, |row| {
                row.child(small().w(px(52.0)).child(node.relation.word()))
            })
            .child(dot(health_kind(node.health), health_color(node.health, theme), theme))
            .child(small().child(node.kind.clone()))
            .child(name)
            .children(node.how.clone().map(|how| {
                small()
                    .flex_shrink(1.0)
                    .min_w_0()
                    .truncate()
                    .font_family(overterm_fonts::TEXT)
                    .child(how)
            }))
            .child(words)
    }

    fn tree(&self, tree: Option<&Tree>, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let broken = tree.map_or(0, Tree::problems);
        let broken = (broken > 0).then(|| {
            let words = div().text_size(px(11.0)).font_weight(FontWeight::MEDIUM);
            words.text_color(color(status::FAILED)).child(format!("{broken} broken"))
        });
        let help = "Read the tree again — once, no watch";
        let again = button("read tree", Icon::REFRESH, px(20.0), help, theme)
            .on_click(cx.listener(|this, _, _, cx| this.read_again(cx)));
        let heading = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(caption("Dependency tree", theme))
            .children(broken)
            .child(again);
        let quiet = |words: String| div().text_size(px(11.0)).text_color(theme.text3).child(words);
        let drawn = div().flex().flex_col().gap(px(3.0)).child(heading);
        let Some(tree) = tree else { return drawn.child(quiet("Reading it…".into())) };
        let nothing = tree.root.children.is_empty();
        let nothing = nothing.then(|| quiet("Nothing it owns, uses or is reached by.".into()));
        let lines = tree.lines().into_iter().enumerate();
        let lines: Vec<_> =
            lines.map(|(at, (depth, node))| self.node(at, depth, node, cx)).collect();
        drawn.children(lines).children(nothing).children(tree.notes.iter().cloned().map(quiet))
    }

    fn pods_drawn(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = &self.theme;
        let opened = self.opened_detail()?;
        let (_, pods) = opened.pods.as_ref()?;
        let namespace = opened.place.namespace.clone();
        let now = wall();
        let read = pods.follow.read(|follow| {
            if let Some(why) = follow.stopped() {
                return Err(why.message.clone());
            }
            let Some(rows) = follow.list().rows() else { return Err("Reading them…".into()) };
            let status = rows.columns().of_status();
            let pod = |row: overterm_kube_rows::rows::Listed| Pod {
                name: row.id().name.to_owned(),
                status: status.map(|it| row.text(it, now).into_owned()).unwrap_or_default(),
                tone: row.tone(),
            };
            Ok((rows.len(), rows.iter().take(PODS).map(pod).collect::<Vec<_>>()))
        });
        let quiet = |words: String| div().text_size(px(11.0)).text_color(theme.text3).child(words);
        let drawn =
            |title: String| div().flex().flex_col().gap(px(3.0)).child(caption(title, theme));
        let (count, pods) = match read {
            Ok(read) => read,
            Err(why) => return Some(drawn("Pods it selects".into()).child(quiet(why))),
        };
        let none = (count == 0).then(|| quiet("None.".into()));
        let more = (count > PODS).then(|| quiet(format!("{} more", count - PODS)));
        let rows: Vec<_> = pods
            .into_iter()
            .enumerate()
            .map(|(at, pod)| {
                let link = Link {
                    version: "v1".into(),
                    kind: "Pod".into(),
                    namespace: namespace.clone(),
                    name: pod.name.clone(),
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .h(px(20.0))
                    .text_size(px(12.0))
                    .child(dot(pod_kind(pod.tone), pod_color(pod.tone, theme), theme))
                    .child(self.link(format!("pod {at}"), pod.name, link, cx).truncate())
                    .child(quiet(pod.status).flex_none())
            })
            .collect();
        Some(
            drawn(format!("Pods it selects ({count})"))
                .children(none)
                .children(rows)
                .children(more),
        )
    }

    fn rollout(&self, it: &Rollout) -> Option<Div> {
        let theme = &self.theme;
        let (kind, ink) = match it.state {
            State::Complete => return None,
            State::Stuck => (StatusDotKind::Failed, color(status::FAILED)),
            State::Progressing | State::WaitingForSpec | State::Paused => {
                (StatusDotKind::Pending, color(status::WAITING))
            }
            State::NotTracked => (StatusDotKind::Idle, theme.text3),
        };
        let words = div().flex_1().min_w_0().child(it.words.clone());
        let row = div().flex().items_center().gap(px(8.0)).p(px(8.0)).rounded(px(6.0));
        Some(row.bg(ink.opacity(0.12)).child(dot(kind, ink, theme)).child(words))
    }

    /// How an object of Argo CD's or Flux's stands, and all that has to do with it.
    fn deploys_drawn(&self, it: &Header, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let (kind, mark) = match it.tone {
            Tone::Good => (StatusDotKind::Good, color(status::DONE)),
            Tone::Waiting => (StatusDotKind::Pending, color(status::WAITING)),
            Tone::Bad => (StatusDotKind::Failed, color(status::FAILED)),
            Tone::Plain | Tone::Dim => (StatusDotKind::Idle, theme.text3),
        };
        let words = div().flex_1().min_w_0().child(it.sentence.clone());
        let row = div().flex().items_center().gap(px(8.0)).p(px(8.0)).rounded(px(6.0));
        let row = row.debug_selector(|| "deploys".into());
        let tags = (!it.tags.is_empty())
            .then(|| div().text_size(px(11.0)).text_color(theme.text3).child(it.tags.clone()));
        let facts = it.cause.iter().chain(&it.facts).enumerate();
        let facts: Vec<_> =
            facts.map(|(at, it)| self.item(format!("deploys {at}"), it, cx)).collect();
        let sections: Vec<_> = it.sections.iter().map(|it| self.part(it, cx)).collect();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(row.bg(mark.opacity(0.12)).child(dot(kind, mark, theme)).child(words))
            .children(tags)
            .child(div().flex().flex_col().gap(px(5.0)).children(facts))
            .children(sections)
    }

    pub(super) fn overview(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let Some(opened) = self.opened_detail() else { return div().into_any_element() };
        let (header, overview, findings, has_tree, tree) = opened.kept.read(|it| {
            let overview = it.object().map(|object| Overview::of(object, wall()));
            let header = it.deploys(wall());
            (
                header,
                overview.unwrap_or_default(),
                it.findings(wall()),
                it.has_tree(),
                it.tree().cloned(),
            )
        });
        let rollout = overview.rollout.as_ref().and_then(|it| self.rollout(it));
        let header = header.map(|it| self.deploys_drawn(&it, cx));
        let facts = overview.facts.iter().enumerate();
        let facts: Vec<_> = facts.map(|(at, it)| self.item(format!("fact {at}"), it, cx)).collect();
        let facts = (!facts.is_empty())
            .then(|| div().flex_none().flex().flex_col().gap(px(5.0)).children(facts));
        let (findings, hidden) = self.findings_shown(findings, cx);
        let ignored = (!hidden.is_empty()).then(|| {
            let words = format!("{} ignored", hidden.len());
            let ignored = chip("ignored", words, theme).debug_selector(|| "ignored".into());
            ignored.on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                let entries = this.ignored_menu(&hidden, cx);
                this.open_menu(entries, event.position(), cx);
            }))
        });
        let health = (!findings.is_empty() || ignored.is_some()).then(|| {
            let lines = findings.iter().enumerate();
            let lines = lines.map(|(at, it)| {
                let (id, fixed) = (at.to_string(), it.clone());
                let fixes = self.mended_in(it, cx).map(|top| {
                    let does = cx.listener(move |this, _, _, cx| this.fix_in_checkout(&fixed, cx));
                    crate::mending::fixes(&id, &top, theme, does)
                });
                let finding = it.clone();
                let ignores = cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                    let entries = this.ignore_menu(&finding);
                    this.open_menu(entries, event.position(), cx);
                });
                crate::health::finding(id, it, None, fixes, Box::new(ignores), theme)
            });
            let all = div().flex_none().flex().flex_col().gap(px(5.0));
            let title = div().flex().items_center().gap(px(8.0));
            let title = title.child(caption("Health checks", theme)).children(ignored);
            all.child(title).children(lines)
        });
        let tree = has_tree.then(|| self.tree(tree.as_ref(), cx));
        let usage = self.usage_drawn(cx).or_else(|| self.volume_drawn(cx));
        let pods = self.pods_drawn(cx);
        let versions = self.versions_drawn(cx);
        let sections: Vec<_> = overview.sections.iter().map(|it| self.part(it, cx)).collect();
        // The parts in their order: the tree comes after the facts and the health.
        let at_tree = usize::from(header.is_some())
            + usize::from(rollout.is_some())
            + usize::from(facts.is_some())
            + usize::from(health.is_some());
        let has_tree = tree.is_some();
        let Some(opened) = self.opened_detail_mut() else { return div().into_any_element() };
        if opened.reveals_tree && has_tree {
            opened.reveals_tree = false;
            opened.scroll.scroll_to_top_of_item(at_tree);
        }
        div()
            .id("overview")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&opened.scroll)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .children(header)
            .children(rollout)
            .children(facts)
            .children(health)
            .children(tree.map(|it| it.flex_none()))
            .children(usage)
            .children(versions)
            .children(pods.map(|it| it.flex_none()))
            .children(sections.into_iter().map(|it| it.flex_none()))
            .into_any_element()
    }
}
