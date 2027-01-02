//! Another CPU and memory for a pod that runs: how much its containers have, and everything
//! that is looked at before a person is asked. What is sent goes the way of every change.

use overterm_kube_detail::object::Place;
use overterm_kube_gitops::tracking::Identity;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::Served;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::slots::For;
use serde_json::Value;

use super::Ways;
use crate::Context;
use crate::change::{
    Act, Asked, Change, METADATA, Manifest, May, Object, Sizes, Text, Typed, maker, spoken, undone,
};

/// The longest metadata of what makes a pod.
const LONGEST: usize = 1 << 20;
/// A pod, its ReplicaSet, and the Deployment of that.
const HOPS: usize = 2;

/// Who makes a pod, by kind and name, and the metadata of that if it could be read.
struct Maker {
    kind: String,
    name: String,
    metadata: Option<Value>,
}

impl Ways {
    /// What a pod's containers ask for and may have now.
    pub fn sizes(
        &self,
        context: &Context,
        place: &Place,
    ) -> impl Future<Output = Result<Sizes, String>> + Send + 'static {
        let (ways, context, place) = (self.clone(), context.clone(), place.clone());
        let since = self.lock().rules.since(&context.name);
        async move {
            ways.still(&context, since)?;
            ways.pod(&context, &place).await?.1.sizes.ok_or_else(|| no_containers(&place))
        }
    }

    /// Everything before the question whether a pod gets what is `typed`, by `sizes` that were
    /// shown for it: whether it may be done, whether the pod still has those, and what becomes
    /// of the change.
    pub fn asks_to_resize(
        &self,
        context: &Context,
        served: &Served,
        place: &Place,
        sizes: Sizes,
        typed: Vec<Typed>,
    ) -> impl Future<Output = Result<Asked, String>> + Send + 'static {
        let (ways, context, place) = (self.clone(), context.clone(), place.clone());
        let refused = Act::Resize.refused(served, &context);
        let since = self.lock().rules.since(&context.name);
        async move {
            if let Some(why) = refused {
                return Err(why);
            }
            let resized = sizes.plan(&typed)?;
            ways.still(&context, since)?;
            let access = Act::Resize.access(&place);
            let may = ways.reviews(&context, &access, std::slice::from_ref(&place)).await.pop();
            let note = match may {
                Some(May::No(why)) => return Err(access.refused(&place, why.as_deref())),
                may => may.and_then(|it| it.note(&access)),
            };
            let (live, object) = ways.pod(&context, &place).await?;
            let name = spoken(&place);
            if object.is_going {
                return Err(format!("{name} is being deleted: nothing to resize."));
            }
            let now = object.sizes.as_ref().ok_or_else(|| no_containers(&place))?;
            if !now.is_as(&sizes) {
                return Err(format!(
                    "{name} has other values by now than were shown: nothing was done — look \
                     again."
                ));
            }
            let metadata = &live["metadata"];
            let made = ways.made_by(&context, &place, metadata).await;
            let made = made.as_ref().map(|it| (&*it.kind, &*it.name, it.metadata.as_ref()));
            let on = Identity {
                group: "",
                kind: &place.title,
                namespace: place.namespace.as_deref(),
                name: &place.name,
            };
            let mut tells: Vec<_> = resized.iter().map(|it| format!("  {it}")).collect();
            tells.extend(now.tells(&resized));
            tells.extend(undone(metadata, &on, made));
            Ok(Asked {
                context,
                since,
                place,
                change: Change::Resize,
                object,
                note,
                manifest: Manifest::default(),
                makes: None,
                tells,
                text: Text::default(),
                resized,
                sources: Vec::new(),
            })
        }
    }

    async fn pod(&self, context: &Context, place: &Place) -> Result<(Value, Object), String> {
        let gone = || format!("{} isn't there any more: nothing to resize.", spoken(place));
        self.whole_if_there(context, place).await?.ok_or_else(gone)
    }

    /// Up to what somebody wrote the template of. One that may not be read is named all the
    /// same.
    async fn made_by(&self, context: &Context, pod: &Place, metadata: &Value) -> Option<Maker> {
        let of = |metadata: &Value| maker(metadata);
        let (mut kind, mut name, mut resource) = of(metadata)?;
        let mut last = None;
        for _ in 0..HOPS {
            let Some(at) = resource else { break };
            let at = Kind::new("apps", "v1", at, true);
            let place = Place::new(at, &kind, pod.namespace.as_deref(), &name);
            last = self.metadata_of(context, &place).await;
            match last.as_ref().and_then(of) {
                Some(next) => ((kind, name, resource), last) = (next, None),
                None => break,
            }
        }
        Some(Maker { kind, name, metadata: last })
    }

    async fn metadata_of(&self, context: &Context, place: &Place) -> Option<Value> {
        let ask = Ask { path: place.path(), accept: METADATA };
        let answer = self.get_at_most(LONGEST, context, For::Asked, ask).await.ok()?;
        let is_there = (200..300).contains(&answer.code);
        let mut whole: Value = serde_json::from_slice(&answer.body).ok().filter(|_| is_there)?;
        Some(whole["metadata"].take())
    }
}

fn no_containers(place: &Place) -> String {
    format!("{} has no container to resize.", spoken(place))
}

#[cfg(test)]
mod tests;
