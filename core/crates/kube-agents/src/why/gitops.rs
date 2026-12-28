//! Why one of Argo CD's or Flux's objects isn't well, along what it takes from.

use std::collections::BTreeSet;

use overterm_bridge::{Call, ToolError};
use overterm_kube_gitops::brief::Brief;
use overterm_kube_gitops::detail::Detail;
use overterm_kube_gitops::facts::Facts;
use overterm_kube_gitops::ladder::Peers;
use overterm_kube_gitops::object::{Key, Object, Role};
use overterm_kube_gitops::summary::served;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::kind::escaped;

use crate::Agents;
use crate::place::{Place, is_name};
use crate::reads::{Failed, Read};
use crate::text::finished;

/// So many objects are read to find what it all comes from.
const CHAIN: usize = 6;

/// The kind that an agent names so, of those that are asked about.
pub(crate) fn role(kind: &str) -> Option<Role> {
    let kind = kind.split_once('.').map_or(kind, |(name, group)| {
        let is_theirs = |it: &Role| it.resource() == name && it.group() == group;
        Role::ALL.iter().find(|it| is_theirs(it)).map_or("", |it| it.resource())
    });
    Some(match kind {
        "application" | "applications" | "app" | "apps" => Role::Application,
        "applicationset" | "applicationsets" | "appset" | "appsets" => Role::ApplicationSet,
        "kustomization" | "kustomizations" | "ks" => Role::Kustomization,
        "helmrelease" | "helmreleases" | "hr" => Role::HelmRelease,
        _ => return None,
    })
}

impl Agents {
    pub(super) fn why_gitops(
        &self,
        call: &Call,
        place: &Place,
        role: Role,
        namespace: &str,
        named: &str,
    ) -> Result<String, ToolError> {
        let discovery = self.discovery(call, place)?;
        if !served(&discovery).any(|it| it.0 == role) {
            let (name, kind) = (&place.context.name, role.kind());
            return Err(ToolError::refused(format!("{name} serves no {kind}.")));
        }
        let key = Key::new(role, Some(namespace), named);
        let answer = place.gitops(call, &discovery, &key)?;
        let now = place.now();
        let unread = || ToolError::refused(format!("{key}: the answer isn't an object."));
        let object = Object::read(&answer, now).ok().flatten().ok_or_else(unread)?;
        let detail = Detail::read(&answer).map_err(|_| unread())?;

        let (mut others, mut tried, mut notes) = (Vec::new(), BTreeSet::new(), Vec::new());
        for _ in 0..CHAIN {
            let peers = Peers::of(others.iter().chain([&object]));
            let facts = Facts { object: &object, detail: &detail, peers: &peers, now };
            let Some(key) = facts.missing(|it| tried.contains(it)) else { break };
            tried.insert(key.clone());
            let read = place.gitops(call, &discovery, &key).and_then(|answer| {
                let read = Object::read(&answer, now).ok().flatten();
                read.ok_or_else(|| Failed::Said("the answer isn't an object".into()))
            });
            match read {
                Ok(other) => others.push(other),
                Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
                Err(why) => {
                    notes.push(format!("{key} ({})", why.to_string().trim_end_matches('.')));
                }
            }
        }
        let peers = Peers::of(others.iter().chain([&object]));
        let facts = Facts { object: &object, detail: &detail, peers: &peers, now };
        let brief = match Brief::of_object(&facts, &place.words(), &notes) {
            Ok(brief) => brief,
            Err(fine) => return Ok(place.fine(&fine)),
        };
        let mut text = format!("Question: {}\n\n{}", brief.question, brief.text);
        for part in &brief.parts {
            text = format!("{text}\n\n## {}\n{}", part.title, part.text);
        }
        Ok(finished(&text))
    }
}

impl Place {
    fn gitops(&self, call: &Call, discovery: &Discovery, key: &Key) -> Read<Vec<u8>> {
        let kind = served(discovery).find(|it| it.0 == key.role).map(|it| &it.1.kind);
        let kind = kind.ok_or_else(|| Failed::Said("its kind isn't served here".into()))?;
        let namespace = key.namespace.as_deref();
        if !is_name(&key.name) || !namespace.is_none_or(is_name) {
            return Err(Failed::Said("its name is none".into()));
        }
        let path = format!("{}/{}", kind.path(namespace), escaped(&key.name));
        self.get(call, Ask { path, accept: overterm_kube_detail::JSON })
    }
}
