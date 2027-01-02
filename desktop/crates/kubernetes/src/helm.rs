//! The Helm section: the releases of the namespaces that are looked at, and one's revisions
//! beside them.
//!
//! - **Only a record's labels are read** for the list, as metadata. Its values, manifest,
//!   chart and notes are in the record itself, which is a Secret: one is asked for when a
//!   person opens a part of it or compares it ([`record`]).
//! - They are read once when the section shows, and again when somebody asks.

pub mod record;

use std::ops::Range;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, FontWeight, ScrollStrategy, SharedString, Task,
    UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use overterm_command_line::quote::quoted;
use overterm_kube::Kept;
use overterm_kube::change::READ_ONLY;
use overterm_kube::tab::OfRelease;
use overterm_kube_detail::helm::Storage;
use overterm_kube_detail::helm::opened::Chart;
use overterm_kube_detail::helm::reads::{Found, Reads};
use overterm_kube_detail::helm::{Record, Release};
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::time;
use overterm_resource_list::head;
use overterm_window::{ChromeTheme, Icon, button, color, icon, push, status, tip};

use crate::clusters::wall;
use crate::detail::events::{ago, counted};
use crate::detail::view::{alone, caption, tab};
use crate::page::{Page, Shows};
use crate::view::{chip, greyed};

pub use record::Part;
use record::Reading;

const ROW: f32 = 28.0;
const NOT_READ: &str = "Read when the release is opened: the list reads only the records' labels";

/// What tells a release from the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub namespace: String,
    pub release: String,
    pub storage: Storage,
}

#[derive(Default)]
pub struct Helm {
    asks: Option<(Kept<Reads>, Task<()>)>,
    pub found: Option<Found>,
    pub chosen: Option<Key>,
    pub is_open: bool,
    /// What shows of the one that is open.
    pub part: Part,
    /// The chart's own values too, and not only the person's.
    shows_all: bool,
    /// The revision that was picked in its history; the newest where none was.
    revision: Option<u32>,
    pub reading: Option<Reading>,
    /// Whose record was read once: its newest revision, and that one's chart.
    charts: Vec<(Key, u32, Chart)>,
    scroll: UniformListScrollHandle,
}

impl Key {
    fn of(it: &Release) -> Self {
        let Record { storage, namespace, release, .. } = it.latest().clone();
        Self { namespace, release, storage }
    }
}

impl Helm {
    /// The kinds of its objects, where a person had a record of it read.
    pub fn kinds(&self) -> &[(String, String)] {
        self.reading.as_ref().map_or(&[], Reading::kinds)
    }

    fn releases(&self) -> &[Release] {
        self.found.as_ref().map_or(&[], |it| &it.releases)
    }

    fn at(&self) -> Option<usize> {
        let chosen = self.chosen.as_ref()?;
        self.releases().iter().position(|it| Key::of(it) == *chosen)
    }

    /// Nobody looks: what was asked for isn't waited for, and no record is kept.
    pub fn rest(&mut self) {
        self.asks = None;
        self.hides_record();
    }

    fn choose(&mut self, key: Option<Key>) {
        if self.chosen != key {
            self.lets_go();
            self.chosen = key;
        }
    }

    pub fn opened(&self) -> Option<&Release> {
        self.at().filter(|_| self.is_open).map(|at| &self.releases()[at])
    }
}

fn list_as_helm(context: &str, scope: &Scope) -> String {
    let line = |place: String| format!("helm list --kube-context {}{place}", quoted(context));
    if scope.is_all() {
        return line(" -A".into());
    }
    let lines = scope.names().map(|name| line(format!(" -n {}", quoted(name))));
    lines.collect::<Vec<_>>().join("\n")
}

fn history_as_helm(context: &str, it: &Key) -> String {
    let [release, context, namespace] = [&*it.release, context, &*it.namespace].map(quoted);
    format!("helm history {release} --kube-context {context} -n {namespace}")
}

fn since(at: Option<i64>, now: i64) -> String {
    at.map_or("—".into(), |at| time::said((now - at).max(0) / 1_000))
}

