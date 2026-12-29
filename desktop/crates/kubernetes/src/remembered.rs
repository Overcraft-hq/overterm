//! What a person left the page with: names and columns, and nothing that was read from a
//! cluster.
//!
//! The context they looked at and the namespaces picked on each are in a file of the
//! page's own; one that can't be read is as none. How each kind's list is laid out and how
//! wide the detail is are the window's to keep, as every page's are.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui::App;
use overterm_kube::forward::Target;
use overterm_kube_gitops::binding::Bindings;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::shown::{Layout, Layouts};
use overterm_platform::{Folder, Platform, kept};
use overterm_resource_list::Detail;
use overterm_window::{forget_look, keep_look, look};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::clusters::wall;
use crate::forward_sets::{Set, Sets};
use crate::forwards::{Goes, Kept};

const PAGE: &str = "kubernetes";
/// As [`Layouts`] writes itself, all kinds together: it keeps no more than it should.
const LISTS: &str = "lists";
const DETAIL: &str = "detail";

pub fn layout(kind: &str, cx: &App) -> Layout {
    layouts(cx).of(kind).into_owned()
}

fn layouts(cx: &App) -> Layouts {
    look::<String>(PAGE, LISTS, cx).map(|it| Layouts::read(&it)).unwrap_or_default()
}

pub fn keep_layout(kind: &str, layout: Layout, cx: &mut App) {
    let mut all = layouts(cx);
    if all.set(kind, layout) {
        keep_look(PAGE, LISTS, &all.to_string(), cx);
    }
}

/// As wide as it was left.
pub fn detail(cx: &App) -> Detail {
    let mut detail = Detail::default();
    detail.wanted = look::<f32>(PAGE, DETAIL, cx).filter(|it| it.is_finite() && *it > 0.0);
    detail
}

/// While it is dragged it isn't left yet.
pub fn keep_detail(pane: &Detail, cx: &mut App) {
    if pane.is_dragged() || look::<f32>(PAGE, DETAIL, cx) == pane.wanted {
        return;
    }
    match pane.wanted {
        Some(wanted) => keep_look(PAGE, DETAIL, &wanted, cx),
        None => forget_look(PAGE, DETAIL, cx),
    }
}

const FILE: &str = "kubernetes.json";
/// A longer one isn't ours.
const LONGEST: u64 = 4 << 20;
/// More contexts than anybody has, and more namespaces than anybody picks.
const MOST: usize = 1_000;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Words {
    #[serde(skip_serializing_if = "Option::is_none")]
    context: Option<String>,
    /// None picked is all of them.
    namespaces: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default)]
pub struct Remembered(Words);

impl Remembered {
    /// Blocks.
    pub fn read(platform: &Platform) -> Self {
        let file = platform.folders().path(Folder::Support).join(FILE);
        let read = kept::read(&file, LONGEST).ok().flatten();
        Self(read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default())
    }

    /// Blocks.
    pub fn write(&self, platform: &Platform) -> std::io::Result<()> {
        let folder = platform.folders().make(Folder::Support)?;
        kept::write(&folder.join(FILE), &serde_json::to_vec_pretty(&self.0)?)
    }

    pub fn context(&self) -> Option<&str> {
        self.0.context.as_deref()
    }

    pub fn scope(&self, context: &str) -> Option<Scope> {
        self.0.namespaces.get(context).map(Scope::of)
    }

    /// Each of these says whether anything is another.
    pub fn set_context(&mut self, context: &str) -> bool {
        let is_new = self.context() != Some(context);
        self.0.context = Some(context.to_owned());
        is_new
    }

    pub fn set_scope(&mut self, context: &str, scope: &Scope) -> bool {
        let all = &mut self.0.namespaces;
        let is_new = all.get(context).map(Scope::of).as_ref() != Some(scope);
        if is_new && (all.len() < MOST || all.contains_key(context)) {
            let names = scope.names().take(MOST).map(Into::into).collect();
            all.insert(context.to_owned(), names);
        }
        is_new
    }
}

/// The bindings' file, as the shipped app has it.
fn bindings_file(folder: &Path) -> PathBuf {
    folder.join("Kubernetes").join("bindings.json")
}

/// Blocks. One that is there and can't be read isn't as none.
pub fn bindings(platform: &Platform) -> Result<Bindings, String> {
    let file = bindings_file(platform.folders().path(Folder::Support));
    match kept::read(&file, LONGEST).map_err(|it| it.to_string())? {
        Some(bytes) => Bindings::read(&bytes),
        None => Ok(Bindings::default()),
    }
}

/// Blocks. `sets_aside`: what is there is somebody's, and couldn't be read.
pub fn keep_bindings(
    platform: &Platform,
    bindings: &Bindings,
    sets_aside: bool,
) -> std::io::Result<()> {
    let file = bindings_file(&platform.folders().make(Folder::Support)?);
    if sets_aside {
        kept::set_aside(&file, wall() / 1_000)?;
    }
    kept::write(&file, &bindings.written())
}

