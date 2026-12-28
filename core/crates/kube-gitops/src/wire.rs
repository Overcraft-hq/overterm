//! What is read of an object, and all that is read of it.
//!
//! Nothing here holds a value, a parameter, a patch or a manifest: not a chart's
//! `values`, a generator's `elements`, a Kustomization's `postBuild`, Argo CD's
//! copies of a source in its `status`, nor `kubectl`'s copy of the whole object.
//! A new key is one to think about: the test below has the list again.

use std::collections::{BTreeSet, VecDeque};

use serde::Deserialize;
use serde::de::Deserializer;
use serde_json::value::RawValue;

use crate::detail::Few;
use crate::read::{Address, Field, Message, Moment, Read, Span, There, Verbatim, entries, records};
use crate::source::inventory_namespace;

records! {
    Object {
        api_version: String = "apiVersion",
        kind: String = "kind",
        metadata: Box<Metadata> = "metadata",
        spec: Box<Spec> = "spec",
        status: Box<Status> = "status",
    }

    /// One page of a list.
    List {
        metadata: ListMetadata = "metadata",
        items: Items = "items",
    }

    ListMetadata {
        next: String = "continue",
        remaining: i64 = "remainingItemCount",
    }

    Metadata {
        name: String = "name",
        namespace: String = "namespace",
        uid: String = "uid",
        resource_version: String = "resourceVersion",
        generation: i64 = "generation",
        created: Moment = "creationTimestamp",
        deleted: There = "deletionTimestamp",
        labels: Labels = "labels",
        annotations: Annotations = "annotations",
        owners: Vec<OwnerReference> = "ownerReferences",
        fields: Vec<ManagedField> = "managedFields",
    }

    /// The labels that say who deploys it, and no other.
    Labels {
        argo_instance: String = "argocd.argoproj.io/instance",
        app_instance: String = "app.kubernetes.io/instance",
        kustomize_name: String = "kustomize.toolkit.fluxcd.io/name",
        kustomize_namespace: String = "kustomize.toolkit.fluxcd.io/namespace",
        helm_name: String = "helm.toolkit.fluxcd.io/name",
        helm_namespace: String = "helm.toolkit.fluxcd.io/namespace",
    }

    /// Never `kubectl`'s last applied copy of it.
    Annotations {
        tracking_id: Verbatim = "argocd.argoproj.io/tracking-id",
        helm_release: String = "meta.helm.sh/release-name",
        manifest_paths: String = "argocd.argoproj.io/manifest-generate-paths",
    }

    OwnerReference {
        kind: String = "kind",
        name: String = "name",
    }

    /// Who set which fields and when: of the fields only whether `spec` and its
    /// `suspend` are among them.
    ManagedField {
        manager: String = "manager",
        time: Moment = "time",
        fields: OwnedFields = "fieldsV1",
    }

    OwnedFields {
        spec: OwnedSpec = "f:spec",
    }

    OwnedSpec {
        suspend: There = "f:suspend",
    }

    Spec {
        // Argo CD's.
        source: ArgoSource = "source",
        sources: Vec<ArgoSource> = "sources",
        destination: Destination = "destination",
        sync_policy: SyncPolicy = "syncPolicy",
        // Flux's.
        suspend: bool = "suspend",
        interval: Span = "interval",
        retry_interval: Span = "retryInterval",
        path: String = "path",
        prune: bool = "prune",
        target_namespace: String = "targetNamespace",
        source_ref: Reference = "sourceRef",
        chart_ref: Reference = "chartRef",
        chart: Chart = "chart",
        depends_on: Vec<Reference> = "dependsOn",
        kube_config: KubeConfig = "kubeConfig",
        url: Address = "url",
        reference: GitReference = "ref",
        endpoint: Address = "endpoint",
    }

    /// Where from, and never what it is rendered with.
    ArgoSource {
        url: Address = "repoURL",
        path: String = "path",
        chart: String = "chart",
        target_revision: String = "targetRevision",
        reference: String = "ref",
    }

    Destination {
        server: Address = "server",
        name: String = "name",
        namespace: String = "namespace",
    }

    SyncPolicy {
        automated: Automated = "automated",
        retry: Retry = "retry",
    }

    Automated {
        enabled: bool = "enabled",
        prune: bool = "prune",
        self_heal: bool = "selfHeal",
    }

    Retry {
        limit: i64 = "limit",
    }

    /// A Flux object that names another.
    Reference {
        kind: String = "kind",
        name: String = "name",
        namespace: String = "namespace",
    }

    ChartTemplate {
        spec: ChartSpec = "spec",
    }

    ChartSpec {
        chart: String = "chart",
        version: String = "version",
        source_ref: Reference = "sourceRef",
    }

    /// The name of the Secret or ConfigMap, and nothing in it.
    KubeConfig {
        secret: Named = "secretRef",
        config_map: Named = "configMapRef",
    }

    Named {
        name: String = "name",
    }

    GitReference {
        branch: String = "branch",
        tag: String = "tag",
        semver: String = "semver",
        name: String = "name",
        commit: String = "commit",
    }

    Status {
        // Argo CD's.
        sync: Sync = "sync",
        health: Health = "health",
        operation: OperationState = "operationState",
        history: Ends = "history",
        reconciled: Moment = "reconciledAt",
        health_source: String = "resourceHealthSource",
        resources: Resources = "resources",
        summary: Summary = "summary",
        // Both.
        conditions: Vec<Condition> = "conditions",
        observed_generation: i64 = "observedGeneration",
        // Flux's.
        applied: String = "lastAppliedRevision",
        attempted: String = "lastAttemptedRevision",
        attempted_digest: String = "lastAttemptedRevisionDigest",
        inventory: Inventory = "inventory",
        artifact: Artifact = "artifact",
    }

    Sync {
        status: String = "status",
        revision: String = "revision",
        revisions: Vec<String> = "revisions",
    }

    Health {
        status: String = "status",
        message: Message = "message",
    }

    Condition {
        kind: String = "type",
        status: String = "status",
        reason: String = "reason",
        message: Message = "message",
        since: Moment = "lastTransitionTime",
    }

    OperationState {
        phase: String = "phase",
        message: Message = "message",
        started: Moment = "startedAt",
        finished: Moment = "finishedAt",
        retries: i64 = "retryCount",
        operation: Operation = "operation",
        result: SyncResult = "syncResult",
    }

    Operation {
        by: InitiatedBy = "initiatedBy",
    }

    InitiatedBy {
        name: String = "username",
        is_automated: bool = "automated",
    }

    SyncResult {
        revision: String = "revision",
        revisions: Vec<String> = "revisions",
        resources: FirstFailed = "resources",
    }

    SyncedResource {
        kind: String = "kind",
        name: String = "name",
        namespace: String = "namespace",
        status: String = "status",
        message: Message = "message",
    }

    /// An entry of Argo CD's history, or of a HelmRelease's.
    HistoryEntry {
        id: i64 = "id",
        revision: String = "revision",
        revisions: Vec<String> = "revisions",
        deployed: Moment = "deployedAt",
        chart_version: String = "chartVersion",
        status: String = "status",
        last_deployed: Moment = "lastDeployed",
    }

    ResourceEntry {
        namespace: String = "namespace",
        needs_pruning: bool = "requiresPruning",
    }

    Summary {
        images: Vec<String> = "images",
    }

    Inventory {
        entries: InventoryEntries = "entries",
    }

    InventoryEntry {
        id: String = "id",
    }

    Artifact {
        revision: String = "revision",
        updated: Moment = "lastUpdateTime",
        metadata: ArtifactMetadata = "metadata",
    }

    ArtifactMetadata {
        source: Address = "org.opencontainers.image.source",
        revision: String = "org.opencontainers.image.revision",
    }

    // What an Application's own page shows besides.

    Whole {
        status: WholeStatus = "status",
    }

    WholeStatus {
        history: History = "history",
        resources: Unsynced = "resources",
        operation: WholeOperation = "operationState",
    }

    WholeOperation {
        result: WholeResult = "syncResult",
    }

    WholeResult {
        resources: Failed = "resources",
    }

    Resource {
        group: String = "group",
        version: String = "version",
        kind: String = "kind",
        namespace: String = "namespace",
        name: String = "name",
        status: String = "status",
        needs_pruning: bool = "requiresPruning",
        health: HealthStatus = "health",
    }

    HealthStatus {
        status: String = "status",
    }

    // What an Application manages, one by one: only to look one up.

    Managing {
        status: ManagingStatus = "status",
    }

    ManagingStatus {
        resources: ManagedNames = "resources",
    }

    ManagedName {
        group: String = "group",
        kind: String = "kind",
        namespace: String = "namespace",
        name: String = "name",
    }
}

