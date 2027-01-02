//! A checkout tied to what it deploys: a context, a namespace, and maybe a release, a label
//! and the workloads. A person says it, once; it is kept in a file of Overterm's own and
//! never in the repository.
//!
//! What is offered before anybody said it is what the page points at and what the
//! checkout's own files name. It is offered only where that is plain, and never taken for
//! an answer.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::health::Kind;
use crate::tracking::{is_label, is_name};

/// How the shipped app writes them too: a newer file isn't ours to read.
const VERSION: u64 = 1;

/// What a checkout deploys. [`cleaned`](Self::cleaned) before it is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Binding {
    /// Its top, by its real path.
    pub checkout: String,
    pub context: String,
    pub namespace: String,
    /// What its chart is installed as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    /// Labels that pick the checkout's own in the namespace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    /// `deploy/web`, `sts/db`, `ds/agent`; none for all that the labels pick.
    pub workloads: Vec<String>,
}

/// `fake-dev · shop · release web`.
impl fmt::Display for Binding {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} · {}", self.context, self.namespace)?;
        self.release.iter().try_for_each(|it| write!(f, " · release {it}"))
    }
}

/// The kinds that can be bound, as `kubectl` calls them for short.
pub const KINDS: [(Kind, &str); 3] =
    [(Kind::Deployment, "deploy"), (Kind::StatefulSet, "sts"), (Kind::DaemonSet, "ds")];

/// `deploy/web`; `None` of a kind that can't be bound.
pub fn workload(kind: &Kind, name: &str) -> Option<String> {
    let (_, short) = KINDS.iter().find(|it| it.0 == *kind)?;
    is_name(name).then(|| format!("{short}/{name}"))
}

/// What a person typed for one: `Deployment/web`, `sts/db`.
fn typed(text: &str) -> Option<String> {
    let (kind, name) = text.trim().split_once('/')?;
    let kind = kind.to_lowercase();
    let is_it = |(of, short): &&(Kind, &str)| {
        let whole = of.name().to_lowercase();
        kind == *short || kind == whole || kind == whole.clone() + "s" || kind == whole + "s.apps"
    };
    workload(&KINDS.iter().find(is_it)?.0, name)
}

impl Binding {
    /// Without what is empty or none; an error says what is still missing.
    pub fn cleaned(self) -> Result<Self, String> {
        let trimmed = |text: String| Some(text.trim().to_owned()).filter(|it| !it.is_empty());
        let both = trimmed(self.context).zip(trimmed(self.namespace));
        let Some((context, namespace)) = both else {
            return Err("A binding needs a context and a namespace.".into());
        };
        if !is_label(&namespace) {
            return Err(format!("“{namespace}” can't be a namespace's name."));
        }
        let mut workloads = Vec::new();
        for text in self.workloads.iter().filter(|it| !it.trim().is_empty()) {
            let Some(said) = typed(text) else {
                return Err(format!(
                    "“{}” is no workload: deploy/web, sts/db or ds/agent.",
                    text.trim()
                ));
            };
            if !workloads.contains(&said) {
                workloads.push(said);
            }
        }
        let (release, selector) = (self.release.and_then(trimmed), self.selector.and_then(trimmed));
        Ok(Self { checkout: self.checkout, context, namespace, release, selector, workloads })
    }

    /// Whether this workload is one of them.
    pub fn has(&self, kind: &Kind, name: &str) -> bool {
        self.workloads.is_empty()
            || workload(kind, name).is_some_and(|it| self.workloads.contains(&it))
    }

    /// Whether a pod of this name may be one of theirs: a workload's pods are called as it
    /// is, with more after that.
    pub fn may_have_pod(&self, name: &str) -> bool {
        self.workloads.is_empty()
            || self
                .workloads
                .iter()
                .filter_map(|it| it.split_once('/'))
                .any(|(_, of)| name.strip_prefix(of).is_some_and(|rest| rest.starts_with('-')))
    }

