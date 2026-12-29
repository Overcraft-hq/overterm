//! What a cluster serves: every kind, its names, and what may be done with it.
//!
//! A server says it in one of two ways. Aggregated, `/api` and `/apis` say all
//! of it in two answers (from Kubernetes 1.27 on, unless switched off). Before
//! that they name the groups and their versions, and each version has a list of
//! its own. [`Walk`](crate::walk::Walk) asks, and takes either.
//!
//! A kind is kept once, in the version its server prefers; one that the
//! preferred version of its group doesn't have, in the first that does, as
//! `kubectl` does: `tcproutes` are in an alpha version only, beside a group
//! that prefers its stable one.
//!
//! A group may have a server of its own, which may be down. What it serves is
//! then missing, and said to be: [`Discovery::stands`] tells a kind that is gone
//! from one that nobody can tell of.

use std::collections::HashSet;
use std::fmt;

use serde::de::{DeserializeSeed, MapAccess, SeqAccess};
use serde_json::value::RawValue;

use crate::json::{self, Given, Key, Take};
use crate::kind::Kind;
use crate::table::Malformed;

/// What a server serves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Discovery {
    kinds: Vec<Served>,
    failed: Vec<Failed>,
}

/// One kind, as its server says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub kind: Kind,
    /// `Pod`, as a manifest has it.
    pub name: String,
    /// `pod`.
    pub singular: String,
    /// `po`.
    pub short: Vec<String>,
    /// `all`: what `kubectl get all` gets.
    pub categories: Vec<String>,
    pub verbs: Verbs,
    /// `log`, `scale`, `status`…, and what may be done with each.
    pub subresources: Vec<(String, Verbs)>,
}

/// One version of a group whose server didn't answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub group: String,
    pub version: String,
    pub why: String,
}

/// What may be done with objects of a kind, as far as the server has it at all:
/// whether this person may is another question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Get,
    List,
    Watch,
    Create,
    Update,
    Patch,
    Delete,
    DeleteCollection,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Verbs(u8);

impl Verbs {
    pub fn has(self, verb: Verb) -> bool {
        self.0 & (1 << verb as u8) != 0
    }

    fn add(&mut self, word: &str) {
        let verb = match word {
            "get" => Verb::Get,
            "list" => Verb::List,
            "watch" => Verb::Watch,
            "create" => Verb::Create,
            "update" => Verb::Update,
            "patch" => Verb::Patch,
            "delete" => Verb::Delete,
            "deletecollection" => Verb::DeleteCollection,
            _ => return,
        };
        self.0 |= 1 << verb as u8;
    }
}

impl Served {
    /// Whether its list can be kept as the server has it.
    pub fn is_followed(&self) -> bool {
        self.verbs.has(Verb::List) && self.verbs.has(Verb::Watch)
    }

    /// What may be done with its subresource `name`: nothing where it has none.
    pub fn subresource(&self, name: &str) -> Verbs {
        self.subresources.iter().find(|(has, _)| has == name).map_or(Verbs::default(), |of| of.1)
    }
}

/// One way a kind may be named.
type Way = fn(&Served, &str) -> bool;

/// In the order they count in.
const WAYS: [Way; 4] = [
    |served, name| served.kind.resource == name,
    |served, name| served.singular == name,
    |served, name| served.short.iter().any(|short| short == name),
    |served, name| served.name.eq_ignore_ascii_case(name),
];

/// How a kind stands that was served before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands<'a> {
    /// It is served, as this. In another version than before, or no longer in
    /// namespaces, its list is another one.
    Served(&'a Served),
    /// Its group didn't say all it serves.
    Unknown,
    Gone,
}

impl Discovery {
    /// The core group first, then as the server lists them.
    pub fn kinds(&self) -> &[Served] {
        &self.kinds
    }

    /// What didn't answer.
    pub fn failed(&self) -> &[Failed] {
        &self.failed
    }

