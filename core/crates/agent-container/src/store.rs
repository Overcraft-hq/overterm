//! Which containers there are: each worktree's own, in `agent-containers/containers.json`
//! in the support folder. By it an agent goes back into the container it had, and the
//! sweep knows what nobody wants any more.

use std::io;
use std::path::{Path, PathBuf};

use overterm_docker::models::ContainerSummary;
use overterm_platform::kept;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::network::Network;
use crate::{egress, spec};

/// One file with a few lines for each container.
const MOST: u64 = 4 << 20;

/// One container, as it was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub name: String,
    pub id: String,
    pub worktree: String,
    pub repository: String,
    pub image: String,
    pub task: String,
    #[serde(default)]
    pub ports: Vec<u16>,
    /// [`Network::key`]. One that isn't said is the narrowest.
    #[serde(default)]
    network: String,
    /// The id of the egress in front of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub egress: Option<String>,
}

impl Record {
    pub fn of(spec: &spec::Spec, id: String, egress: Option<String>) -> Self {
        Self {
            name: spec.name.clone(),
            id,
            worktree: spec.checkout.worktree.clone(),
            repository: spec.checkout.repository().to_owned(),
            image: spec.image.clone(),
            task: spec.task.clone(),
            ports: spec.ports.clone(),
            network: spec.network.key().to_owned(),
            egress,
        }
    }

    pub fn network(&self) -> Network {
        Network::of(&self.network)
    }
}

/// The folder of the records, and of each container's files.
#[derive(Debug, Clone)]
pub struct Store {
    folder: PathBuf,
}