    /// Whether one of this kind was named: a DaemonSet is looked for only then.
    pub fn names(&self, kind: &Kind) -> bool {
        let short = KINDS.iter().find(|it| it.0 == *kind).map(|it| it.1);
        let mut kinds = self.workloads.iter().filter_map(|it| it.split_once('/'));
        kinds.any(|(it, _)| Some(it) == short)
    }
}

/// All of them, by their checkouts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bindings(BTreeMap<String, Binding>);

#[derive(Serialize, Deserialize)]
struct File {
    version: u64,
    bindings: Vec<Value>,
}

impl Bindings {
    /// An error for a file that isn't one of these: it is somebody's, and not empty. One
    /// binding that says nothing is left out by itself.
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let file: File = serde_json::from_slice(bytes).map_err(|it| it.to_string())?;
        if file.version > VERSION {
            return Err(format!("it is of a newer Overterm (version {})", file.version));
        }
        let all = file.bindings.into_iter();
        let all = all.filter_map(|it| serde_json::from_value::<Binding>(it).ok()?.cleaned().ok());
        let all = all.filter(|it| !it.checkout.is_empty());
        Ok(Self(all.map(|it| (it.checkout.clone(), it)).collect()))
    }

    pub fn written(&self) -> Vec<u8> {
        let all = self.0.values().map(|it| serde_json::to_value(it).expect("plain text"));
        let file = File { version: VERSION, bindings: all.collect() };
        serde_json::to_vec_pretty(&file).expect("plain text")
    }

    pub fn of(&self, checkout: &str) -> Option<&Binding> {
        self.0.get(checkout)
    }

    /// The checkouts that are bound to a context, whatever the namespace.
    pub fn on<'a>(&'a self, context: &'a str) -> impl Iterator<Item = &'a str> {
        let all = self.0.values().filter(move |it| it.context == context);
        all.map(|it| it.checkout.as_str())
    }

    /// Each of these says whether anything is another.
    pub fn bind(&mut self, binding: Binding) -> bool {
        self.0.insert(binding.checkout.clone(), binding.clone()).as_ref() != Some(&binding)
    }

    pub fn unbind(&mut self, checkout: &str) -> bool {
        self.0.remove(checkout).is_some()
    }
}

/// How the page came to the context it is on, or would open on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// It is kubeconfig's current one.
    Current,
    /// Somebody picked it on the page.
    Page,
    /// No current one is named.
    First,
}

/// Where the page points while nothing is bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub context: String,
    /// The one its context opens in.
    pub namespace: Option<String>,
    /// Marked so by a person, or nobody can say.
    pub is_production: bool,
    pub from: From,
}

impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let named =
            format!("{}{}", self.context, if self.is_production { " (production)" } else { "" });
        match self.from {
            From::Current => write!(
                f,
                "Not bound — the Kubernetes page follows kubeconfig's current context, {named}."
            ),
            From::Page => write!(
                f,
                "Not bound — the Kubernetes page is on {named}, not kubeconfig's current context."
            ),
            From::First => write!(
                f,
                "Not bound — kubeconfig names no current context; the Kubernetes page opens on \
                 {named}."
            ),
        }
    }
}

/// How many namespaces are named where there are more.
const NAMED: usize = 3;

