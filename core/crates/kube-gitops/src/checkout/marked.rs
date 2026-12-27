//! Which of Argo CD's apps deploy a checkout where only marks tell of them: Argo CD runs in
//! another cluster, or its Applications can't be read. No mark says where an app is from, so
//! it is told by what the checkout and the app have in common, the surest first:
//!
//! 1. The workloads that somebody bound to the checkout carry its mark: it *owns* them.
//! 2. The checkout's manifests name its objects: they *describe* it. A copy of the
//!    repository does so too, so that isn't to say that it is deployed from here.
//! 3. A manifest without a namespace names one of its objects in the bound namespace, its
//!    name is the checkout's, or an image is called as the repository: *probably*. That is
//!    said only where nothing better was found, first of the apps in the bound namespace, and
//!    not at all of more than a few: a name says little where ten apps have it.
//!
//! Where nothing is found, that isn't to say that nothing deploys it. It is said what was
//! compared and what couldn't be.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::{Checkout, Why};
use crate::app::{App, AppKey, MemberKey};
use crate::apps::Apps;
use crate::health::{Health, Kind};
use crate::image;
use crate::manifests::{Manifests, Named};
use crate::reading::listed;

/// Of more than so many that only perhaps are the checkout's none is shown.
const MOST: usize = 3;
/// How many namespaces are named where others are counted.
const NAMED: usize = 5;

/// What there is to compare.
#[derive(Clone, Copy, Debug)]
pub struct Compared<'a> {
    pub checkout: &'a Checkout,
    /// The namespace that is bound to it.
    pub namespace: &'a str,
    pub manifests: &'a Manifests,
    /// All that were found in the cluster.
    pub apps: &'a Apps,
    /// What couldn't be read of the cluster:
    /// [`Reading::unread`](crate::reading::Reading::unread).
    pub unread: &'a [String],
}

/// An app that deploys the checkout, or may.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub app: Arc<App>,
    pub whys: Vec<Why>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// Those that own what is bound, or that the manifests describe.
    pub found: Vec<Found>,
    /// Where there are none of those: those in the bound namespace, else all.
    pub probably: Vec<Found>,
    /// Or that there are too many of them.
    pub too_many: Option<String>,
    /// More of them, in other namespaces: counted.
    pub elsewhere: Vec<Found>,
    /// What wasn't compared, a line each.
    pub besides: Vec<String>,
    /// Where nothing is found: what was compared.
    pub nothing: Option<String>,
}

/// `bound`: each app that the marks on the bound workloads name, as those make it, and which
/// they are. `compared`: `None` where nothing but them was read.
pub fn found(bound: &[(Arc<App>, Vec<MemberKey>)], compared: Option<&Compared>) -> Answer {
    let mut answer = Answer::default();
    for (app, workloads) in bound {
        if !answer.found.iter().any(|it| it.app.key == app.key) {
            let whys = vec![Why::Owns(workloads.clone())];
            answer.found.push(Found { app: app.clone(), whys });
        }
    }
    let Some(compared) = compared else { return answer };
    let Common { described, mut probably } = compared.common();
    for (key, count) in described {
        let Some(app) = compared.apps.get(key) else { continue };
        let why = Why::Describes { count, of: app.members.len() };
        match answer.found.iter_mut().find(|it| it.app.key == *key) {
            Some(known) => known.whys.push(why),
            None => answer.found.push(Found { app: app.clone(), whys: vec![why] }),
        }
    }
    let unread = compared.manifests.unread().into_iter().chain(compared.unread.iter().cloned());
    answer.besides = unread.collect();
    if !answer.found.is_empty() {
        return answer;
    }
    for app in compared.apps.iter() {
        let words = [compared.by_name(app), compared.by_image(app)].into_iter().flatten();
        let whys: Vec<_> = words.map(Why::Probably).collect();
        if !whys.is_empty() {
            probably.entry(&app.key).or_default().extend(whys);
        }
    }
    let probably = probably
        .into_iter()
        .filter_map(|(key, whys)| Some(Found { app: compared.apps.get(key)?.clone(), whys }));
    let (here, there): (Vec<_>, Vec<_>) =
        probably.partition(|it| it.app.namespaces().contains(compared.namespace));
    let said = match here.is_empty() {
        true => there,
        false => {
            answer.elsewhere = there;
            here
        }
    };
    if said.len() > MOST {
        let count = said.len();
        answer.too_many = Some(format!("{count} apps by name or image: too many to tell"));
    } else if said.is_empty() {
        let read = std::iter::once(compared.manifests.compared());
        let read: Vec<_> = read.chain(std::mem::take(&mut answer.besides)).collect();
        answer.nothing = Some(format!("No marked app matched: {}", read.join(", ")));
    } else {
        answer.probably = said;
    }
    answer
}

