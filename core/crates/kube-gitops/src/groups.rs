//! The section's rows put together: by tool, by what deploys them, by where they
//! are deployed from and to.
//!
//! A group that an object heads has that object's state among its own, whether a
//! filter hides its row or not: of ten things that wait for one source, that
//! source is what to look at.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use crate::app::App;
use crate::ladder::{Peers, State};
use crate::object::{Key, Object, Role, Tool};
use crate::repository::Repository;
use crate::section::{Of, Row, Section, chips};
use crate::source::Source;

/// What the rows are put together by, in the order in which one key goes through
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum By {
    Tool,
    Source,
    Owner,
    Destination,
    Installation,
}

impl By {
    /// Those there are to choose from: by installation only where the marks are of
    /// several.
    pub fn offered(has_installations: bool) -> &'static [Self] {
        const ALL: [By; 5] = [By::Tool, By::Source, By::Owner, By::Destination, By::Installation];
        &ALL[..if has_installations { 5 } else { 4 }]
    }

    /// The next one, where `None` is not to put them together at all.
    pub fn after(by: Option<Self>, has_installations: bool) -> Option<Self> {
        let offered = Self::offered(has_installations);
        let Some(by) = by else { return offered.first().copied() };
        let at = offered.iter().position(|one| *one == by)?;
        offered.get(at + 1).copied()
    }
}

/// Which group it is, and what is written over it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Heading {
    Tool(Tool),
    /// Argo CD's apps that only marks tell of.
    Marked,
    /// This object heads it.
    Object(Key),
    Repository(Repository),
    /// An address that is no git repository's.
    Address(String),
    /// An image, without its tag.
    Image(String),
    Namespace(String),
    Namespaces(Vec<String>),
    /// Another cluster, as the object names it.
    Elsewhere(String),
    /// What others are deployed from.
    Sources,
    /// It hasn't deployed anything yet.
    Nowhere,
    /// Which Argo CD, where its marks say it.
    Installation(Option<String>),
    /// What was read whole and has no marks to go by.
    Objects,
    /// Those that have no source, or no owner.
    Without(By),
    /// Those of which only a list's cells are known.
    Unread,
}

impl Heading {
    /// Whether it holds what no other does, and so comes last.
    pub fn is_rest(&self) -> bool {
        matches!(self, Self::Objects | Self::Without(_) | Self::Unread)
    }

    /// Where `source` is. Nothing of who signs in to it is left in an address.
    fn of_source(source: &Source) -> Option<Self> {
        let address = || (!source.url.is_empty()).then(|| Self::Address(source.url.clone()));
        source.repository().map(Self::Repository).or_else(address)
    }

    fn of_namespaces<'a>(namespaces: impl IntoIterator<Item = &'a str>) -> Self {
        let namespaces: BTreeSet<&str> = namespaces.into_iter().collect();
        let mut namespaces: Vec<String> = namespaces.into_iter().map(Into::into).collect();
        match namespaces.len() {
            0 => Self::Nowhere,
            1 => Self::Namespace(namespaces.remove(0)),
            _ => Self::Namespaces(namespaces),
        }
    }
}

impl fmt::Display for Heading {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Tool(tool) => tool.fmt(f),
            Self::Marked => f.write_str("Argo CD (from marks)"),
            Self::Object(key) => key.fmt(f),
            Self::Repository(repository) => repository.fmt(f),
            Self::Address(text) | Self::Image(text) | Self::Namespace(text) => f.write_str(text),
            Self::Namespaces(names) => {
                f.write_str(&names[..names.len().min(3)].join(", "))?;
                if names.len() > 3 { write!(f, " +{}", names.len() - 3) } else { Ok(()) }
            }
            Self::Elsewhere(server) => write!(f, "⇢ {server} — another cluster"),
            Self::Sources => f.write_str("Sources — deploy nothing themselves"),
            Self::Nowhere => f.write_str("Nothing applied yet"),
            Self::Installation(Some(id)) => write!(f, "Installation {id}"),
            Self::Installation(None) => f.write_str("No installation id"),
            Self::Objects => f.write_str("Argo CD's and Flux's own objects"),
            Self::Without(by) => match by {
                By::Source => f.write_str("No source"),
                _ => f.write_str("No owner"),
            },
            Self::Unread => f.write_str("Not summarised"),
        }
    }
}