/// `revisions` where it has any, else the one `revision`: an Application with
/// several sources says the first, with one the second. A source of which nothing
/// was fetched yet keeps its place, empty.
pub(crate) fn revisions(many: Option<Vec<String>>, one: Option<String>) -> Vec<String> {
    many.filter(|many| !many.is_empty()).unwrap_or_else(|| one.into_iter().collect())
}

/// How many objects of a page are read. No more than 500 are asked for at once.
const MOST_ITEMS: usize = 10_000;
/// In how many namespaces an object deploys, at most, as far as is kept.
const MOST_NAMESPACES: usize = 64;
/// How much of its history an Application's page shows.
const HISTORY: usize = 10;
/// How many of its resources that page lists; the rest are counted.
const LISTED: usize = 50;

/// `spec.chart`: a HelmRelease's template, or the word a HelmChart has there.
#[derive(Debug)]
pub(crate) enum Chart {
    Template(ChartSpec),
    Name(String),
}

impl Field for Chart {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let raw = <&RawValue>::deserialize(value)?.get();
        // It was read once, so it is read again without a fault.
        Ok(match raw.starts_with('"') {
            true => {
                serde_json::from_str::<Read<String>>(raw).ok().and_then(|it| it.0).map(Self::Name)
            }
            false => serde_json::from_str::<Read<ChartTemplate>>(raw)
                .ok()
                .and_then(|it| it.0?.spec)
                .map(Self::Template),
        })
    }
}

