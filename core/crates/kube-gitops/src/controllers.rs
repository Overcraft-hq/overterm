//! Argo CD's and Flux's own programs in the cluster. While one of them isn't well,
//! what its objects say may be old: that is said, and no state is another for it.

use std::collections::{BTreeMap, BTreeSet};

use overterm_kube_rows::rows::Rows;

use crate::object::Tool;

/// Where Argo CD is, unless its Applications are elsewhere.
pub const ARGO_CD: &str = "argocd";
pub const FLUX: &str = "flux-system";

/// The namespace that a tool lives in where nothing says otherwise.
pub(crate) fn home(tool: Tool) -> &'static str {
    match tool {
        Tool::ArgoCd => ARGO_CD,
        Tool::Flux => FLUX,
    }
}

/// What Argo CD's are called, with the name of its installation in front.
const ARGO_CDS: [&str; 4] =
    ["application-controller", "repo-server", "applicationset-controller", "argocd-server"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Controller {
    pub tool: Tool,
    pub namespace: String,
    pub name: String,
    /// `0/1`, as its row has it.
    pub ready: String,
    pub is_ready: bool,
}

/// The programs of `tool` among `rows`: its namespace's Deployments, or for Argo CD
/// its StatefulSets too.
pub fn among(rows: &Rows, tool: Tool) -> Vec<Controller> {
    let is_its = |name: &str| match tool {
        Tool::ArgoCd => ARGO_CDS.iter().any(|its| name.ends_with(its)),
        Tool::Flux => name.ends_with("-controller"),
    };
    let at = rows.columns().find("Ready");
    let its = rows.iter().filter(|row| is_its(row.id().name));
    let controller = |row: overterm_kube_rows::rows::Listed| Controller {
        tool,
        namespace: row.id().namespace.unwrap_or_default().into(),
        name: row.id().name.into(),
        ready: at.map_or("", |at| row.row().cell(at).text).trim().into(),
        is_ready: !row.is_wrong(),
    };
    its.map(controller).collect()
}

/// The tools of which what is said may be old: what [`judged`](crate::summary::judged)
/// tags them with.
pub fn unwell(controllers: &[Controller]) -> Vec<Tool> {
    let is_unwell = |tool: &Tool| controllers.iter().any(|it| it.tool == *tool && !it.is_ready);
    [Tool::ArgoCd, Tool::Flux].into_iter().filter(is_unwell).collect()
}

/// `kustomize-controller 0/1 ready in flux-system — Flux's states below may be old`,
/// above the list; `None` while all are well.
pub fn banner(controllers: &[Controller]) -> Option<String> {
    let unwell: Vec<_> = controllers.iter().filter(|it| !it.is_ready).collect();
    let whose = match self::unwell(controllers)[..] {
        [] => return None,
        [tool] => format!("{tool}'s"),
        _ => format!("{}'s and {}'s", Tool::ArgoCd, Tool::Flux),
    };
    let names: Vec<_> =
        unwell.iter().map(|it| format!("{} {}", it.name, it.ready).trim_end().to_owned()).collect();
    let places: BTreeSet<_> = unwell.iter().map(|it| &*it.namespace).collect();
    let places = places.into_iter().collect::<Vec<_>>().join(", ");
    Some(format!("{} ready in {places} — {whose} states below may be old", names.join(", ")))
}

/// Where Argo CD's own programs are looked for: where most of its Applications are.
pub fn argo_cds_namespace<'a>(applications: impl IntoIterator<Item = &'a str>) -> &'a str {
    let mut counts = BTreeMap::<&str, usize>::new();
    for namespace in applications {
        *counts.entry(namespace).or_default() += 1;
    }
    // The first by name of those that have as many.
    let most = counts.into_iter().rev().max_by_key(|(_, count)| *count);
    most.map_or(ARGO_CD, |(namespace, _)| namespace)
}

#[cfg(test)]
mod tests {
    use overterm_kube_rows::kind::Kind;
    use overterm_kube_rows::table::Reader;
    use serde_json::json;

    use super::*;

    /// These workloads of `namespace`, each with its Ready cell.
    fn rows(resource: &str, namespace: &str, of: &[(&str, &str)]) -> Rows {
        let kind = Kind::new("apps", "v1", resource, true);
        let row = |(name, ready): &(&str, &str)| {
            let metadata = json!({ "name": name, "namespace": namespace });
            json!({ "cells": [name, ready, 1, 1], "object": { "metadata": metadata } })
        };
        let columns = ["Name", "Ready", "Up-to-date", "Available"];
        let columns = columns.map(|name| json!({ "name": name }));
        let of: Vec<_> = of.iter().map(row).collect();
        let answer = json!({ "kind": "Table", "columnDefinitions": columns, "rows": of });
        let mut rows = Rows::new(kind.clone());
        let table = Reader::new(&kind, Some(namespace)).read(answer.to_string().as_bytes(), None);
        rows.list(Some(namespace), table.unwrap(), 0);
        rows
    }

    #[test]
    fn one_that_is_not_ready_is_said_and_so_is_whose_it_is() {
        let flux = [
            ("kustomize-controller", "0/1"),
            ("source-controller", "1/1"),
            ("weave-gitops", "0/1"),
        ];
        let flux = among(&rows("deployments", FLUX, &flux), Tool::Flux);
        let names: Vec<_> = flux.iter().map(|it| &*it.name).collect();
        assert_eq!(names, ["kustomize-controller", "source-controller"]);
        assert_eq!(unwell(&flux), [Tool::Flux]);
        assert_eq!(
            banner(&flux).unwrap(),
            "kustomize-controller 0/1 ready in flux-system — Flux's states below may be old"
        );
        assert_eq!((banner(&flux[1..]), unwell(&flux[1..])), (None, vec![]));

        let argo =
            [("argocd-server", "2/2"), ("acme-argocd-repo-server", "0/2"), ("argocd-redis", "0/1")];
        let mut all = among(&rows("deployments", "gitops", &argo), Tool::ArgoCd);
        let sets = [("argocd-application-controller", "0/1")];
        all.extend(among(&rows("statefulsets", "gitops", &sets), Tool::ArgoCd));
        assert_eq!(all.len(), 3);
        assert_eq!(
            banner(&all).unwrap(),
            "acme-argocd-repo-server 0/2, argocd-application-controller 0/1 ready in gitops — \
             Argo CD's states below may be old"
        );
        all.extend(flux);
        assert_eq!(unwell(&all), [Tool::ArgoCd, Tool::Flux]);
        let said = banner(&all).unwrap();
        let end = "ready in flux-system, gitops — Argo CD's and Flux's states below may be old";
        assert!(said.ends_with(end), "{said}");
    }

    #[test]
    fn argo_cd_is_where_most_of_its_applications_are() {
        let of = |namespaces: &[&'static str]| argo_cds_namespace(namespaces.iter().copied());
        assert_eq!(of(&[]), "argocd");
        assert_eq!(of(&["argocd", "team-a", "team-a"]), "team-a");
        assert_eq!(of(&["team-b", "team-a"]), "team-a");
    }
}