/// Where a row belongs, as far as it says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Belongs {
    /// The repository it is deployed from, with its host.
    pub(crate) repository: Option<Heading>,
    source: Option<Heading>,
    owner: Option<Key>,
    destination: Option<Heading>,
}

impl Belongs {
    pub(crate) fn of_object(object: &Object, peers: &Peers) -> Self {
        Self {
            repository: repository(object, peers),
            source: source(object, peers),
            owner: owner(object, peers),
            destination: Some(destination(object)),
        }
    }

    /// Of an app that only marks tell of: its image stands for its source, which
    /// is in its Application.
    pub(crate) fn of_app(app: &App) -> Self {
        Self {
            source: app.images().first().map(|image| Heading::Image(without_tag(image).into())),
            destination: Some(Heading::of_namespaces(app.namespaces())),
            ..Self::default()
        }
    }

    /// Of an object that wasn't read. One that others are deployed from is its own
    /// source, and deploys nothing: that much its kind says.
    pub(crate) fn of_cells(key: &Key, address: &str) -> Self {
        let source = Source { url: address.into(), ..Source::default() };
        let is_source = key.role.is_source();
        Self {
            repository: Heading::of_source(&source),
            source: is_source.then(|| Heading::Object(key.clone())),
            owner: None,
            destination: is_source.then_some(Heading::Sources),
        }
    }
}

/// `registry.acme.example:5000/acme/web:4.12.0` without its tag and digest.
fn without_tag(image: &str) -> &str {
    let name = image.split_once('@').map_or(image, |(name, _)| name);
    // What comes after a colon and has a slash is a port and a path.
    match name.rsplit_once(':') {
        Some((before, tag)) if !tag.contains('/') => before,
        _ => name,
    }
}

/// The first of an Application's sources that is more than values for the others.
fn first_source(object: &Object) -> Option<&Source> {
    let mut sources = object.sources.iter();
    sources.find(|source| source.values_for.is_none()).or_else(|| object.sources.first())
}

/// What a Flux object is deployed from, as it names it.
fn from(object: &Object) -> Option<&Key> {
    let flux = object.flux()?;
    flux.chart.as_ref().or(flux.source.as_ref())
}

fn repository(object: &Object, peers: &Peers) -> Option<Heading> {
    match object.key.role {
        Role::Application => Heading::of_source(first_source(object)?),
        Role::ApplicationSet => None,
        role => {
            let own = |object: &Object| Heading::of_source(object.sources.first()?);
            if role.is_source()
                && let Some(own) = own(object)
            {
                return Some(own);
            }
            // A chart's own source has the address.
            let peer = peers.get(from(object)?)?;
            own(peer).or_else(|| own(peers.get(from(peer)?)?))
        }
    }
}

fn source(object: &Object, peers: &Peers) -> Option<Heading> {
    let key = match object.key.role {
        Role::Application => return repository(object, peers),
        Role::ApplicationSet => return None,
        Role::HelmChart => from(object).unwrap_or(&object.key),
        role if role.is_source() => &object.key,
        _ => {
            let source = from(object)?;
            // A chart stands for the repository it is from, as its own row does.
            peers.get(source).and_then(from).unwrap_or(source)
        }
    };
    Some(Heading::Object(key.clone()))
}

