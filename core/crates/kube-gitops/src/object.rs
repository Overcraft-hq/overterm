//! One of Argo CD's or Flux's objects: what it deploys, from where, and how that
//! goes, as far as it says it itself.

use std::collections::BTreeSet;
use std::fmt;

use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::table::Malformed;
use serde_json::value::RawValue;

use crate::message;
use crate::owner::{Marks, Owner};
use crate::read::{Address, Message, Moment, Read, Span};
use crate::repository::Repository;
use crate::source::{Source, is_own_cluster};
use crate::tracking::Identity;
use crate::wire;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tool {
    ArgoCd,
    Flux,
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::ArgoCd => "Argo CD",
            Self::Flux => "Flux",
        })
    }
}

/// The kinds that are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    Application,
    ApplicationSet,
    Kustomization,
    HelmRelease,
    GitRepository,
    OciRepository,
    HelmRepository,
    HelmChart,
    Bucket,
}

impl Role {
    pub const ALL: [Self; 9] = [
        Self::Application,
        Self::Kustomization,
        Self::HelmRelease,
        Self::GitRepository,
        Self::OciRepository,
        Self::ApplicationSet,
        Self::HelmRepository,
        Self::HelmChart,
        Self::Bucket,
    ];

    /// Its group, its kind and its plural.
    const fn names(self) -> (&'static str, &'static str, &'static str) {
        const ARGO: &str = "argoproj.io";
        const SOURCE: &str = "source.toolkit.fluxcd.io";
        match self {
            Self::Application => (ARGO, "Application", "applications"),
            Self::ApplicationSet => (ARGO, "ApplicationSet", "applicationsets"),
            Self::Kustomization => {
                ("kustomize.toolkit.fluxcd.io", "Kustomization", "kustomizations")
            }
            Self::HelmRelease => ("helm.toolkit.fluxcd.io", "HelmRelease", "helmreleases"),
            Self::GitRepository => (SOURCE, "GitRepository", "gitrepositories"),
            Self::OciRepository => (SOURCE, "OCIRepository", "ocirepositories"),
            Self::HelmRepository => (SOURCE, "HelmRepository", "helmrepositories"),
            Self::HelmChart => (SOURCE, "HelmChart", "helmcharts"),
            Self::Bucket => (SOURCE, "Bucket", "buckets"),
        }
    }

    pub fn group(self) -> &'static str {
        self.names().0
    }

    /// `Kustomization`, as a manifest has it.
    pub fn kind(self) -> &'static str {
        self.names().1
    }

    /// The plural in paths: `kustomizations`.
    pub fn resource(self) -> &'static str {
        self.names().2
    }

    fn of(group: &str, kind: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| (role.group(), role.kind()) == (group, kind))
    }

    /// The role of a kind a cluster serves.
    pub fn of_kind(kind: &Kind) -> Option<Self> {
        let is_it =
            |role: &Self| (role.group(), role.resource()) == (&*kind.group, &*kind.resource);
        Self::ALL.into_iter().find(is_it)
    }

    pub fn tool(self) -> Tool {
        match self {
            Self::Application | Self::ApplicationSet => Tool::ArgoCd,
            _ => Tool::Flux,
        }
    }

    /// What `flux` calls it: `kustomization`, `source git`.
    pub fn flux(self) -> Option<&'static str> {
        Some(match self {
            Self::Application | Self::ApplicationSet => return None,
            Self::Kustomization => "kustomization",
            Self::HelmRelease => "helmrelease",
            Self::GitRepository => "source git",
            Self::OciRepository => "source oci",
            Self::HelmRepository => "source helm",
            Self::HelmChart => "source chart",
            Self::Bucket => "source bucket",
        })
    }

    /// Whether Flux fetches from it.
    pub fn is_source(self) -> bool {
        self.group() == Self::Bucket.group()
    }
}

/// What names an object among those of Argo CD and Flux.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    pub role: Role,
    pub namespace: Option<String>,
    pub name: String,
}

impl Key {
    pub fn new(role: Role, namespace: Option<&str>, name: &str) -> Self {
        Self { role, namespace: namespace.map(Into::into), name: name.into() }
    }
}

/// `Kustomization flux-system/acme-infra`.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} ", self.role.kind())?;
        if let Some(namespace) = &self.namespace {
            write!(f, "{namespace}/")?;
        }
        f.write_str(&self.name)
    }
}

