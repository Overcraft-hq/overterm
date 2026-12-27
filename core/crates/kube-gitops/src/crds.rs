//! What is read, held against Argo CD's and Flux's own definitions: each key is
//! one they have, where it is read. The files are pinned beside the Mac app's
//! tests, whose script fetches them; nothing is downloaded here.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::object::Role;
use crate::wire::KEYS;

const FILES: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../../Tests/OvertermTests/Fixtures/gitops-crds");

const APPLICATIONS: &str = "applications.argoproj.io";
const SETS: &str = "applicationsets.argoproj.io";
const KUSTOMIZATIONS: &str = "kustomizations.kustomize.toolkit.fluxcd.io";
const RELEASES: &str = "helmreleases.helm.toolkit.fluxcd.io";
const GIT: &str = "gitrepositories.source.toolkit.fluxcd.io";
const OCI: &str = "ocirepositories.source.toolkit.fluxcd.io";
const CHARTS: &str = "helmcharts.source.toolkit.fluxcd.io";
const BUCKETS: &str = "buckets.source.toolkit.fluxcd.io";

/// Where each record is read, `[]` for the entries of a list. A record that is
/// read in several places needs each of its keys in one of them.
const PLACES: &[(&str, &str, &str)] = &[
    ("Spec", APPLICATIONS, "spec"),
    ("Spec", KUSTOMIZATIONS, "spec"),
    ("Spec", RELEASES, "spec"),
    ("Spec", GIT, "spec"),
    ("Spec", BUCKETS, "spec"),
    ("ArgoSource", APPLICATIONS, "spec.source"),
    ("ArgoSource", APPLICATIONS, "spec.sources.[]"),
    ("Destination", APPLICATIONS, "spec.destination"),
    ("SyncPolicy", APPLICATIONS, "spec.syncPolicy"),
    ("Automated", APPLICATIONS, "spec.syncPolicy.automated"),
    ("Retry", APPLICATIONS, "spec.syncPolicy.retry"),
    ("Reference", KUSTOMIZATIONS, "spec.sourceRef"),
    ("Reference", RELEASES, "spec.chartRef"),
    ("ChartTemplate", RELEASES, "spec.chart"),
    ("ChartSpec", RELEASES, "spec.chart.spec"),
    ("KubeConfig", KUSTOMIZATIONS, "spec.kubeConfig"),
    ("Named", KUSTOMIZATIONS, "spec.kubeConfig.secretRef"),
    ("Named", RELEASES, "spec.kubeConfig.configMapRef"),
    ("GitReference", GIT, "spec.ref"),
    ("Status", APPLICATIONS, "status"),
    ("Status", KUSTOMIZATIONS, "status"),
    ("Status", RELEASES, "status"),
    ("Status", OCI, "status"),
    ("Sync", APPLICATIONS, "status.sync"),
    ("Health", APPLICATIONS, "status.health"),
    ("Condition", KUSTOMIZATIONS, "status.conditions.[]"),
    ("Condition", SETS, "status.conditions.[]"),
    ("OperationState", APPLICATIONS, "status.operationState"),
    ("Operation", APPLICATIONS, "status.operationState.operation"),
    ("InitiatedBy", APPLICATIONS, "status.operationState.operation.initiatedBy"),
    ("SyncResult", APPLICATIONS, "status.operationState.syncResult"),
    ("SyncedResource", APPLICATIONS, "status.operationState.syncResult.resources.[]"),
    ("HistoryEntry", APPLICATIONS, "status.history.[]"),
    ("HistoryEntry", RELEASES, "status.history.[]"),
    ("ResourceEntry", APPLICATIONS, "status.resources.[]"),
    ("Summary", APPLICATIONS, "status.summary"),
    ("Inventory", KUSTOMIZATIONS, "status.inventory"),
    ("InventoryEntry", KUSTOMIZATIONS, "status.inventory.entries.[]"),
    ("Artifact", OCI, "status.artifact"),
    ("WholeStatus", APPLICATIONS, "status"),
    ("WholeOperation", APPLICATIONS, "status.operationState"),
    ("WholeResult", APPLICATIONS, "status.operationState.syncResult"),
    ("Resource", APPLICATIONS, "status.resources.[]"),
    ("HealthStatus", APPLICATIONS, "status.resources.[].health"),
    ("ManagingStatus", APPLICATIONS, "status"),
    ("ManagedName", APPLICATIONS, "status.resources.[]"),
];
/// Every object has these, or the server makes them, or their keys are anybody's.
const NOT_THEIRS: &str = "Object List ListMetadata Metadata Labels Annotations OwnerReference \
                          ManagedField OwnedFields OwnedSpec ArtifactMetadata Whole Managing";

