//! A chart of the checkout, for the release that it installs: rendered here by the person's
//! own `helm`, compared, and the same folder once more before helm upgrades by it.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::hash::{BuildHasher as _, Hasher as _, RandomState};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use overterm_kube_detail::helm::Record;
use overterm_kube_detail::helm::rendered::{Becomes, Differs};
use overterm_kube_detail::object::Place;
use overterm_kube_rows::discovery::Served;

/// What is rendered, and for which release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chart {
    pub folder: PathBuf,
    pub namespace: String,
    pub release: String,
}

/// It came out, and what it would change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendered {
    pub(crate) chart: Chart,
    /// `web-1.5.0`.
    pub(crate) called: String,
    /// The newest one, whose values it was rendered with.
    pub(crate) record: Record,
    pub(crate) print: Print,
    pub(crate) differs: Differs,
}

/// A program that changes nothing and is asked for what it prints: `helm template`.
pub struct Renders {
    pub words: Vec<String>,
    /// For its stdin: a file of it would be a secret on a disk.
    pub input: Vec<u8>,
    pub within: Duration,
    pub most: usize,
}

pub(crate) const MOVED: &str = "The chart changed since its diff (a template, values.yaml, a \
    dependency): nothing was run — diff again.";
pub(crate) const UNREAD: &str = "The chart's folder couldn't be read whole (too big, or \
    unreadable): there is nothing to compare.";
/// So many kinds of an upgrade's objects are reviewed.
const KINDS: usize = 8;
/// A system takes no longer one: Linux 128 KB.
const LONGEST_WORD: usize = 64 << 10;

impl Rendered {
    pub fn differs(&self) -> &Differs {
        &self.differs
    }

    pub fn revision(&self) -> u32 {
        self.record.revision
    }

    /// `web-1.5.0`, or its folder where it doesn't say.
    pub fn called(&self) -> &str {
        &self.called
    }

    /// What an upgrade does to the kinds it changes, and what of that isn't reviewed.
    pub(crate) fn places(&self, served: &[Served]) -> (Vec<(&'static str, Place)>, Option<String>) {
        if served.is_empty() {
            let note = "Only its records' access was reviewed: the server's kinds couldn't be \
                        read, so its objects' wasn't.";
            return (Vec::new(), (!self.differs.kinds.is_empty()).then(|| note.into()));
        }
        let mut places = Vec::new();
        let mut left = 0;
        for (becomes, group, name) in &self.differs.kinds {
            let it = served.iter().find(|it| it.kind.group == *group && it.name == *name);
            let Some(it) = it.filter(|_| places.len() < KINDS) else {
                left += 1;
                continue;
            };
            let verb = match becomes {
                Becomes::Made => "create",
                Becomes::Changed => "patch",
                Becomes::Deleted => "delete",
            };
            let namespace = it.kind.namespaced.then_some(&*self.chart.namespace);
            places.push((verb, Place::new(it.kind.clone(), name, namespace, "")));
        }
        let what = if left == 1 { "kind wasn't" } else { "kinds weren't" };
        let note = format!("{left} more of its objects' {what} reviewed: helm says if it may not.");
        (places, (left > 0).then_some(note))
    }
}

impl Chart {
    pub(crate) fn spoken(&self) -> String {
        format!("Helm release {}/{}", self.namespace, self.release)
    }

    /// Its folder as helm is given it. None where that is no whole path, or no text.
    pub(crate) fn path(&self) -> Option<&str> {
        let path = self.folder.to_str().filter(|_| self.folder.is_absolute())?;
        (!path.chars().any(char::is_control)).then_some(path)
    }