/// One object. Moments are milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub key: Key,
    pub api_version: String,
    pub uid: Option<String>,
    pub resource_version: Option<String>,
    pub generation: Option<i64>,
    /// The generation its controller last looked at.
    pub observed_generation: Option<i64>,
    /// When its `spec` was last changed, as far as the server remembers.
    pub spec_changed: Option<i64>,
    pub created: Option<i64>,
    pub is_deleting: bool,
    pub conditions: Vec<Condition>,
    pub sources: Vec<Source>,
    pub destination: Option<Destination>,
    /// What it deploys, once it did.
    pub managed: Option<Managed>,
    pub revisions: Revisions,
    /// What deploys the object itself.
    pub parent: Option<Owner>,
    /// The ApplicationSet that made it.
    pub made_by: Option<Key>,
    /// The first of its messages that says something, in one line's length.
    pub last_error: Option<String>,
    /// What only its own kind has.
    pub own: Own,
    pub read_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Own {
    Application(Box<Application>),
    ApplicationSet,
    Flux(Box<Flux>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    pub kind: String,
    /// `True`, `False` or `Unknown`.
    pub status: String,
    pub reason: Option<String>,
    pub message: Option<String>,
    pub since: Option<i64>,
}

impl Condition {
    pub fn is_true(&self) -> bool {
        self.status == "True"
    }

    pub fn is_false(&self) -> bool {
        self.status == "False"
    }

    /// `BuildFailed: no such file`.
    pub(crate) fn said(&self) -> Option<String> {
        let words: Vec<&str> =
            [&self.reason, &self.message].into_iter().filter_map(|word| word.as_deref()).collect();
        (!words.is_empty()).then(|| words.join(": "))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    /// Another cluster, as the object names it. `None` for the one it is in.
    ///
    /// What is deployed there isn't in this one, whatever its namespace.
    pub elsewhere: Option<String>,
    pub namespace: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Managed {
    pub count: usize,
    /// No more than 64 of them.
    pub namespaces: BTreeSet<String>,
    /// There are more namespaces than are kept: one that isn't among them may be its too.
    pub has_more: bool,
    /// How many git no longer has.
    pub to_prune: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Revisions {
    /// What is deployed: one for each of an Application's sources.
    pub applied: Vec<String>,
    /// What git has, as Argo CD last compared.
    pub wanted: Vec<String>,
    /// What Flux last tried.
    pub attempted: Option<String>,
    /// The digest of the chart it tried, where that is an OCI repository's.
    pub attempted_digest: Option<String>,
    /// A HelmRelease's newest.
    pub release: Option<Release>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub chart_version: Option<String>,
    pub status: Option<String>,
    pub deployed: Option<i64>,
}

/// What an Argo CD Application says besides.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Application {
    pub sync: Option<String>,
    pub health: Option<String>,
    pub health_message: Option<String>,
    pub auto_sync: Option<AutoSync>,
    /// How often a sync that fails is tried again, where that is said: less than
    /// nought is without end.
    pub retry_limit: Option<i64>,
    pub reconciled: Option<i64>,
    pub operation: Option<Operation>,
    /// Argo CD 3 keeps its resources' health in its own memory, so they have none.
    pub is_health_elsewhere: bool,
    /// The first twenty.
    pub images: Vec<String>,
    /// The paths that make it look at a commit.
    pub manifest_paths: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoSync {
    pub is_on: bool,
    pub prunes: bool,
    pub heals: bool,
}

/// Argo CD's last sync, or the one it is at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Operation {
    pub phase: String,
    pub started: Option<i64>,
    pub finished: Option<i64>,
    pub revisions: Vec<String>,
    pub message: Option<String>,
    pub retries: i64,
    pub by: Option<String>,
    pub is_automated: bool,
    /// The first resource that failed: `Deployment/acme-web: denied`.
    pub failed: Option<String>,
}

/// What one of Flux's objects says besides.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flux {
    pub suspended: Option<Suspension>,
    /// How often it looks, in milliseconds.
    pub interval: Option<i64>,
    pub retry_interval: Option<i64>,
    pub prunes: bool,
    pub source: Option<Key>,
    /// A chart a HelmRelease names, in place of a template for one.
    pub chart: Option<Key>,
    pub depends_on: Vec<Key>,
    /// The branch, tag or commit a source follows.
    pub follows: Option<String>,
    pub artifact: Option<Artifact>,
}

/// Since when nothing is done, and who said so, as far as the server remembers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suspension {
    pub at: Option<i64>,
    pub by: Option<String>,
}

/// What a source fetched last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub revision: Option<String>,
    pub updated: Option<i64>,
    /// The git repository an OCI artifact was made from, and the revision, where
    /// it says so.
    pub made_from: Option<(Repository, Option<String>)>,
}