/// What deploys it: its ApplicationSet, or the first of those who deploy each
/// other, or what it waits for before all else.
fn owner(object: &Object, peers: &Peers) -> Option<Key> {
    if let Some(set) = &object.made_by {
        return Some(set.clone());
    }
    if let Some(first) = first(object, peers, |object| parent(object, peers)) {
        // Which may be one of an ApplicationSet's.
        let set = peers.get(&first).and_then(|object| object.made_by.clone());
        return Some(set.unwrap_or(first));
    }
    first(object, peers, |object| object.flux()?.depends_on.first().cloned())
}

/// The last that is reached from `object` by `before`. A circle ends where it
/// would begin again.
fn first(object: &Object, peers: &Peers, before: impl Fn(&Object) -> Option<Key>) -> Option<Key> {
    let mut seen = vec![object.key.clone()];
    let mut current = object;
    for _ in 0..LINKS {
        let Some(key) = before(current).filter(|key| !seen.contains(key)) else { break };
        let next = peers.get(&key);
        seen.push(key);
        let Some(next) = next else { break };
        current = next;
    }
    seen.drain(1..).next_back()
}

/// How far a chain of owners is followed.
const LINKS: usize = 5;

/// What its marks say deploys it. One that wasn't read is only taken from a mark
/// that is sure.
fn parent(object: &Object, peers: &Peers) -> Option<Key> {
    let owner = object.parent.as_ref()?;
    let of = |namespace: Option<&str>| Key::new(owner.role, namespace, &owner.name);
    let own = object.key.namespace.as_deref();
    let argo_cds = (owner.role == Role::Application).then_some("argocd");
    let places = [owner.namespace.as_deref(), own, argo_cds].into_iter().flatten();
    let mut keys = places.map(|namespace| of(Some(namespace)));
    let read = keys.find(|key| peers.get(key).is_some());
    read.or_else(|| owner.is_certain().then(|| of(owner.namespace.as_deref().or(own))))
}

fn destination(object: &Object) -> Heading {
    if object.key.role.is_source() {
        return Heading::Sources;
    }
    if let Some(server) = object.elsewhere() {
        return Heading::Elsewhere(server.into());
    }
    let to = object.destination.as_ref().and_then(|to| to.namespace.clone());
    let managed = object.managed.iter().flat_map(|managed| &managed.namespaces);
    to.map(Heading::Namespace)
        .unwrap_or_else(|| Heading::of_namespaces(managed.map(|namespace| &**namespace)))
}

/// Rows that belong together.
#[derive(Clone, Debug)]
pub struct Group<'a> {
    pub heading: Heading,
    /// The row of the object that heads it, shown or not.
    pub head: Option<&'a Row>,
    /// In the order in which they were shown, the head before all.
    pub rows: Vec<&'a Row>,
}

impl Group<'_> {
    /// The worst state of any of them.
    pub fn worst(&self) -> State {
        let states = self.rows.iter().copied().chain(self.head).map(|row| row.state);
        states.min().unwrap_or(State::Unknown)
    }
}

/// `5 objects · 2 failing · 1 blocked`, the one that heads it aside.
impl fmt::Display for Group<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let head = self.head.map(|row| &row.of);
        let others = || self.rows.iter().copied().filter(|row| Some(&row.of) != head);
        let count = others().count();
        write!(f, "{count} object{}", if count == 1 { "" } else { "s" })?;
        for chip in chips(others()).iter().filter(|chip| chip.state.is_problem()) {
            write!(f, " · {chip}")?;
        }
        Ok(())
    }
}

