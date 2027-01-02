//! The checkouts whose stacks run on ports of their own (Up on Free Ports),
//! kept in Overterm's own folder — never in the repository: `index.json` and
//! one override file a checkout, `<project>-<hash of its folder>.yaml`, passed
//! to Compose with `-f` after the checkout's files. Every compose command
//! that reads files is made here ([`PortStore::command`]), so a forgotten
//! override — its path still in the containers' `config_files` label — is
//! left out. Swift's `ComposePortStore` and `ComposePortOverride`; what reads
//! Compose's config to write one again is the app's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::commands;
use crate::compose::{COMPOSE_FILE_NAMES, ComposeProject, OVERRIDE_FILE_NAMES};
use crate::compose_ports::{PortMove, slug};
use crate::endpoint::Endpoint;

/// The index's largest: a file a person could write by hand.
const MOST: u64 = 4 << 20;

/// A move as the index keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptMove {
    pub service: String,
    pub target: i64,
    pub proto: String,
    pub from: i64,
    pub to: i64,
}

impl From<&PortMove> for KeptMove {
    fn from(it: &PortMove) -> Self {
        KeptMove {
            service: it.service.clone(),
            target: it.target,
            proto: it.proto.clone(),
            from: it.from,
            to: it.to,
        }
    }
}

impl From<&KeptMove> for PortMove {
    fn from(it: &KeptMove) -> Self {
        PortMove {
            service: it.service.clone(),
            target: it.target,
            proto: it.proto.clone(),
            from: it.from,
            to: it.to,
        }
    }
}

/// One checkout's stack on ports of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    /// Compose's project folder — its first file's, as a real path: the key.
    pub folder: String,
    /// The name it runs as.
    pub project: String,
    /// The name its own files give it.
    pub file_name: String,
    /// The checkout's compose files (real paths, in Compose's order).
    pub base_files: Vec<String>,
    pub moves: Vec<KeptMove>,
    /// When it was made, as ISO 8601 says it.
    pub made: String,
    /// What its base files and their folder's `.env` were when it was
    /// written, by size and date: when they differ, it is written again from
    /// them before a command reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<BTreeMap<String, String>>,
}

impl Override {
    pub fn moves(&self) -> Vec<PortMove> {
        self.moves.iter().map(PortMove::from).collect()
    }

    /// `web 8080 → 18080 · db 5432 → 15432`; with nothing moved, the name.
    pub fn summary(&self) -> String {
        if self.moves.is_empty() {
            return format!(
                "its own name, “{}” (its files say “{}”)",
                self.project, self.file_name
            );
        }
        self.moves().iter().map(PortMove::label).collect::<Vec<_>>().join(" · ")
    }
}

/// The files `docker compose` reads in `folder` when given none, in its
/// order: `COMPOSE_FILE` in the folder's `.env`, else the first default name
/// there and the first override name.
pub fn compose_files(folder: &Path, dot_env: &BTreeMap<String, String>) -> Vec<PathBuf> {
    if let Some(list) = dot_env.get("COMPOSE_FILE").filter(|it| !it.is_empty()) {
        let separator = dot_env
            .get("COMPOSE_PATH_SEPARATOR")
            .filter(|it| !it.is_empty())
            .map_or(":", String::as_str);
        return list
            .split(separator)
            .filter(|it| !it.is_empty())
            .map(|part| {
                let path = Path::new(part);
                if path.is_absolute() { path.to_path_buf() } else { folder.join(path) }
            })
            .collect();
    }
    let first = |names: &[&str]| names.iter().map(|it| folder.join(it)).find(|it| it.is_file());
    let Some(file) = first(&COMPOSE_FILE_NAMES) else { return Vec::new() };
    let mut files = vec![file];
    files.extend(first(&OVERRIDE_FILE_NAMES));
    files
}

/// A compose file's path as Compose takes it: its folder a real path, the
/// file as named — a linked `compose.yaml` keeps the checkout its folder.
pub fn compose_path(file: &Path) -> String {
    let folder = file.parent().unwrap_or(file);
    let real = overterm_platform::real_path(folder).unwrap_or_else(|_| folder.to_path_buf());
    let name = file.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    real.join(name).to_string_lossy().into_owned()
}

/// The folder Compose makes a checkout's project of: its first file's, as a
/// real path. None with no compose file.
pub fn project_folder(checkout: &Path, dot_env: &BTreeMap<String, String>) -> Option<String> {
    let first = compose_files(checkout, dot_env).into_iter().next()?;
    let folder = first.parent()?.to_path_buf();
    let real = overterm_platform::real_path(&folder).unwrap_or(folder);
    Some(real.to_string_lossy().into_owned())
}