#[derive(Debug)]
pub(crate) struct Items(pub(crate) Vec<Object>);

impl Field for Items {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut items = Vec::new();
        let read = entries(value, |item: Option<Object>| {
            items.extend(item.filter(|_| items.len() < MOST_ITEMS));
        })?;
        Ok(read.map(|()| Self(items)))
    }
}

/// The two ends of a history: Argo CD's newest is the last, a HelmRelease's the
/// first.
#[derive(Debug, Default)]
pub(crate) struct Ends {
    pub(crate) first: Option<HistoryEntry>,
    /// `None` where the first is the last.
    after: Option<Option<HistoryEntry>>,
}

impl Ends {
    pub(crate) fn last(self) -> Option<HistoryEntry> {
        self.after.unwrap_or(self.first)
    }
}

impl Field for Ends {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut ends = Self::default();
        let mut are_any = false;
        let read = entries(value, |entry| match are_any {
            true => ends.after = Some(entry),
            false => {
                are_any = true;
                ends.first = entry;
            }
        })?;
        Ok(read.map(|()| ends))
    }
}

/// The first resource that failed to sync.
#[derive(Debug)]
pub(crate) struct FirstFailed(pub(crate) Option<SyncedResource>);

impl Field for FirstFailed {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut first = None;
        let read = entries(value, |resource: Option<SyncedResource>| {
            if first.is_none() {
                first = resource.filter(SyncedResource::has_failed);
            }
        })?;
        Ok(read.map(|()| Self(first)))
    }
}

impl SyncedResource {
    fn has_failed(&self) -> bool {
        self.status.as_deref() == Some("SyncFailed")
    }
}

/// What an object manages: how many, where, and how many of them git no longer
/// has.
#[derive(Debug, Default)]
pub(crate) struct Resources {
    pub(crate) count: usize,
    pub(crate) namespaces: BTreeSet<String>,
    pub(crate) has_more: bool,
    pub(crate) to_prune: usize,
}

impl Resources {
    fn add(&mut self, namespace: Option<String>) {
        self.count += 1;
        let Some(namespace) = namespace else { return };
        if self.namespaces.len() < MOST_NAMESPACES {
            self.namespaces.insert(namespace);
        } else if !self.namespaces.contains(&namespace) {
            self.has_more = true;
        }
    }
}