/// `rows`, which are some of `section`'s, put together. What heads a group is looked
/// for among all of them.
pub fn grouped<'a>(rows: &[&'a Row], by: By, section: &'a Section) -> Vec<Group<'a>> {
    let mut heads: HashMap<&Key, &Row> = HashMap::new();
    let mut owners: HashSet<&Key> = HashSet::new();
    if matches!(by, By::Source | By::Owner) {
        let all = || section.rows.iter().chain(&section.unplaced);
        heads.extend(all().filter_map(|row| Some((row.of.object()?, row))));
        owners.extend(all().filter_map(|row| row.belongs.owner.as_ref()));
    }
    let mut places: HashMap<Heading, usize> = HashMap::new();
    let mut groups: Vec<Group> = Vec::new();
    for &row in rows {
        let heading = heading(row, by, &owners);
        let at = *places.entry(heading).or_insert_with_key(|heading| {
            let head = match heading {
                Heading::Object(key) => heads.get(key).copied(),
                _ => None,
            };
            groups.push(Group { heading: heading.clone(), head, rows: Vec::new() });
            groups.len() - 1
        });
        let group = &mut groups[at];
        match group.head {
            Some(head) if head.of == row.of => group.rows.insert(0, row),
            _ => group.rows.push(row),
        }
    }
    groups.sort_by_cached_key(|group| {
        let first = match (&group.heading, by) {
            (Heading::Tool(Tool::ArgoCd), _) => 0,
            (Heading::Marked, _) => 1,
            (Heading::Tool(Tool::Flux), _) => 2,
            // The Argo CD that has the most here.
            (_, By::Installation) => usize::MAX - group.rows.len(),
            _ => group.worst() as usize,
        };
        (group.heading.is_rest(), first, natural(&group.heading.to_string()))
    });
    groups
}

fn heading(row: &Row, by: By, owners: &HashSet<&Key>) -> Heading {
    let belongs = &row.belongs;
    let own = || row.of.object().filter(|key| owners.contains(key)).cloned();
    let heading = match (by, &row.of) {
        (By::Tool, Of::App(_)) => return Heading::Marked,
        (By::Tool, Of::Object(key)) => return Heading::Tool(key.role.tool()),
        (By::Installation, Of::App(app)) => {
            return Heading::Installation(app.installation.clone());
        }
        (By::Installation, Of::Object(_)) => return Heading::Objects,
        (By::Source, _) => belongs.source.clone(),
        (By::Owner, _) => belongs.owner.clone().or_else(own).map(Heading::Object),
        (By::Destination, _) => belongs.destination.clone(),
    };
    let without = if row.is_read { Heading::Without(by) } else { Heading::Unread };
    heading.unwrap_or(without)
}

/// A text's words and numbers, to put `web-2` before `web-10`.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// How many digits it has without the noughts before them, and which.
    Number(usize, String),
    Text(String),
}

fn natural(text: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let is_number = first.is_ascii_digit();
        let end = rest.find(|c: char| c.is_ascii_digit() != is_number).unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        parts.push(match is_number {
            true => {
                let digits = part.trim_start_matches('0');
                Part::Number(digits.len(), digits.into())
            }
            false => Part::Text(part.to_lowercase()),
        });
        rest = after;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_in_the_order_a_person_has_them_in() {
        let mut names = [
            "web-10", "Web-9", "web-9-b", "api", "web", "web-010x", "9", "10", "", "żółw", "web-2",
        ];
        names.sort_by_cached_key(|name| natural(name));
        let sorted = [
            "", "9", "10", "api", "web", "web-2", "Web-9", "web-9-b", "web-10", "web-010x", "żółw",
        ];
        assert_eq!(names, sorted);
        assert_eq!(natural("a007"), natural("A7"));
        assert!(natural(&"9".repeat(1_000)) > natural(&"8".repeat(1_000)), "of any length");
    }

    #[test]
    fn an_image_without_its_tag() {
        for (image, name) in [
            ("registry.acme.example/acme/web:4.12.0", "registry.acme.example/acme/web"),
            ("registry.acme.example:5000/acme/web", "registry.acme.example:5000/acme/web"),
            (
                "registry.acme.example:5000/acme/web:1@sha256:ab",
                "registry.acme.example:5000/acme/web",
            ),
            ("web@sha256:ab", "web"),
            ("web", "web"),
            (":", ""),
        ] {
            assert_eq!(without_tag(image), name, "{image}");
        }
    }
}