/// One page of a list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub objects: Vec<Object>,
    /// What to ask for the next.
    pub next: Option<String>,
    /// How many more there are, where the server says.
    pub remaining: Option<i64>,
}

impl Page {
    /// Reads an answer to a list of `kind`. A list needn't say what kind its
    /// objects are.
    pub fn read(answer: &[u8], kind: &Kind, read_at: i64) -> Result<Self, Malformed> {
        let list = read::<wire::List>(answer)?.unwrap_or_default();
        let role = Role::of_kind(kind);
        let version = match &*kind.group {
            "" => kind.version.clone(),
            group => format!("{group}/{}", kind.version),
        };
        let objects = list.items.map(|items| items.0).unwrap_or_default().into_iter();
        let objects = objects.filter_map(|mut object| {
            object.kind = object.kind.or_else(|| Some(role?.kind().into()));
            object.api_version.get_or_insert_with(|| version.clone());
            Object::of(object, read_at)
        });
        let metadata = list.metadata.unwrap_or_default();
        Ok(Self { objects: objects.collect(), next: metadata.next, remaining: metadata.remaining })
    }
}

pub(crate) fn read<T: crate::read::Field>(answer: &[u8]) -> Result<Option<T>, Malformed> {
    Ok(serde_json::from_str::<Read<T>>(str::from_utf8(answer)?)?.0)
}

impl Object {
    /// Reads the answer to a GET. `None` for any other kind of object, of which
    /// nothing is kept, and for one without a name.
    pub fn read(answer: &[u8], read_at: i64) -> Result<Option<Self>, Malformed> {
        Ok(read::<wire::Object>(answer)?.and_then(|object| Self::of(object, read_at)))
    }

    /// Which version of an object `metadata` is of, and when its `spec` was last
    /// changed.
    pub(crate) fn version(metadata: &RawValue) -> (Option<String>, Option<i64>) {
        // It was read once, so it is read again without a fault.
        let metadata = serde_json::from_str::<Read<wire::Metadata>>(metadata.get());
        let metadata = metadata.ok().and_then(|metadata| metadata.0).unwrap_or_default();
        let fields = metadata.fields.unwrap_or_default().into_iter();
        let of_spec = fields
            .filter(|field| field.fields.as_ref().is_some_and(|fields| fields.spec.is_some()));
        (metadata.resource_version, of_spec.filter_map(|field| at(field.time)).max())
    }

    pub fn application(&self) -> Option<&Application> {
        match &self.own {
            Own::Application(own) => Some(own),
            _ => None,
        }
    }

    pub fn flux(&self) -> Option<&Flux> {
        match &self.own {
            Own::Flux(own) => Some(own),
            _ => None,
        }
    }

    pub fn condition(&self, kind: &str) -> Option<&Condition> {
        self.conditions.iter().find(|condition| condition.kind == kind)
    }

    /// The other cluster it deploys to.
    pub fn elsewhere(&self) -> Option<&str> {
        self.destination.as_ref()?.elsewhere.as_deref()
    }

