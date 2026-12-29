//! What a person left the page with: names and columns, and nothing that was read from a
//! cluster.
//!
//! The context they looked at and the namespaces picked on each are in a file of the
//! page's own; one that can't be read is as none. How each kind's list is laid out and how
//! wide the detail is are the window's to keep, as every page's are.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui::App;
use overterm_kube_gitops::binding::Bindings;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::shown::{Layout, Layouts};
use overterm_platform::{Folder, Platform, kept};
use overterm_resource_list::Detail;
use overterm_window::{forget_look, keep_look, look};
use serde::{Deserialize, Serialize};

use crate::clusters::wall;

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
