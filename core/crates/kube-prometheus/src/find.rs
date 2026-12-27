//! Looks for a cluster's Prometheus where the usual ways of installing it put it.
//!
//! This asks the API server itself, one question after another. How it is driven:
//! [`wire`](overterm_kube_rows::wire).

use std::time::Duration;

use overterm_kube_rows::status::Status;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};

use crate::service::{Provider, Service};

/// An answer that nothing is heard of is given up.
const OVERDUE: Duration = Duration::from_secs(30);

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Is(Service, Provider),
    /// There is none, or none that may be seen. Looking again finds none either, until somebody
    /// has changed that.
    Nowhere(String),
    /// It couldn't be looked for, for now.
    Failed(String),
}

#[derive(Debug, Default)]
pub struct Search {
    /// How many places were looked at.
    asked: usize,
    open: Option<(Request, Duration)>,
    last: Request,
    /// What may not be seen.
    refused: Vec<&'static str>,
    found: Option<Found>,
}

impl Search {
    pub fn found(&self) -> Option<&Found> {
        self.found.as_ref()
    }

    /// When `next` has something to say, if nothing is heard before.
    pub fn wakes(&self) -> Option<Duration> {
        match self.open {
            Some((_, asked)) => Some(asked + OVERDUE),
            None => self.found.is_none().then_some(Duration::ZERO),
        }
    }

    /// The next thing to do, until there is none.
    pub fn next(&mut self, now: Now) -> Option<Step> {
        if let Some((request, asked)) = self.open {
            if asked + OVERDUE > now.since {
                return None;
            }
            self.open = None;
            let why = "Prometheus couldn't be looked for: the server didn't answer in time.";
            self.found = Some(Found::Failed(why.into()));
            return Some(Step::Close(request));
        }
        let provider = Provider::ALL.get(self.asked).filter(|_| self.found.is_none())?;
        self.last = self.last.after();
        self.open = Some((self.last, now.since));
        Some(Step::Ask { request: self.last, ask: provider.ask(), streams: false })
    }

    pub fn heard(&mut self, request: Request, heard: Heard) {
        let is_its = self.open.is_some_and(|(open, _)| open == request);
        if !is_its || matches!(heard, Heard::Began | Heard::Bytes(_)) {
            return;
        }
        self.open = None;
        let provider = Provider::ALL[self.asked];
        self.asked += 1;
        self.found = match heard {
            Heard::Answer { code: 200..300, body, .. } => {
                provider.read(body).map(|service| Found::Is(service, provider))
            }
            Heard::Answer { code: 404, .. } => None,
            Heard::Answer { code: 403, .. } => {
                let what = match provider {
                    Provider::Lens => "lens-metrics' Services",
                    _ => "Services across namespaces",
                };
                if !self.refused.contains(&what) {
                    self.refused.push(what);
                }
                None
            }
            Heard::Answer { code, retry_after, body } => {
                let why = Status::of_answer(code, retry_after, body).message;
                Some(Found::Failed(format!("Prometheus couldn't be looked for: {why}")))
            }
            Heard::Stopped(why) => Some(Found::Failed(why.into())),
            Heard::Broke(why) | Heard::TooLong(why) => {
                Some(Found::Failed(format!("Prometheus couldn't be looked for: {why}")))
            }
            _ => Some(Found::Failed("Prometheus couldn't be looked for.".into())),
        };
        if self.found.is_none() && self.asked == Provider::ALL.len() {
            self.found = Some(Found::Nowhere(match &self.refused[..] {
                [] => Provider::nowhere(),
                refused => format!(
                    "No Prometheus found, and the cluster refused listing {}. Name it in the \
                     context's prometheus setting (namespace/service:port).",
                    refused.join(" and ")
                ),
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(at: u64) -> Now {
        Now { since: Duration::from_secs(at), clock: 0 }
    }

    /// Everything that is asked, each answered so, and what comes of it.
    fn search(answers: &[(u16, &str)]) -> (usize, Found) {
        let mut search = Search::default();
        for (at, (code, body)) in answers.iter().enumerate() {
            let Some(Step::Ask { request, streams: false, .. }) = search.next(now(9)) else {
                panic!("{at}")
            };
            assert_eq!((search.next(now(9)), search.found()), (None, None));
            assert_eq!(search.wakes(), Some(now(39).since));
            let body = body.as_bytes();
            search.heard(request.after(), Heard::Broke("another's"));
            search.heard(request, Heard::Answer { code: *code, retry_after: None, body });
            if let Some(found) = search.found().cloned() {
                assert_eq!((search.next(now(9)), search.wakes()), (None, None));
                return (at + 1, found);
            }
        }
        panic!("nothing found")
    }

    #[test]
    fn a_server_that_says_nothing_is_not_waited_for() {
        let mut search = Search::default();
        search.next(now(0));
        assert_eq!(search.next(now(29)), None);
        assert!(matches!(search.next(now(30)), Some(Step::Close(_))));
        assert!(matches!(search.found(), Some(Found::Failed(_))));
    }

    const ONE: &str = r#"{"items":[{"metadata":{"namespace":"monitoring","name":"p"},
        "spec":{"ports":[{"port":9090}]}}]}"#;

    #[test]
    fn it_is_looked_for_until_it_is_found() {
        let none = (200, r#"{"items":[]}"#);
        let (asked, found) = search(&[(404, ""), none, (200, ONE)]);
        let service = Service::of_setting("monitoring/p:9090").unwrap();
        assert_eq!((asked, found), (3, Found::Is(service, Provider::Chart)));
        assert_eq!(
            search(&[(404, ""), none, none, none]),
            (4, Found::Nowhere(Provider::nowhere()))
        );
        let (_, refused) = search(&[(403, ""), (403, ""), (403, ""), none]);
        let Found::Nowhere(why) = refused else { panic!("{refused:?}") };
        assert!(why.contains("listing lens-metrics' Services and Services across namespaces. "));
        let (asked, failed) = search(&[(500, r#"{"message":"etcd is slow"}"#)]);
        let why = "Prometheus couldn't be looked for: etcd is slow";
        assert_eq!((asked, failed), (1, Found::Failed(why.into())));
    }
}
