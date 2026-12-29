//! A rollout that somebody follows until it is over: a read of the object every few seconds,
//! and what is said at the end of it.

use std::time::Duration;

use overterm_kube_rows::kind::Kind;
use serde_json::Value;

use crate::object::Place;
use crate::rollout::{Rollout, State};

/// Between two reads.
pub const EVERY: Duration = Duration::from_secs(3);
/// A Deployment says by itself that it is stuck, after ten minutes if nobody set another time.
pub const LONGEST: Duration = Duration::from_secs(15 * 60);
/// So many reads that fail one after the other end it.
pub const FAILS: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    pub place: Place,
    /// The context, as people read it.
    pub context: String,
    /// By the clock it is read by.
    pub since: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    pub words: String,
    pub is_failed: bool,
}

/// Whether it has a rollout to follow.
pub fn has_rollout(kind: &Kind) -> bool {
    kind.group == "apps" && matches!(&*kind.resource, "deployments" | "statefulsets" | "daemonsets")
}

impl Follow {
    /// `deploy/web`.
    pub fn object(&self) -> String {
        let short = match &*self.place.kind.resource {
            "deployments" => "deploy",
            "statefulsets" => "sts",
            "daemonsets" => "ds",
            other => other,
        };
        format!("{short}/{}", self.place.name)
    }

    fn ends(&self, is_failed: bool, words: &str) -> End {
        let at = self.place.namespace.as_ref().map(|it| format!(" · {it}")).unwrap_or_default();
        let words = format!("{} {words} — {}{at}", self.object(), self.context);
        End { words, is_failed }
    }

    /// The object as it is now; `None` while it goes on.
    pub fn read(&self, object: &Value, now: Duration) -> Option<End> {
        let Some(it) = Rollout::of(object, &self.place.title) else {
            return Some(self.ends(true, "has no rollout to follow"));
        };
        Some(match it.state {
            State::Complete => self.ends(false, "rolled out"),
            State::Stuck => self.ends(true, &format!("is stuck: {}", it.words)),
            State::Paused => {
                self.ends(true, "is paused: its rollout waits until somebody resumes it")
            }
            State::NotTracked => self.ends(true, &format!("isn't followed: {}", it.words)),
            State::Progressing | State::WaitingForSpec => {
                if now.saturating_sub(self.since) < LONGEST {
                    return None;
                }
                let minutes = LONGEST.as_secs() / 60;
                self.ends(true, &format!("still rolls out after {minutes} min: {}", it.words))
            }
        })
    }

    pub fn gone(&self) -> End {
        self.ends(true, "was deleted while it was followed")
    }

    pub fn unread(&self, why: &str) -> End {
        self.ends(true, &format!("isn't followed any more: {}", why.trim_end_matches('.')))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn follow() -> Follow {
        let kind = Kind::new("apps", "v1", "deployments", true);
        let place = Place::new(kind, "Deployment", Some("shop"), "web");
        Follow { place, context: "Dev".into(), since: Duration::from_secs(100) }
    }

    #[test]
    fn it_ends_as_the_rollout_does() {
        let of = |updated: u32, reason: &str, is_paused: bool| {
            json!({
                "metadata": { "name": "web", "generation": 2 },
                "spec": { "replicas": 2, "paused": is_paused },
                "status": {
                    "observedGeneration": 2, "replicas": 2, "updatedReplicas": updated,
                    "availableReplicas": 2,
                    "conditions": [{ "type": "Progressing", "reason": reason }],
                },
            })
        };
        let (it, soon) = (follow(), Duration::from_secs(110));
        let read = |object: &Value, now| it.read(object, now).map(|it| (it.is_failed, it.words));
        assert_eq!(read(&of(1, "", false), soon), None);
        let done = (false, "deploy/web rolled out — Dev · shop".to_owned());
        assert_eq!(read(&of(2, "", false), soon), Some(done));
        for (object, now, says) in [
            (of(1, "ProgressDeadlineExceeded", false), soon, "is stuck: deployment \"web\""),
            (of(1, "", true), soon, "is paused"),
            (of(1, "", false), Duration::from_secs(1_000), "after 15 min: Waiting for"),
        ] {
            let (is_failed, words) = read(&object, now).unwrap();
            assert!(is_failed && words.contains(says), "{words}");
        }
        // What the change asked for hasn't been seen yet: the old state is no end.
        let mut unseen = of(2, "", false);
        unseen["metadata"]["generation"] = json!(3);
        assert_eq!(read(&unseen, soon), None);
        assert!(it.gone().words.contains("was deleted"));
    }
}
