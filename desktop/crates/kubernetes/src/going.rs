//! Going to a place on the page from elsewhere in the window: the checkout's panel names a
//! context, a namespace and an object, and the page may not have read any of it yet.

use gpui::{App, Context as Cx};
use overterm_kube_detail::object::{Link, Place};
use overterm_kube_detail::tab::Tab;
use overterm_kube_gitops::binding::{From as Points, Point};
use overterm_kube_gitops::brief::Part;
use overterm_kube_gitops::checkout::deploys::Goes;
use overterm_kube_gitops::section::Of;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::saved::Saved;
use overterm_kube_rows::scope::Scope;

use crate::catalog::Section;
use crate::detail::From;
use crate::page::Page;

/// Where to.
#[derive(Clone, Debug, PartialEq)]
pub struct Going {
    /// Empty: the one that the page comes to look at.
    pub context: String,
    pub namespace: String,
    pub to: To,
}

#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Overview,
    /// Helm's releases.
    Helm,
    /// A kind's list, by its full name.
    List(&'static str),
    /// An object, beside its kind's list.
    Object(&'static str, Link),
    /// The same, and an agent is asked why it isn't well.
    Why(&'static str, Link),
    /// An object with its charts.
    Charts(Place),
    /// An object by its row, of a kind that goes by its full name.
    Row(String, RowId),
    /// A filter that was kept, over its own list and namespaces.
    Filter(Box<Saved>),
    /// One that deploys, in the GitOps section.
    Deploys(Goes),
    /// The same, and an agent is asked why it isn't well.
    WhyDeploys(Goes, Vec<Part>),
    /// A new object, from the app's template of that name.
    New(&'static str),
}

impl Page {
    /// Goes there, at once or as soon as it is known what the cluster serves.
    pub fn go_to(&mut self, going: Going, cx: &mut Cx<Self>) {
        let again = going.clone();
        if self.holds(None, move |it, cx| it.go_to(again, cx), cx) {
            return;
        }
        if self.looks.as_ref().is_none_or(|it| it.context.name != going.context) {
            self.pick_context(&going.context, cx);
        }
        self.going = Some(going);
        self.arrive(cx);
    }

    pub(crate) fn arrive(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = self.looks.as_ref().filter(|it| it.discovery.is_some()) else { return };
        let context = looks.context.name.clone();
        let Some(going) = self.going.take_if(|it| it.context.is_empty() || it.context == context)
        else {
            return;
        };
        // What is in none is seen from any.
        if !going.namespace.is_empty() {
            self.show_namespaces(Scope::of([&going.namespace]), cx);
        }
        match going.to {
            To::Overview => {
                self.leave_detail(cx);
                self.show_section(Section::Overview, cx);
            }
            To::Helm => {
                self.leave_detail(cx);
                self.show_section(Section::Helm, cx);
            }
            To::List(kind) => {
                self.leave_detail(cx);
                self.show_kind(kind, cx);
            }
            To::Object(kind, link) => {
                self.show_kind(kind, cx);
                self.follow_link(&link, cx);
            }
            To::Charts(place) => {
                self.show_kind(&place.kind.to_string(), cx);
                self.leave_detail(cx);
                self.tab = Tab::Metrics;
                self.open_place(place, From::Link, cx);
            }
            To::Row(kind, id) => {
                self.show_kind(&kind, cx);
                let kind = self.offered().map(|it| it.kind().clone());
                if let Some(kind) = kind.filter(|it| it.to_string() == self.kind) {
                    self.open_kind(&kind, &id, None, cx);
                }
            }
            To::Filter(saved) => {
                self.leave_detail(cx);
                if let Some(scope) = saved.scope() {
                    self.show_namespaces(scope, cx);
                }
                self.show_kind(&saved.kind().to_string(), cx);
                self.set_filter(&saved.filter, cx);
            }
            To::Why(kind, link) => {
                self.show_kind(kind, cx);
                // Never of what stood there before, where this one can't be opened.
                self.leave_detail(cx);
                self.follow_link(&link, cx);
                if self.opened_detail().is_some() {
                    self.ask_about_shown(cx);
                }
            }
            To::Deploys(goes) => self.arrive_at(goes, None, cx),
            To::WhyDeploys(goes, besides) => self.arrive_at(goes, Some(besides), cx),
            To::New(name) => self.begin_named(name, cx),
        }
    }

    /// `asks_why`: an agent is asked, with this beside.
    fn arrive_at(&mut self, goes: Goes, asks_why: Option<Vec<Part>>, cx: &mut Cx<Self>) {
        self.show_section(Section::GitOps, cx);
        self.leave_detail(cx);
        match goes {
            Goes::Object(key) => {
                if let Some(place) = self.place_of_gitops(&Of::Object(key)) {
                    self.open_place(place, From::Link, cx);
                }
                if let Some(besides) = asks_why.filter(|_| self.opened_detail().is_some()) {
                    self.ask_with(besides, cx);
                }
            }
            Goes::App(key) => {
                let Some(gitops) = self.gitops().cloned() else { return };
                gitops.update(cx, |it, cx| {
                    it.open_app(key, cx);
                    if asks_why.is_some() {
                        it.ask_app(cx);
                    }
                });
            }
        }
    }

    /// Where it points, or would open: what a checkout that isn't bound is told.
    pub fn points_at(&self, cx: &App) -> Option<Point> {
        let clusters = self.clusters.read(cx);
        let (last, pinned) = (clusters.remembered.context(), &clusters.options().pinned);
        let context = clusters.contexts.first(self.wanted.as_deref(), last, pinned)?;
        let current = clusters.contexts.current();
        let is_picked = self.wanted.is_some() || last == Some(context.name.as_str());
        let from = match current {
            Some(current) if current.name == context.name => Points::Current,
            None if !is_picked => Points::First,
            _ => Points::Page,
        };
        Some(Point {
            context: context.name.clone(),
            namespace: context.opens_in().map(ToOwned::to_owned),
            is_production: context.is_as_production(),
            from,
        })
    }

    /// The namespaces of `context`, where the page has listed all of them.
    pub fn known_namespaces(&self, context: &str) -> Option<Vec<String>> {
        self.looks.as_ref().filter(|it| it.context.name == context)?;
        let (names, is_whole, _) = self.names();
        is_whole.then_some(names)
    }
}
