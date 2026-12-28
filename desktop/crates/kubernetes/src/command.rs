//! `:`, k9s's way to go somewhere: `<kind>[ <namespace>][ /<filter>][ <label=value,…>][
//! @<context>]`, or `ctx` and `ns` with a name or without one.

use overterm_kube_gitops::object::Tool;

use crate::catalog::{Catalog, Fits};

/// What was typed, taken apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Command {
    /// The first word, in small letters.
    pub target: String,
    pub namespace: Option<String>,
    pub is_everywhere: bool,
    pub labels: Option<String>,
    pub context: Option<String>,
    pub filter: Option<String>,
}

/// What it asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    Kind(String),
    /// Without a name: the picker.
    Context(Option<String>),
    Namespace(Option<String>),
    Everywhere,
    /// Of one of the two, or of both.
    GitOps(Option<Tool>),
}

const GITOPS: [(&str, Option<Tool>); 4] = [
    ("gitops", None),
    ("argo", Some(Tool::ArgoCd)),
    ("argocd", Some(Tool::ArgoCd)),
    ("flux", Some(Tool::Flux)),
];
const CONTEXT: [&str; 3] = ["ctx", "context", "contexts"];

/// `app=web`, `env!=prod`. A filter's `label:app=web` is the filter's.
fn is_labels(word: &str) -> bool {
    word.contains('=') && !word.contains(':') && !word.starts_with('/')
}

impl Command {
    /// The filter begins at a word with a `/` before it and goes on to the next label or
    /// context, for its own words have a `:`.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let mut words = text.strip_prefix(':').unwrap_or(text).split_whitespace();
        let first = words.next()?;
        if first.contains('=') || first.starts_with(['@', '/']) {
            return None;
        }
        let mut command = Self { target: first.to_lowercase(), ..Self::default() };
        let mut filter: Option<Vec<&str>> = None;
        let mut had_filter = false;
        for word in words {
            if let Some(name) = word.strip_prefix('@') {
                if name.is_empty() || command.context.is_some() {
                    return None;
                }
                command.context = Some(name.to_owned());
                command.ends(&mut filter);
            } else if is_labels(word) {
                command.labels = Some(match command.labels.take() {
                    Some(before) => format!("{before},{word}"),
                    None => word.to_owned(),
                });
                command.ends(&mut filter);
            } else if let Some(filter) = &mut filter {
                filter.push(word);
            } else if let Some(rest) = word.strip_prefix('/') {
                if had_filter {
                    return None;
                }
                had_filter = true;
                filter = Some(if rest.is_empty() { vec![] } else { vec![rest] });
            } else if word == "-A" || word.eq_ignore_ascii_case("all") {
                command.is_everywhere = true;
            } else if command.namespace.is_none() {
                command.namespace = Some(word.to_owned());
            } else {
                return None;
            }
        }
        command.ends(&mut filter);
        Some(command)
    }

    fn ends(&mut self, filter: &mut Option<Vec<&str>>) {
        if let Some(words) = filter.take().filter(|words| !words.is_empty()) {
            self.filter = Some(words.join(" "));
        }
    }

    pub fn does(&self) -> Does {
        match &*self.target {
            it if CONTEXT.contains(&it) => {
                Does::Context(self.namespace.clone().or_else(|| self.context.clone()))
            }
            "ns" if self.is_everywhere => Does::Everywhere,
            "ns" => Does::Namespace(self.namespace.clone()),
            kind => match GITOPS.iter().find(|it| it.0 == kind) {
                Some((_, tool)) => Does::GitOps(*tool),
                None => Does::Kind(kind.to_owned()),
            },
        }
    }
}

/// What the word that is being typed may become.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub text: String,
    pub detail: String,
}

/// More of them nobody reads.
const MOST: usize = 8;

const COMMANDS: [(&str, &str); 3] = [
    ("ctx", "Switch context"),
    ("ns", "Switch namespace"),
    ("gitops", "GitOps: Argo CD and Flux  g"),
];

/// What can be named in the bar.
#[derive(Clone, Copy)]
pub struct Named<'a> {
    pub catalog: &'a Catalog,
    pub namespaces: &'a [String],
    pub contexts: &'a [String],
}

/// The word that is being typed, and where it begins; `None` behind a blank and in a
/// filter. A context can be named behind one.
fn word(text: &str) -> Option<(usize, &str)> {
    let start = text
        .rfind(char::is_whitespace)
        .map_or(0, |at| at + text[at..].chars().next().map_or(0, char::len_utf8));
    let word = &text[start..];
    let is_filter = text.contains('/') && !word.starts_with('@');
    ((start == 0 || !word.is_empty()) && !is_filter).then_some((start, word))
}