/// Each definition's own name, with the paths of all its keys: `/` between them,
/// a list's entries where the list is.
fn definitions() -> BTreeMap<String, BTreeSet<String>> {
    let mut all = BTreeMap::new();
    for file in fs::read_dir(FILES).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "yaml") {
            for text in fs::read_to_string(&path).unwrap().replace("\r\n", "\n").split("\n---\n") {
                let (keys, name) = keys(text);
                all.extend(name.map(|name| (name, keys)));
            }
        }
    }
    all
}

/// As much of YAML as a generated definition has: keys by how far they are set
/// in, and text over several lines, which has none.
fn keys(text: &str) -> (BTreeSet<String>, Option<String>) {
    let mut open: Vec<(usize, &str)> = Vec::new();
    let (mut all, mut name) = (BTreeSet::new(), None);
    let mut text_under = None;
    for line in text.lines() {
        let mut rest = line.trim_start();
        let mut indent = line.len() - rest.len();
        if rest.is_empty() || text_under.is_some_and(|under| indent > under) {
            continue;
        }
        text_under = None;
        while let Some(entry) = rest.strip_prefix("- ") {
            indent += 2;
            rest = entry;
        }
        let Some((key, value)) = rest.split_once(':') else { continue };
        if key.contains(' ') || !(value.is_empty() || value.starts_with(' ')) {
            continue;
        }
        if value.trim_start().starts_with(['|', '>']) {
            text_under = Some(indent);
        }
        open.retain(|(before, _)| *before < indent);
        open.push((indent, key));
        let path: Vec<&str> = open.iter().map(|(_, key)| *key).collect();
        if path == ["metadata", "name"] {
            name = Some(value.trim().to_owned());
        }
        all.insert(path.join("/"));
    }
    (all, name)
}

/// `status.history.[]` as a definition has it.
fn schema(place: &str) -> String {
    let parts = place.split('.').map(|part| match part {
        "[]" => "/items".into(),
        name => format!("/properties/{name}"),
    });
    format!("spec/versions/schema/openAPIV3Schema{}", parts.collect::<String>())
}

#[test]
fn every_key_that_is_read_is_one_they_have() {
    let definitions = definitions();
    for (record, keys) in KEYS {
        let places: Vec<_> = PLACES.iter().filter(|(of, ..)| of == record).collect();
        let is_theirs = !NOT_THEIRS.split_whitespace().any(|name| name == *record);
        assert_eq!(is_theirs, !places.is_empty(), "{record}");
        for (_, definition, place) in &places {
            assert!(definitions[*definition].contains(&schema(place)), "{definition} {place}");
        }
        for key in *keys {
            let has = |(_, definition, place): &&&(&str, &str, &str)| {
                definitions[*definition].contains(&format!("{}/properties/{key}", schema(place)))
            };
            assert!(!is_theirs || places.iter().any(|place| has(&place)), "{record}: {key}");
        }
    }
}

#[test]
fn what_the_rules_stand_on_is_where_they_look() {
    let definitions = definitions();
    for (definition, places) in [
        (
            APPLICATIONS,
            "spec.syncPolicy.automated.enabled spec.syncPolicy.automated.selfHeal \
             spec.syncPolicy.retry.limit status.sync.revisions status.operationState.retryCount \
             status.operationState.syncResult.revisions status.history.[].revisions \
             status.history.[].deployedAt status.resources.[].requiresPruning \
             status.resourceHealthSource status.reconciledAt status.summary.images",
        ),
        (SETS, "status.conditions.[].type"),
        (
            KUSTOMIZATIONS,
            "status.inventory.entries.[].id status.lastAttemptedRevision spec.retryInterval \
             spec.dependsOn.[].name spec.suspend",
        ),
        (
            RELEASES,
            "status.history.[].chartVersion status.history.[].status spec.chartRef.kind \
             spec.chart.spec.sourceRef.name status.lastAttemptedRevisionDigest spec.suspend",
        ),
        (OCI, "status.artifact.metadata spec.ref"),
        (GIT, "spec.ref.commit status.artifact.lastUpdateTime"),
        (CHARTS, "spec.chart spec.sourceRef.kind"),
        (BUCKETS, "spec.endpoint"),
    ] {
        for place in places.split_whitespace() {
            assert!(definitions[definition].contains(&schema(place)), "{definition} {place}");
        }
    }
}

#[test]
fn every_kind_that_is_read_is_defined() {
    assert!(Path::new(FILES).is_dir());
    let definitions = definitions();
    assert_eq!(definitions.len(), 10, "{:?}", definitions.keys());
    for role in Role::ALL {
        let name = format!("{}.{}", role.resource(), role.group());
        assert!(definitions.contains_key(&name), "{name}");
    }
}