/// The forwards' file, as the shipped app has it, with where each one's context led. That is
/// a digest; there is no address in it and no credential.
fn forwards_file(folder: &Path) -> PathBuf {
    folder.join("Kubernetes").join("forwards.json")
}

const FORWARDS_VERSION: u32 = 1;
/// More than anybody has.
const MOST_FORWARDS: usize = 200;

#[derive(Deserialize, Serialize)]
struct Forwards {
    version: u32,
    forwards: Vec<Spec>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    context: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    way: Option<String>,
    namespace: String,
    target: To,
    remote_port: u16,
    local_port: u16,
    #[serde(default)]
    https: bool,
    #[serde(flatten)]
    others: Map<String, Value>,
}

#[derive(Deserialize, Serialize)]
struct To {
    kind: String,
    name: String,
}

impl Spec {
    fn of(Kept { context, way, goes, others }: &Kept) -> Self {
        let Goes { target, remote, local, is_https } = goes;
        Self {
            context: context.clone(),
            way: way.clone(),
            namespace: target.namespace.clone(),
            target: To { kind: target.to.word().to_owned(), name: target.name.clone() },
            remote_port: *remote,
            local_port: *local,
            https: *is_https,
            others: others.clone(),
        }
    }

    /// `None`: no object is called so, or there is no such port.
    fn kept(self) -> Option<Kept> {
        let is_name = |it: &str| {
            let is_plain = |it: u8| it.is_ascii_alphanumeric() || matches!(it, b'-' | b'.');
            (1..=253).contains(&it.len())
                && it.bytes().all(is_plain)
                && it.starts_with(|it: char| it.is_ascii_alphanumeric())
        };
        let To { kind, name } = self.target;
        let is_so = is_name(&self.namespace) && is_name(&name) && !self.context.is_empty();
        let has_ports = self.remote_port > 0 && self.local_port > 0;
        let to = overterm_kube::forward::To::named(&kind).filter(|_| is_so && has_ports)?;
        let target = Target { to, namespace: self.namespace, name };
        let (remote, local) = (self.remote_port, self.local_port);
        let goes = Goes { target, remote, local, is_https: self.https };
        Some(Kept { context: self.context, way: self.way, goes, others: self.others })
    }
}

/// Blocks. One that is there and can't be read isn't as none.
pub fn forwards(platform: &Platform) -> Result<Vec<Kept>, String> {
    let file = forwards_file(platform.folders().path(Folder::Support));
    let Some(bytes) = kept::read(&file, LONGEST).map_err(|it| it.to_string())? else {
        return Ok(Vec::new());
    };
    let read: Forwards = serde_json::from_slice(&bytes).map_err(|it| it.to_string())?;
    if read.version > FORWARDS_VERSION {
        return Err(format!("it is of a newer Overterm (version {})", read.version));
    }
    let all: Option<Vec<Kept>> =
        read.forwards.into_iter().take(MOST_FORWARDS).map(Spec::kept).collect();
    all.ok_or_else(|| "one of them has no such target or port".into())
}

/// Blocks. `sets_aside`: as for [`keep_bindings`].
pub fn keep_forwards(platform: &Platform, all: &[Kept], sets_aside: bool) -> std::io::Result<()> {
    let file = forwards_file(&platform.folders().make(Folder::Support)?);
    if sets_aside {
        kept::set_aside(&file, wall() / 1_000)?;
    }
    let forwards = all.iter().take(MOST_FORWARDS).map(Spec::of).collect();
    let all = Forwards { version: FORWARDS_VERSION, forwards };
    kept::write(&file, &serde_json::to_vec_pretty(&all)?)
}

/// The checkouts' sets of them, as the shipped app has it.
fn sets_file(folder: &Path) -> PathBuf {
    folder.join("Kubernetes").join("forward-sets.json")
}

#[derive(Deserialize, Serialize)]
struct KeptSets {
    version: u32,
    sets: Vec<KeptSet>,
}

#[derive(Deserialize, Serialize)]
struct KeptSet {
    checkout: String,
    name: String,
    entries: Vec<Spec>,
    #[serde(flatten)]
    others: Map<String, Value>,
}

/// Blocks. One that is there and can't be read isn't as none.
pub fn forward_sets(platform: &Platform) -> Result<Sets, String> {
    let file = sets_file(platform.folders().path(Folder::Support));
    let Some(bytes) = kept::read(&file, LONGEST).map_err(|it| it.to_string())? else {
        return Ok(Sets::new());
    };
    let read: KeptSets = serde_json::from_slice(&bytes).map_err(|it| it.to_string())?;
    if read.version > FORWARDS_VERSION {
        return Err(format!("it is of a newer Overterm (version {})", read.version));
    }
    let of = |KeptSet { checkout, name, entries, others }: KeptSet| {
        let entries = entries.into_iter().take(MOST_FORWARDS).map(Spec::kept);
        let entries: Option<Vec<Kept>> = entries.collect();
        Some((checkout, Set { name, entries: entries?, others }))
    };
    let all: Option<Sets> = read.sets.into_iter().take(MOST).map(of).collect();
    all.ok_or_else(|| "one of them has no such target or port".into())
}

