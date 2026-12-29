//! What each cluster says of its own kinds, read as somebody asks for it and kept in
//! memory: the same for all windows.
//!
//! - **Only what is asked for**: the index, and the one document of the kind that a person
//!   writes. Opening a manifest reads nothing.
//! - **A pointer that rests somewhere asks as a watch does**: nobody signs in for it.
//! - **What failed isn't asked again for a minute**, unless somebody presses for it.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::FutureExt as _;
use futures::future::Shared;
use gpui::{App, Context as Cx, Entity, Task, WeakEntity};
use overterm_editor::{Completion, Hover, Knows, Rope};
use overterm_kube::{Context, Ways};
use overterm_kube_detail::JSON;
use overterm_kube_detail::docs::{
    DOCUMENT_MOST, Document, Field, INDEX, INDEX_MOST, Index, Looked, Named, fields,
};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;

use crate::clusters::Clusters;

const CLUSTERS: usize = 4;
/// Of all clusters: how many, and how large they were as they came.
const DOCUMENTS: usize = 12;
const SIZE: usize = 48 << 20;
/// A document that is another has another path, so only the index is asked for again.
const INDEX_STANDS: Duration = Duration::from_secs(5 * 60);
/// A resource definition was applied since, maybe.
const LOOKS_AGAIN: Duration = Duration::from_secs(30);
const FAILED: Duration = Duration::from_secs(60);

pub type Reading = Shared<Task<Result<Arc<Document>, Arc<str>>>>;

/// Who wants to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    /// The pointer rests there.
    Nobody,
    Types,
    Presses,
}

struct Held {
    path: String,
    document: Arc<Document>,
    used: Cell<Instant>,
}

struct Server {
    context: Context,
    index: Option<(Arc<Index>, Instant)>,
    /// By what the index calls them.
    documents: HashMap<String, Held>,
    failed: HashMap<String, (Arc<str>, Instant)>,
    reading: HashMap<String, Reading>,
}

#[derive(Default)]
pub struct Docs {
    /// The one that was asked last is the last.
    of: Vec<Server>,
}

/// What came of asking.
struct Came {
    index: Option<Arc<Index>>,
    document: Result<(String, Arc<Document>), Arc<str>>,
    /// The index has none of it: that isn't kept as a failure, for it is looked at again.
    is_unserved: bool,
}

/// `fake-dev's API`.
pub fn source(context: &Context) -> String {
    format!("{}'s API", context.title())
}

impl Docs {
    fn server(&mut self, context: &Context) -> &mut Server {
        let at = self.of.iter().position(|it| it.context.name == context.name);
        let old = at.map(|at| self.of.remove(at));
        let kept = old.filter(|it| it.context.is_same_way(context));
        self.of.push(kept.unwrap_or_else(|| Server {
            context: context.clone(),
            index: None,
            documents: HashMap::new(),
            failed: HashMap::new(),
            reading: HashMap::new(),
        }));
        if self.of.len() > CLUSTERS {
            self.of.remove(0);
        }
        let last = self.of.len() - 1;
        &mut self.of[last]
    }

    pub fn forget(&mut self) {
        self.of.clear();
    }

    /// What was read of it; nothing is asked.
    pub fn known(&self, context: &Context, kind: &Named, cx: &App) -> Option<Arc<Document>> {
        let is_its =
            |it: &&Server| it.context.name == context.name && it.context.is_same_way(context);
        let held = self.of.iter().find(is_its)?.documents.get(&kind.document())?;
        held.used.set(cx.background_executor().now());
        Some(held.document.clone())
    }

