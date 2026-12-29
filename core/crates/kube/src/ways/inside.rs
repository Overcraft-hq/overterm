//! Whether a person may go into a pod, or drain a node, asked before they do.

use overterm_kube_detail::object::Place;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use serde_json::Value;

use super::Ways;
use crate::Context;
use crate::change::{May, Object, said, spoken};
use crate::inside::{Entry, Inside, enterable};
use crate::within;

/// The longest pod that is read.
const LONGEST: usize = 8 << 20;

impl Ways {
    /// Why a review said lately that this person may not.
    pub fn refused_inside(
        &self,
        context: &Context,
        inside: Inside,
        place: &Place,
    ) -> Option<String> {
        let all = inside.accesses(place);
        all.iter().find_map(|(access, of)| self.refused_access(context, access, of))
    }

    /// Everything before the question: whether it may be done, by the settings and by the
    /// cluster, and which containers there are now. Or why not.
    pub fn enters(
        &self,
        context: &Context,
        inside: Inside,
        place: &Place,
    ) -> impl Future<Output = Result<Entry, String>> + Send + 'static {
        let (ways, context, place) = (self.clone(), context.clone(), place.clone());
        let since = self.lock().rules.since(&context.name);
        async move {
            if let Some(why) = inside.refused(&context) {
                return Err(why.into());
            }
            ways.still(&context, since)?;
            let mut note = None;
            for (access, of) in inside.accesses(&place) {
                let at = std::slice::from_ref(&of);
                match ways.reviews(&context, &access, at).await.pop() {
                    Some(May::No(why)) => return Err(access.refused(&of, why.as_deref())),
                    may => note = note.or(may.and_then(|it| it.note(&access))),
                }
            }
            let name = spoken(&place);
            let ask = Ask { path: place.path(), accept: "application/json" };
            let answer = ways.get_at_most(LONGEST, &context, For::Asked, ask).await;
            let answer = answer
                .map_err(|why| format!("Couldn't read {name}: {}", why.said(&context.name)))?;
            let (mut uid, mut homes) = (None, Vec::new());
            let containers = match answer.code {
                200..300 if inside == Inside::Drain => Vec::new(),
                200..300 if matches!(inside, Inside::RollBack(_)) => {
                    let object = Object::read(&answer.body, &place)
                        .ok_or_else(|| format!("{name} can't be read."))?;
                    if object.is_held == Some(true) {
                        // kubectl refuses it, in a tab that was opened for nothing.
                        return Err(format!("{name} is paused: resume it first."));
                    }
                    if object.marked.is_argos() {
                        let undone = "Argo CD deploys it and may undo this: whether selfHeal is \
                                      on is in its Application.";
                        note = Some(note.map_or(undone.into(), |it| format!("{undone} {it}")));
                    }
                    Vec::new()
                }
                200..300 => {
                    let pod: Value = serde_json::from_slice(&answer.body)
                        .map_err(|_| format!("{name} can't be read."))?;
                    let containers = enterable(&pod, inside);
                    if inside == Inside::Files {
                        uid = pod["metadata"]["uid"].as_str().map(ToOwned::to_owned);
                        homes = within::homes(&pod, &containers);
                    }
                    containers
                }
                404 => return Err(format!("{name} isn't there any more.")),
                code => {
                    let retry = answer.retry_after.as_deref();
                    let status = Status::of_answer(code, retry, &answer.body);
                    return Err(format!("Couldn't read {name}: {}.", said(&status)));
                }
            };
            Ok(Entry { context, place, inside, containers, image: None, note, uid, homes })
        }
    }
}
