//! What somebody follows until it is over: a rollout, or an object that deploys what is
//! pushed until it has got to a commit. It is a read of the object every few seconds, and
//! what is said at the end of it.

use std::time::Duration;

use overterm_kube_gitops::lands::{Far, Lands};
use overterm_kube_gitops::object::Object;
use overterm_kube_gitops::reach::Run;
use overterm_kube_rows::kind::Kind;
use serde_json::Value;

use crate::object::Place;
use crate::rollout::{Rollout, State};

/// Between two reads of what rolls out, and of what waits for git.
const EVERY: Duration = Duration::from_secs(3);
const SELDOM: Duration = Duration::from_secs(10);
/// A Deployment says by itself that it is stuck, after ten minutes if nobody set another time.
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// Whoever deploys it may look at git every ten minutes only.
const LANDS: Duration = Duration::from_secs(30 * 60);
/// So many reads that fail one after the other end it.
pub const FAILS: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    pub place: Place,
    /// The context, as people read it.
    pub context: String,
    /// By the clock it is read by.
    pub since: Duration,
    pub until: Until,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Until {
    /// Its rollout is over.
    RolledOut,
    /// It has applied a commit.
    Lands(Lands),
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
            _ => return format!("{} {}", self.place.title, self.place.name),
        };
        format!("{short}/{}", self.place.name)
    }

    fn ends(&self, is_failed: bool, words: &str) -> End {
        let at = self.place.namespace.as_ref().map(|it| format!(" · {it}")).unwrap_or_default();
        let words = format!("{} {words} — {}{at}", self.object(), self.context);
        End { words, is_failed }
    }

    pub fn every(&self) -> Duration {
        match self.until {
            Until::RolledOut => EVERY,
            Until::Lands(_) => SELDOM,
        }
    }

    /// What was answered for it now; `None` while it goes on. `at`: the time, in milliseconds
    /// since 1970. It may block, for `git` is asked of the checkout.
    pub fn read(
        &self,
        answer: &[u8],
        now: Duration,
        at: i64,
        git: Option<&Run>,
    ) -> Result<Option<End>, String> {
        let unread = || "its answer can't be read".to_owned();
        let lands = match &self.until {
            Until::RolledOut => {
                let object = serde_json::from_slice(answer).map_err(|_| unread())?;
                return Ok(self.rolls_out(&object, now));
            }
            Until::Lands(lands) => lands,
        };
        let object = Object::read(answer, at).ok().flatten().ok_or_else(unread)?;
        let git = git.ok_or("git can't be run")?;
        let commit = lands.commit.short();
        Ok(match lands.far(&object, git) {
            Far::There => Some(self.ends(false, &format!("has applied {commit}"))),
            Far::Failed(why) => Some(self.ends(true, &why)),
            Far::NotYet(_) if now.saturating_sub(self.since) < LANDS => None,
            Far::NotYet(has) => {
                let has = has.map(|it| format!(": it has {it}")).unwrap_or_default();
                let minutes = LANDS.as_secs() / 60;
                Some(self.ends(true, &format!("hasn't applied {commit} after {minutes} min{has}")))
            }
        })
    }

    fn rolls_out(&self, object: &Value, now: Duration) -> Option<End> {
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
        Follow {
            place,
            context: "Dev".into(),
            since: Duration::from_secs(100),
            until: Until::RolledOut,
        }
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
        let read =
            |object: &Value, now| it.rolls_out(object, now).map(|it| (it.is_failed, it.words));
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