impl Answer {
    /// `2 more by name or image in other namespaces: acme-market, acme-water`.
    pub fn more(&self) -> Option<String> {
        let namespaces: BTreeSet<&str> =
            self.elsewhere.iter().flat_map(|it| it.app.namespaces()).collect();
        if namespaces.is_empty() {
            return None;
        }
        let what = if namespaces.len() == 1 { "another namespace" } else { "other namespaces" };
        let mut names: Vec<_> = namespaces.iter().take(NAMED).copied().collect();
        if namespaces.len() > NAMED {
            names.push("…");
        }
        let count = self.elsewhere.len();
        Some(format!("{count} more by name or image in {what}: {}", names.join(", ")))
    }
}

/// What the manifests and the apps have in common.
struct Common<'a> {
    /// How many of its objects the manifests name.
    described: BTreeMap<&'a AppKey, usize>,
    probably: BTreeMap<&'a AppKey, Vec<Why>>,
}

impl<'a> Compared<'a> {
    fn common(&self) -> Common<'a> {
        let mut common = Common { described: BTreeMap::new(), probably: BTreeMap::new() };
        let mut by_identity: BTreeMap<Named, &'a App> = BTreeMap::new();
        for app in self.apps.iter() {
            // Those that only a label puts there may be anybody's.
            for member in app.members.iter().filter(|member| member.is_tracked()) {
                by_identity.insert(member.key.named(), app);
            }
        }
        for object in self.manifests.objects() {
            if object.namespace.is_some() {
                if let Some(app) = by_identity.get(object) {
                    *common.described.entry(&app.key).or_default() += 1;
                }
                continue;
            }
            let here = Named { namespace: Some(self.namespace.into()), ..object.clone() };
            if let Some(app) = by_identity.get(&here) {
                let why = format!(
                    "a manifest names {object} without a namespace; this app's is in {}, the \
                     bound one",
                    self.namespace
                );
                common.probably.entry(&app.key).or_default().push(Why::Probably(why));
            }
        }
        common
    }

    /// Whether the app is called as the repository, as a folder of what is to be deployed,
    /// or as something in a manifest.
    fn by_name(&self, app: &App) -> Option<String> {
        let whole = app.key.app.name.to_lowercase();
        let short = short(&whole, &app.namespaces());
        if short.len() < 2 {
            return None;
        }
        let names = if short == whole { vec![short] } else { vec![short, &*whole] };
        let is_repository = |name: &&str| {
            let mut paths = self.checkout.remotes.iter().map(|remote| remote.repository.path());
            paths.any(|path| last(path).eq_ignore_ascii_case(name))
        };
        let namespaces = app.namespaces();
        let is_in_manifest = |name: &&str| {
            self.manifests.objects().any(|object| {
                let namespace = object.namespace.as_deref().unwrap_or(self.namespace);
                object.name == **name && namespaces.contains(namespace)
            })
        };
        let what = if names.iter().any(is_repository) {
            "the repository's"
        } else if names.iter().any(|name| self.manifests.has_folder(name)) {
            "a folder's under apps/, deploy/, k8s/, charts/ or manifests/"
        } else if names.iter().any(is_in_manifest) {
            "in a manifest here"
        } else {
            return None;
        };
        Some(match short == whole {
            true => format!("its name is {what}"),
            false => format!("its name, read as {short}, is {what}"),
        })
    }

    /// Whether one of its images is called as the repository is.
    fn by_image(&self, app: &App) -> Option<String> {
        let is_its = |image: &&str| {
            let (name, _) = image::parts(image);
            let mut paths = self.checkout.remotes.iter().map(|remote| remote.repository.path());
            paths.any(|path| last(path).eq_ignore_ascii_case(last(name)))
        };
        let image = app.images().into_iter().find(is_its)?;
        Some(format!("its image {} is named as this repository", image::short(image)))
    }
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// An app's name as its checkout would call it: `prod-payments-checkout-api-service`, in
/// payments, is `checkout-api`. `<env>-<namespace>-` goes from its beginning where there is
/// something before the namespace, and `-service` from its end.
fn short<'a>(name: &'a str, namespaces: &BTreeSet<&str>) -> &'a str {
    let mut namespaces: Vec<_> = namespaces.iter().filter(|name| !name.is_empty()).collect();
    // One may be the beginning of another.
    namespaces.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let after = namespaces.iter().find_map(|namespace| {
        let inside = format!("-{namespace}-");
        // No name begins with a dash, so there is something before it.
        let at = name.find(&inside)?;
        Some(&name[at + inside.len()..]).filter(|rest| !rest.is_empty())
    });
    let name = after.unwrap_or(name);
    name.strip_suffix("-service").filter(|rest| !rest.is_empty()).unwrap_or(name)
}