    pub fn read(
        &mut self,
        kind: &Named,
        context: &Context,
        ways: &Ways,
        wants: Wants,
        cx: &mut Cx<Self>,
    ) -> Reading {
        let (now, name) = (cx.background_executor().now(), kind.document());
        let since = |then: Instant| now.saturating_duration_since(then);
        let server = self.server(context);
        if let Some(reading) = server.reading.get(&name) {
            return reading.clone();
        }
        let index = server.index.as_ref();
        let has_path = index.is_some_and(|it| it.0.path(kind).is_some());
        let stands = if has_path { INDEX_STANDS } else { LOOKS_AGAIN };
        let index = index.filter(|it| since(it.1) < stands).map(|it| it.0.clone());
        let held = server.documents.get(&name).map(|it| (it.path.clone(), it.document.clone()));
        if let Some((path, document)) = &held
            && index.as_ref().is_some_and(|it| it.path(kind) == Some(path))
        {
            return Task::ready(Ok(document.clone())).shared();
        }
        if wants != Wants::Presses
            && let Some((why, _)) = server.failed.get(&name).filter(|it| since(it.1) < FAILED)
        {
            return Task::ready(Err(why.clone())).shared();
        }
        let whose = if wants == Wants::Nobody { For::Watch } else { For::Page };
        let asks = asks(kind.clone(), context.clone(), ways.clone(), whose, index, held);
        let asks = cx.background_executor().spawn(asks);
        let (own, of) = (name.clone(), context.clone());
        let reading = cx.spawn(async move |this, cx| {
            let came = asks.await;
            let document = came.document.as_ref().map(|it| it.1.clone()).map_err(Clone::clone);
            let _ = this.update(cx, |this, cx| this.came(&of, own, came, cx));
            document
        });
        let reading = reading.shared();
        self.server(context).reading.insert(name, reading.clone());
        reading
    }

    fn came(&mut self, context: &Context, name: String, came: Came, cx: &mut Cx<Self>) {
        let now = cx.background_executor().now();
        let is_its =
            |it: &&mut Server| it.context.name == context.name && it.context.is_same_way(context);
        // Another cluster has its name since.
        let Some(server) = self.of.iter_mut().find(is_its) else { return };
        server.reading.remove(&name);
        if let Some(index) = came.index {
            server.index = Some((index, now));
        }
        match came.document {
            Ok((path, document)) => {
                server.failed.remove(&name);
                server.documents.insert(name, Held { path, document, used: Cell::new(now) });
            }
            Err(_) if came.is_unserved => drop(server.documents.remove(&name)),
            Err(why) => drop(server.failed.insert(name, (why, now))),
        }
        self.drops();
        cx.notify();
    }

    /// Those that were used longest ago, until there is room.
    fn drops(&mut self) {
        loop {
            let all = || self.of.iter().flat_map(|it| it.documents.values());
            let size: usize = all().map(|it| it.document.size).sum();
            if all().count() <= DOCUMENTS && (size <= SIZE || all().count() == 1) {
                return;
            }
            let Some(oldest) = all().map(|it| it.used.get()).min() else { return };
            for server in &mut self.of {
                server.documents.retain(|_, it| it.used.get() != oldest);
            }
        }
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.of.iter().map(|it| it.documents.len()).sum()
    }
}

/// The index where it isn't known, and the document that it names.
async fn asks(
    kind: Named,
    context: Context,
    ways: Ways,
    whose: For,
    known: Option<Arc<Index>>,
    held: Option<(String, Arc<Document>)>,
) -> Came {
    let get = async |path: &str, most: usize, what: &str| -> Result<Vec<u8>, Arc<str>> {
        let ask = Ask { path: path.into(), accept: JSON };
        let answer = ways.get_at_most(most, &context, whose, ask).await;
        let answer = answer.map_err(|it| it.said(&context.name))?;
        match answer.code {
            200 => Ok(answer.body),
            404 => Err("The cluster serves no OpenAPI v3; Kubernetes 1.27 and later do.".into()),
            code => {
                let retry = answer.retry_after.as_deref();
                let why = Status::of_answer(code, retry, &answer.body).message;
                Err(format!("{what} couldn't be read: {why}").into())
            }
        }
    };
    let failed = |why: Arc<str>| Came { index: None, document: Err(why), is_unserved: false };
    let (index, is_new) = match known {
        Some(index) => (index, false),
        None => {
            let read = get(INDEX, INDEX_MOST, "The index of its API").await;
            match read.and_then(|it| Index::read(&it).map_err(Arc::from)) {
                Ok(index) => (Arc::new(index), true),
                Err(why) => return failed(why),
            }
        }
    };
    let new = is_new.then(|| index.clone());
    let Some(path) = index.path(&kind).map(ToOwned::to_owned) else {
        let why = format!("{} serves no {}.", context.title(), kind.api_version());
        return Came { index: new, document: Err(why.into()), is_unserved: true };
    };
    if let Some(held) = held.filter(|it| it.0 == path) {
        return Came { index: new, document: Ok(held), is_unserved: false };
    }
    let what = format!("What {} is", kind.api_version());
    let read = get(&path, DOCUMENT_MOST, &what).await;
    let read = read.and_then(|it| Document::read(&it).map_err(Arc::from));
    Came { index: new, document: read.map(|it| (path, Arc::new(it))), is_unserved: false }
}