/// Blocks. `sets_aside`: as for [`keep_bindings`].
pub fn keep_forward_sets(platform: &Platform, all: &Sets, sets_aside: bool) -> std::io::Result<()> {
    let file = sets_file(&platform.folders().make(Folder::Support)?);
    if sets_aside {
        kept::set_aside(&file, wall() / 1_000)?;
    }
    let sets = all.iter().map(|(checkout, set)| KeptSet {
        checkout: checkout.clone(),
        name: set.name.clone(),
        entries: set.entries.iter().map(Spec::of).collect(),
        others: set.others.clone(),
    });
    let all = KeptSets { version: FORWARDS_VERSION, sets: sets.collect() };
    kept::write(&file, &serde_json::to_vec_pretty(&all)?)
}

/// A list of what a person keeps, by its file's name in the same folder.
pub const FILTERS: &str = "filters.json";
pub const IGNORED: &str = "health-ignores.json";

fn list_file(folder: &Path, name: &str) -> PathBuf {
    folder.join("Kubernetes").join(name)
}

/// Blocks. One that is there and can't be read isn't as none.
pub fn list<T: DeserializeOwned>(platform: &Platform, name: &str) -> Result<Vec<T>, String> {
    let file = list_file(platform.folders().path(Folder::Support), name);
    match kept::read(&file, LONGEST).map_err(|it| it.to_string())? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|it| it.to_string()),
        None => Ok(Vec::new()),
    }
}

/// Blocks. `sets_aside`: as for [`keep_bindings`].
pub fn keep_list<T: Serialize>(
    platform: &Platform,
    name: &str,
    all: &[T],
    sets_aside: bool,
) -> std::io::Result<()> {
    let file = list_file(&platform.folders().make(Folder::Support)?, name);
    if sets_aside {
        kept::set_aside(&file, wall() / 1_000)?;
    }
    kept::write(&file, &serde_json::to_vec_pretty(all)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_platform::App;

    #[gpui::test]
    fn the_windows_keep_how_a_list_is_laid_out(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let wide = Layout { wide: true, ..Layout::default() };
            keep_layout("pods", wide.clone(), cx);
            keep_layout("nodes", wide, cx);
            keep_layout("nodes", Layout::default(), cx);
            assert!(layout("pods", cx).wide && !layout("nodes", cx).wide);
            assert_eq!(detail(cx).wanted, None);
            let mut wide = Detail::default();
            wide.wanted = Some(500.0);
            keep_detail(&wide, cx);
            assert_eq!(detail(cx).wanted, Some(500.0));
            keep_detail(&Detail::default(), cx);
            assert_eq!(detail(cx).wanted, None);
            // A file that somebody wrote in.
            keep_look(PAGE, LISTS, &3, cx);
            keep_look(PAGE, DETAIL, &-4.0, cx);
            assert_eq!((layout("pods", cx), detail(cx).wanted), (Layout::default(), None));
        });
    }

    #[test]
    fn bindings_that_cant_be_read_are_laid_aside() {
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        assert_eq!(bindings(&platform), Ok(Bindings::default()));
        let file = bindings_file(platform.folders().path(Folder::Support));
        kept::write(&file, b"{\"version\": 9, \"bindings\": []}").unwrap();
        assert!(bindings(&platform).unwrap_err().contains("newer"));
        keep_bindings(&platform, &Bindings::default(), true).unwrap();
        assert_eq!(bindings(&platform), Ok(Bindings::default()));
        assert!(kept::is_any_aside(&file));
    }

    #[test]
    fn it_comes_back() {
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let mut kept = Remembered::read(&platform);
        assert!(kept.set_context("fake-dev") && !kept.set_context("fake-dev"));
        assert!(kept.set_scope("fake-dev", &Scope::of(["shop", "pay"])));
        assert!(kept.set_scope("kind", &Scope::all()));
        kept.write(&platform).unwrap();
        let mut again = Remembered::read(&platform);
        assert_eq!(again.context(), Some("fake-dev"));
        assert_eq!(again.scope("fake-dev"), Some(Scope::of(["pay", "shop"])));
        assert_eq!(again.scope("kind"), Some(Scope::all()), "all is a choice, too");
        assert_eq!(again.scope("other"), None);
        assert!(!again.set_scope("kind", &Scope::all()));
        let file = platform.folders().path(Folder::Support).join(FILE);
        std::fs::write(file, "{\"context\": 3").unwrap();
        assert_eq!(Remembered::read(&platform).context(), None);
    }
}
