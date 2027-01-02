//! The contexts that a new task's terminal may go to, for the sheet that makes one: all but
//! those marked as production, the one that the repository is bound to first.

use std::path::Path;

use gpui::{Context as Cx, Task};
use overterm_kube_gitops::binding::Binding;
use overterm_layout::SavedPin;
use overterm_platform::Platform;

use crate::changing::WRITTEN;
use crate::clusters::Clusters;
use crate::rail::top_of;
use crate::terminal::pin_to;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskContexts {
    pub choices: Vec<TaskContext>,
    /// The repository's own.
    pub suggested: Option<String>,
    /// Why that isn't there.
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskContext {
    pub name: String,
    /// What the person calls it, and the namespace.
    pub title: String,
    /// Where it leads, for [`Clusters::task_pin`].
    pub way: String,
}

impl Clusters {
    /// None: Kubernetes is off, or its files can't be read now.
    pub fn for_tasks(
        &mut self,
        repository: &Path,
        cx: &mut Cx<Self>,
    ) -> Task<Option<TaskContexts>> {
        if !self.options().is_on {
            return Task::ready(None);
        }
        let (read, repository) = (self.read_through(cx), repository.to_owned());
        let own = Own(self.platform().clone());
        cx.spawn(async move |this, cx| {
            if !read.await {
                return None;
            }
            let own = cx.background_executor().spawn(async move { own.of(&repository) }).await;
            this.read_with(cx, |it, _| it.offers(it.bindings.of(&own))).ok()
        })
    }

    fn offers(&self, bound: Option<&Binding>) -> TaskContexts {
        let mut offered = TaskContexts::default();
        for context in self.contexts.iter() {
            let bound = bound.filter(|it| *it.context == *context.name);
            if context.is_as_production() {
                if bound.is_some() {
                    offered.note = Some(format!(
                        "The repository is bound to {}, which is production: no task's terminal \
                         goes there.",
                        context.title()
                    ));
                }
                continue;
            }
            let namespace = bound.map(|it| it.namespace.as_str()).or(context.opens_in());
            let at = namespace.map(|it| format!(" · {it}")).unwrap_or_default();
            let choice = TaskContext {
                name: context.name.clone(),
                title: format!("{}{at}", context.title()),
                way: context.way(),
            };
            if bound.is_some() {
                offered.suggested = Some(context.name.clone());
                offered.choices.insert(0, choice);
            } else {
                offered.choices.push(choice);
            }
        }
        offered
    }

    /// Where a task's terminal is to go, by the files and the marks as they are now. `way`:
    /// where the context led as it was offered. Without it its name is all that is known.
    pub fn task_pin(
        &mut self,
        context: &str,
        way: Option<&str>,
        repository: &Path,
        cx: &mut Cx<Self>,
    ) -> Task<Result<SavedPin, String>> {
        if !self.options().is_on {
            return Task::ready(Err("Kubernetes is turned off in Settings.".into()));
        }
        let (read, name) = (self.read_through(cx), context.to_owned());
        let way = way.map(str::to_owned);
        let (own, repository) = (Own(self.platform().clone()), repository.to_owned());
        cx.spawn(async move |this, cx| {
            if !read.await {
                return Err(WRITTEN.into());
            }
            let own = cx.background_executor().spawn(async move { own.of(&repository) }).await;
            let pin = this.read_with(cx, |it, _| {
                let Some(context) = it.contexts.get(&name) else {
                    return Err(format!("No kubeconfig names {name} any more."));
                };
                if context.is_as_production() {
                    return Err(format!(
                        "{} is production: no task's terminal goes there.",
                        context.title()
                    ));
                }
                if way.is_some_and(|it| it != context.way()) {
                    return Err(context.moved());
                }
                let bound = it.bindings.of(&own).filter(|it| it.context == name);
                let namespace = bound.map(|it| it.namespace.as_str());
                Ok(pin_to(context, namespace.or(context.opens_in())))
            });
            pin.unwrap_or_else(|_| Err("Overterm is quitting.".into()))
        })
    }
}

/// What a repository is called in a binding.
struct Own(Platform);

impl Own {
    /// Blocks.
    fn of(&self, repository: &Path) -> String {
        let top = top_of(repository, &self.0).unwrap_or_else(|| repository.to_owned());
        top.to_string_lossy().into_owned()
    }
}