    pub(crate) fn of(wire: wire::Object, read_at: i64) -> Option<Self> {
        let api_version = wire.api_version?;
        let group = api_version.split_once('/').map_or("", |(group, _)| group);
        let role = Role::of(group, &wire.kind?)?;
        let metadata = *wire.metadata?;
        let key = Key { role, namespace: metadata.namespace, name: metadata.name? };
        let spec = *wire.spec.unwrap_or_default();
        let mut status = *wire.status.unwrap_or_default();

        let mut spec_changed = None;
        let mut suspension = Suspension::default();
        for field in metadata.fields.unwrap_or_default() {
            let Some(spec) = field.fields.and_then(|fields| fields.spec) else { continue };
            let at = at(field.time);
            spec_changed = spec_changed.max(at);
            let is_first = suspension == Suspension::default();
            if spec.suspend.is_some() && (is_first || at > suspension.at) {
                suspension = Suspension { at, by: field.manager };
            }
        }

        let labels = metadata.labels.unwrap_or_default();
        let annotations = metadata.annotations.unwrap_or_default();
        let marks = Marks {
            tracking_id: annotations.tracking_id.as_ref().map(|id| &*id.0),
            argo_instance: labels.argo_instance.as_deref(),
            app_instance: labels.app_instance.as_deref(),
            helm_release: annotations.helm_release.as_deref(),
            kustomize_name: labels.kustomize_name.as_deref(),
            kustomize_namespace: labels.kustomize_namespace.as_deref(),
            helm_name: labels.helm_name.as_deref(),
            helm_namespace: labels.helm_namespace.as_deref(),
        };
        let on = Identity {
            group,
            kind: role.kind(),
            namespace: key.namespace.as_deref(),
            name: &key.name,
        };
        // One whose label has its own name is not its own parent.
        let is_itself = |owner: &Owner| (owner.role, &owner.name) == (role, &key.name);
        let parent = marks.owners(&on).into_iter().find(|owner| !is_itself(owner));
        let mut owners = metadata.owners.unwrap_or_default().into_iter();
        let made_by = owners
            .find(|owner| owner.kind.as_deref() == Some(Role::ApplicationSet.kind()))
            .and_then(|owner| {
                Some(Key::new(Role::ApplicationSet, key.namespace.as_deref(), &owner.name?))
            });

        let conditions = status.conditions.take().unwrap_or_default().into_iter();
        let mut object = Self {
            uid: metadata.uid,
            resource_version: metadata.resource_version,
            generation: metadata.generation,
            observed_generation: status.observed_generation,
            spec_changed,
            created: at(metadata.created),
            is_deleting: metadata.deleted.is_some(),
            conditions: conditions
                .filter_map(|condition| {
                    Some(Condition {
                        kind: condition.kind?,
                        status: condition.status.unwrap_or_else(|| "Unknown".into()),
                        reason: condition.reason,
                        message: said(condition.message),
                        since: at(condition.since),
                    })
                })
                .collect(),
            sources: Vec::new(),
            destination: None,
            managed: None,
            revisions: Revisions::default(),
            parent,
            made_by,
            last_error: None,
            own: Own::ApplicationSet,
            read_at,
            api_version,
            key,
        };
        match role {
            Role::Application => {
                let paths = annotations.manifest_paths.unwrap_or_default();
                object.application_of(spec, status, &paths);
            }
            Role::ApplicationSet => {}
            _ => object.flux_of(spec, status, suspension),
        }
        object.last_error = object.error().map(|error| message::line(&error));
        Some(object)
    }