    pub fn stands(&self, kind: &Kind) -> Stands<'_> {
        let is_it = |served: &&Served| {
            (&served.kind.group, &served.kind.resource) == (&kind.group, &kind.resource)
        };
        match self.kinds.iter().find(is_it) {
            Some(served) => Stands::Served(served),
            None if self.failed.iter().any(|failed| failed.group == kind.group) => Stands::Unknown,
            None => Stands::Gone,
        }
    }

    /// A kind by any name `kubectl` knows it by: `pods`, `po`, `pod`, `Pod`, and
    /// with its group, `deploy.apps`, or its version too, `deployments.v1.apps`.
    /// Where two have the name the core group has it, then the first listed.
    pub fn find(&self, name: &str) -> Option<&Served> {
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return None;
        }
        let of = |name: &str, is_there: &dyn Fn(&Kind) -> bool| {
            WAYS.iter().find_map(|is| {
                self.kinds.iter().find(|served| is_there(&served.kind) && is(served, name))
            })
        };
        let Some((name, rest)) = name.split_once('.') else { return of(&name, &|_| true) };
        of(name, &|kind| kind.group == rest).or_else(|| {
            let (version, group) = rest.split_once('.')?;
            of(name, &|kind| kind.version == version && kind.group == group)
        })
    }

    /// Everything of a category: what `kubectl get all` gets is less than all.
    pub fn category(&self, name: &str) -> impl Iterator<Item = &Served> {
        self.kinds.iter().filter(move |served| served.categories.iter().any(|has| has == name))
    }
}

/// `/version`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// 34 of Kubernetes 1.34; some clouds write `34+`.
    pub minor: Option<u32>,
    /// `v1.34.2-eks-…`, as it says itself.
    pub full: String,
}

impl Version {
    pub fn read(answer: &[u8]) -> Result<Self, Malformed> {
        let (mut minor, mut full) = (None, None);
        fields(whole(answer)?, |key, value| match key {
            "minor" => minor = json::text(value),
            "gitVersion" => full = name(value),
            _ => {}
        });
        let full = full.ok_or_else(|| Malformed("no version".into()))?;
        let digits =
            |text: &str| text[..text.bytes().take_while(u8::is_ascii_digit).count()].parse().ok();
        Ok(Self { minor: minor.and_then(|minor| digits(&minor)), full })
    }
}

/// A name in Kubernetes is shorter. One that is not is left out and not cut:
/// what is left of it would be another's.
const LONGEST_NAME: usize = 253;
/// Of short names, categories and subresources, to a kind.
const MOST_NAMES: usize = 50;
/// A cluster with 1,000 kinds of its own is a very great one.
const MOST_KINDS: usize = 20_000;
pub(crate) const MOST_VERSIONS: usize = 2_000;

/// What an answer is of: which of the two ways, and which part of it.
#[derive(Debug)]
pub(crate) enum Answer {
    /// Everything of its groups.
    Aggregated(Kinds),
    /// `/api`, the other way: its versions.
    Core(Vec<String>),
    /// `/apis`, the other way: each group's versions, the preferred one first.
    Groups(Vec<(String, Vec<String>)>),
}

/// Kinds as they come together.
#[derive(Debug, Default)]
pub(crate) struct Kinds {
    kinds: Vec<Served>,
    /// Those there are, by group and resource.
    have: HashSet<(String, String)>,
    failed: Vec<Failed>,
}

impl Kinds {
    /// Unless an earlier version had it.
    fn add(&mut self, served: Served) {
        let of = (served.kind.group.clone(), served.kind.resource.clone());
        if self.kinds.len() < MOST_KINDS && self.have.insert(of) {
            self.kinds.push(served);
        }
    }

    pub(crate) fn fail(&mut self, group: &str, version: &str, why: String) {
        if self.failed.len() < MOST_VERSIONS {
            self.failed.push(Failed { group: group.into(), version: version.into(), why });
        }
    }

    pub(crate) fn append(&mut self, other: Self) {
        other.kinds.into_iter().for_each(|served| self.add(served));
        self.failed.extend(other.failed);
    }

    pub(crate) fn done(self) -> Discovery {
        Discovery { kinds: self.kinds, failed: self.failed }
    }
}

impl Answer {
    pub(crate) fn read(answer: &[u8]) -> Result<Self, Malformed> {
        let (mut kind, mut items, mut groups, mut versions) = (None, None, None, None);
        fields(whole(answer)?, |key, value| match key {
            "kind" => kind = json::text(value),
            "items" => items = Some(value),
            "groups" => groups = Some(value),
            "versions" => versions = Some(value),
            _ => {}
        });
        Ok(match kind.as_deref() {
            Some("APIGroupDiscoveryList") => Self::Aggregated(aggregated(items)),
            Some("APIVersions") => Self::Core(names(versions)),
            Some("APIGroupList") => {
                let mut all = Vec::new();
                each(groups, MOST_VERSIONS, |group| all.extend(versions_of(group)));
                Self::Groups(all)
            }
            _ => return Err(Malformed("no answer of what is served".into())),
        })
    }
}

