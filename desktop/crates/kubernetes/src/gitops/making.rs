//! What the section says, made of what was read: off the main thread, for a large cluster
//! has a thousand Applications and as many marked objects again.
//!
//! The lists are locked while they are looked at, and each is locked before what it is
//! told to: the runner of either locks only its own.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use overterm_kube::{Kept, Marked};
use overterm_kube_gitops::above::{Above, When};
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::beside::{Applications, Marks};
use overterm_kube_gitops::controllers;
use overterm_kube_gitops::health::Kind;
use overterm_kube_gitops::hover;
use overterm_kube_gitops::lists::{Looked, Pace};
use overterm_kube_gitops::object::{Object, Role, Tool};
use overterm_kube_gitops::objects::Objects;
use overterm_kube_gitops::reading::Reading;
use overterm_kube_gitops::section::{Of, Read, Section};
use overterm_kube_gitops::summary::{judged, served};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::{Follow, News};
use overterm_kube_rows::row::Id;
use overterm_kube_rows::rows::Rows;
use overterm_kube_rows::scope::Scope;

pub type List<K> = (K, Arc<Kept<Follow>>);

/// What goes on from one time to the next.
#[derive(Clone, Default)]
pub struct Held {
    pub apps: Arc<Apps>,
    pub pace: Pace,
    /// When anything of either was read last.
    objects_at: Option<i64>,
    marks_at: Option<i64>,
}

/// Everything there is to make it of.
pub struct Making {
    pub context: String,
    pub scope: Scope,
    pub discovery: Arc<Discovery>,
    pub looked: Arc<[Looked]>,
    pub objects: Arc<Kept<Objects>>,
    pub roles: Vec<List<Role>>,
    pub controllers: Vec<List<Tool>>,
    pub marked: Arc<Kept<Marked>>,
    pub lists: Vec<List<Kind>>,
    pub held: Held,
    pub now: i64,
}

/// What is said over the rows.
#[derive(Default)]
pub struct Words {
    pub header: String,
    pub lead: Option<String>,
    pub limits: Option<String>,
    pub limits_hover: String,
    pub notes: Vec<String>,
    /// How many apps have no Application here.
    pub beside: Option<String>,
    /// Where only marks could tell of anything, and none was found.
    pub nothing: Option<String>,
    pub banner: Option<String>,
}

#[derive(Default)]
pub struct Made {
    pub section: Section,
    /// Where each row is: those that can't be placed come after the others.
    places: HashMap<Of, usize>,
    pub hovers: HashMap<Of, String>,
    pub marks: Option<Marks>,
    /// What of the workloads wasn't looked at for them.
    pub unread: Vec<String>,
    pub words: Words,
    pub is_reading: bool,
    pub held: Held,
    /// Where Argo CD's own programs are looked for.
    pub argo_cds: Option<String>,
    pub now: i64,
}

impl Made {
    pub fn row(&self, at: usize) -> Option<&overterm_kube_gitops::section::Row> {
        let Section { rows, unplaced, .. } = &self.section;
        rows.get(at).or_else(|| unplaced.get(at - rows.len()))
    }

    pub fn place(&self, of: &Of) -> Option<usize> {
        self.places.get(of).copied()
    }
}

type ReadList<'a, K> = (&'a K, &'a Follow);

/// `with` all of these lists, held together for as long as it looks at them.
fn with_all<K, R>(
    lists: &[List<K>],
    read: Vec<ReadList<K>>,
    with: &dyn Fn(&[ReadList<K>]) -> R,
) -> R {
    let Some(((of, follow), rest)) = lists.split_first() else { return with(&read) };
    follow.read(|follow| {
        let mut read = read.clone();
        read.push((of, follow));
        with_all(rest, read, with)
    })
}

impl Making {
    pub fn make(mut self) -> Made {
        self.tell();
        let applications = self.applications();
        let marks = self.mark(&applications);
        let argo_cds = applications.home();

        let (objects, refused, is_reading, notes) = self.objects.read(|it| {
            let objects: Vec<Object> = it.iter().cloned().collect();
            (objects, it.refused(), it.is_reading(), it.notes())
        });
        let reading = with_all(&self.lists, Vec::new(), &|lists| {
            Reading::of(&self.scope, &self.looked, lists.iter().copied())
        });
        let controllers: Vec<_> = self
            .controllers
            .iter()
            .flat_map(|(tool, follow)| {
                follow.read(|it| {
                    it.list().rows().map(|rows| controllers::among(rows, *tool)).unwrap_or_default()
                })
            })
            .collect();
        let judged = judged(&objects, self.now, &controllers::unwell(&controllers));
        let apps = self.held.apps.clone();
        let section = with_all(&self.roles, Vec::new(), &|lists| {
            let lists: Vec<(Role, &Rows)> = lists
                .iter()
                .filter_map(|(role, follow)| Some((**role, follow.list().rows()?)))
                .collect();
            Section::of(&Read {
                objects: &judged,
                lists: &lists,
                refused: &refused,
                apps: &apps,
                marks: &marks,
                scope: &self.scope,
                now: self.now,
            })
        });

        let mut hovers: HashMap<Of, String> = judged
            .iter()
            .map(|it| (Of::Object(it.object.key.clone()), hover::of_object(it)))
            .collect();
        let all = || section.rows.iter().chain(&section.unplaced);
        for row in all() {
            if let Some(app) = row.of.app().and_then(|key| apps.get(key)) {
                hovers.insert(row.of.clone(), hover::of_app(app, row.beside.as_ref()));
            } else if let Some(key) = row.of.object().filter(|_| !row.is_read) {
                let why = if refused.contains(key) { hover::REFUSED } else { hover::UNREAD };
                hovers.insert(row.of.clone(), why.into());
            }
        }
        let places = all().enumerate().map(|(at, row)| (row.of.clone(), at)).collect();
        let serves: Vec<Role> = served(&self.discovery).map(|it| it.0).collect();
        let summarised = match (serves.is_empty(), is_reading, self.held.objects_at) {
            (true, ..) => When::Never,
            (_, true, _) | (_, _, None) => When::Now,
            (_, _, Some(at)) => When::At(at),
        };
        let above = Above {
            context: &self.context,
            served: &serves,
            objects: summarised,
            apps: &apps,
            marks: &marks,
            reading: &reading,
            marks_read: self.held.marks_at,
            section: &section,
            now: self.now,
        };
        let mut all_notes = above.notes();
        all_notes.extend(notes);
        let mut said = BTreeSet::new();
        all_notes.retain(|it| said.insert(it.clone()));
        let words = Words {
            header: above.header(),
            lead: above.lead(),
            limits: above.limits(),
            limits_hover: above.limits_hover(),
            notes: all_notes,
            beside: above.beside(),
            nothing: above.nothing(),
            banner: controllers::banner(&controllers),
        };
        Made {
            section,
            places,
            hovers,
            marks: Some(marks),
            unread: reading.unread(),
            words,
            is_reading: is_reading || reading.is_reading(),
            held: self.held,
            argo_cds,
            now: self.now,
        }
    }

