//! What the panel lists of a checkout: its roots by the folder they are in, its modules with
//! the roots that call them, what is Terragrunt's, and the examples. And which of them would
//! do something else for what is changed here. Nothing of a root's own state is in it: that
//! is its [`Card`](crate::card::Card)'s, read for those that are on the screen.

use std::collections::BTreeSet;

use crate::roots::{Folder, Kind, Read, callers, calls, touched};
use crate::said::escaped;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub groups: Vec<Group>,
    pub modules: Vec<Module>,
    /// What Terragrunt runs: only a terminal does that here.
    pub units: Vec<String>,
    /// The folders with settings of Terragrunt's.
    pub settings: Vec<String>,
    pub examples: Vec<String>,
    /// The checkout has more files than were looked at.
    pub is_cut: bool,
}

/// Roots in one folder of the checkout's top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// `None` for those that are in no folder, and the top itself.
    pub folder: Option<String>,
    pub roots: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// From the checkout's top; `""` is the top.
    pub path: String,
    /// The path as it is read under its group.
    pub name: String,
    /// Something is changed that it is made of.
    pub is_touched: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub path: String,
    /// The roots that call it, through others too.
    pub callers: Vec<String>,
    pub is_touched: bool,
}

impl List {
    /// `folders` are [`guess`](crate::roots::guess)'s of `read`, and `changed` the files that
    /// aren't as they were committed, by their paths from the top.
    pub fn of<'c>(
        folders: &'c [Folder],
        read: &Read,
        changed: impl IntoIterator<Item = &'c str>,
        is_cut: bool,
    ) -> Self {
        let of = |kind| folders.iter().filter(move |it| it.kind == kind).map(|it| &*it.path);
        let owned = |kind| of(kind).map(str::to_owned).collect();
        let changed: Vec<&str> = changed.into_iter().collect();
        let roots: BTreeSet<&str> = of(Kind::Root).collect();
        let callers = callers(roots.iter().copied(), &calls(read));
        let touched = touched(changed.iter().copied(), &roots, &callers);

        let mut groups: Vec<Group> = Vec::new();
        for path in &roots {
            let (folder, name) = match path.split_once('/') {
                Some((folder, name)) => (Some(folder), name),
                None => (None, if path.is_empty() { "." } else { path }),
            };
            let row = Row {
                path: (*path).to_owned(),
                name: name.to_owned(),
                is_touched: touched.contains(path),
            };
            match groups.iter_mut().find(|it| it.folder.as_deref() == folder) {
                Some(group) => group.roots.push(row),
                None => groups.push(Group { folder: folder.map(str::to_owned), roots: vec![row] }),
            }
        }
        // Those in no folder come first, wherever their names stand among the others.
        groups.sort_by_key(|it| it.folder.is_some());

        let module = |path: &str| {
            let is_below = |file: &&str| {
                let rest = file.strip_prefix(path);
                path.is_empty() || rest.is_some_and(|rest| rest.starts_with('/'))
            };
            let callers = callers.get(path).into_iter().flatten();
            Module {
                path: path.to_owned(),
                callers: callers.map(|root| (*root).to_owned()).collect(),
                is_touched: changed.iter().any(is_below),
            }
        };
        Self {
            groups,
            modules: of(Kind::Module).map(module).collect(),
            units: owned(Kind::Unit),
            settings: owned(Kind::Settings),
            examples: owned(Kind::Example),
            is_cut,
        }
    }

    pub fn roots(&self) -> impl Iterator<Item = &Row> {
        self.groups.iter().flat_map(|group| &group.roots)
    }

    /// Nothing of Terraform's is here, as far as anybody looked.
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
            && self.modules.is_empty()
            && self.units.is_empty()
            && self.settings.is_empty()
            && self.examples.is_empty()
    }
}

impl Module {
    /// `Called by envs/dev, envs/prod`.
    pub fn called_by(&self) -> String {
        if self.callers.is_empty() {
            return "No root here calls it".to_owned();
        }
        let names = self.callers.iter().map(|root| if root.is_empty() { "." } else { root });
        format!("Called by {}", escaped(&names.collect::<Vec<_>>().join(", ")))
    }
}

/// What the environment that the app was started with changes for every root, in words, by
/// `value`: a name and what it is set to. A plan of ours is given the workspace that is
/// shown, and each root's own `.terraform`; a terminal's terraform isn't.
pub fn inherited(value: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let set = |name| value(name).filter(|it| !it.is_empty());
    let workspace = set("TF_WORKSPACE").map(|name| {
        format!(
            "Your shell sets TF_WORKSPACE={}: a terraform typed in a terminal uses it, whatever \
             the root selects.",
            escaped(&name)
        )
    });
    let folder = set("TF_DATA_DIR").map(|_| {
        "Your shell sets TF_DATA_DIR: Overterm uses each root's own .terraform; a terminal's \
         terraform uses yours."
            .to_owned()
    });
    let profile = set("AWS_PROFILE").map(|name| {
        format!(
            "Your shell sets AWS_PROFILE={}: Overterm's runs and a terminal's terraform use it.",
            escaped(&name)
        )
    });
    workspace.into_iter().chain(folder).chain(profile).collect()
}