/// The items of an aggregated answer.
fn aggregated(items: Option<&RawValue>) -> Kinds {
    let mut all = Kinds::default();
    each(items, MOST_VERSIONS, |item| {
        let (mut group, mut versions) = (String::new(), None);
        fields(item, |key, value| match key {
            "metadata" => fields(value, |key, value| {
                if key == "name" {
                    group = name(value).unwrap_or_default();
                }
            }),
            "versions" => versions = Some(value),
            _ => {}
        });
        // The server lists them as it prefers them.
        each(versions, MOST_NAMES, |item| {
            let (mut version, mut is_stale, mut resources) = (None, false, None);
            fields(item, |key, value| match key {
                "version" => version = name(value),
                "freshness" => is_stale = json::text(value).as_deref() == Some("Stale"),
                "resources" => resources = Some(value),
                _ => {}
            });
            let Some(version) = version else { return };
            if is_stale {
                // What it said when it last answered, if that is there at all.
                return all.fail(&group, &version, "Its server isn't answering.".into());
            }
            each(resources, MOST_KINDS, |item| {
                if let Some(served) = resource(&group, &version, item) {
                    all.add(served);
                }
            });
        });
    });
    all
}

/// One resource of an aggregated answer.
fn resource(group: &str, version: &str, item: &RawValue) -> Option<Served> {
    let mut served = Unnamed::default();
    fields(item, |key, value| match key {
        "resource" => served.resource = name(value),
        "responseKind" => fields(value, |key, value| {
            if key == "kind" {
                served.name = name(value);
            }
        }),
        "singularResource" => served.singular = name(value),
        "scope" => served.namespaced = json::text(value).as_deref() == Some("Namespaced"),
        "subresources" => each(Some(value), MOST_NAMES, |item| {
            let (mut has, mut verbs) = (None, Verbs::default());
            fields(item, |key, value| match key {
                "subresource" => has = name(value),
                "verbs" => verbs = verbs_of(value),
                _ => {}
            });
            served.subresources.extend(has.map(|has| (has, verbs)));
        }),
        _ => served.take(key, value),
    });
    served.named(group, version)
}

/// What one version of a group serves, as `/apis/apps/v1` says it: in that version, and be
/// another the preferred one.
pub fn in_version(answer: &[u8]) -> Result<Vec<Served>, Malformed> {
    resources(answer).map(|it| it.kinds)
}

/// The list of one group's version, the other way: its subresources are
/// resources too, `pods/log`. It says itself what it is of.
pub(crate) fn resources(answer: &[u8]) -> Result<Kinds, Malformed> {
    let (mut kind, mut of, mut items) = (None, None, None);
    fields(whole(answer)?, |key, value| match key {
        "kind" => kind = json::text(value),
        "groupVersion" => of = json::text(value),
        "resources" => items = Some(value),
        _ => {}
    });
    let of = of.filter(|_| kind.as_deref() == Some("APIResourceList"));
    let of = of.ok_or_else(|| Malformed("no list of resources".into()))?;
    let (group, version) = of.split_once('/').unwrap_or(("", &of));
    let mut all: Vec<Unnamed> = Vec::new();
    let mut parts = Vec::new();
    each(items, MOST_KINDS, |item| {
        let mut served = Unnamed::default();
        fields(item, |key, value| match key {
            "name" => served.resource = name(value),
            "kind" => served.name = name(value),
            "singularName" => served.singular = name(value),
            "namespaced" => served.namespaced = value.get() == "true",
            _ => served.take(key, value),
        });
        match served.resource.as_deref().and_then(|name| name.split_once('/')) {
            Some((of, part)) => parts.push((of.to_owned(), part.to_owned(), served.verbs)),
            None => all.push(served),
        }
    });
    parts.sort_by(|a, b| a.0.cmp(&b.0));
    let mut kinds = Kinds::default();
    for mut served in all {
        let Some(name) = &served.resource else { continue };
        let from = parts.partition_point(|part| part.0 < *name);
        let its = parts[from..].iter().take_while(|part| part.0 == *name).take(MOST_NAMES);
        served.subresources = its.map(|(_, part, verbs)| (part.clone(), *verbs)).collect();
        if let Some(served) = served.named(group, version) {
            kinds.add(served);
        }
    }
    Ok(kinds)
}

