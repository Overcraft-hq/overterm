//! The releases of some namespaces, or of all: each list of records asked for once, a page
//! after the other.

use std::collections::VecDeque;

use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};

use super::{PAGE, Record, Release, Storage, records, releases};
use crate::log::answered;

/// So many are asked at once.
const AT_ONCE: usize = 4;
/// Of one list no more than so many pages: records are kept by the ten a release.
const PAGES: usize = 20;

/// What was found, and what wasn't read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub releases: Vec<Release>,
    /// Secrets can't be listed by this person, and that is where Helm keeps them.
    pub refused: Option<String>,
    /// A sentence for each list that failed or was cut.
    pub notes: Vec<String>,
}

struct Page {
    storage: Storage,
    namespace: Option<String>,
    /// How many came before it, and where they ended.
    at: usize,
    next: Option<String>,
}

pub struct Reads {
    scope: Scope,
    waits: VecDeque<Page>,
    out: Vec<(Request, Page)>,
    last: Request,
    records: Vec<Record>,
    is_refused: bool,
    notes: Vec<String>,
    found: Option<Found>,
}

impl Reads {
    pub fn new(scope: Scope) -> Self {
        let kind = |all| Kind::new("", "v1", all, true);
        let of = [(Storage::Secrets, kind("secrets")), (Storage::ConfigMaps, kind("configmaps"))];
        let mut waits = VecDeque::new();
        for (storage, kind) in &of {
            for namespace in scope.reads(kind) {
                let namespace = namespace.map(Into::into);
                waits.push_back(Page { storage: *storage, namespace, at: 0, next: None });
            }
        }
        Self {
            scope,
            waits,
            out: Vec::new(),
            last: Request::default(),
            records: Vec::new(),
            is_refused: false,
            notes: Vec::new(),
            found: None,
        }
    }

    /// `None` until all of it was read.
    pub fn found(&self) -> Option<&Found> {
        self.found.as_ref()
    }

    pub fn next(&mut self, _: Now) -> Option<Step> {
        let page = self.waits.pop_front_if(|_| self.out.len() < AT_ONCE)?;
        let ask = page.storage.ask(page.namespace.as_deref(), page.next.as_deref());
        self.last = self.last.after();
        self.out.push((self.last, page));
        Some(Step::Ask { request: self.last, ask, streams: false })
    }

    pub fn heard(&mut self, request: Request, heard: Heard, _: Now) {
        let Some(at) = self.out.iter().position(|it| it.0 == request) else { return };
        let page = self.out.swap_remove(at).1;
        match answered(heard) {
            Ok(answer) => self.came(page, answer),
            Err(why) => self.failed(&page, &why),
        }
        if self.out.is_empty() && self.waits.is_empty() {
            let refused = self.is_refused.then(|| {
                let place = match () {
                    () if self.scope.is_all() => "across all namespaces".into(),
                    () => format!("in {}", self.scope.title()),
                };
                format!(
                    "Releases can't be read here: this user can't list Secrets {place}, and \
                     Helm keeps its releases in them. helm in a terminal reads them with your \
                     own credentials."
                )
            });
            let releases = releases(std::mem::take(&mut self.records));
            let notes = std::mem::take(&mut self.notes);
            self.found = Some(Found { releases, refused, notes });
        }
    }

    fn came(&mut self, page: Page, answer: &[u8]) {
        let place = place(&page);
        let Some((records, next)) = records(answer, page.storage) else {
            let kept = page.storage.said();
            self.notes.push(format!(
                "Releases kept in {kept}s couldn't be read{place}: the answer is no list."
            ));
            return;
        };
        let scope = &self.scope;
        self.records.extend(records.into_iter().filter(|it| scope.includes(Some(&it.namespace))));
        let Some(next) = next else { return };
        let at = page.at + 1;
        if at < PAGES {
            self.waits.push_back(Page { at, next: Some(next), ..page });
        } else {
            let (most, kept) = (PAGES * PAGE, page.storage.said());
            self.notes.push(format!(
                "More than {most} records of releases in {kept}s{place}: the others aren't here."
            ));
        }
    }