impl Field for Resources {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut all = Self::default();
        let read = entries(value, |entry: Option<ResourceEntry>| {
            let Some(entry) = entry else { return };
            all.add(entry.namespace);
            all.to_prune += usize::from(entry.needs_pruning == Some(true));
        })?;
        Ok(read.map(|()| all))
    }
}

#[derive(Debug, Default)]
pub(crate) struct ManagedNames(pub(crate) Vec<ManagedName>);

impl Field for ManagedNames {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut all = Vec::new();
        let read = entries(value, |entry: Option<ManagedName>| all.extend(entry))?;
        Ok(read.map(|()| Self(all)))
    }
}

/// The same of a Kustomization's inventory.
#[derive(Debug)]
pub(crate) struct InventoryEntries(pub(crate) Resources);

impl Field for InventoryEntries {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut all = Resources::default();
        let read = entries(value, |entry: Option<InventoryEntry>| {
            let Some(entry) = entry else { return };
            all.add(entry.id.as_deref().and_then(inventory_namespace).map(Into::into));
        })?;
        Ok(read.map(|()| Self(all)))
    }
}

/// The last entries, the newest last.
#[derive(Debug, Default)]
pub(crate) struct History(pub(crate) Vec<HistoryEntry>);

impl Field for History {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut last = VecDeque::new();
        let read = entries(value, |entry: Option<HistoryEntry>| {
            last.extend(entry);
            if last.len() > HISTORY {
                last.pop_front();
            }
        })?;
        Ok(read.map(|()| Self(last.into())))
    }
}

fn few_of<'de, T: Field, D: Deserializer<'de>>(
    value: D,
    is_wanted: fn(&T) -> bool,
) -> Result<Option<Few<T>>, D::Error> {
    let mut few = Few::default();
    let read = entries(value, |entry: Option<T>| {
        let Some(entry) = entry.filter(is_wanted) else { return };
        match few.first.len() < LISTED {
            true => few.first.push(entry),
            false => few.more += 1,
        }
    })?;
    Ok(read.map(|()| few))
}

/// The resources that are not as git has them.
#[derive(Debug, Default)]
pub(crate) struct Unsynced(pub(crate) Few<Resource>);

impl Field for Unsynced {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let is_wanted = |resource: &Resource| {
            resource.status.as_deref() == Some("OutOfSync") || resource.needs_pruning == Some(true)
        };
        Ok(few_of(value, is_wanted)?.map(Self))
    }
}

/// The resources that failed to sync.
#[derive(Debug, Default)]
pub(crate) struct Failed(pub(crate) Few<SyncedResource>);