    /// Tells what came to those who ask for the objects themselves.
    fn tell(&mut self) {
        for (role, follow) in &self.roles {
            follow.read(|follow| {
                if follow.news() == News::Rows
                    && let Some(rows) = follow.list().rows()
                {
                    self.objects.with(|it, now| it.rows(*role, rows, now));
                }
            });
        }
        if self.objects.read(Objects::news) || self.held.objects_at.is_none() {
            let is_read = !self.objects.read(|it| it.is_reading());
            self.held.objects_at = is_read.then_some(self.now).or(self.held.objects_at);
        }
        for (kind, follow) in &self.lists {
            follow.read(|follow| {
                if follow.news() == News::Nothing {
                    return;
                }
                let list = follow.list();
                self.marked.with(|it, now| {
                    if let Some(rows) = list.rows() {
                        it.reads.rows(kind, rows, now);
                    }
                    if list.is_refused() || follow.stopped().is_some() {
                        it.reads.listed(kind, now);
                    }
                });
                self.held.marks_at = Some(self.now);
            });
        }
        let news = self.marked.read(|it| it.reads.news());
        if !news.changed.is_empty() || !news.gone.is_empty() {
            Arc::make_mut(&mut self.held.apps).merge(news.changed, &news.gone);
            self.held.marks_at = Some(self.now);
        }
    }

    fn applications(&self) -> Known {
        let follow = self.roles.iter().find(|it| it.0 == Role::Application);
        let Some((_, follow)) = follow else { return Known::Unlisted };
        follow.read(|follow| {
            let list = follow.list();
            // It is read where it may be, in a moment.
            let places = || self.objects.read(|it| !it.places(Role::Application).is_empty());
            if list.is_refused() {
                let goes_on = list.scope().is_all() && places();
                return if goes_on { Known::Unlisted } else { Known::Refused };
            }
            let Some(rows) = list.rows() else { return Known::Unlisted };
            let ids = rows.iter().map(|row| row.id().to_owned()).collect();
            if list.scope().is_all() && !rows.is_cut() {
                return Known::All(ids);
            }
            // Of a list that is cut nobody knows what isn't in it.
            let refused: Vec<_> = list.refused().filter_map(|it| it.0).collect();
            let names = list.scope().names().filter(|it| !refused.contains(it) && !rows.is_cut());
            Known::In(names.map(Into::into).collect(), ids)
        })
    }

    fn mark(&mut self, applications: &Known) -> Marks {
        let apps = &self.held.apps;
        let marks = applications.with(|it| Marks::of(Some(&self.discovery), it, apps));
        let are_listed = !matches!(applications, Known::Unlisted);
        self.held.pace = Pace::of(&marks, are_listed, apps.iter().count(), self.held.pace);
        let unsaid = marks.unsaid();
        self.marked.with(|it, _| it.reads.only(unsaid));
        marks
    }
}

/// What is known of the Applications there are.
enum Known {
    Unlisted,
    All(Vec<overterm_kube_rows::row::RowId>),
    In(BTreeSet<String>, Vec<overterm_kube_rows::row::RowId>),
    Refused,
}

impl Known {
    fn with<R>(&self, with: impl FnOnce(Applications) -> R) -> R {
        let ids: Vec<Id> = match self {
            Self::All(ids) | Self::In(_, ids) => ids.iter().map(|it| it.as_ref()).collect(),
            _ => Vec::new(),
        };
        with(match self {
            Self::Unlisted => Applications::Unlisted,
            Self::All(_) => Applications::All(&ids),
            Self::In(names, _) => Applications::In(names, &ids),
            Self::Refused => Applications::Refused,
        })
    }

    /// Where most of them are.
    fn home(&self) -> Option<String> {
        let (Self::All(ids) | Self::In(_, ids)) = self else { return None };
        let spaces = ids.iter().filter_map(|it| it.as_ref().namespace);
        (!ids.is_empty()).then(|| controllers::argo_cds_namespace(spaces).to_owned())
    }
}