/// Its base files and their folder's `.env` by size and date, a link by
/// what it points at: what an override was written from.
pub fn stamp(files: &[String], folder: &str) -> BTreeMap<String, String> {
    let dot_env = Path::new(folder).join(".env").to_string_lossy().into_owned();
    files
        .iter()
        .chain([&dot_env])
        .map(|path| {
            let said = std::fs::metadata(path).map_or_else(
                |_| "-".to_owned(),
                |it| {
                    let date = it
                        .modified()
                        .ok()
                        .and_then(|it| it.duration_since(UNIX_EPOCH).ok())
                        .map_or(0.0, |it| it.as_secs_f64());
                    format!("{}:{date}", it.len())
                },
            );
            (path.clone(), said)
        })
        .collect()
}

/// The overrides, by Compose's project folder.
#[derive(Clone, Debug)]
pub struct PortStore {
    folder: PathBuf,
    /// The folder as given and as a real path: what a path of ours starts with.
    roots: Vec<String>,
    /// There is an index, and it couldn't be opened.
    is_unread: bool,
    pub overrides: BTreeMap<String, Override>,
}

impl PortStore {
    /// Reads the index and nothing else: nothing is written until something
    /// is saved, forgotten or pruned. One that can't be read is set aside,
    /// at the latest before another is written.
    pub fn open(folder: &Path) -> PortStore {
        let index = folder.join("index.json");
        let mut is_unread = false;
        let overrides = match overterm_platform::kept::read(&index, MOST) {
            Ok(Some(bytes)) => match serde_json::from_slice::<Vec<Override>>(&bytes) {
                Ok(list) => list.into_iter().map(|it| (it.folder.clone(), it)).collect(),
                Err(_) => {
                    let _ =
                        overterm_platform::kept::set_aside(&index, Timestamp::now().as_second());
                    BTreeMap::new()
                }
            },
            Ok(None) => BTreeMap::new(),
            Err(_) => {
                is_unread = true;
                BTreeMap::new()
            }
        };
        let folder = folder.to_path_buf();
        let mut store = PortStore { folder, roots: Vec::new(), is_unread, overrides };
        store.update_roots();
        store
    }

