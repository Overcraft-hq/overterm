//! What a person left the page with, in a file of its own: the context they looked at, the
//! namespaces picked on each, and how each kind's list is laid out. Names and columns:
//! nothing that was read from a cluster. A file that can't be read is as none.

use std::collections::BTreeMap;

use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::shown::{Layout, Layouts};
use overterm_platform::{Folder, Platform, kept};
use serde::{Deserialize, Serialize};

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
    /// As [`Layouts`] writes itself.
    layouts: String,
}

#[derive(Clone, Debug, Default)]
pub struct Remembered {
    words: Words,
    layouts: Layouts,
}

impl Remembered {
    /// Blocks.
    pub fn read(platform: &Platform) -> Self {
        let file = platform.folders().path(Folder::Support).join(FILE);
        let read = kept::read(&file, LONGEST).ok().flatten();
        let words: Words =
            read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Self { layouts: Layouts::read(&words.layouts), words }
    }

    /// Blocks.
    pub fn write(&self, platform: &Platform) -> std::io::Result<()> {
        let words = Words { layouts: self.layouts.to_string(), ..self.words.clone() };
        let folder = platform.folders().make(Folder::Support)?;
        kept::write(&folder.join(FILE), &serde_json::to_vec_pretty(&words)?)
    }

    pub fn context(&self) -> Option<&str> {
        self.words.context.as_deref()
    }

    pub fn scope(&self, context: &str) -> Option<Scope> {
        self.words.namespaces.get(context).map(Scope::of)
    }

    pub fn layout(&self, kind: &str) -> Layout {
        self.layouts.of(kind).into_owned()
    }

    /// Each of these says whether anything is another.
    pub fn set_context(&mut self, context: &str) -> bool {
        let is_new = self.context() != Some(context);
        self.words.context = Some(context.to_owned());
        is_new
    }

    pub fn set_scope(&mut self, context: &str, scope: &Scope) -> bool {
        let all = &mut self.words.namespaces;
        let is_new = all.get(context).map(Scope::of).as_ref() != Some(scope);
        if is_new && (all.len() < MOST || all.contains_key(context)) {
            let names = scope.names().take(MOST).map(Into::into).collect();
            all.insert(context.to_owned(), names);
        }
        is_new
    }

    pub fn set_layout(&mut self, kind: &str, layout: Layout) -> bool {
        self.layouts.set(kind, layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_platform::App;

    #[test]
    fn it_comes_back() {
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let mut kept = Remembered::read(&platform);
        assert!(kept.set_context("fake-dev") && !kept.set_context("fake-dev"));
        assert!(kept.set_scope("fake-dev", &Scope::of(["shop", "pay"])));
        assert!(kept.set_scope("kind", &Scope::all()));
        assert!(kept.set_layout("pods", Layout { wide: true, ..Layout::default() }));
        kept.write(&platform).unwrap();
        let mut again = Remembered::read(&platform);
        assert_eq!(again.context(), Some("fake-dev"));
        assert_eq!(again.scope("fake-dev"), Some(Scope::of(["pay", "shop"])));
        assert_eq!(again.scope("kind"), Some(Scope::all()), "all is a choice, too");
        assert_eq!(again.scope("other"), None);
        assert!(again.layout("pods").wide && !again.layout("nodes").wide);
        assert!(!again.set_scope("kind", &Scope::all()));
        let file = platform.folders().path(Folder::Support).join(FILE);
        std::fs::write(file, "{\"context\": 3").unwrap();
        assert_eq!(Remembered::read(&platform).context(), None);
    }
}