fn state(record: &Record, theme: &ChromeTheme) -> Div {
    let ink = match &*record.status {
        "deployed" => color(status::DONE),
        "failed" => color(status::FAILED),
        "superseded" | "uninstalled" => theme.text3,
        _ => theme.orange_text,
    };
    let dot = div().flex_none().size(px(6.0)).rounded_full().bg(ink);
    let word = div().min_w_0().truncate().text_color(ink).child(record.status.clone());
    div().min_w_0().flex().items_center().gap(px(6.0)).child(dot).child(word)
}

/// Its cells: the namespace only where there are several.
struct Cells {
    namespace: Option<AnyElement>,
    name: AnyElement,
    revision: AnyElement,
    status: AnyElement,
    chart: AnyElement,
    version: AnyElement,
    updated: AnyElement,
}

impl Cells {
    fn line(self) -> Div {
        let cell = |wide: f32, it| div().flex_none().w(px(wide)).truncate().child(it);
        div()
            .flex()
            .items_center()
            .gap(px(14.0))
            .px(px(16.0))
            .children(self.namespace.map(|it| cell(110.0, it)))
            .child(div().flex_1().min_w_0().truncate().child(self.name))
            .child(cell(60.0, self.revision).text_right())
            .child(cell(120.0, self.status))
            .child(cell(110.0, self.chart))
            .child(cell(90.0, self.version))
            .child(cell(70.0, self.updated).text_right())
    }
}

impl Page {
    /// Reads the releases, where that wasn't done and somebody looks.
    pub fn read_helm(&mut self, cx: &mut Context<Self>) {
        let tell = self.tell();
        let Some(looks) = self.looks.as_mut().filter(|_| self.is_shown) else { return };
        if looks.helm.found.is_some() || looks.helm.asks.is_some() {
            return;
        }
        let (asks, runs) = looks.client.releases(Reads::new(looks.scope.clone()), tell);
        looks.helm.asks = Some((asks, cx.background_executor().spawn(runs)));
        cx.notify();
    }

    /// The releases stand until others are here.
    pub fn read_helm_again(&mut self, cx: &mut Context<Self>) {
        let last = self.looks.as_mut().and_then(|it| {
            it.helm.asks = None;
            it.helm.found.take()
        });
        self.read_helm(cx);
        if let Some(looks) = &mut self.looks {
            looks.helm.found = last;
        }
    }

    pub fn heard_helm(&mut self, cx: &mut Context<Self>) {
        let Some(helm) = self.looks.as_mut().map(|it| &mut it.helm) else { return };
        let Some((asks, _)) = &helm.asks else { return };
        if let Some(found) = asks.read(|it| it.found().cloned()) {
            (helm.asks, helm.found) = (None, Some(found));
            helm.is_open &= helm.at().is_some();
            if !helm.is_open {
                helm.lets_go();
            }
            cx.notify();
        }
    }

    pub fn open_release(&mut self, key: Key, cx: &mut Context<Self>) {
        if let Some(helm) = self.looks.as_mut().map(|it| &mut it.helm) {
            helm.choose(Some(key));
            helm.is_open = true;
        }
        cx.notify();
    }

    /// The keys of its list, while it shows.
    pub fn helm_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(looks) = self.looks.as_mut().filter(|_| self.shows == Shows::Helm) else {
            return false;
        };
        let helm = &mut looks.helm;
        let (at, last) = (helm.at(), helm.releases().len().checked_sub(1));
        let to = match (key, last) {
            ("escape", _) if helm.is_open => {
                helm.is_open = false;
                helm.lets_go();
                cx.notify();
                return true;
            }
            ("enter", _) if at.is_some() => {
                helm.is_open = true;
                cx.notify();
                return true;
            }
            ("down" | "j", Some(last)) => at.map_or(0, |at| (at + 1).min(last)),
            ("up", Some(last)) => at.map_or(last, |at| at.saturating_sub(1)),
            ("home", Some(_)) => 0,
            ("end", Some(last)) => last,
            _ => return false,
        };
        helm.choose(helm.releases().get(to).map(Key::of));
        helm.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    /// The opened release's revisions, else the list.
    pub fn as_helm(&self) -> Option<String> {
        let looks = self.looks.as_ref()?;
        let context = &looks.context.name;
        let opened = looks.helm.opened().map(|it| history_as_helm(context, &Key::of(it)));
        Some(opened.unwrap_or_else(|| list_as_helm(context, &looks.scope)))
    }