    fn application_of(&mut self, spec: wire::Spec, status: wire::Status, paths: &str) {
        let sources = spec.sources.filter(|sources| !sources.is_empty());
        let sources = sources.unwrap_or_else(|| spec.source.into_iter().collect());
        self.sources = sources
            .into_iter()
            .map(|source| Source {
                url: address(source.url),
                path: source.path,
                chart: source.chart,
                target_revision: source.target_revision,
                values_for: source.reference,
            })
            .collect();
        self.destination = spec.destination.map(|to| {
            let server = to.server.map(|server| server.0);
            let is_here = is_own_cluster(server.as_deref(), to.name.as_deref());
            let elsewhere = server.or(to.name).filter(|_| !is_here);
            Destination { elsewhere, namespace: to.namespace }
        });
        let resources = status.resources;
        self.managed = resources.map(|all| Managed {
            count: all.count,
            namespaces: all.namespaces,
            has_more: all.has_more,
            to_prune: all.to_prune,
        });

        let operation = status.operation.and_then(|state| {
            let by = state.operation.and_then(|operation| operation.by).unwrap_or_default();
            let result = state.result.unwrap_or_default();
            Some(Operation {
                phase: state.phase?,
                started: at(state.started),
                finished: at(state.finished),
                revisions: wire::revisions(result.revisions, result.revision),
                message: said(state.message),
                retries: state.retries.unwrap_or_default(),
                by: by.name,
                is_automated: by.is_automated == Some(true),
                failed: result.resources.and_then(|resources| resources.0).map(|failed| {
                    let what = [failed.kind, failed.name].into_iter().flatten();
                    let what = what.collect::<Vec<_>>().join("/");
                    match failed.message {
                        Some(Message(message)) => format!("{what}: {message}"),
                        None => what,
                    }
                }),
            })
        });
        let newest = status.history.and_then(wire::Ends::last).unwrap_or_default();
        self.revisions.applied = wire::revisions(newest.revisions, newest.revision);
        if self.revisions.applied.is_empty() {
            // One that failed was never applied.
            let done = operation.as_ref().filter(|operation| operation.phase == "Succeeded");
            self.revisions.applied = done.map(|done| done.revisions.clone()).unwrap_or_default();
        }
        let sync = status.sync.unwrap_or_default();
        self.revisions.wanted = wire::revisions(sync.revisions, sync.revision);

        let policy = spec.sync_policy.unwrap_or_default();
        let health = status.health.unwrap_or_default();
        let mut images = status.summary.and_then(|summary| summary.images).unwrap_or_default();
        images.truncate(20);
        let paths = paths.split(';').map(str::trim).filter(|path| !path.is_empty());
        self.own = Own::Application(Box::new(Application {
            sync: sync.status,
            health: health.status,
            health_message: said(health.message),
            auto_sync: policy.automated.map(|automated| AutoSync {
                is_on: automated.enabled.unwrap_or(true),
                prunes: automated.prune.unwrap_or_default(),
                heals: automated.self_heal.unwrap_or_default(),
            }),
            retry_limit: policy.retry.map(|retry| retry.limit.unwrap_or_default()),
            reconciled: at(status.reconciled),
            operation,
            is_health_elsewhere: status.health_source.as_deref() == Some("appTree"),
            images,
            manifest_paths: paths.map(Into::into).collect(),
        }));
    }

    fn flux_of(&mut self, spec: wire::Spec, status: wire::Status, suspension: Suspension) {
        let role = self.key.role;
        let own_namespace = self.key.namespace.as_deref();
        let named = |role: Role, reference: wire::Reference| {
            let namespace = reference.namespace.or_else(|| own_namespace.map(Into::into));
            Some(Key { role, namespace, name: reference.name? })
        };
        let source_of = |reference: Option<wire::Reference>| {
            let mut reference = reference?;
            let role = Role::of(Role::Bucket.group(), &reference.kind.take()?)?;
            named(role, reference)
        };
        let mut flux = Flux {
            suspended: (spec.suspend == Some(true)).then_some(suspension),
            interval: spec.interval.map(|Span(interval)| interval),
            retry_interval: spec.retry_interval.map(|Span(interval)| interval),
            prunes: spec.prune == Some(true),
            ..Flux::default()
        };
        let elsewhere = spec.kube_config.map(|config| {
            let named = |of: Option<wire::Named>, field| {
                Some(format!("spec.kubeConfig.{field} {}", of?.name?))
            };
            named(config.secret, "secretRef")
                .or_else(|| named(config.config_map, "configMapRef"))
                .unwrap_or_else(|| "spec.kubeConfig".into())
        });
        let depends_on = spec.depends_on.unwrap_or_default().into_iter();
        match role {
            Role::Kustomization => {
                flux.source = source_of(spec.source_ref);
                flux.depends_on = depends_on.filter_map(|on| named(role, on)).collect();
                self.revisions.applied = status.applied.into_iter().collect();
                self.revisions.attempted = status.attempted;
                let inventory = status.inventory.and_then(|inventory| inventory.entries);
                self.managed = inventory.map(|all| Managed {
                    count: all.0.count,
                    namespaces: all.0.namespaces,
                    has_more: all.0.has_more,
                    to_prune: 0,
                });
                self.destination =
                    Some(Destination { elsewhere, namespace: spec.target_namespace });
                let of = |path| Source { path: Some(path), ..Source::default() };
                self.sources.extend(spec.path.map(of));
            }
            Role::HelmRelease => {
                flux.chart = source_of(spec.chart_ref);
                flux.depends_on = depends_on.filter_map(|on| named(role, on)).collect();
                if let Some(wire::Chart::Template(template)) = spec.chart {
                    flux.source = source_of(template.source_ref);
                    self.sources.extend(template.chart.map(|chart| Source {
                        chart: Some(chart),
                        target_revision: template.version,
                        ..Source::default()
                    }));
                }
                self.revisions.attempted = status.attempted;
                self.revisions.attempted_digest = status.attempted_digest;
                self.revisions.release =
                    status.history.and_then(|history| history.first).map(|newest| Release {
                        chart_version: newest.chart_version,
                        status: newest.status,
                        deployed: at(newest.last_deployed),
                    });
                let namespace = spec.target_namespace.or_else(|| own_namespace.map(Into::into));
                self.destination = Some(Destination { elsewhere, namespace });
            }
            _ => {
                let reference = spec.reference.unwrap_or_default();
                // The first that is said counts, in this order.
                flux.follows = reference
                    .commit
                    .or(reference.name)
                    .or(reference.semver)
                    .or(reference.tag)
                    .or(reference.branch);
                self.sources.extend(spec.url.or(spec.endpoint).map(|url| Source {
                    url: url.0,
                    target_revision: flux.follows.clone(),
                    ..Source::default()
                }));
                if role == Role::GitRepository {
                    flux.follows.get_or_insert_with(|| "master".into());
                }
                if role == Role::HelmChart {
                    flux.source = source_of(spec.source_ref);
                    if let Some(wire::Chart::Name(chart)) = spec.chart {
                        self.sources = vec![Source { chart: Some(chart), ..Source::default() }];
                    }
                }
                flux.artifact = status.artifact.map(|artifact| {
                    let metadata = artifact.metadata.unwrap_or_default();
                    let from = metadata.source.and_then(|Address(from)| Repository::of(&from));
                    Artifact {
                        revision: artifact.revision,
                        updated: at(artifact.updated),
                        made_from: from.map(|from| (from, metadata.revision)),
                    }
                });
            }
        }
        self.own = Own::Flux(Box::new(flux));
    }

