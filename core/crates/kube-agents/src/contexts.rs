//! `k8s_contexts`: whose clusters there are, and what may be done with each.

use overterm_bridge::{Call, ToolError};
use overterm_kube::settings::Class;
use overterm_kube::{Context, Stand};

use crate::text::finished;
use crate::{Agents, Clusters};

impl Agents {
    pub(crate) fn contexts(&self, call: &Call) -> Result<String, ToolError> {
        let (clusters, binding) = self.clusters(call)?;
        if clusters.contexts.is_empty() {
            return Ok(finished(&clusters.none()));
        }
        let usual = clusters.usual(binding.as_ref());
        let first = match usual {
            Some(_) => {
                "The kubeconfig's contexts (* the one the tools use unless told another). Agents \
                 only read."
            }
            None => {
                "The kubeconfig's contexts. None is selected on the Kubernetes page, so every \
                 call names its “context”. Agents only read."
            }
        };
        let mut lines = vec![first.to_owned()];
        for context in &clusters.contexts {
            let is_usual = usual == Some(&*context.name);
            let scope = clusters.scope_of(context, binding.as_ref());
            let names: Vec<_> = scope.names().collect();
            let names = if scope.is_all() { "all namespaces".into() } else { names.join(", ") };
            lines.push(line(&clusters, context, is_usual, &names));
        }
        Ok(finished(&lines.join("\n")))
    }
}

fn line(clusters: &Clusters, context: &Context, is_usual: bool, names: &str) -> String {
    let mut line = format!("{} {}", if is_usual { "*" } else { " " }, context.name);
    if context.title() != context.name {
        line = format!("{line} (“{}”)", context.title());
    }
    line += match context.class() {
        Class::Production => " — PRODUCTION",
        Class::Remote => " — remote",
        Class::Local => " — local",
    };
    line += match context.is_writable() {
        true => ", writable for Overterm (not for agents)",
        false => ", read-only for Overterm",
    };
    line = format!("{line}; namespace {names}");
    if clusters.contexts.current().is_some_and(|it| it.name == context.name) {
        line += "; kubectl's current context";
    }
    if let Stand::Failed(problem) = clusters.ways.stand(&context.name) {
        line = format!("{line}; not answering now: {}", problem.said(&context.name));
    }
    line
}