/// What an app's health is of, for it is that of what was read and no more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    /// Of so many that are bound, with so many Argo Rollouts of the app beside them.
    /// `elsewhere`: how many more it has in each namespace; `None` where nobody looked.
    /// `is_whole`: whether all of the cluster was looked at.
    Bound {
        count: usize,
        rollouts: usize,
        elsewhere: Option<BTreeMap<String, usize>>,
        is_whole: bool,
    },
    /// Of its workloads in the whole cluster, by their rows.
    Rows(usize),
}

impl std::fmt::Display for Of {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (count, rollouts, elsewhere, is_whole) = match self {
            Self::Rows(1) => return f.write_str("health of its 1 workload, from its row"),
            Self::Rows(count) => {
                return write!(f, "health of its {count} workloads, from their rows");
            }
            Self::Bound { count, rollouts, elsewhere, is_whole } => {
                (count, rollouts, elsewhere, is_whole)
            }
        };
        write!(
            f,
            "health of the {count} {} bound here",
            if *count == 1 { "object" } else { "objects" }
        )?;
        match rollouts {
            0 => {}
            1 => f.write_str(" with its app's Argo Rollout")?,
            count => write!(f, " with its app's {count} Argo Rollouts")?,
        }
        let Some(elsewhere) = elsewhere else {
            return f.write_str("; other namespaces not read");
        };
        if !elsewhere.is_empty() {
            let mut more = " more";
            let places = elsewhere.iter().map(|(namespace, count)| {
                format!("{count}{} in {namespace}", std::mem::take(&mut more))
            });
            write!(f, "; {} not counted", listed(places, "and"))?;
        }
        if *is_whole { Ok(()) } else { f.write_str("; other namespaces not all read") }
    }
}

/// `app` where its Argo Rollouts couldn't be read: `why`. One that a Rollout runs has its
/// Deployment at nothing, so of a Deployment at nothing nobody can say how it is.
pub fn without_rollouts(app: &Arc<App>, why: &str) -> Arc<App> {
    let is_in_doubt = |key: &MemberKey| key.kind == Kind::Deployment;
    if app.members.iter().any(|member| member.key.kind == Kind::Rollout) {
        return app.clone();
    }
    let mut app = App::clone(app);
    for member in app.members.iter_mut().filter(|member| is_in_doubt(&member.key)) {
        if let Some(finding) = member.finding.as_mut().filter(|it| it.is_scaled_to_zero) {
            finding.health = Some(Health::Unknown);
            finding.why = format!("scaled to 0; an Argo Rollout may run it ({why})");
        }
    }
    app.put_right();
    Arc::new(app)
}
