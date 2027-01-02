//! What `argocd`, `flux` and `helm` do to a cluster, in a terminal of the person's: a sync, a
//! reconcile with its source, a rollback, an uninstall. How each is done is the program's own
//! knowledge, which nobody copies here; the tab shows what it says as it goes.
//!
//! - It changes the cluster, so it is asked each time ([`Ways::asks_to_run`]), and what was
//!   asked about is read once more after the yes ([`Ways::runs`]). Only that gives a
//!   [`Command`]: nobody has a line to type without a person's yes.
//! - The context and the namespace are named in the line always. What the person's shell
//!   exports that would send it elsewhere is taken out for the one command.
//!
//! [`Ways::asks_to_run`]: crate::Ways::asks_to_run
//! [`Ways::runs`]: crate::Ways::runs

pub mod chart;

use overterm_command_line::typed::Shell;
use overterm_kube_detail::helm::{Record, Storage};
use overterm_kube_detail::object::Place;
use overterm_kube_gitops::revision;
use overterm_kube_rows::kind::Kind;
use overterm_masking as masking;

use crate::Context;
use crate::change::{Access, spoken};

use self::chart::{Print, Rendered};

/// A program that is looked for, and never brought along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Argocd,
    Flux,
    Helm,
}

/// What is to be run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    /// An Application gets what its source says now.
    Sync(Place),
    /// It gets what that entry of its history deployed.
    RollBack(Place, i64),
    /// One of Flux's is reconciled after its source was fetched.
    WithSource(Place),
    /// A release, by any record of it.
    Release(Record, OfRelease),
    /// A release gets the checkout's chart, as it was compared.
    Upgrade(Box<Rendered>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfRelease {
    /// To that revision.
    RollBack(u32),
    Uninstall,
}

/// A release's revision, by its record's labels.
pub(crate) type Revision = (u32, String, String);

/// What it was when it was read for the question: all of it has to be so still.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    Application {
        uid: String,
        /// Of its spec, which may have a credential in it.
        spec: u64,
        /// Where Argo CD itself runs: `argocd` reads its settings there.
        home: String,
        /// What the entry deployed.
        entry: Option<Vec<String>>,
    },
    Flux {
        uid: String,
        generation: Option<i64>,
        /// What `flux` has fetched before, in that order.
        sources: Vec<Place>,
    },
    /// The newest first.
    Release(Vec<Revision>),
    /// The same, and the chart's folder.
    Chart(Vec<Revision>, Print),
}

/// What is asked of the person, and what was read for it.
#[derive(Clone, Debug)]
pub struct Running {
    pub(crate) context: Context,
    pub(crate) since: Option<u64>,
    pub(crate) runs: Runs,
    /// Those of Flux's and Argo CD's kinds that are served.
    pub(crate) kinds: Vec<Kind>,
    pub(crate) found: Found,
    pub(crate) command: Command,
    pub(crate) notes: Vec<String>,
}

/// What a person said yes to.
#[derive(Debug)]
pub struct Agreed(Running);

/// A line that may be typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// By its name where `PATH` has it, else its whole path.
    program: String,
    /// Taken out of the environment for it.
    unset: &'static [&'static str],
    set: Option<(&'static str, &'static str)>,
    words: Vec<String>,
}

/// The title, what is said, and the button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub lines: Vec<String>,
    pub button: &'static str,
}

/// They would send `argocd` to the server it is signed in to.
const NOT_ARGOCDS: &[&str] = &["ARGOCD_SERVER", "ARGOCD_AUTH_TOKEN", "ARGOCD_OPTS"];
/// They would send `helm` to another server, or as another user, than was asked about.
const NOT_HELMS: &[&str] = &[
    "HELM_KUBEAPISERVER",
    "HELM_KUBETOKEN",
    "HELM_KUBEASUSER",
    "HELM_KUBEASGROUPS",
    "HELM_KUBECAFILE",
    "HELM_KUBEINSECURE_SKIP_TLS_VERIFY",
    "HELM_KUBETLS_SERVER_NAME",
];
/// As helm has it.
const LONGEST_NAME: usize = 53;
/// The longest that is said of a name or a revision of the cluster's.
const LONG: usize = 80;