/// A group's name and its versions, the one it prefers first.
fn versions_of(group: &RawValue) -> Option<(String, Vec<String>)> {
    let (mut of, mut versions, mut preferred) = (None, Vec::new(), None);
    let version = |value| {
        let mut version = None;
        fields(value, |key, value| {
            if key == "version" {
                version = name(value);
            }
        });
        version
    };
    fields(group, |key, value| match key {
        "name" => of = name(value),
        "versions" => each(Some(value), MOST_NAMES, |value| versions.extend(version(value))),
        "preferredVersion" => preferred = version(value),
        _ => {}
    });
    if let Some(preferred) = preferred {
        versions.retain(|version| *version != preferred);
        versions.insert(0, preferred);
    }
    of.map(|of| (of, versions))
}

/// A kind whose name may still come.
#[derive(Default)]
struct Unnamed {
    resource: Option<String>,
    name: Option<String>,
    singular: Option<String>,
    namespaced: bool,
    short: Vec<String>,
    categories: Vec<String>,
    verbs: Verbs,
    subresources: Vec<(String, Verbs)>,
}

impl Unnamed {
    /// What both ways call the same.
    fn take(&mut self, key: &str, value: &RawValue) {
        match key {
            "verbs" => self.verbs = verbs_of(value),
            "shortNames" => self.short = names(Some(value)),
            "categories" => self.categories = names(Some(value)),
            _ => {}
        }
    }

    fn named(self, group: &str, version: &str) -> Option<Served> {
        let name = self.name.unwrap_or_default();
        Some(Served {
            kind: Kind::new(group, version, &self.resource?, self.namespaced),
            singular: self.singular.unwrap_or_else(|| name.to_ascii_lowercase()),
            name,
            short: self.short,
            categories: self.categories,
            verbs: self.verbs,
            subresources: self.subresources,
        })
    }
}

fn verbs_of(value: &RawValue) -> Verbs {
    let mut verbs = Verbs::default();
    each(Some(value), MOST_NAMES, |word| verbs.add(&json::text(word).unwrap_or_default()));
    verbs
}

fn names(value: Option<&RawValue>) -> Vec<String> {
    let mut names = Vec::new();
    each(value, MOST_NAMES, |value| names.extend(name(value)));
    names
}

/// A text that can be a name; none for one that can't.
fn name(value: &RawValue) -> Option<String> {
    let name = json::text(value)?;
    (1..=LONGEST_NAME).contains(&name.len()).then(|| name.into_owned())
}

/// All of an answer, if it is JSON. Its parts are looked through as often as
/// they are deep, some five times: that is slow for JSON, and 14 ms for a
/// thousand kinds, which is seldom read.
fn whole(answer: &[u8]) -> Result<&RawValue, Malformed> {
    serde_json::from_slice(answer).map_err(|error| Malformed(format!("column {}", error.column())))
}

/// Each field of an object; none of anything else.
fn fields<'de>(value: &'de RawValue, each: impl FnMut(&str, &'de RawValue)) {
    struct Fields<F>(F);
    impl<'de, F: FnMut(&str, &'de RawValue)> Take<'de> for Fields<F> {
        fn object<A: MapAccess<'de>>(mut self, mut object: A) -> Result<(), A::Error> {
            while let Some(Key(key)) = object.next_key()? {
                (self.0)(&key, json::raw(&mut object)?);
            }
            Ok(())
        }
    }
    // It was read as a whole: what is wrong yet is an odd escape in a key, and
    // what came before it stays.
    let _ = Given(Fields(each)).deserialize(&mut serde_json::Deserializer::from_str(value.get()));
}

/// Each item of a list, `most` of them; none of anything else.
fn each<'de>(value: Option<&'de RawValue>, most: usize, each: impl FnMut(&'de RawValue)) {
    struct Items<F>(usize, F);
    impl<'de, F: FnMut(&'de RawValue)> Take<'de> for Items<F> {
        fn list<A: SeqAccess<'de>>(mut self, mut list: A) -> Result<(), A::Error> {
            while let Some(item) = list.next_element::<&RawValue>()? {
                if self.0 > 0 {
                    self.0 -= 1;
                    (self.1)(item);
                }
            }
            Ok(())
        }
    }
    let Some(value) = value else { return };
    let _ =
        Given(Items(most, each)).deserialize(&mut serde_json::Deserializer::from_str(value.get()));
}

/// `apps/v1`, and `v1` of the core group.
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.group.is_empty() {
            f.write_str(&self.version)
        } else {
            write!(f, "{}/{}", self.group, self.version)
        }
    }
}
