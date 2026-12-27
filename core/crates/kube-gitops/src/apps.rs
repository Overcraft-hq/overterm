//! Argo CD's apps, put together from the marks on their objects, where no
//! Application says what it deploys.
//!
//! An object is of the app its own mark names. A mark that was copied to it makes
//! it nobody's, and one that isn't readable is counted and never guessed at. The
//! label a chart has too makes apps only where nothing carries Argo CD's own
//! marks, and then they are only probably its.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::app::{App, AppKey, Member, MemberKey};
use crate::marked::{Installation, Marked, Tracking};
use crate::tracking::Instance;

/// Where its marks put an object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// In this app. `is_unreadable`: by its label, beside a tracking id that is
    /// none.
    App {
        app: AppKey,
        is_unreadable: bool,
    },
    /// In this app, if Argo CD tracks by the label that charts have too.
    Probably(AppKey),
    /// Its mark names another object, of this app where that can be told.
    Copy(Option<AppKey>),
    /// Its mark is none that Argo CD writes, or doesn't say whose it is.
    Unreadable,
    /// Its label is Helm's own.
    Helms,
    Nowhere,
}

impl Place {
    pub fn of(marks: &Marked) -> Self {
        let installation = match &marks.installation {
            Installation::Unsaid => Some(None),
            Installation::Named(id) => Some(Some(id)),
            Installation::Unreadable => None,
        };
        let of = |app: &Instance| {
            let installation = installation?.cloned();
            Some(AppKey { installation, app: app.clone() })
        };
        let is_unreadable = marks.tracking == Tracking::Unreadable;
        let app = match (&marks.tracking, &marks.argo_instance) {
            (Tracking::Copied(id), _) => return Self::Copy(of(&id.app)),
            (Tracking::Own(id), _) => &id.app,
            (_, Some(app)) => app,
            (Tracking::Unreadable, None) => return Self::Unreadable,
            (Tracking::None, None) => {
                return match &marks.app_instance {
                    Some(_) if marks.is_helms => Self::Helms,
                    Some(app) => Self::Probably(AppKey { installation: None, app: app.clone() }),
                    None => Self::Nowhere,
                };
            }
        };
        of(app).map_or(Self::Unreadable, |app| Self::App { app, is_unreadable })
    }
}

/// What is in no app though something marks it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub copied: usize,
    /// Those too that are in an app by their label.
    pub unreadable: usize,
    pub helms: usize,
}

impl LeftOut {
    fn of(&mut self, place: &Place) -> Option<&mut usize> {
        match place {
            Place::Copy(_) => Some(&mut self.copied),
            Place::Unreadable | Place::App { is_unreadable: true, .. } => {
                Some(&mut self.unreadable)
            }
            Place::Helms => Some(&mut self.helms),
            _ => None,
        }
    }
}

/// All the apps, kept as objects come, change and go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apps {
    /// Where each object is that carries a mark.
    places: HashMap<MemberKey, Place>,
    marked: BTreeMap<AppKey, Arc<App>>,
    probable: BTreeMap<AppKey, Arc<App>>,
    left_out: LeftOut,
}

/// What a change does to one app.
#[derive(Default)]
struct Change {
    out: HashSet<MemberKey>,
    members: Vec<Member>,
    hooks: Vec<Member>,
    copies: Vec<Member>,
}

impl Apps {
    /// Argo CD's, and only where there is none the probable ones.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<App>> {
        let apps = if self.is_probable() { &self.probable } else { &self.marked };
        apps.values().filter(|app| app.is_there())
    }

    pub fn get(&self, key: &AppKey) -> Option<&Arc<App>> {
        let apps = if self.is_probable() { &self.probable } else { &self.marked };
        apps.get(key).filter(|app| app.is_there())
    }

    /// Whether nothing here carries Argo CD's own marks, so that these may be
    /// Helm's or an operator's too.
    pub fn is_probable(&self) -> bool {
        !self.marked.values().any(|app| app.is_there())
    }

    /// What needs a person first.
    pub fn ranked(&self) -> Vec<&Arc<App>> {
        let mut apps: Vec<_> = self.iter().collect();
        apps.sort_by_cached_key(|app| (app.health.state, app.key.to_string()));
        apps
    }

    pub fn left_out(&self) -> LeftOut {
        self.left_out
    }

    /// Where an object is, by its marks.
    pub fn place(&self, member: &MemberKey) -> &Place {
        self.places.get(member).unwrap_or(&Place::Nowhere)
    }

    /// Takes in what came or changed and lets go of what went, one that is in both
    /// having come again. It says which apps that touches, and only those are put
    /// together again.
    pub fn merge(&mut self, changed: Vec<Member>, gone: &[MemberKey]) -> BTreeSet<AppKey> {
        // The last that is said of an object holds.
        let changed: BTreeMap<_, _> =
            changed.into_iter().map(|member| (member.key.clone(), member)).collect();
        let (mut marked, mut probable) = (BTreeMap::new(), BTreeMap::new());
        for key in gone.iter().chain(changed.keys()) {
            let Some(place) = self.places.remove(key) else { continue };
            if let Some(count) = self.left_out.of(&place) {
                *count -= 1;
            }
            let change: Option<&mut Change> = match place {
                Place::App { app, .. } | Place::Copy(Some(app)) => {
                    Some(marked.entry(app).or_default())
                }
                Place::Probably(app) => Some(probable.entry(app).or_default()),
                _ => None,
            };
            if let Some(change) = change {
                change.out.insert(key.clone());
            }
        }
        for (key, member) in changed {
            let place = Place::of(&member.marks);
            if let Some(count) = self.left_out.of(&place) {
                *count += 1;
            }
            let is_hook = member.marks.hook.is_some();
            let of = |change: &mut Change| match is_hook {
                true => change.hooks.push(member.clone()),
                false => change.members.push(member.clone()),
            };
            match &place {
                Place::Nowhere => continue,
                Place::App { app, .. } => of(marked.entry(app.clone()).or_default()),
                Place::Probably(app) => of(probable.entry(app.clone()).or_default()),
                Place::Copy(Some(app)) => {
                    marked.entry(app.clone()).or_default().copies.push(member);
                }
                Place::Copy(None) | Place::Unreadable | Place::Helms => {}
            }
            self.places.insert(key, place);
        }
        let mut touched = BTreeSet::new();
        for (apps, changes) in [(&mut self.marked, marked), (&mut self.probable, probable)] {
            for (key, change) in changes {
                touched.insert(key.clone());
                change.apply(apps, key);
            }
        }
        touched
    }
}

impl Change {
    fn apply(self, apps: &mut BTreeMap<AppKey, Arc<App>>, key: AppKey) {
        let app = apps.entry(key.clone()).or_insert_with(|| Arc::new(App::new(key.clone())));
        let app = Arc::make_mut(app);
        let new = [self.members, self.hooks, self.copies];
        for (list, new) in app.lists().into_iter().zip(new) {
            list.retain(|member| !self.out.contains(&member.key));
            list.extend(new);
        }
        app.put_right();
        if !app.is_there() && app.copies.is_empty() {
            apps.remove(&key);
        }
    }
}