impl Point {
    /// The one binding that is plain, or why there is none. `files`: the namespaces that the
    /// checkout's files name. `known`: the context's, where somebody has listed them.
    pub fn suggested(&self, files: &[String], known: Option<&[String]>) -> Result<String, String> {
        if files.len() > 1 {
            let more = if files.len() > NAMED { "…" } else { "" };
            let shown = files[..files.len().min(NAMED)].join(", ") + more;
            return Err(format!(
                "The files name {} namespaces ({shown}): choose one.",
                files.len()
            ));
        }
        let Some(namespace) = files.first().or(self.namespace.as_ref()) else {
            let context = &self.context;
            return Err(format!("Neither the files nor {context} name a namespace: choose one."));
        };
        if known.is_some_and(|it| !it.is_empty() && !it.contains(namespace)) {
            let whose = if files.is_empty() { "The context's" } else { "The files'" };
            return Err(format!(
                "{whose} namespace {namespace} isn't on {}: choose one.",
                self.context
            ));
        }
        Ok(namespace.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> Binding {
        Binding {
            checkout: "/work/shop".into(),
            context: " fake-dev ".into(),
            namespace: "shop".into(),
            release: Some(" ".into()),
            selector: Some("app.kubernetes.io/part-of=shop ".into()),
            workloads: ["Deployment/web", "deploy/web", "sts/db", " "].map(Into::into).into(),
        }
    }

    #[test]
    fn it_is_kept_without_what_says_nothing() {
        let clean = binding().cleaned().unwrap();
        assert_eq!(clean.to_string(), "fake-dev · shop");
        assert_eq!((clean.release.as_deref(), clean.workloads.len()), (None, 2));
        assert_eq!(clean.selector.as_deref(), Some("app.kubernetes.io/part-of=shop"));
        assert!(clean.has(&Kind::Deployment, "web") && !clean.has(&Kind::Deployment, "db"));
        assert!(!clean.has(&Kind::Rollout, "web") && !clean.names(&Kind::DaemonSet));
        assert!(clean.may_have_pod("web-7f9-x") && clean.may_have_pod("db-0"));
        assert!(!clean.may_have_pod("website-1") && !clean.may_have_pod("web"));
        let all = Binding { workloads: Vec::new(), ..clean };
        assert!(all.has(&Kind::DaemonSet, "agent") && all.may_have_pod("anything"));
    }

    #[test]
    fn what_is_wrong_with_it_is_said() {
        let said = |it: Binding| it.cleaned().unwrap_err();
        assert!(said(Binding { context: "".into(), ..binding() }).contains("a context"));
        assert!(said(Binding { namespace: "a/b".into(), ..binding() }).contains("a/b"));
        let odd = Binding { workloads: vec!["cm/settings".into()], ..binding() };
        assert!(said(odd).contains("cm/settings"));
    }

    #[test]
    fn the_file_comes_back_and_a_strange_one_is_no_empty_one() {
        let mut all = Bindings::default();
        let clean = binding().cleaned().unwrap();
        assert!(all.bind(clean.clone()) && !all.bind(clean.clone()));
        let mut again = Bindings::read(&all.written()).unwrap();
        assert_eq!((&again, again.of("/work/shop")), (&all, Some(&clean)));
        assert!(again.unbind("/work/shop") && !again.unbind("/work/shop"));

        // As the shipped app writes it, and one entry that nobody can read.
        let theirs = r#"{"version": 1, "bindings": [{"checkout": "/work/a", "context": "dev",
            "namespace": "a", "workloads": []}, 3, {"checkout": "/b", "context": ""}]}"#;
        let theirs = Bindings::read(theirs.as_bytes()).unwrap();
        assert_eq!(theirs.0.len(), 1);
        assert!(Bindings::read(b"{").is_err());
        let newer = br#"{"version": 2, "bindings": []}"#;
        assert!(Bindings::read(newer).unwrap_err().contains("newer"));
    }

    #[test]
    fn only_what_is_plain_is_offered() {
        let point = |namespace: Option<&str>, from| Point {
            context: "fake-prod".into(),
            namespace: namespace.map(Into::into),
            is_production: true,
            from,
        };
        let on = point(Some("shop"), From::Current);
        assert!(on.to_string().ends_with("current context, fake-prod (production)."));
        let names = |all: &[&str]| all.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
        assert_eq!(on.suggested(&[], None).as_deref(), Ok("shop"));
        assert_eq!(on.suggested(&names(&["pay"]), None).as_deref(), Ok("pay"));
        let four = on.suggested(&names(&["a", "b", "c", "d"]), None).unwrap_err();
        assert_eq!(four, "The files name 4 namespaces (a, b, c…): choose one.");
        let none = point(None, From::First).suggested(&[], None).unwrap_err();
        assert!(none.starts_with("Neither the files nor fake-prod"));
        let known = names(&["shop"]);
        assert!(on.suggested(&names(&["pay"]), Some(&known)).unwrap_err().contains("isn't on"));
        // Nothing was listed: that says nothing.
        assert!(on.suggested(&names(&["pay"]), Some(&[])).is_ok());
    }
}