pub(crate) const AUTO_SYNCED: &str = "Auto-sync is on: Argo CD would sync it straight back to \
    git, and argocd refuses a rollback while it is — turn auto-sync off first.";

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Argocd => "argocd",
            Self::Flux => "flux",
            Self::Helm => "helm",
        }
    }

    pub(crate) fn is_missing(self) -> String {
        match self {
            Self::Helm => "helm isn't installed (or set kubernetes.helmPath in Settings ▸ \
                           Kubernetes): nothing was run."
                .into(),
            _ => format!("{} isn't installed: nothing was run.", self.name()),
        }
    }
}

/// Whether helm would give a release that name. It stands in front of the options, so this is
/// what keeps one from being read as one of them.
pub fn is_release(name: &str) -> bool {
    let is_end =
        |it: Option<char>| it.is_some_and(|it| it.is_ascii_lowercase() || it.is_ascii_digit());
    let is_part = |it: &str| {
        is_end(it.chars().next())
            && is_end(it.chars().last())
            && it.chars().all(|it| is_end(Some(it)) || it == '-')
    };
    name.len() <= LONGEST_NAME && name.split('.').all(is_part)
}

pub(crate) fn no_release(name: &str) -> String {
    format!(
        "\"{}\" isn't a name helm gives a release (lowercase letters, digits, - and ., at most \
         {LONGEST_NAME}): Overterm types nothing for it.",
        masking::excerpt(name, LONG)
    )
}

pub(crate) const NO_PATH: &str =
    "The chart's folder isn't a path helm can be given: Overterm types nothing for it.";

impl Runs {
    pub fn tool(&self) -> Tool {
        match self {
            Self::Sync(_) | Self::RollBack(..) => Tool::Argocd,
            Self::WithSource(_) => Tool::Flux,
            Self::Release(..) | Self::Upgrade(_) => Tool::Helm,
        }
    }

    /// `application argocd/store`, `Helm release shop/web`.
    pub fn spoken(&self) -> String {
        match self {
            Self::Sync(place) | Self::RollBack(place, _) | Self::WithSource(place) => spoken(place),
            Self::Release(it, _) => format!("Helm release {}/{}", it.namespace, it.release),
            Self::Upgrade(it) => it.chart.spoken(),
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Sync(place) | Self::RollBack(place, _) | Self::WithSource(place) => &place.name,
            Self::Release(it, _) => &it.release,
            Self::Upgrade(it) => &it.chart.release,
        }
    }

    pub(crate) fn namespace(&self) -> &str {
        match self {
            Self::Sync(place) | Self::RollBack(place, _) | Self::WithSource(place) => {
                place.namespace.as_deref().unwrap_or_default()
            }
            Self::Release(it, _) => &it.namespace,
            Self::Upgrade(it) => &it.chart.namespace,
        }
    }

    /// Why it is run for none of that name.
    pub(crate) fn refused(&self) -> Option<String> {
        let name = self.name();
        match self {
            Self::Release(..) | Self::Upgrade(_) if !is_release(name) => Some(no_release(name)),
            Self::Upgrade(it) if it.chart.path().is_none() => Some(NO_PATH.into()),
            _ if name.is_empty() || name.starts_with('-') || self.namespace().is_empty() => {
                Some("It has no name that a command can be told: nothing was run.".into())
            }
            _ => None,
        }
    }