impl Store {
    /// In the app's support folder. Nothing is read or made yet.
    pub fn new(support: &Path) -> Self {
        Self { folder: support.join("agent-containers") }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn file(&self) -> PathBuf {
        self.folder.join("containers.json")
    }

    /// All there are, by their names. A file that can't be read is an error, and not none:
    /// by none the sweep would take every container.
    pub fn all(&self) -> io::Result<Vec<Record>> {
        match kept::read(&self.file(), MOST)? {
            Some(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            None => Ok(Vec::new()),
        }
    }

    /// The one of a worktree, by its real path.
    pub fn of(&self, worktree: &str) -> io::Result<Option<Record>> {
        Ok(self.all()?.into_iter().find(|it| it.worktree == worktree))
    }

    /// The one of a worktree however it is written, also once it is gone.
    pub fn at(&self, worktree: &Path) -> io::Result<Option<Record>> {
        let all = self.all()?;
        if all.is_empty() {
            return Ok(None);
        }
        let above = || Some(worktree.parent()?.canonicalize().ok()?.join(worktree.file_name()?));
        let real = worktree.canonicalize().ok().or_else(above);
        let real = real.unwrap_or_else(|| worktree.to_owned());
        Ok(all.into_iter().find(|it| Path::new(&it.worktree) == real))
    }

    pub fn add(&self, record: Record) -> io::Result<()> {
        let mut all = self.all()?;
        all.retain(|it| it.name != record.name);
        all.push(record);
        self.write(all)
    }

    /// Without it, and without its folder.
    pub fn forget(&self, name: &str) -> io::Result<()> {
        let mut all = self.all()?;
        all.retain(|it| it.name != name);
        self.write(all)?;
        self.clear(name);
        Ok(())
    }

    fn write(&self, mut all: Vec<Record>) -> io::Result<()> {
        all.sort_by(|one, other| one.name.cmp(&other.name));
        kept::write(&self.file(), &serde_json::to_vec_pretty(&all)?)
    }

    /// A container's own folder: only ever one of its name here.
    fn of_name(&self, name: &str) -> Option<PathBuf> {
        (spec::is_name(name) && egress::is_ours(name)).then(|| self.folder.join(name))
    }

    /// Where its panes' files for Claude Code are, which it reads and doesn't write.
    pub fn tools(&self, name: &str) -> Option<PathBuf> {
        Some(self.of_name(name)?.join("mcp"))
    }

    /// Where its egress' settings are.
    pub fn egress(&self, name: &str) -> Option<PathBuf> {
        Some(self.of_name(name)?.join("egress"))
    }

    pub(crate) fn clear(&self, name: &str) {
        if let Some(folder) = self.of_name(name) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// Whose a container is: this app's support folder, by a hash. Two of them on one engine,
/// a release and one of a test, leave each other's alone.
pub fn owner(support: &Path) -> String {
    let digest = Sha256::digest(support.as_os_str().as_encoded_bytes());
    digest.iter().take(6).map(|it| format!("{it:02x}")).collect()
}

/// Of all that the engine has, what this app made and nobody wants: an agent's container
/// that isn't in the records or whose worktree is gone, and an egress without its
/// container. Another's, and one that doesn't say whose it is, isn't among them.
pub fn leftovers<'a>(
    listed: &'a [ContainerSummary],
    records: &[Record],
    owner: &str,
    is_gone: impl Fn(&str) -> bool,
) -> Vec<&'a ContainerSummary> {
    let is_wanted = |name: &str| records.iter().any(|it| it.name == name && !is_gone(&it.worktree));
    let is_left = |it: &&ContainerSummary| {
        let label = |key: &str| it.labels.as_ref().and_then(|all| all.get(key)).map(String::as_str);
        if label(spec::OWNER) != Some(owner) || !egress::is_ours(&it.name()) {
            return false;
        }
        match label(egress::LABEL) {
            Some(agent) => !is_wanted(agent),
            None => label(spec::LABEL).is_some() && !is_wanted(&it.name()),
        }
    };
    listed.iter().filter(is_left).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn record(name: &str, worktree: &str) -> Record {
        Record {
            name: name.into(),
            id: format!("id-{name}"),
            worktree: worktree.into(),
            repository: "/r".into(),
            image: crate::IMAGE.into(),
            task: "t".into(),
            ports: vec![42000],
            network: "internet".into(),
            egress: Some("e".into()),
        }
    }

    #[test]
    fn the_records_are_this_users_alone_and_sorted() {
        let support = tempfile::tempdir().unwrap();
        let store = Store::new(support.path());
        assert_eq!(store.all().unwrap(), []);
        assert!(!store.folder().exists(), "made by being asked");
        let (b, a) = (record("overterm-preview-b", "/b"), record("overterm-preview-a", "/a"));
        store.add(b.clone()).unwrap();
        store.add(a.clone()).unwrap();
        store.add(Record { id: "new".into(), ..b.clone() }).unwrap();
        assert_eq!(store.all().unwrap(), [a.clone(), Record { id: "new".into(), ..b }]);
        assert_eq!(store.of("/a").unwrap(), Some(a.clone()));
        assert_eq!(a.network(), Network::Internet);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(store.file()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let tools = store.tools(&a.name).unwrap();
        std::fs::create_dir_all(&tools).unwrap();
        store.forget(&a.name).unwrap();
        assert!(!tools.exists());
        assert_eq!(store.of("/a").unwrap(), None);
    }

    #[test]
    fn a_folder_is_only_ever_a_containers_own() {
        let store = Store::new(Path::new("/support"));
        for name in ["..", "../x", "", ".", "overterm-shop", "overterm-preview", "a/b"] {
            assert_eq!(store.tools(name), None, "{name}");
        }
        assert!(store.egress("overterm-preview-x").unwrap().ends_with("overterm-preview-x/egress"));
    }

    #[test]
    fn what_cannot_be_read_is_not_nothing() {
        let support = tempfile::tempdir().unwrap();
        let store = Store::new(support.path());
        kept::write(&store.file(), b"{").unwrap();
        assert!(store.all().is_err());
        // Nor is it written over.
        assert!(store.add(record("overterm-preview-a", "/a")).is_err());
        assert_eq!(std::fs::read(store.file()).unwrap(), b"{");
        let old = r#"[{"name": "overterm-preview-a", "id": "1", "worktree": "/a", "repository": "/r", "image": "i", "task": "t"}]"#;
        kept::write(&store.file(), old.as_bytes()).unwrap();
        assert_eq!(store.all().unwrap()[0].network(), Network::Allowed);
    }

    fn listed(name: &str, labels: &[(&str, &str)]) -> ContainerSummary {
        let labels: BTreeMap<_, _> = labels.iter().copied().collect();
        let value = serde_json::json!({
            "Id": format!("id-{name}"), "Names": [format!("/{name}")], "Image": "i",
            "State": "running", "Status": "Up", "Created": 1, "Labels": labels,
        });
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn only_what_this_app_made_and_nobody_wants_is_swept() {
        let (agent, whose) = ((spec::LABEL, "1"), (spec::OWNER, "me"));
        let egress_of = |agent| [(egress::LABEL, agent), whose];
        let all = [
            listed("overterm-preview-kept", &[agent, whose]),
            listed("overterm-preview-kept-egress", &egress_of("overterm-preview-kept")),
            listed("overterm-preview-orphan", &[agent, whose]),
            listed("overterm-preview-crashed", &[agent, whose]),
            listed("overterm-preview-crashed-egress", &egress_of("overterm-preview-crashed")),
            // Another run's, nobody's, and the person's own.
            listed("overterm-preview-other", &[agent, (spec::OWNER, "other")]),
            listed("overterm-preview-unsaid", &[agent]),
            listed("database", &[whose]),
            listed("overterm-preview-thing", &[whose]),
            listed("database-2", &[agent, whose]),
            // The Swift app's.
            listed(
                "overterm-shop-feat-x",
                &[("overterm.agent-container", "1"), ("overterm.owner", "me")],
            ),
        ];
        let records =
            [record("overterm-preview-kept", "/there"), record("overterm-preview-orphan", "/gone")];
        let swept = leftovers(&all, &records, "me", |it| it == "/gone");
        let names: Vec<_> = swept.iter().map(|it| it.name()).collect();
        assert_eq!(
            names,
            [
                "overterm-preview-orphan",
                "overterm-preview-crashed",
                "overterm-preview-crashed-egress"
            ]
        );
    }

    #[test]
    fn two_apps_have_two_marks() {
        assert_eq!(owner(Path::new("/a")).len(), 12);
        assert_ne!(owner(Path::new("/a")), owner(Path::new("/b")));
    }
}