    fn update_roots(&mut self) {
        let real = overterm_platform::real_path(&self.folder).unwrap_or(self.folder.clone());
        let mut roots: Vec<String> = [&self.folder, &real]
            .iter()
            .map(|it| {
                let text = it.to_string_lossy().into_owned();
                if text.ends_with('/') { text } else { format!("{text}/") }
            })
            .collect();
        roots.dedup();
        self.roots = roots;
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Its override file: named for the project and its folder, the same
    /// from one launch to the next (it is in the containers' labels).
    pub fn file_of(&self, kept: &Override) -> PathBuf {
        let hash = Sha256::digest(kept.folder.as_bytes());
        let hash: String = hash.iter().take(4).map(|it| format!("{it:02x}")).collect();
        let name = slug(&kept.project);
        let name = if name.is_empty() { "project".to_owned() } else { name };
        self.folder.join(format!("{name}-{hash}.yaml"))
    }

    /// Whether a compose file is one of these overrides.
    pub fn is_ours(&self, path: &str) -> bool {
        self.roots.iter().any(|it| path.starts_with(it.as_str()))
    }

    pub fn override_in(&self, folder: &str) -> Option<&Override> {
        self.overrides.get(folder)
    }

    /// The one a project runs with: its folder's, under its name — or the one
    /// its containers were made with, by its file. A project before it runs
    /// is its checkout's, by `project_folder` (its checkout's compose folder).
    pub fn override_of(
        &self,
        project: &ComposeProject,
        project_folder: Option<&str>,
    ) -> Option<&Override> {
        if project.planned {
            return self.overrides.get(project_folder?);
        }
        if let Some(folder) = &project.working_dir
            && let Some(kept) = self.overrides.get(folder)
            && kept.project == project.name
        {
            return Some(kept);
        }
        let names: BTreeSet<String> = project
            .config_files
            .iter()
            .filter(|it| self.is_ours(it))
            .filter_map(|it| Path::new(it).file_name().map(|it| it.to_string_lossy().into_owned()))
            .collect();
        if names.is_empty() {
            return None;
        }
        self.overrides.values().find(|it| {
            self.file_of(it)
                .file_name()
                .is_some_and(|name| names.contains(&*name.to_string_lossy()))
        })
    }

    /// The ports the other checkouts' overrides give out: never twice.
    pub fn reserved_ports(&self, except: &str) -> std::collections::HashSet<i64> {
        self.overrides
            .values()
            .filter(|it| it.folder != except)
            .flat_map(|it| it.moves.iter().map(|it| it.to))
            .collect()
    }

    /// The other checkouts' names, each with its folder.
    pub fn reserved_names(&self, except: &str) -> BTreeMap<String, String> {
        self.overrides
            .values()
            .filter(|it| it.folder != except)
            .map(|it| (it.project.clone(), it.folder.clone()))
            .collect()
    }

    /// A project's compose files as Compose should be given them: its own (a
    /// forgotten override's left out), then the one kept, if any. `base`:
    /// what a kept one is read with when the project names none.
    pub fn files_for(
        &self,
        project: &ComposeProject,
        kept: Option<&Override>,
        base: &[String],
    ) -> Vec<String> {
        let mut files: Vec<String> =
            project.config_files.iter().filter(|it| !self.is_ours(it)).cloned().collect();
        let Some(kept) = kept else { return files };
        if files.is_empty() {
            files = base.to_vec();
        }
        files.push(self.file_of(kept).to_string_lossy().into_owned());
        files
    }

    /// A compose verb for a project, with the files it should read. One
    /// before it runs is its folder's files, no `-p` — unless its checkout
    /// has an override: its name then, and its files.
    #[allow(clippy::too_many_arguments)]
    pub fn command(
        &self,
        project: &ComposeProject,
        kept: Option<&Override>,
        base: &[String],
        verb: &str,
        services: &[String],
        profiles: &[String],
        endpoint: Option<&Endpoint>,
    ) -> String {
        let files = self.files_for(project, kept, base);
        if project.planned
            && let Some(kept) = kept
        {
            return commands::compose_named(
                Some(&kept.project),
                &files,
                verb,
                services,
                profiles,
                endpoint,
            );
        }
        commands::compose(project, verb, services, profiles, endpoint, Some(&files))
    }

    /// Whether the files changed since it was written.
    pub fn is_stale(kept: &Override, base: &[String]) -> bool {
        base != kept.base_files || kept.stamp.as_ref() != Some(&stamp(base, &kept.folder))
    }

    /// The override file, then the index, each written whole.
    pub fn save(&mut self, kept: Override, yaml: &str) -> std::io::Result<()> {
        if let Some(old) = self.overrides.get(&kept.folder)
            && self.file_of(old) != self.file_of(&kept)
        {
            let _ = std::fs::remove_file(self.file_of(old));
        }
        overterm_platform::kept::write(&self.file_of(&kept), yaml.as_bytes())?;
        let mut next = self.overrides.clone();
        next.insert(kept.folder.clone(), kept);
        self.write(&next)?;
        self.overrides = next;
        self.update_roots();
        Ok(())
    }

    /// Back to the file's ports: the record and its file go.
    pub fn forget(&mut self, folder: &str) {
        let Some(old) = self.overrides.get(folder).cloned() else { return };
        let mut next = self.overrides.clone();
        next.remove(folder);
        let _ = self.write(&next);
        let _ = std::fs::remove_file(self.file_of(&old));
        self.overrides = next;
    }

    /// The overrides whose folder was deleted (a worktree removed), and not one on a disk
    /// that isn't connected. It asks the disks, so never on the interface's thread.
    pub fn gone(&self) -> Vec<Override> {
        let is_gone = |it: &&Override| overterm_platform::is_deleted(Path::new(&it.folder));
        self.overrides.values().filter(is_gone).cloned().collect()
    }

    /// Forgets those that [`gone`](Self::gone) found, but for one made anew since.
    pub fn prune(&mut self, gone: &[Override]) {
        let mut next = self.overrides.clone();
        next.retain(|_, it| !gone.contains(it));
        if next.len() == self.overrides.len() || self.write(&next).is_err() {
            return;
        }
        for old in self.overrides.values().filter(|it| !next.contains_key(&it.folder)) {
            let _ = std::fs::remove_file(self.file_of(old));
        }
        self.overrides = next;
    }

    fn write(&mut self, overrides: &BTreeMap<String, Override>) -> std::io::Result<()> {
        let index = self.folder.join("index.json");
        if self.is_unread {
            match overterm_platform::kept::set_aside(&index, Timestamp::now().as_second()) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => self.is_unread = false,
            }
        }
        let list: Vec<&Override> = overrides.values().collect();
        let bytes = serde_json::to_vec_pretty(&list).map_err(std::io::Error::other)?;
        overterm_platform::kept::write(&index, &bytes)
    }
}
