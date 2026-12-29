//! What a person keeps by the context it is of, in lists of its own under Overterm's folder:
//! filters with a name, and the findings that were accepted. The same in all windows, and the
//! shipped app's files.

use gpui::{App, Context as Cx, Window};
use overterm_kube_detail::health::Finding;
use overterm_kube_detail::health::ignored::{Ignored, hiding, split};
use overterm_kube_rows::saved::{self, Saved};
use overterm_window::{Entry, MenuItem, Row, RowKind};
use serde::Serialize;

use crate::clusters::Clusters;
use crate::going::{Going, To};
use crate::page::{Over, Page, Prompt};
use crate::remembered::{self, FILTERS, IGNORED};
use crate::switcher::on_page;

/// One of the files.
pub struct List<T> {
    pub all: Vec<T>,
    /// Why it couldn't be read, or be written.
    pub unkept: Option<String>,
    /// It is laid aside before a new one takes its place.
    is_unreadable: bool,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self { all: Vec::new(), unkept: None, is_unreadable: false }
    }
}

impl<T: Clone + Serialize + Send + 'static> List<T> {
    pub fn comes_back(&mut self, read: Result<Vec<T>, String>, what: &str) {
        self.is_unreadable = read.is_err();
        match read {
            Ok(all) => (self.all, self.unkept) = (all, None),
            Err(why) => self.unkept = Some(format!("{what} couldn't be read: {why}")),
        }
    }
}

/// Keeps one of them as it is now. `of` finds it.
fn keeps<T: Clone + Serialize + Send + 'static>(
    clusters: &mut Clusters,
    (file, what): (&'static str, &'static str),
    of: fn(&mut Clusters) -> &mut List<T>,
    cx: &mut Cx<Clusters>,
) {
    let list = of(clusters);
    list.unkept = None;
    let (all, sets_aside) = (list.all.clone(), std::mem::take(&mut list.is_unreadable));
    let failed = move |this: &mut Clusters, why| {
        let list = of(this);
        list.unkept = Some(format!("{what} couldn't be kept: {why}"));
        list.is_unreadable = sets_aside;
    };
    clusters.writes(move |it| remembered::keep_list(it, file, &all, sets_aside), failed, cx);
    cx.notify();
}

pub const THE_FILTERS: &str = "The saved filters";
pub const THE_IGNORED: &str = "The ignored checks";

impl Clusters {
    pub fn save_filter(&mut self, it: Saved, cx: &mut Cx<Self>) {
        saved::keep(&mut self.filters.all, it);
        keeps(self, (FILTERS, THE_FILTERS), |it| &mut it.filters, cx);
    }

    pub fn forget_filter(&mut self, id: &str, cx: &mut Cx<Self>) {
        self.filters.all.retain(|it| it.id != id);
        keeps(self, (FILTERS, THE_FILTERS), |it| &mut it.filters, cx);
    }

    pub fn ignore(&mut self, it: Ignored, cx: &mut Cx<Self>) {
        if !self.ignored.all.contains(&it) {
            self.ignored.all.push(it);
            keeps(self, (IGNORED, THE_IGNORED), |it| &mut it.ignored, cx);
        }
    }

    pub fn stop_ignoring(&mut self, it: &Ignored, cx: &mut Cx<Self>) {
        self.ignored.all.retain(|had| had != it);
        keeps(self, (IGNORED, THE_IGNORED), |it| &mut it.ignored, cx);
    }
}

/// A line that only says something.
fn note(words: String) -> Entry {
    MenuItem::new(words, |_, _| {}).enabled(false).into()
}

// Filters.

impl Page {
    /// Those of the context that shows, and the one to be kept.
    pub fn filters_kept(&self, cx: &Cx<Self>) -> Vec<Entry> {
        let mut entries = Vec::new();
        let is_empty = self.filters.read(cx).text().trim().is_empty();
        let this = cx.weak_entity();
        let save = MenuItem::new("Save This Filter…", move |window, cx| {
            let _ = this.update(cx, |it, cx| it.ask_filters_name(window, cx));
        });
        entries.push(save.enabled(!is_empty).into());
        let own = self.looks.as_ref().map(|it| it.context.name.clone());
        let clusters = self.clusters.read(cx);
        let its = clusters.filters.all.iter().filter(|it| Some(&it.context) == own.as_ref());
        let mut its: Vec<_> = its.collect();
        its.sort_by_cached_key(|it| it.name.to_lowercase());
        for it in &its {
            let (this, saved) = (cx.weak_entity(), (*it).clone());
            let item = MenuItem::new(it.name.clone(), move |_, cx| {
                let _ = this.update(cx, |it, cx| it.use_filter(saved.clone(), cx));
            });
            entries.push(item.detail(Some(it.said().into())).into());
        }
        for it in &its {
            let (this, id) = (cx.weak_entity(), it.id.clone());
            let item = MenuItem::new(format!("Forget “{}”", it.name), move |_, cx| {
                let _ = this.update(cx, |it, cx| {
                    it.clusters.update(cx, |it, cx| it.forget_filter(&id, cx));
                });
            });
            entries.push(item.into());
        }
        entries.extend(clusters.filters.unkept.clone().map(note));
        entries
    }

