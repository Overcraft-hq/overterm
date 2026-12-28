//! What a call names: its arguments, and the context and the namespaces it is about.

use std::time::Duration;

use overterm_bridge::{Call, ToolError};
use overterm_kube::settings::ContextSettings;
use overterm_kube::{Context, Ways};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::scope::Scope;
use serde_json::Value;

use crate::reads::WAITS;
use crate::{Agents, Binding, Clusters};

/// The text `name` without the space around it; an empty one is none.
pub(crate) fn text<'a>(call: &'a Call, name: &str) -> Option<&'a str> {
    call.text(name).map(str::trim).filter(|it| !it.is_empty())
}

/// The number `name`, brought between `least` and `most`: an agent's may be any, and may
/// come as text.
pub(crate) fn number(call: &Call, name: &str, or: usize, (least, most): (usize, usize)) -> usize {
    let given = match call.arguments().get(name) {
        // One that is too large for it is the largest there is.
        Some(Value::Number(number)) => number.as_f64().map(|it| it.max(0.0) as usize),
        Some(Value::String(text)) => text.trim().parse::<i64>().ok().map(|it| it.max(0) as usize),
        _ => None,
    };
    given.unwrap_or(or).clamp(least, most)
}

pub(crate) fn needs<'a>(
    call: &'a Call,
    tool: &str,
    name: &str,
    hint: &str,
) -> Result<&'a str, ToolError> {
    text(call, name).ok_or_else(|| ToolError::arguments(format!("{tool} needs “{name}” — {hint}.")))
}

/// Whether it is one part of a path, and never a path.
pub(crate) fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= 253
        && text != "."
        && text != ".."
        && !text.contains(|it: char| it == '/' || it == '\0' || it.is_control())
}

/// The name of an object, or the error that says `what` it isn't.
pub(crate) fn name<'a>(text: &'a str, what: &str) -> Result<&'a str, ToolError> {
    match is_name(text) {
        true => Ok(text),
        false => Err(ToolError::arguments(format!("“{text}” isn't {what} name."))),
    }
}

/// Where a call looks.
pub(crate) struct Place {
    pub context: Context,
    pub scope: Scope,
    pub ways: Ways,
    /// So long one read of it may take.
    pub waits: Duration,
}

impl Place {
    /// `Context acme-dev (read-only for Overterm), namespace shop.`: what every answer
    /// begins with. A `kind` that lives in no namespace names none.
    pub fn header(&self, kind: Option<&Kind>) -> String {
        self.header_of(&self.scope, kind)
    }

    pub fn header_of(&self, scope: &Scope, kind: Option<&Kind>) -> String {
        let name = &self.context.name;
        let context = match () {
            () if self.context.is_production() => {
                format!("PRODUCTION context {name} (read only: change nothing there)")
            }
            () if self.context.is_writable() => format!("Context {name}"),
            () => format!("Context {name} (read-only for Overterm)"),
        };
        match kind.is_none_or(|it| it.namespaced) {
            true => format!("{context}, {scope}."),
            false => format!("{context}."),
        }
    }

    /// The one namespace, where it is one.
    pub fn namespace(&self) -> Option<&str> {
        self.scope.names().next().filter(|_| !self.scope.spans())
    }

    /// The one that an object is in.
    pub fn needs_namespace(&self, tool: &str) -> Result<&str, ToolError> {
        self.namespace().ok_or_else(|| {
            let (scope, name) = (&self.scope, &self.context.name);
            ToolError::arguments(format!(
                "{tool} needs “namespace”: the Kubernetes page shows {scope} of {name}."
            ))
        })
    }

    pub fn settings(&self) -> &ContextSettings {
        &self.context.settings
    }
}

impl Clusters {
    /// The pane's binding, where the kubeconfig still has its context.
    pub(crate) fn bound(&self, binding: Option<Binding>) -> Option<Binding> {
        binding.filter(|it| self.contexts.get(&it.context).is_some())
    }

    /// The context of a call that names none. Never `kubectl`'s own.
    pub(crate) fn usual<'a>(&'a self, binding: Option<&'a Binding>) -> Option<&'a str> {
        let selected = || self.selected.as_deref().filter(|it| self.contexts.get(it).is_some());
        binding.map(|it| &*it.context).or_else(selected)
    }

    /// The namespaces of a call that names none.
    pub(crate) fn scope_of(&self, context: &Context, binding: Option<&Binding>) -> Scope {
        if let Some(binding) = binding.filter(|it| it.context == context.name) {
            return Scope::of([&binding.namespace]);
        }
        let own = || Scope::of([context.opens_in().unwrap_or("default")]);
        self.scopes.get(&context.name).cloned().unwrap_or_else(own)
    }

    pub(crate) fn none(&self) -> String {
        let mut said = "The kubeconfig has no context.".to_owned();
        for problem in &self.problems {
            said = said + " " + problem;
        }
        said
    }
}

impl Agents {
    /// What the app has now, and what the pane's checkout is bound to.
    pub(crate) fn clusters(&self, call: &Call) -> Result<(Clusters, Option<Binding>), ToolError> {
        let clusters = call.wait(self.host.clusters())?.map_err(ToolError::refused)?;
        let binding = clusters.bound(self.host.binding(call.pane()));
        Ok((clusters, binding))
    }

    pub(crate) fn place(&self, call: &Call) -> Result<Place, ToolError> {
        Ok(self.place_in(call)?.0)
    }

    pub(crate) fn place_in(
        &self,
        call: &Call,
    ) -> Result<(Place, Clusters, Option<Binding>), ToolError> {
        let (clusters, binding) = self.clusters(call)?;
        if clusters.contexts.is_empty() {
            return Err(ToolError::refused(clusters.none()));
        }
        let names = || {
            let names: Vec<_> = clusters.contexts.iter().map(|it| &*it.name).collect();
            names.join(", ")
        };
        let named = text(call, "context");
        let name = match named.or_else(|| clusters.usual(binding.as_ref())) {
            Some(name) => name,
            None => {
                let why = format!("Name a “context”: {}.", names());
                return Err(ToolError::arguments(why));
            }
        };
        let Some(context) = clusters.contexts.get(name) else {
            let why = format!("No context “{name}” in the kubeconfig. It has: {}.", names());
            return Err(ToolError::refused(why));
        };
        let scope = match text(call, "namespace") {
            None => clusters.scope_of(context, binding.as_ref()),
            Some("all" | "*" | "-A" | "--all-namespaces") => Scope::all(),
            Some(several) if several.contains(',') => {
                let names: Vec<_> = several.split(',').filter(|it| !it.is_empty()).collect();
                let names: Vec<_> = names.into_iter().map(str::trim).collect();
                if names.is_empty() || !names.iter().all(|it| is_name(it)) {
                    let why = format!("“{several}” isn't a list of namespaces' names.");
                    return Err(ToolError::arguments(why));
                }
                Scope::of(names)
            }
            Some(one) => Scope::of([name_of_namespace(one)?]),
        };
        let (context, ways) = (context.clone(), clusters.ways.clone());
        let place = Place { context, scope, ways, waits: WAITS };
        Ok((place, clusters, binding))
    }
}

fn name_of_namespace(text: &str) -> Result<&str, ToolError> {
    name(text, "a namespace's")
}