/// A manifest's words for the editor that it is written in.
pub struct Fields {
    pub clusters: WeakEntity<Clusters>,
    pub context: Context,
}

/// The document of `kind`, read if it wasn't.
pub fn read(
    clusters: &Entity<Clusters>,
    context: &Context,
    kind: &Named,
    wants: Wants,
    cx: &mut App,
) -> Option<Reading> {
    let (docs, ways) = {
        let it = clusters.read(cx);
        (it.docs.clone(), it.ways()?.clone())
    };
    Some(docs.update(cx, |it, cx| it.read(kind, context, &ways, wants, cx)))
}

/// Whether what it holds goes on its own lines.
fn holds_more(of: &Field) -> bool {
    let simple = ["string", "integer", "boolean", "number", "Quantity", "IntOrString", "Time"];
    !simple.contains(&&*of.of)
}

impl Knows for Fields {
    fn offers(&self, text: &Rope, caret: usize, cx: &mut App) -> Task<Vec<Completion>> {
        let (clusters, context, text) = (self.clusters.clone(), self.context.clone(), text.clone());
        let slot =
            cx.background_executor().spawn(async move { fields::slot(&text.to_string(), caret) });
        cx.spawn(async move |cx| {
            let Some(slot) = slot.await else { return Vec::new() };
            let reading =
                cx.update(|cx| read(&clusters.upgrade()?, &context, &slot.kind, Wants::Types, cx));
            let Some(reading) = reading else { return Vec::new() };
            let Ok(document) = reading.await else { return Vec::new() };
            let offers =
                cx.background_executor().spawn(async move { (slot.offers(&document), slot) });
            let (offers, slot) = offers.await;
            let offer = |(at, of): (usize, Field)| Completion {
                text: match (slot.is_last, holds_more(&of)) {
                    (true, true) => format!("{}:", of.name),
                    (true, false) => format!("{}: ", of.name),
                    (false, _) => of.name.clone(),
                },
                label: of.name,
                // A field, as the protocol counts them.
                kind: Some(5),
                detail: Some(if of.is_required { format!("{}, required", of.of) } else { of.of }),
                documentation: Some(of.about),
                replaces: Some(slot.typed.clone()),
                sort_text: Some(format!("{at:04}")),
                ..Completion::default()
            };
            offers.into_iter().enumerate().map(offer).collect()
        })
    }

    fn says(&self, text: &Rope, at: usize, is_asked: bool, cx: &mut App) -> Task<Option<Hover>> {
        let (clusters, context, text) = (self.clusters.clone(), self.context.clone(), text.clone());
        let field =
            cx.background_executor().spawn(async move { fields::at(&text.to_string(), at) });
        cx.spawn(async move |cx| {
            let (kind, path) = field.await?;
            let wants = if is_asked { Wants::Presses } else { Wants::Nobody };
            let reading = cx.update(|cx| read(&clusters.upgrade()?, &context, &kind, wants, cx))?;
            let markdown = match reading.await {
                Ok(document) => match document.look(&kind, &path) {
                    Looked::Found(doc) => doc.hover(&source(&context)),
                    _ => return None,
                },
                // Nobody asked: nothing is said of what failed.
                Err(why) if is_asked => why.to_string(),
                Err(_) => return None,
            };
            Some(Hover { markdown, range: None })
        })
    }
}

/// The same, as an editor takes it.
pub fn knower(clusters: &Entity<Clusters>, context: &Context) -> overterm_editor::Knower {
    let clusters = clusters.downgrade();
    overterm_editor::Knower(Rc::new(Fields { clusters, context: context.clone() }))
}