    pub fn ask_filters_name(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let text = self.filters.read(cx).text().trim().to_owned();
        if text.is_empty() || self.offered().is_none() {
            return self.say("There is no filter to keep.", cx);
        }
        let (field, _hears) = self.asks("Name", window, cx);
        self.over = Some(Over::Asks { asks: Prompt::Filter(text), field, why: None, _hears });
        cx.notify();
    }

    /// Whether it had a name.
    pub fn save_filter(&mut self, name: &str, filter: &str, cx: &mut Cx<Self>) -> bool {
        let (Some(looks), Some(offered)) = (&self.looks, self.offered()) else { return false };
        let kind = (offered.kind(), &*offered.served.name);
        let saved = Saved::new(name, &looks.context.name, kind, &looks.scope, filter);
        let is_one = saved.is_some();
        if let Some(saved) = saved {
            self.clusters.update(cx, |it, cx| it.save_filter(saved, cx));
            self.say(format!("Kept as “{}”.", name.trim()), cx);
        }
        is_one
    }

    pub fn use_filter(&mut self, saved: Saved, cx: &mut Cx<Self>) {
        let context = saved.context.clone();
        self.go_to(
            Going { context, namespace: String::new(), to: To::Filter(Box::new(saved)) },
            cx,
        );
    }

    /// For the list of everything.
    pub fn filters_at_hand(&self, cx: &App) -> Vec<Row> {
        let row = |it: &Saved| {
            let saved = it.clone();
            let does = move |window: &mut Window, cx: &mut App| {
                let saved = saved.clone();
                on_page(window, cx, move |page, _, cx| page.use_filter(saved, cx));
            };
            let title = format!("Kubernetes Filter: {}", it.name);
            let row =
                Row::new(RowKind::Command, format!("kubernetes.filter.{}", it.id), title, does);
            row.detail(it.said())
        };
        self.clusters.read(cx).filters.all.iter().map(row).collect()
    }
}

// Findings.

impl Page {
    /// Those that show of an object's, and those that were accepted.
    pub fn findings_shown(&self, all: Vec<Finding>, cx: &App) -> (Vec<Finding>, Vec<Finding>) {
        let Some(looks) = &self.looks else { return (all, Vec::new()) };
        split(all, &self.clusters.read(cx).ignored.all, &looks.context.name)
    }

    /// On this object, or on all of its namespace.
    pub fn ignore_menu(&self, finding: &Finding) -> Vec<Entry> {
        let Some(looks) = &self.looks else { return Vec::new() };
        let context = &looks.context.name;
        let rules = [Some(Ignored::object(finding, context)), Ignored::namespace(finding, context)];
        let item = |rule: Ignored| {
            let (clusters, words) = (self.clusters.clone(), format!("Ignore {}", rule.said()));
            Entry::from(MenuItem::new(words, move |_, cx| {
                clusters.update(cx, |it, cx| it.ignore(rule.clone(), cx));
            }))
        };
        rules.into_iter().flatten().map(item).collect()
    }

    pub fn ignored_menu(&self, hidden: &[Finding], cx: &App) -> Vec<Entry> {
        let Some(looks) = &self.looks else { return Vec::new() };
        let ignored = &self.clusters.read(cx).ignored;
        let item = |rule: &Ignored| {
            let (clusters, words) =
                (self.clusters.clone(), format!("Stop Ignoring {}", rule.said()));
            let rule = rule.clone();
            Entry::from(MenuItem::new(words, move |_, cx| {
                clusters.update(cx, |it, cx| it.stop_ignoring(&rule, cx));
            }))
        };
        let rules = hiding(hidden, &ignored.all, &looks.context.name).into_iter().map(item);
        rules.chain(ignored.unkept.clone().map(note)).collect()
    }
}