impl Field for Failed {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        Ok(few_of(value, SyncedResource::has_failed)?.map(Self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What may be read, gone through by a person: a key that is new here is one
    /// to think about first.
    const REVIEWED: &[(&str, &str)] = &[
        ("Object", "apiVersion kind metadata spec status"),
        ("List", "metadata items"),
        ("ListMetadata", "continue remainingItemCount"),
        (
            "Metadata",
            "name namespace uid resourceVersion generation creationTimestamp deletionTimestamp \
             labels annotations ownerReferences managedFields",
        ),
        (
            "Labels",
            "argocd.argoproj.io/instance app.kubernetes.io/instance \
             kustomize.toolkit.fluxcd.io/name kustomize.toolkit.fluxcd.io/namespace \
             helm.toolkit.fluxcd.io/name helm.toolkit.fluxcd.io/namespace",
        ),
        (
            "Annotations",
            "argocd.argoproj.io/tracking-id meta.helm.sh/release-name \
             argocd.argoproj.io/manifest-generate-paths",
        ),
        ("OwnerReference", "kind name"),
        ("ManagedField", "manager time fieldsV1"),
        ("OwnedFields", "f:spec"),
        ("OwnedSpec", "f:suspend"),
        (
            "Spec",
            "source sources destination syncPolicy suspend interval retryInterval path prune \
             targetNamespace sourceRef chartRef chart dependsOn kubeConfig url ref endpoint",
        ),
        ("ArgoSource", "repoURL path chart targetRevision ref"),
        ("Destination", "server name namespace"),
        ("SyncPolicy", "automated retry"),
        ("Automated", "enabled prune selfHeal"),
        ("Retry", "limit"),
        ("Reference", "kind name namespace"),
        ("ChartTemplate", "spec"),
        ("ChartSpec", "chart version sourceRef"),
        ("KubeConfig", "secretRef configMapRef"),
        ("Named", "name"),
        ("GitReference", "branch tag semver name commit"),
        (
            "Status",
            "sync health operationState history reconciledAt resourceHealthSource resources \
             summary conditions observedGeneration lastAppliedRevision lastAttemptedRevision \
             lastAttemptedRevisionDigest inventory artifact",
        ),
        ("Sync", "status revision revisions"),
        ("Health", "status message"),
        ("Condition", "type status reason message lastTransitionTime"),
        ("OperationState", "phase message startedAt finishedAt retryCount operation syncResult"),
        ("Operation", "initiatedBy"),
        ("InitiatedBy", "username automated"),
        ("SyncResult", "revision revisions resources"),
        ("SyncedResource", "kind name namespace status message"),
        ("HistoryEntry", "id revision revisions deployedAt chartVersion status lastDeployed"),
        ("ResourceEntry", "namespace requiresPruning"),
        ("Summary", "images"),
        ("Inventory", "entries"),
        ("InventoryEntry", "id"),
        ("Artifact", "revision lastUpdateTime metadata"),
        ("ArtifactMetadata", "org.opencontainers.image.source org.opencontainers.image.revision"),
        ("Whole", "status"),
        ("WholeStatus", "history resources operationState"),
        ("WholeOperation", "syncResult"),
        ("WholeResult", "resources"),
        ("Resource", "group version kind namespace name status requiresPruning health"),
        ("HealthStatus", "status"),
        ("Managing", "status"),
        ("ManagingStatus", "resources"),
        ("ManagedName", "group kind namespace name"),
    ];

    #[test]
    fn only_what_somebody_went_through_is_read() {
        let read: Vec<(&str, String)> =
            KEYS.iter().map(|(record, keys)| (*record, keys.join(" "))).collect();
        let reviewed: Vec<(&str, String)> =
            REVIEWED.iter().map(|(record, keys)| (*record, (*keys).to_owned())).collect();
        assert_eq!(read, reviewed);
    }

    #[test]
    fn nothing_that_may_hold_a_secret_is_on_the_list() {
        for never in FORBIDDEN.split_whitespace() {
            for (record, keys) in KEYS {
                assert!(!keys.contains(&never), "{record} reads {never}");
            }
        }
        // Argo CD copies the source, with its values, into its status.
        let of_status = KEYS.iter().skip_while(|(record, _)| *record != "Status");
        for (record, keys) in of_status {
            assert!(!keys.contains(&"source") && !keys.contains(&"sources"), "{record}");
        }
    }

    const FORBIDDEN: &str = include_str!("../tests/common/forbidden.txt");

    #[test]
    fn a_history_has_two_ends() {
        let ends = |list: &str| {
            let ends = serde_json::from_str::<Read<Ends>>(list).unwrap().0.unwrap();
            let revision = |entry: Option<HistoryEntry>| entry.and_then(|entry| entry.revision);
            (revision(ends.first.as_ref().map(copy)), revision(ends.last()))
        };
        fn copy(entry: &HistoryEntry) -> HistoryEntry {
            HistoryEntry { revision: entry.revision.clone(), ..Default::default() }
        }
        let one = |revision: &str| Some(revision.to_owned());
        assert_eq!(
            ends(r#"[{"revision":"1"},{"revision":"2"},{"revision":"3"}]"#),
            (one("1"), one("3"))
        );
        assert_eq!(ends(r#"[{"revision":"1"}]"#), (one("1"), one("1")));
        assert_eq!(ends("[]"), (None, None));
        // The newest can't be read, and an older one isn't it.
        assert_eq!(ends(r#"[{"revision":"1"},null]"#), (one("1"), None));
    }
}