    /// The first message that says something, in the order that says most.
    fn error(&self) -> Option<String> {
        let of = |kind, is: fn(&Condition) -> bool| {
            self.condition(kind).filter(|condition| is(condition)).and_then(Condition::said)
        };
        match &self.own {
            Own::Application(app) => {
                let conditions = &self.conditions;
                if let Some(error) = conditions.iter().find(|has| has.kind.ends_with("Error")) {
                    return Some(error.message.as_ref().unwrap_or(&error.kind).clone());
                }
                let failed = app.operation.as_ref().filter(|operation| operation.has_failed());
                let of_operation = failed.and_then(|operation| {
                    let words = [&operation.message, &operation.failed].into_iter().flatten();
                    let words: Vec<&str> = words.map(|word| &**word).collect();
                    (!words.is_empty()).then(|| words.join(" — "))
                });
                let is_warning = |has: &&Condition| {
                    matches!(&*has.kind, "OrphanedResourceWarning" | "SharedResourceWarning")
                };
                of_operation.or_else(|| app.health_message.clone()).or_else(|| {
                    let warning = conditions.iter().find(is_warning)?;
                    Some(match &warning.message {
                        Some(message) => format!("{}: {message}", warning.kind),
                        None => warning.kind.clone(),
                    })
                })
            }
            Own::ApplicationSet => {
                let error = self.condition("ErrorOccurred").filter(|error| error.is_true())?;
                error.message.clone().or_else(|| error.reason.clone())
            }
            Own::Flux(_) => of("Ready", Condition::is_false)
                .or_else(|| of("Stalled", Condition::is_true))
                .or_else(|| of("Reconciling", Condition::is_retrying))
                .or_else(|| of("Released", Condition::is_false))
                .or_else(|| of("Remediated", Condition::is_false)),
        }
    }
}

impl Condition {
    /// Whether Flux tries again after a failure.
    pub(crate) fn is_retrying(&self) -> bool {
        self.is_true() && self.reason.as_deref() == Some("ProgressingWithRetry")
    }
}

impl Operation {
    pub fn has_failed(&self) -> bool {
        matches!(&*self.phase, "Failed" | "Error")
    }
}

fn at(moment: Option<Moment>) -> Option<i64> {
    moment.map(|Moment(at)| at)
}

fn said(message: Option<Message>) -> Option<String> {
    message.map(|Message(text)| text)
}

fn address(address: Option<Address>) -> String {
    address.map(|Address(address)| address).unwrap_or_default()
}