    fn failed(&mut self, page: &Page, why: &Status) {
        if why.is_forbidden() {
            // Few keep them in ConfigMaps, so that nobody misses those.
            self.is_refused |= page.storage == Storage::Secrets;
            return;
        }
        let (kept, place) = (page.storage.said(), place(page));
        self.notes
            .push(format!("Releases kept in {kept}s couldn't be listed{place}: {}", why.message));
    }
}

fn place(page: &Page) -> String {
    page.namespace.iter().map(|it| format!(" in {it}")).collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::*;

    const NOW: Now = Now { since: Duration::ZERO, clock: 0 };

    fn record(name: &str, namespace: &str) -> Value {
        json!({ "metadata": { "name": name, "namespace": namespace } })
    }

    fn list(items: &[Value], next: &str) -> Value {
        json!({ "metadata": { "continue": next }, "items": items })
    }

    /// Answers each question by `says` until there is none, and says what was asked.
    fn read(scope: Scope, says: impl Fn(&str) -> (u16, Value)) -> (Found, Vec<String>) {
        let (mut reads, mut asked) = (Reads::new(scope), Vec::new());
        while let Some(Step::Ask { request, ask, streams }) = reads.next(NOW) {
            assert!(!streams && ask.accept.contains("PartialObjectMetadataList"), "{ask:?}");
            let (code, body) = says(&ask.path);
            let body = body.to_string();
            reads.heard(
                request,
                Heard::Answer { code, retry_after: None, body: body.as_bytes() },
                NOW,
            );
            asked.push(ask.path);
        }
        (reads.found().unwrap().clone(), asked)
    }

    #[test]
    fn releases_are_read_a_page_after_the_other() {
        let (found, asked) = read(Scope::all(), |path| match path {
            it if it.contains("configmaps") => (200, list(&[], "")),
            it if it.contains("continue=more") => {
                (200, list(&[record("sh.helm.release.v1.web.v1", "shop")], ""))
            }
            _ => (200, list(&[record("sh.helm.release.v1.web.v2", "shop")], "more")),
        });
        assert_eq!(asked.len(), 3, "{asked:?}");
        let [web] = &found.releases[..] else { panic!("{found:?}") };
        assert_eq!(web.history.iter().map(|it| it.revision).collect::<Vec<_>>(), [2, 1]);
        assert!(found.refused.is_none() && found.notes.is_empty(), "{found:?}");
    }

    #[test]
    fn what_goes_on_for_ever_is_cut() {
        let (found, asked) = read(Scope::of(["shop"]), |path| match path {
            it if it.contains("configmaps") => (200, json!({ "no": "list" })),
            _ => (200, list(&[record("sh.helm.release.v1.web.v2", "shop")], "more")),
        });
        assert_eq!(asked.len(), PAGES + 1);
        assert_eq!(found.notes.len(), 2, "{found:?}");
        assert!(found.notes.iter().any(|it| it.starts_with("More than 10000 records")));
    }

    #[test]
    fn who_may_not_list_secrets_is_told() {
        let (found, _) = read(Scope::of(["shop"]), |path| match path {
            it if it.contains("configmaps") => {
                (200, list(&[record("sh.helm.release.v1.web.v2", "shop")], ""))
            }
            _ => (403, json!({ "message": "secrets is forbidden" })),
        });
        assert_eq!(found.releases.len(), 1);
        assert!(found.refused.unwrap().contains("can't list Secrets in shop"));
        let (found, _) = read(Scope::all(), |path| match path {
            it if it.contains("configmaps") => (403, json!({})),
            _ => (500, json!({ "message": "etcd is away" })),
        });
        assert!(found.refused.is_none());
        assert_eq!(found.notes, ["Releases kept in Secrets couldn't be listed: etcd is away"]);
    }
}