    /// `helm template`, as the cluster would have it: by its version and by what it serves. A
    /// chart may ask for either, and would render another without.
    ///
    /// A release's manifest has none of its hooks, so they aren't rendered either.
    pub(crate) fn words(
        &self,
        path: &str,
        version: Option<&str>,
        served: &[Served],
    ) -> Vec<String> {
        let words = ["template", &self.release, path, "--namespace", &self.namespace];
        let words = words.into_iter().chain(["--values", "-", "--is-upgrade", "--no-hooks"]);
        let mut words: Vec<String> = words.map(Into::into).collect();
        if let Some(version) = version {
            words.extend(["--kube-version".into(), version.into()]);
        }
        let mut all = BTreeSet::new();
        for Served { kind, name, .. } in served {
            let version = match &*kind.group {
                "" => kind.version.clone(),
                group => format!("{group}/{}", kind.version),
            };
            all.insert(format!("{version}/{name}"));
            all.insert(version);
        }
        let mut list = String::new();
        for it in all {
            if !list.is_empty() && list.len() + it.len() > LONGEST_WORD {
                words.extend(["--api-versions".into(), std::mem::take(&mut list)]);
            }
            if !list.is_empty() {
                list.push(',');
            }
            list += &it;
        }
        if !list.is_empty() {
            words.extend(["--api-versions".into(), list]);
        }
        words
    }
}

/// Whether `helm template` is given a variable: none that leads it to a cluster, or to a
/// cloud.
pub(crate) fn is_given(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_uppercase();
    let leads = ["HELM_KUBE", "AWS_", "KUBERNETES_SERVICE_"];
    name != "HELM_DRIVER" && !leads.iter().any(|it| name.starts_with(it))
}

/// All that is in a folder, as a number that no other has: `helm upgrade` reads it again, and
/// somebody may be at work in it. It is worth something in this process only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Print([u64; 2]);

const MOST_FILES: usize = 5_000;
const MOST_BYTES: u64 = 64 << 20;

impl Print {
    /// None where it can't be read whole. Links are followed, as helm does: what is behind
    /// one is deployed too. It blocks.
    pub(crate) fn of(folder: &Path) -> Option<Self> {
        static KEYS: OnceLock<[RandomState; 2]> = OnceLock::new();
        let keys = KEYS.get_or_init(|| [RandomState::new(), RandomState::new()]);
        let mut hashers = keys.each_ref().map(RandomState::build_hasher);
        let mut takes = |bytes: &[u8]| {
            for hasher in &mut hashers {
                hasher.write_usize(bytes.len());
                hasher.write(bytes);
            }
        };
        let top = fs::canonicalize(folder).ok().filter(|it| it.is_dir())?;
        let (mut count, mut left) = (0, MOST_BYTES);
        // Each with the folders it is in: one that is in itself never ends.
        let mut folders = vec![(PathBuf::new(), vec![top])];
        while let Some((name, within)) = folders.pop() {
            let mut entries = Vec::new();
            for entry in fs::read_dir(within.last()?).ok()? {
                entries.push(entry.ok()?.path());
                count += 1;
                if count > MOST_FILES {
                    return None;
                }
            }
            entries.sort();
            for path in entries {
                let name = name.join(path.file_name()?);
                let real = fs::canonicalize(&path).ok()?;
                let facts = fs::metadata(&real).ok()?;
                takes(name.as_os_str().as_encoded_bytes());
                if facts.is_dir() {
                    if within.contains(&real) {
                        return None;
                    }
                    takes(b"folder");
                    folders.push((name, within.iter().cloned().chain([real]).collect()));
                    continue;
                }
                // A pipe would never end.
                if !facts.is_file() {
                    return None;
                }
                let mut bytes = Vec::new();
                fs::File::open(&real).ok()?.take(left + 1).read_to_end(&mut bytes).ok()?;
                left = left.checked_sub(bytes.len() as u64)?;
                takes(&bytes);
            }
        }
        Some(Self(hashers.map(|it| it.finish())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_is_touched_is_another() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        fs::create_dir(at("templates")).unwrap();
        fs::write(at("Chart.yaml"), "name: web").unwrap();
        fs::write(at("templates/a.yaml"), "a: 1").unwrap();
        let of = || Print::of(folder.path());
        let first = of().unwrap();
        assert_eq!(of(), Some(first));
        fs::write(at("templates/a.yaml"), "a: 2").unwrap();
        assert_ne!(of(), Some(first));
        fs::write(at("templates/a.yaml"), "a: 1").unwrap();
        assert_eq!(of(), Some(first));
        fs::rename(at("templates/a.yaml"), at("templates/b.yaml")).unwrap();
        assert_ne!(of(), Some(first));
        assert_eq!(Print::of(&at("nowhere")), None);
        assert_eq!(Print::of(&at("Chart.yaml")), None);
    }

    #[cfg(unix)]
    #[test]
    fn what_is_behind_a_link_counts() {
        use std::os::unix::fs::symlink;

        let (folder, shared) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(shared.path().join("a.yaml"), "a: 1").unwrap();
        symlink(shared.path(), folder.path().join("templates")).unwrap();
        let first = Print::of(folder.path());
        assert!(first.is_some());
        fs::write(shared.path().join("a.yaml"), "a: 2").unwrap();
        assert_ne!(Print::of(folder.path()), first);
        // One that is in itself.
        symlink(folder.path(), shared.path().join("again")).unwrap();
        assert_eq!(Print::of(folder.path()), None);
    }

    #[test]
    fn nothing_leads_it_to_a_cluster() {
        for name in ["HELM_KUBETOKEN", "HELM_KUBECONTEXT", "helm_kubeapiserver", "AWS_PROFILE"] {
            assert!(!is_given(OsStr::new(name)), "{name}");
        }
        assert!(!is_given(OsStr::new("HELM_DRIVER")));
        assert!(is_given(OsStr::new("PATH")) && is_given(OsStr::new("HELM_CACHE_HOME")));
    }
}