impl Named<'_> {
    /// What the word at the end of `text` may become, best first.
    pub fn completions(&self, text: &str) -> Vec<Completion> {
        let Some((start, word)) = word(text) else { return Vec::new() };
        let typed = word.to_lowercase();
        let of = |text: &str, detail: &str| Completion { text: text.into(), detail: detail.into() };
        if text[..start].trim().is_empty() {
            return self.kinds(&typed);
        }
        if let Some(name) = typed.strip_prefix('@') {
            let found = self.contexts.iter().filter(|it| it.to_lowercase().contains(name));
            return found.take(MOST).map(|it| of(&format!("@{it}"), "Context")).collect();
        }
        if typed.contains('=') || typed == "-a" {
            return Vec::new();
        }
        let begins = self.namespaces.iter().filter(|it| it.starts_with(&typed));
        let within = self.namespaces.iter().filter(|it| !it.starts_with(&typed));
        let found = begins.chain(within.filter(|it| it.contains(&typed)));
        found.take(MOST).map(|it| of(it, "Namespace")).collect()
    }

    fn kinds(&self, typed: &str) -> Vec<Completion> {
        let mut found: Vec<(Fits, Completion)> = Vec::new();
        for (name, detail) in COMMANDS {
            if name.starts_with(typed) {
                let fits =
                    if typed.is_empty() || name == typed { Fits::Whole } else { Fits::Begins };
                found.push((fits, Completion { text: name.into(), detail: detail.into() }));
            }
        }
        for (fits, it) in self.catalog.named_as(typed) {
            let kind = it.kind();
            // One of two that share a plural could never be picked by it.
            let has_it = |other: &&crate::catalog::Offered| other.kind().resource == kind.resource;
            let is_shared = self.catalog.iter().filter(has_it).count() > 1;
            let text = if is_shared { kind.to_string() } else { kind.resource.clone() };
            let short = it.served.short.first().map(|it| format!(" · {it}")).unwrap_or_default();
            let group = if kind.group.is_empty() { "" } else { "/" };
            let version = format!("{}{group}{}", kind.group, kind.version);
            found.push((
                fits,
                Completion { text, detail: format!("{}{short} · {version}", it.title) },
            ));
        }
        found.sort_by_key(|(fits, _)| *fits);
        found.into_iter().map(|(_, it)| it).take(MOST).collect()
    }

    /// The text with its last word completed.
    pub fn complete(text: &str, with: &Completion) -> String {
        match word(text) {
            Some((start, _)) => format!("{}{}", &text[..start], with.text),
            None => text.to_owned(),
        }
    }

    /// What Return runs: the word completed first, where it isn't a whole name by itself.
    pub fn entered(&self, text: &str, chosen: Option<&Completion>) -> Option<Command> {
        let Some((start, word)) = word(text).filter(|(_, word)| !word.is_empty()) else {
            return Command::read(text);
        };
        let typed = word.to_lowercase();
        let is_command = |it: &&str| **it == typed;
        let is_whole = text[..start].trim().is_empty()
            && (CONTEXT.iter().chain(GITOPS.iter().map(|it| &it.0)).chain(&["ns"]).any(is_command)
                || self.catalog.named_as(&typed).first().is_some_and(|it| it.0 == Fits::Whole));
        match chosen.filter(|it| !is_whole && it.text.to_lowercase() != typed) {
            Some(chosen) => Command::read(&Self::complete(text, chosen)),
            None => Command::read(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::catalog;

    fn read(text: &str) -> Command {
        Command::read(text).unwrap()
    }

    #[test]
    fn a_line_is_taken_apart() {
        let all = read(":po shop /status:running web app=web,tier=fe @fake-dev");
        let some = |text: &str| Some(text.to_owned());
        let wanted = Command {
            target: "po".into(),
            namespace: some("shop"),
            is_everywhere: false,
            labels: some("app=web,tier=fe"),
            context: some("fake-dev"),
            filter: some("status:running web"),
        };
        assert_eq!(all, wanted);
        assert_eq!(read("svc /label:app=web").filter, some("label:app=web"));
        assert!(read("deploy ALL").is_everywhere && read("deploy -A").is_everywhere);
        for wrong in ["", ":", "@fake", "/web", "a=b", "po a b", "po @", "po @a @b", "po /a @b /c"]
        {
            assert_eq!(Command::read(wrong), None, "{wrong}");
        }
        let does = ["ctx fake", "ctx", "ns shop", "ns", "ns all", "flux", "po"];
        let does = does.map(|it| read(it).does());
        let wanted = [
            Does::Context(some("fake")),
            Does::Context(None),
            Does::Namespace(some("shop")),
            Does::Namespace(None),
            Does::Everywhere,
            Does::GitOps(Some(Tool::Flux)),
            Does::Kind("po".into()),
        ];
        assert_eq!(does, wanted);
    }

    #[test]
    fn a_word_is_completed() {
        let catalog = catalog();
        let names = |all: &[&str]| all.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
        let (namespaces, contexts) = (names(&["api-shop", "shop"]), names(&["fake-dev", "kind"]));
        let named = Named { catalog: &catalog, namespaces: &namespaces, contexts: &contexts };
        let texts = |text: &str| -> Vec<String> {
            named.completions(text).into_iter().map(|it| it.text).collect()
        };
        assert_eq!(texts("po")[0], "pods");
        assert_eq!(texts("po sho"), ["shop", "api-shop"]);
        assert_eq!(texts("po /web @FA"), ["@fake-dev"]);
        assert_eq!(texts("po /we"), [""; 0]);
        assert_eq!(texts("po "), [""; 0]);
        assert_eq!(texts("")[..2], ["ctx", "ns"]);
        // Return completes what isn't a name yet, and leaves what is one.
        let enter = |text: &str| {
            let first = named.completions(text).into_iter().next();
            named.entered(text, first.as_ref()).unwrap()
        };
        assert_eq!(enter("depl").target, "deployments");
        assert_eq!(enter("po").target, "po");
        assert_eq!(enter("po sh").namespace.as_deref(), Some("shop"));
        assert_eq!(enter("ns").does(), Does::Namespace(None));
    }

    #[test]
    fn nothing_typed_is_too_strange() {
        let catalog = Catalog::default();
        let named = Named { catalog: &catalog, namespaces: &[], contexts: &[] };
        for text in ["\u{2003}", "é\u{2003}ü", "@", "/ @", "ns\u{a0}İ", "ß=", ": :"] {
            let first = named.completions(text).into_iter().next();
            let _ = named.entered(text, first.as_ref());
        }
    }
}