    /// All that the cluster has to allow for it, each with what it is asked of. `besides`: what
    /// becomes of a release's own objects, as far as that is known.
    pub(crate) fn accesses(
        &self,
        found: &Found,
        besides: &[(&'static str, Place)],
    ) -> Vec<(Access, Place)> {
        let on = |verb, place: &Place| {
            let Kind { group, resource, .. } = &place.kind;
            let (group, resource) = (group.clone(), resource.clone());
            (Access { verb, group, resource, subresource: None }, place.clone())
        };
        let all = |resource, title, namespace: &str| {
            Place::new(Kind::new("", "v1", resource, true), title, Some(namespace), "")
        };
        match (self, found) {
            (Self::Sync(app) | Self::RollBack(app, _), Found::Application { home, .. }) => vec![
                on("patch", app),
                on("get", &all("configmaps", "ConfigMap", home)),
                on("list", &all("secrets", "Secret", home)),
            ],
            (Self::WithSource(it), Found::Flux { sources, .. }) => {
                [it].into_iter().chain(sources).map(|it| on("patch", it)).collect()
            }
            (Self::Release(..) | Self::Upgrade(_), _) => {
                let (record, verbs) = match self {
                    Self::Release(it, OfRelease::Uninstall) => (it, ["update", "delete"]),
                    Self::Upgrade(it) => (&it.record, ["create", "update"]),
                    Self::Release(it, _) => (it, ["create", "update"]),
                    _ => return Vec::new(),
                };
                let (resource, title) = match record.storage {
                    Storage::Secrets => ("secrets", "Secret"),
                    Storage::ConfigMaps => ("configmaps", "ConfigMap"),
                };
                let records = all(resource, title, &record.namespace);
                let records = verbs.map(|verb| on(verb, &records));
                records.into_iter().chain(besides.iter().map(|(verb, it)| on(verb, it))).collect()
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn command(&self, context: &str, program: String) -> Command {
        let (name, namespace) = (self.name().to_owned(), self.namespace());
        let words = |all: &[&str]| all.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
        let helm = ["--kube-context", context, "-n", namespace];
        let argocd = ["--app-namespace", namespace, "--core", "--kube-context", context];
        let (unset, set, words) = match self {
            Self::Sync(_) => {
                (NOT_ARGOCDS, None, [words(&["app", "sync", &name]), words(&argocd)].concat())
            }
            Self::RollBack(_, entry) => {
                let does = words(&["app", "rollback", &name, &entry.to_string()]);
                (NOT_ARGOCDS, None, [does, words(&argocd)].concat())
            }
            Self::WithSource(place) => {
                let kind = overterm_kube_gitops::object::Role::of_kind(&place.kind);
                let kind = kind.and_then(|it| it.flux()).unwrap_or_default();
                let line = ["reconcile", kind, &name, "--with-source", "--context", context, "-n"];
                (&[][..], None, [words(&line), words(&[namespace])].concat())
            }
            Self::Release(record, what) => {
                let does = match what {
                    OfRelease::RollBack(to) => words(&["rollback", &name, &to.to_string()]),
                    OfRelease::Uninstall => words(&["uninstall", &name]),
                };
                (NOT_HELMS, driver(record), [does, words(&helm)].concat())
            }
            Self::Upgrade(it) => {
                // The chart's own values with the person's over them, as it was rendered:
                // `--reuse-values` would keep those of the chart before.
                let path = it.chart.path().unwrap_or_default();
                let does = words(&["upgrade", &name, path, "--reset-then-reuse-values"]);
                (NOT_HELMS, driver(&it.record), [does, words(&helm)].concat())
            }
        };
        Command { program, unset, set, words }
    }
}

impl Command {
    /// As `shell` takes it. None where it has no way to write one of the words.
    pub fn line(&self, shell: Shell) -> Option<String> {
        let is_plain = self.unset.is_empty() && self.set.is_none();
        if let Shell::PowerShell { .. } = shell {
            // It has no `env`: they are gone from this tab, which is there for this.
            let gone = self.unset.iter().map(|it| format!("Env:{it}")).collect::<Vec<_>>();
            let gone = match gone.is_empty() {
                true => String::new(),
                false => format!("Remove-Item {} -ErrorAction SilentlyContinue; ", gone.join(", ")),
            };
            let set = self.set.as_slice();
            // A word in quotes is a text there, unless it is called.
            let program = format!("& {}", shell.word(&self.program)?);
            return Some(gone + &shell.line(set, &program, &self.words)?);
        }
        if is_plain {
            return shell.line(&[], &shell.word(&self.program)?, &self.words);
        }
        let unset = self.unset.iter().flat_map(|it| ["-u".to_owned(), (*it).to_owned()]);
        let set = self.set.iter().map(|(name, value)| format!("{name}={value}"));
        let program = [self.program.clone()];
        let words: Vec<_> =
            unset.chain(set).chain(program).chain(self.words.iter().cloned()).collect();
        shell.line(&[], "env", &words)
    }

    /// As it is said in a question.
    fn shown(&self) -> String {
        let shell =
            if cfg!(windows) { Shell::PowerShell { is_windows_own: false } } else { Shell::Posix };
        self.line(shell).unwrap_or_else(|| self.words.join(" "))
    }
}

/// Which store was looked at, whatever the shell says.
fn driver(record: &Record) -> Option<(&'static str, &'static str)> {
    let driver = match record.storage {
        Storage::Secrets => "secret",
        Storage::ConfigMaps => "configmap",
    };
    Some(("HELM_DRIVER", driver))
}

const IN_CONFIG_MAPS: &str =
    "Its records are ConfigMaps, so helm is told so (HELM_DRIVER=configmap).";

fn said(text: &str) -> String {
    masking::excerpt(text, LONG)
}

/// `5d0c1e2 · 1.4.2`, one for each source.
pub fn shown(revisions: &[String]) -> String {
    let all: Vec<_> = revisions.iter().map(|it| said(&revision::shown(it))).collect();
    all.join(" · ")
}

/// What is under way, as far as its newest record says.
fn pending(history: &[Revision]) -> Option<String> {
    let (_, _, status) = history.first().filter(|it| it.2.starts_with("pending-"))?;
    let status = said(status);
    Some(format!("Its newest revision is {status}: another helm may be at it just now."))
}

impl Running {
    pub fn context(&self) -> &Context {
        &self.context
    }

    /// The namespace that it is done in.
    pub fn namespace(&self) -> &str {
        self.runs.namespace()
    }

    /// The one its tab is in: `argocd` takes Argo CD's own from there.
    pub fn pinned_to(&self) -> &str {
        match &self.found {
            Found::Application { home, .. } => home,
            _ => self.namespace(),
        }
    }

    /// What is typed before it is done, where the context is marked as production.
    pub fn wants_the_name(&self) -> Option<&str> {
        self.context.is_as_production().then(|| self.runs.name())
    }

    /// Whether nothing brings back what it takes away.
    pub fn is_grave(&self) -> bool {
        matches!(self.runs, Runs::Release(_, OfRelease::Uninstall))
    }

    pub fn spoken(&self) -> String {
        self.runs.spoken()
    }

    /// The person said yes to it. **For the answer to the question and for nothing else.**
    pub fn person_agreed(self) -> Agreed {
        Agreed(self)
    }

    pub fn question(&self) -> Question {
        let object = self.spoken();
        let title = self.context.title();
        let (title_is, mut lines, button) = match (&self.runs, &self.found) {
            (Runs::Sync(_), Found::Application { home, .. }) => (
                format!("Sync {object}?"),
                vec![
                    "argocd applies what its source says now — pruning what it is set to prune, \
                     running its hooks — and the tab shows it as it goes."
                        .to_owned(),
                    self.in_core_mode(home),
                ],
                "Sync in a Tab",
            ),
            (Runs::RollBack(_, entry), Found::Application { home, entry: revisions, .. }) => {
                let has = revisions.as_deref().map(shown).filter(|it| !it.is_empty());
                let has = has.map(|it| format!(" ({it})")).unwrap_or_default();
                (
                    format!("Roll back {object} to history entry {entry}{has}?"),
                    vec![
                        "argocd syncs what that entry deployed again, as argocd app rollback does \
                         — its hooks run and what it prunes goes, as a sync's — and the tab shows \
                         it as it goes. Auto-sync is off, so it stays there until the next sync."
                            .to_owned(),
                        self.in_core_mode(home),
                    ],
                    "Roll Back in a Tab",
                )
            }
            (Runs::WithSource(_), Found::Flux { sources, .. }) => {
                let sources: Vec<_> = sources.iter().map(spoken).collect();
                (
                    format!("Reconcile {object} with its source?"),
                    vec![format!(
                        "flux fetches its source again ({}), then reconciles it, and the tab \
                         shows each as flux waits for it.",
                        sources.join(", then ")
                    )],
                    "Reconcile in a Tab",
                )
            }
            (Runs::Release(record, what), Found::Release(history)) => {
                let newest = history.first();
                let at = newest.map_or(0, |it| it.0);
                let (title, does, button) = match what {
                    OfRelease::RollBack(to) => (
                        format!("Roll back {object} to revision {to}?"),
                        format!(
                            "helm makes revision {} from revision {to}'s chart and values (it is \
                             at {at} now): the resources go back to what revision {to} had, hooks \
                             run, and helm history keeps both.",
                            at + 1
                        ),
                        "Roll Back in a Tab",
                    ),
                    OfRelease::Uninstall => (
                        format!("Uninstall {object}?"),
                        format!(
                            "helm deletes every resource the release made, runs its delete hooks, \
                             and deletes its history ({} revision{}): it can't be rolled back \
                             after.",
                            history.len(),
                            if history.len() == 1 { "" } else { "s" }
                        ),
                        "Uninstall in a Tab",
                    ),
                };
                let mut lines = vec![does];
                lines.extend(pending(history));
                if record.storage == Storage::ConfigMaps {
                    lines.push(IN_CONFIG_MAPS.into());
                }
                (title, lines, button)
            }
            (Runs::Upgrade(it), Found::Chart(history, _)) => {
                let (from, called) = (it.revision(), said(&it.called));
                let mut lines = vec![
                    format!(
                        "helm makes revision {} from the checkout's chart ({called}) with \
                         revision {from}'s values over its defaults, and rolls the resources out \
                         to it; its hooks run, and helm history keeps both, so it can be rolled \
                         back.",
                        from + 1
                    ),
                    it.differs.said(),
                ];
                lines.extend(pending(history));
                if it.record.storage == Storage::ConfigMaps {
                    lines.push(IN_CONFIG_MAPS.into());
                }
                let title = format!("Upgrade {object} from the checkout's chart?");
                (title, lines, "Upgrade in a Tab")
            }
            // Nothing reads one as another.
            _ => (format!("Run it for {object}?"), Vec::new(), "Run in a Tab"),
        };
        lines.push(format!("Runs in a new tab pinned to {title}: {}", self.command.shown()));
        lines.extend(self.notes.iter().cloned());
        Question { title: title_is, lines, button }
    }

    fn in_core_mode(&self, home: &str) -> String {
        format!(
            "In core mode it reaches {} by the context, not an Argo CD server it may be signed in \
             to, and reads Argo CD's settings in namespace {home}, the tab's.",
            self.context.title()
        )
    }
}

impl Agreed {
    pub(crate) fn to(self) -> Running {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_nowhere_else() {
        let place = |group, resource, title, namespace, name| {
            Place::new(Kind::new(group, "v1", resource, true), title, Some(namespace), name)
        };
        let app = place("argoproj.io", "applications", "Application", "team-a", "it's");
        let line = |runs: &Runs, shell| {
            runs.command("fake dev", runs.tool().name().into()).line(Shell::named(shell).unwrap())
        };
        assert_eq!(
            line(&Runs::Sync(app.clone()), "zsh").unwrap(),
            r"env -u ARGOCD_SERVER -u ARGOCD_AUTH_TOKEN -u ARGOCD_OPTS argocd app sync 'it'\''s' --app-namespace team-a --core --kube-context 'fake dev'"
        );
        let back = line(&Runs::RollBack(app, 7), "fish").unwrap();
        assert!(back.contains(r"argocd app rollback 'it\'s' 7 --app-namespace team-a --core"));
        let shop =
            place("kustomize.toolkit.fluxcd.io", "kustomizations", "", "flux-system", "shop");
        assert_eq!(
            line(&Runs::WithSource(shop), "bash").unwrap(),
            "flux reconcile kustomization shop --with-source --context 'fake dev' -n flux-system"
        );
        let record = Record {
            storage: Storage::ConfigMaps,
            namespace: "shop".into(),
            object: "sh.helm.release.v1.web.v3".into(),
            release: "web".into(),
            revision: 3,
            status: "deployed".into(),
            updated: None,
        };
        let back = Runs::Release(record.clone(), OfRelease::RollBack(1));
        let said = line(&back, "zsh").unwrap();
        assert!(said.starts_with("env -u HELM_KUBEAPISERVER -u HELM_KUBETOKEN "), "{said}");
        let ends = "HELM_DRIVER=configmap helm rollback web 1 --kube-context 'fake dev' -n shop";
        assert!(said.ends_with(ends), "{said}");
        // Windows' shells have no `env`.
        let gone = Runs::Release(record, OfRelease::Uninstall);
        let said = line(&gone, "pwsh").unwrap();
        assert!(said.starts_with("Remove-Item Env:HELM_KUBEAPISERVER, Env:HELM_KUBETOKEN"));
        let ends = "-ErrorAction SilentlyContinue; $env:HELM_DRIVER = 'configmap'; & 'helm' \
                    'uninstall' 'web' '--kube-context' 'fake dev' '-n' 'shop'";
        assert!(said.ends_with(ends), "{said}");
    }

    #[test]
    fn a_release_has_a_name_that_is_no_option() {
        for it in ["web", "a.vip", "web-2", &"a".repeat(53)] {
            assert!(is_release(it), "{it}");
        }
        for it in ["", "-x", "--kubeconfig=x", "Web", "a..b", "a-", "a b", &"a".repeat(54), "ş"] {
            assert!(!is_release(it), "{it}");
        }
    }
}