    pub fn helm_header(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (theme, looks) = (&self.theme, self.looks.as_ref()?);
        let words = match &looks.helm.found {
            None => "Reading Helm's release records…".to_owned(),
            Some(it) => format!(
                "{} · {} · from its records' labels",
                it.releases.len(),
                looks.scope.title()
            ),
        };
        let title = div().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD);
        let small = div().min_w_0().truncate().text_size(px(12.0)).text_color(theme.text3);
        let small = small.debug_selector(|| "helm count".into());
        let copy = button("copy helm", Icon::LIST, px(24.0), "Copy as helm  k", theme).on_click(
            cx.listener(|this, _, window, cx| {
                this.press("k", window, cx);
            }),
        );
        let again = push("Refresh", false, theme)
            .on_click(cx.listener(|this, _, _, cx| this.read_helm_again(cx)));
        let left = div().min_w_0().flex().items_center().gap(px(10.0));
        let left = left.child(title.child("Helm")).child(small.child(words));
        let scope = self.scope_chip(&looks.scope, cx).into_any_element();
        let controls = [scope, again.into_any_element(), copy.into_any_element()];
        Some(head(left, controls, self.help_chip(cx)))
    }

    /// The person may not list them: how to read them all the same.
    fn helm_refused(&self, why: &str, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let line = self.looks.as_ref().map(|it| list_as_helm(&it.context.name, &it.scope));
        let line = line.unwrap_or_default();
        let said = div().min_w_0().truncate().font_family(overterm_fonts::TEXT);
        let said = said.text_size(px(11.0)).text_color(theme.text2).child(line.clone());
        let copy = push("Copy", false, theme)
            .on_click(cx.listener(move |this, _, _, cx| this.copy(line.clone(), cx)));
        let ink = color(status::WAITING);
        div()
            .debug_selector(|| "helm refused".into())
            .flex_none()
            .mx(px(16.0))
            .mb(px(8.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(ink.opacity(0.1))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(why.to_owned())
            .child(div().flex().items_center().gap(px(8.0)).child(said).child(copy))
    }

    fn release(&self, it: &Release, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let (theme, last) = (self.theme, it.latest());
        let looks = self.looks.as_ref();
        let spans = looks.is_some_and(|it| it.scope.spans());
        let (key, chosen) = (Key::of(it), looks.and_then(|it| it.helm.chosen.as_ref()));
        let is_chosen = chosen == Some(&key);
        let quiet = || div().truncate().text_color(theme.text2);
        let chart = looks.and_then(|it| it.helm.chart(&key, last.revision));
        let from_record = |id: &'static str, words: Option<String>| {
            if let Some(words) = words.filter(|it| !it.is_empty()) {
                return quiet().child(words).into_any_element();
            }
            let id = SharedString::from(format!("{id} {} {}", last.namespace, last.release));
            let cell = div().id(id).text_color(theme.text3).child("—");
            let is_read = chart.is_some();
            cell.when(!is_read, |it| it.tooltip(tip(NOT_READ, &theme))).into_any_element()
        };
        let kept = (last.storage == Storage::ConfigMaps)
            .then(|| div().flex_none().text_size(px(10.0)).text_color(theme.text3))
            .map(|it| it.child("ConfigMap"));
        let name = div().min_w_0().truncate().child(last.release.clone());
        let name = div().flex().items_center().gap(px(6.0)).child(name).children(kept);
        let cells = Cells {
            namespace: spans.then(|| quiet().child(last.namespace.clone()).into_any_element()),
            name: name.into_any_element(),
            revision: quiet().child(last.revision.to_string()).into_any_element(),
            status: state(last, &theme).into_any_element(),
            chart: from_record("chart", chart.map(ToString::to_string)),
            version: from_record("version", chart.map(|it| it.app_version.clone())),
            updated: quiet().child(since(last.updated, now)).into_any_element(),
        };
        let id = SharedString::from(format!("release {}/{}", last.namespace, last.release));
        cells
            .line()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .role(Role::Row)
            .aria_label(format!("{}, revision {}, {}", last.release, last.revision, last.status))
            .aria_selected(is_chosen)
            .w_full()
            .h(px(ROW))
            .hover(move |it| it.bg(theme.row_hovered))
            .when(is_chosen, |it| it.bg(theme.row_selected))
            .on_click(cx.listener(move |this, _, _, cx| this.open_release(key.clone(), cx)))
            .into_any_element()
    }

    pub fn helm_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let Some(looks) = &self.looks else { return self.nothing(cx) };
        let Some(found) = &looks.helm.found else { return self.nothing(cx) };
        let refused = found.refused.as_ref().map(|why| self.helm_refused(why, cx));
        let note = |it: &String| {
            let line = div().flex_none().px(px(16.0)).pb(px(6.0)).text_size(px(11.0));
            line.text_color(theme.orange_text).child(it.clone())
        };
        let all = div().size_full().flex().flex_col().children(refused);
        let all = all.children(found.notes.iter().map(note));
        if found.releases.is_empty() {
            let words = match (&found.refused, found.notes.is_empty()) {
                (None, true) if looks.scope.is_all() => "No Helm releases in this cluster.".into(),
                (None, true) => format!("No Helm releases in {}.", looks.scope.title()),
                _ => "No releases readable here.".into(),
            };
            return all.child(alone(words, theme)).into_any_element();
        }
        let head = |words: &'static str| div().truncate().child(words).into_any_element();
        let heads = Cells {
            namespace: looks.scope.spans().then(|| head("Namespace")),
            name: head("Name"),
            revision: head("Revision"),
            status: head("Status"),
            chart: head("Chart"),
            version: head("App Version"),
            updated: head("Updated"),
        };
        let heads = heads.line().flex_none().h(px(30.0)).border_b_1().border_color(theme.border);
        let draw =
            |this: &mut Self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>| {
                let now = wall();
                let all = this.looks.as_ref().map_or(&[][..], |it| it.helm.releases());
                let rows = all.get(range).unwrap_or_default().to_vec();
                rows.iter().map(|it| this.release(it, now, cx)).collect::<Vec<_>>()
            };
        let rows = uniform_list("releases", found.releases.len(), cx.processor(draw))
            .track_scroll(&looks.helm.scroll)
            .flex_1()
            .min_h_0();
        all.child(heads.text_color(theme.text2).text_size(px(11.0))).child(rows).into_any_element()
    }

    /// The release that was opened: what its records' labels say of each revision, or what
    /// is in the picked one's record.
    pub fn helm_detail(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let part = self.looks.as_ref()?.helm.part;
        let head = self.release_head(cx)?;
        let body = match part {
            Part::History => self.release_history(cx)?,
            _ => self.record_drawn(cx),
        };
        let all = div().debug_selector(|| "release detail".into()).size_full().flex().flex_col();
        Some(all.child(head).child(div().flex_1().min_h_0().child(body)).into_any_element())
    }

    fn release_head(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = &self.theme;
        let looks = self.looks.as_ref()?;
        let it = looks.helm.opened()?;
        let (last, key) = (it.latest(), Key::of(it));
        let quiet = |words: String| {
            div().truncate().text_size(px(11.0)).text_color(theme.text3).child(words)
        };
        let close = button("close release", Icon::CLOSE, px(22.0), "Close  Esc", theme).on_click(
            cx.listener(|this, _, window, cx| {
                this.helm_key("escape", cx);
                window.focus(&this.focus, cx);
            }),
        );
        let line = history_as_helm(&looks.context.name, &key);
        let words = format!("Copy as helm — {line}");
        let copy = button("copy history", Icon::LIST, px(22.0), words, theme)
            .on_click(cx.listener(move |this, _, _, cx| this.copy(line.clone(), cx)));
        let kind = div().flex_1().min_w_0().child(quiet("Helm release".into()));
        let top = div().flex().items_center().gap(px(4.0)).child(kind).child(copy).child(close);
        let name = div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).line_clamp(2);
        let place = [&*last.namespace, &*looks.context.name].join(" · ");
        let verbs = self.release_verbs(looks.context.is_writable(), cx);
        let kept = last.storage.said();
        let parts = Part::ALL.map(|part| {
            let help = match part {
                Part::History => format!("The revisions, by the labels of their {kept}s"),
                _ => format!("Reads the revision's {kept}: what looks secret is masked"),
            };
            tab(part.title(), help, part == looks.helm.part, theme)
                .on_click(cx.listener(move |this, _, window, cx| this.show_part(part, window, cx)))
        });
        let parts = div().pt(px(4.0)).flex().flex_wrap().gap(px(4.0)).children(parts);
        let head = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .child(top)
            .child(name.child(last.release.clone()))
            .child(quiet(place))
            .child(div().pt(px(4.0)).flex().flex_wrap().gap(px(4.0)).children(verbs))
            .child(parts);
        Some(head)
    }

    /// Each is asked first, and is helm's own to do, in a tab.
    fn release_verbs(&self, is_writable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let verb = |label: &'static str, does: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let it = match is_writable {
                false => greyed(label, label, READ_ONLY, theme),
                true => chip(label, label, theme)
                    .debug_selector(move || format!("release {label}"))
                    .on_click(cx.listener(move |this, _, window, cx| does(this, window, cx))),
            };
            it.h(px(22.0)).text_size(px(11.0)).into_any_element()
        };
        vec![
            verb("Roll Back in a Tab…", Self::roll_back_release),
            verb("Uninstall in a Tab…", |this, window, cx| {
                this.does_to_release(OfRelease::Uninstall, window, cx);
            }),
        ]
    }

    fn release_history(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (theme, now) = (&self.theme, wall());
        let helm = &self.looks.as_ref()?.helm;
        let it = helm.opened()?;
        let kept = it.latest().storage.said();
        let picked = helm.picked().map_or(0, |it| it.revision);
        let quiet = |words: String| {
            div().truncate().text_size(px(11.0)).text_color(theme.text3).child(words)
        };
        let count = counted(it.history.len(), "revision");
        let count = quiet(format!("{count} kept, newest first, each in a {kept} of its own"));
        let rows = it.history.iter().enumerate().map(|(at, record)| {
            let revision = record.revision;
            let (is_picked, hovered) = (revision == picked, theme.row_hovered);
            let number = div().flex_none().w(px(90.0)).child(format!("Revision {revision}"));
            let when = record.updated.map(|at| ago(at, now)).unwrap_or_default();
            // The picked one against the one before it, any other against the picked one.
            let (words, help) = match (is_picked, it.history.get(at + 1)) {
                (false, _) => ("Compare", format!("Revision {revision} against {picked}")),
                (true, Some(old)) => {
                    let help = format!("Revision {revision} against {}", old.revision);
                    ("Diff with Previous", help)
                }
                (true, None) => {
                    ("Diff with Previous", "The oldest revision kept, against nothing".into())
                }
            };
            let compares = move |this: &mut Self,
                                 _: &gpui::ClickEvent,
                                 window: &mut Window,
                                 cx: &mut Context<Self>| {
                cx.stop_propagation();
                match is_picked {
                    true => this.compare_with_previous(revision, window, cx),
                    false => this.compare_with_picked(revision, window, cx),
                }
            };
            let id = SharedString::from(format!("compare revision {revision}"));
            let compare = push(words, false, theme)
                .id(id.clone())
                .debug_selector(move || id.to_string())
                .h(px(20.0))
                .text_size(px(11.0))
                .tooltip(tip(help, theme))
                .on_click(cx.listener(compares));
            let id = SharedString::from(format!("revision {revision}"));
            div()
                .id(id.clone())
                .debug_selector(move || id.to_string())
                .role(Role::Row)
                .aria_selected(is_picked)
                .flex()
                .items_center()
                .gap(px(8.0))
                .h(px(26.0))
                .px(px(6.0))
                .rounded(px(6.0))
                .hover(move |it| it.bg(hovered))
                .when(is_picked, |it| it.bg(theme.row_selected))
                .on_click(cx.listener(move |this, _, _, cx| this.pick_revision(revision, cx)))
                .child(icon(Icon::BACK_IN_TIME, px(11.0), theme.text3))
                .child(number)
                .child(div().flex_1().min_w_0().child(state(record, theme)))
                .child(quiet(when).flex_none())
                .child(compare)
        });
        let rows = rows.collect::<Vec<_>>();
        let body = div().id("release").size_full().overflow_y_scroll().p(px(12.0));
        let body = body.flex().flex_col().gap(px(4.0));
        let body = body.child(caption("History", theme)).children(self.record_summary());
        Some(body.child(count).children(rows).into_any_element())
    }
}
