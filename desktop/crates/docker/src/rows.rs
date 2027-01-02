//! The lists: their sections and columns, a row, and the rows made from what
//! the engine said last, filtered, grouped and sorted.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use overterm_docker::apple;
use overterm_docker::builds::BuildRecord;
use overterm_docker::bytes;
use overterm_docker::compose::{ComposeProject, ProjectStatus};
use overterm_docker::filter::{DockerKey, Filter};
use overterm_docker::model::{Resource, Snapshot};
use overterm_docker::model_runner::{self, RunnerModel};
use overterm_docker::models::{
    ContainerState, ContainerSummary, ImageSummary, NetworkSummary, VolumeSummary,
};
use overterm_docker::stats::{PublishedPort, Usage};
use overterm_resource_list::{Column, Sort};

/// What the page lists, one at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Containers,
    Images,
    Volumes,
    Networks,
    /// buildx's history.
    Builds,
    /// Docker Model Runner's models.
    Models,
    /// Apple's `container`: listed only while its tool is there.
    Apple,
}

impl Section {
    pub const ALL: [Section; 7] = [
        Section::Containers,
        Section::Images,
        Section::Volumes,
        Section::Networks,
        Section::Builds,
        Section::Models,
        Section::Apple,
    ];

    /// What the engine's model lists; the rest the page reads itself.
    pub fn is_engines(self) -> bool {
        matches!(self, Section::Containers | Section::Images | Section::Volumes | Section::Networks)
    }

    pub fn title(self) -> &'static str {
        match self {
            Section::Containers => "Containers",
            Section::Images => "Images",
            Section::Volumes => "Volumes",
            Section::Networks => "Networks",
            Section::Builds => "Builds",
            Section::Models => "Models",
            Section::Apple => "Apple Containers",
        }
    }

    /// What the model reads for it besides the containers.
    pub fn resource(self) -> Option<Resource> {
        match self {
            Section::Containers | Section::Builds | Section::Models | Section::Apple => None,
            Section::Images => Some(Resource::Images),
            Section::Volumes => Some(Resource::Volumes),
            Section::Networks => Some(Resource::Networks),
        }
    }

    /// One of them, by their count.
    pub fn counted(self, count: usize) -> String {
        let (one, many) = match self {
            Section::Containers => ("container", "containers"),
            Section::Images => ("image", "images"),
            Section::Volumes => ("volume", "volumes"),
            Section::Networks => ("network", "networks"),
            Section::Builds => ("build", "builds"),
            Section::Models => ("model", "models"),
            Section::Apple => ("container", "containers"),
        };
        format!("{count} {}", if count == 1 { one } else { many })
    }
}

/// A column of any of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Col {
    Name,
    State,
    Image,
    Ports,
    Cpu,
    Memory,
    Id,
    Size,
    Created,
    Used,
    Driver,
    Scope,
    Members,
    Duration,
    Steps,
    Params,
    Address,
}

pub fn columns(section: Section) -> Vec<Column<Col>> {
    match section {
        Section::Containers => vec![
            Column::new(Col::Name, "Name", 230.0).least(120.0),
            Column::new(Col::State, "State", 170.0),
            Column::new(Col::Image, "Image", 190.0),
            Column::new(Col::Ports, "Ports", 140.0).unsorted(),
            Column::new(Col::Cpu, "CPU", 64.0)
                .number()
                .help("Of one core, as docker stats says it"),
            Column::new(Col::Memory, "Memory", 80.0).number().help("Less the page cache"),
        ],
        Section::Images => vec![
            Column::new(Col::Name, "Name", 280.0).least(120.0),
            Column::new(Col::Id, "ID", 110.0),
            Column::new(Col::Size, "Size", 80.0).number(),
            Column::new(Col::Created, "Created", 110.0),
            Column::new(Col::Used, "In Use", 100.0).number(),
        ],
        Section::Volumes => vec![
            Column::new(Col::Name, "Name", 300.0).least(120.0),
            Column::new(Col::Driver, "Driver", 90.0),
            Column::new(Col::Size, "Size", 80.0).number(),
            Column::new(Col::Used, "Used By", 100.0).number(),
        ],
        Section::Networks => vec![
            Column::new(Col::Name, "Name", 280.0).least(120.0),
            Column::new(Col::Driver, "Driver", 90.0),
            Column::new(Col::Scope, "Scope", 80.0),
            Column::new(Col::Members, "Containers", 100.0).number(),
        ],
        Section::Builds => vec![
            Column::new(Col::Name, "Name", 260.0).least(120.0),
            Column::new(Col::State, "Status", 110.0),
            Column::new(Col::Steps, "Steps", 110.0),
            Column::new(Col::Duration, "Duration", 90.0).number(),
            Column::new(Col::Created, "Started", 150.0),
        ],
        Section::Models => vec![
            Column::new(Col::Name, "Name", 240.0).least(120.0),
            Column::new(Col::State, "State", 90.0),
            Column::new(Col::Params, "Model", 240.0),
            Column::new(Col::Id, "ID", 110.0),
            Column::new(Col::Created, "Created", 110.0),
        ],
        Section::Apple => vec![
            Column::new(Col::Name, "Name", 220.0).least(120.0),
            Column::new(Col::State, "State", 90.0),
            Column::new(Col::Image, "Image", 220.0),
            Column::new(Col::Address, "Address", 130.0),
            Column::new(Col::Ports, "Ports", 140.0).unsorted(),
        ],
    }
}

/// What a row is told by, wherever it moves to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Name {
    /// A compose project's, a test run's or the others' heading, by its id.
    Group(String),
    Container(String),
    Image(String),
    Volume(String),
    Network(String),
    /// A build, by its ref.
    Build(String),
    Model(String),
    Apple(String),
}

/// How a row's dot is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Running,
    Waiting,
    Failed,
    Stopped,
}

impl Tone {
    /// What its dot says besides its colour, where shapes are asked for.
    pub fn dot_kind(self) -> overterm_window::StatusDotKind {
        use overterm_window::StatusDotKind;
        match self {
            Tone::Running => StatusDotKind::Good,
            Tone::Waiting => StatusDotKind::Pending,
            Tone::Failed => StatusDotKind::Failed,
            Tone::Stopped => StatusDotKind::Idle,
        }
    }

    pub fn of(container: &ContainerSummary) -> Tone {
        let state = container.container_state();
        if container.health_status().as_deref() == Some("unhealthy")
            || state == ContainerState::Dead
            || container.exit_code().is_some_and(|it| it != 0)
        {
            return Tone::Failed;
        }
        match state {
            ContainerState::Running => Tone::Running,
            ContainerState::Paused | ContainerState::Restarting | ContainerState::Removing => {
                Tone::Waiting
            }
            _ => Tone::Stopped,
        }
    }

    /// In a word, for who can't see the dot.
    pub fn word(self) -> &'static str {
        match self {
            Tone::Running => "running",
            Tone::Waiting => "waiting",
            Tone::Failed => "failed",
            Tone::Stopped => "stopped",
        }
    }
}

/// A heading over a group's containers.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub title: String,
    /// What follows the title: how much of it runs, where it is.
    pub said: String,
    pub tone: Tone,
    pub is_project: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Group(Group),
    Container { container: ContainerSummary, in_group: bool },
    Image { image: ImageSummary, users: usize },
    Volume { volume: VolumeSummary, users: usize },
    Network { network: NetworkSummary, members: usize },
    Build(BuildRecord),
    Model { model: RunnerModel, loaded: bool },
    Apple(apple::Container),
}

impl Row {
    pub fn name(&self) -> Name {
        match self {
            Row::Group(group) => Name::Group(group.id.clone()),
            Row::Container { container, .. } => Name::Container(container.id.clone()),
            Row::Image { image, .. } => Name::Image(image.id.clone()),
            Row::Volume { volume, .. } => Name::Volume(volume.name.clone()),
            Row::Network { network, .. } => Name::Network(network.id.clone()),
            Row::Build(build) => Name::Build(build.r#ref.clone()),
            Row::Model { model, .. } => Name::Model(model.id.clone()),
            Row::Apple(container) => Name::Apple(container.id.clone()),
        }
    }

    pub fn depth(&self) -> usize {
        match self {
            Row::Container { in_group: true, .. } => 1,
            _ => 0,
        }
    }

    /// What a column of it says.
    pub fn text(&self, column: Col, cx: &Made) -> String {
        match self {
            Row::Group(group) => match column {
                Col::Name => group.title.clone(),
                _ => String::new(),
            },
            Row::Container { container, .. } => container_text(container, column, cx),
            Row::Image { image, users } => match column {
                Col::Name => image_name(image),
                Col::Id => short(&image.id),
                Col::Size => bytes::string(image.size, false),
                Col::Created => date(image.created),
                Col::Used => counted(*users),
                _ => String::new(),
            },
            Row::Volume { volume, users } => match column {
                Col::Name => volume.name.clone(),
                Col::Driver => volume.driver.clone(),
                Col::Size => {
                    volume_size(volume).map_or_else(String::new, |it| bytes::string(it, false))
                }
                Col::Used => counted(*users),
                _ => String::new(),
            },
            Row::Network { network, members } => match column {
                Col::Name => network.name.clone(),
                Col::Driver => network.driver.clone().unwrap_or_default(),
                Col::Scope => network.scope.clone().unwrap_or_default(),
                Col::Members => counted(*members),
                _ => String::new(),
            },
            Row::Build(build) => match column {
                Col::Name => build.name.clone(),
                Col::State => build.status.clone(),
                Col::Steps => format!(
                    "{} of {} · {} cached",
                    build.completed_steps, build.total_steps, build.cached_steps
                ),
                Col::Duration => {
                    build.duration().map(BuildRecord::duration_text).unwrap_or_default()
                }
                Col::Created => {
                    build.created_at.chars().take(19).collect::<String>().replace('T', " ")
                }
                _ => String::new(),
            },
            Row::Model { model, loaded } => match column {
                Col::Name => model.name(),
                Col::State => if *loaded { "loaded" } else { "on disk" }.into(),
                Col::Params => model.summary(),
                Col::Id => model.short_id(),
                Col::Created => date(model.created),
                _ => String::new(),
            },
            Row::Apple(container) => match column {
                Col::Name => container.id.clone(),
                Col::State => container.state.word().into(),
                Col::Image => apple::short_reference(&container.image),
                Col::Address => container.address().unwrap_or_default().to_owned(),
                Col::Ports => {
                    container.ports.iter().map(apple::Port::label).collect::<Vec<_>>().join(", ")
                }
                _ => String::new(),
            },
        }
    }

    /// What is said of it to who can't see it.
    pub fn spoken(&self, cx: &Made) -> String {
        match self {
            Row::Group(group) => format!("{}, {}", group.title, group.said),
            Row::Container { container, .. } => {
                let tone = Tone::of(container).word();
                let image = &container.image;
                format!("{}, container, {tone}, {}, {image}", container.name(), container.status)
                    + &cx
                        .usage(&container.id)
                        .map(|it| format!(", CPU {}", it.cpu_label()))
                        .unwrap_or_default()
            }
            Row::Image { image, users } => {
                format!(
                    "{}, image, {}, used by {users}",
                    image_name(image),
                    bytes::string(image.size, false)
                )
            }
            Row::Volume { volume, users } => format!("{}, volume, used by {users}", volume.name),
            Row::Network { network, members } => {
                format!("{}, network, {members} containers", network.name)
            }
            Row::Build(build) => format!("{}, build, {}", build.name, build.status),
            Row::Model { model, loaded } => {
                format!("{}, model, {}", model.name(), if *loaded { "loaded" } else { "on disk" })
            }
            Row::Apple(container) => {
                format!("{}, Apple container, {}", container.id, container.state.word())
            }
        }
    }
}

fn container_text(container: &ContainerSummary, column: Col, cx: &Made) -> String {
    let usage = || cx.usage(&container.id);
    let has_stats = container.container_state().has_stats();
    match column {
        Col::Name => container.name(),
        Col::State => container.status.clone(),
        Col::Image => container.image.clone(),
        Col::Ports => ports(container, cx.remote_host.as_deref()),
        Col::Cpu if has_stats => usage().map_or_else(|| "—".into(), |it| it.cpu_label()),
        Col::Memory if has_stats => usage().map_or_else(|| "—".into(), |it| it.memory_label()),
        _ => String::new(),
    }
}

pub fn ports(container: &ContainerSummary, remote_host: Option<&str>) -> String {
    let ports = PublishedPort::of(container.ports.as_deref().unwrap_or_default(), remote_host);
    ports.iter().map(PublishedPort::label).collect::<Vec<_>>().join(", ")
}

fn counted(count: usize) -> String {
    match count {
        0 => "—".into(),
        1 => "1 container".into(),
        _ => format!("{count} containers"),
    }
}

/// `sha256:0123…` → its first twelve.
pub fn short(id: &str) -> String {
    id.strip_prefix("sha256:").unwrap_or(id).chars().take(12).collect()
}

pub fn image_name(image: &ImageSummary) -> String {
    image.tags().into_iter().next().unwrap_or_else(|| "<none>".into())
}

pub fn date(seconds: i64) -> String {
    Timestamp::from_second(seconds)
        .map_or_else(|_| String::new(), |it| it.strftime("%Y-%m-%d").to_string())
}

fn volume_size(volume: &VolumeSummary) -> Option<i64> {
    volume.usage_data.as_ref().map(|it| it.size).filter(|it| *it >= 0)
}

/// What the rows are made of, besides the snapshot: what each container
/// uses, and where a remote engine's ports are.
#[derive(Default)]
pub struct Made {
    pub usages: HashMap<String, Usage>,
    pub remote_host: Option<String>,
    /// The checkout's stack before it runs.
    pub planned: Option<ComposeProject>,
    /// What the page itself reads: builds, models, Apple's containers.
    pub builds: Vec<BuildRecord>,
    pub models: Option<model_runner::Contents>,
    pub apple: Vec<apple::Container>,
}

impl Made {
    pub fn usage(&self, id: &str) -> Option<&Usage> {
        self.usages.get(id)
    }
}

/// The rows of a section.
pub fn make(
    section: Section,
    snapshot: &Snapshot,
    filter: &str,
    folded: &HashSet<String>,
    sort: Option<Sort<Col>>,
    made: &Made,
) -> Vec<Row> {
    let filter = Filter::<DockerKey>::parse(filter);
    let mut rows = match section {
        Section::Containers => containers(snapshot, &filter, folded, sort, made),
        Section::Images => images(snapshot, &filter),
        Section::Volumes => volumes(snapshot, &filter),
        Section::Networks => networks(snapshot, &filter),
        Section::Builds => made
            .builds
            .iter()
            .filter(|it| words_match(&filter, &[&it.name, &it.status]))
            .cloned()
            .map(Row::Build)
            .collect(),
        Section::Models => made
            .models
            .iter()
            .flat_map(|it| {
                it.models.iter().map(|model| Row::Model {
                    model: model.clone(),
                    loaded: it.running.iter().any(|running| running.runs(model)),
                })
            })
            .filter(|it| match it {
                Row::Model { model, .. } => words_match(&filter, &[&model.name(), &model.id]),
                _ => true,
            })
            .collect(),
        Section::Apple => made
            .apple
            .iter()
            .filter(|it| words_match(&filter, &[&it.id, &it.image]))
            .cloned()
            .map(Row::Apple)
            .collect(),
    };
    if section != Section::Containers
        && let Some(sort) = sort
    {
        rows.sort_by(|a, b| order(a, b, sort, made));
    }
    rows
}

fn containers(
    snapshot: &Snapshot,
    filter: &Filter<DockerKey>,
    folded: &HashSet<String>,
    sort: Option<Sort<Col>>,
    made: &Made,
) -> Vec<Row> {
    let mut rows = Vec::new();
    // The checkout's stack before it runs: first, until a project takes its
    // place.
    if let Some(planned) = &made.planned
        && !snapshot.projects.iter().any(|it| overterm_docker::compose::replaces(it, planned))
        && filter.is_empty()
    {
        let services = planned.services.len();
        let mut said =
            format!("not created yet · {services} service{}", if services == 1 { "" } else { "s" });
        if let Some(folder) = &planned.working_dir {
            said.push_str(&format!(" · {folder}"));
        }
        let id = format!("planned:{}", planned.name);
        rows.push(Row::Group(Group {
            id,
            title: planned.name.clone(),
            said,
            tone: Tone::Stopped,
            is_project: true,
        }));
    }
    let mut put = |group: Group, members: Vec<&ContainerSummary>| {
        let mut shown: Vec<&ContainerSummary> =
            members.into_iter().filter(|it| filter.matches_container(it)).collect();
        if shown.is_empty() && !filter.is_empty() {
            return;
        }
        if let Some(sort) = sort {
            shown.sort_by(|a, b| container_order(a, b, sort, made));
        }
        let is_open = !folded.contains(&group.id);
        rows.push(Row::Group(group));
        if is_open {
            let in_group = true;
            rows.extend(
                shown.into_iter().map(|it| Row::Container { container: it.clone(), in_group }),
            );
        }
    };
    for project in &snapshot.projects {
        let members = project.containers();
        let tone = match project.status() {
            _ if !project.failing().is_empty() => Tone::Failed,
            ProjectStatus::Running => Tone::Running,
            ProjectStatus::Partial => Tone::Waiting,
            ProjectStatus::Stopped => Tone::Stopped,
        };
        let mut said = format!("{} of {} running", project.running(), project.expected());
        if let Some(folder) = &project.working_dir {
            said.push_str(&format!(" · {folder}"));
        }
        let id = format!("project:{}", project.name);
        put(Group { id, title: project.name.clone(), said, tone, is_project: true }, members);
    }
    for session in &snapshot.testcontainers {
        let members: Vec<_> = session.containers.iter().collect();
        let running = members.iter().filter(|it| it.container_state() == ContainerState::Running);
        let said = format!("{} of {} running", running.count(), members.len());
        let short: String = session.id.chars().take(8).collect();
        let title = if short.is_empty() {
            "Testcontainers".into()
        } else {
            format!("Testcontainers run {short}")
        };
        let id = format!("tests:{}", session.id);
        put(Group { id, title, said, tone: Tone::Running, is_project: false }, members);
    }
    if !snapshot.loose.is_empty() {
        let members: Vec<_> = snapshot.loose.iter().collect();
        let said = Section::Containers.counted(members.len());
        let group = Group {
            id: "others".into(),
            title: "Other containers".into(),
            said,
            tone: Tone::Stopped,
            is_project: false,
        };
        put(group, members);
    }
    rows
}

fn images(snapshot: &Snapshot, filter: &Filter<DockerKey>) -> Vec<Row> {
    let users = |image: &ImageSummary| -> Vec<ContainerSummary> {
        let of = |it: &&ContainerSummary| it.image_id.as_deref() == Some(image.id.as_str());
        snapshot.containers.iter().filter(of).cloned().collect()
    };
    let rows = snapshot.images.iter().filter_map(|image| {
        let users = users(image);
        filter
            .matches_image(image, &users)
            .then(|| Row::Image { image: image.clone(), users: users.len() })
    });
    rows.collect()
}

fn volumes(snapshot: &Snapshot, filter: &Filter<DockerKey>) -> Vec<Row> {
    let users = |volume: &VolumeSummary| -> Vec<ContainerSummary> {
        let mounts = |it: &&ContainerSummary| {
            it.mounts
                .iter()
                .flatten()
                .any(|mount| mount.name.as_deref() == Some(volume.name.as_str()))
        };
        snapshot.containers.iter().filter(mounts).cloned().collect()
    };
    let rows = snapshot.volumes.iter().filter_map(|volume| {
        let users = users(volume);
        filter
            .matches_volume(volume, &users)
            .then(|| Row::Volume { volume: volume.clone(), users: users.len() })
    });
    rows.collect()
}

fn networks(snapshot: &Snapshot, filter: &Filter<DockerKey>) -> Vec<Row> {
    let members = |network: &NetworkSummary| -> Vec<ContainerSummary> {
        let on = |it: &&ContainerSummary| it.network_names().contains(&network.name);
        snapshot.containers.iter().filter(on).cloned().collect()
    };
    let rows = snapshot.networks.iter().filter_map(|network| {
        let members = members(network);
        let matches = filter.matches_network(network, &members);
        matches.then(|| Row::Network { network: network.clone(), members: members.len() })
    });
    rows.collect()
}

fn number(row: &Row, column: Col, made: &Made) -> Option<f64> {
    match (row, column) {
        (Row::Container { container, .. }, Col::Cpu) => {
            made.usage(&container.id).map(|it| it.cpu_percent)
        }
        (Row::Container { container, .. }, Col::Memory) => {
            made.usage(&container.id).map(|it| it.memory_bytes as f64)
        }
        (Row::Image { image, .. }, Col::Size) => Some(image.size as f64),
        (Row::Image { image, .. }, Col::Created) => Some(image.created as f64),
        (Row::Volume { volume, .. }, Col::Size) => volume_size(volume).map(|it| it as f64),
        (Row::Image { users, .. } | Row::Volume { users, .. }, Col::Used) => Some(*users as f64),
        (Row::Network { members, .. }, Col::Members) => Some(*members as f64),
        (Row::Build(build), Col::Duration) => build.duration(),
        (Row::Model { model, .. }, Col::Created) => Some(model.created as f64),
        _ => None,
    }
}

fn order(a: &Row, b: &Row, sort: Sort<Col>, made: &Made) -> Ordering {
    let by = match (number(a, sort.column, made), number(b, sort.column, made)) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        // What has no number goes last, whichever way.
        (Some(_), None) => return Ordering::Less,
        (None, Some(_)) => return Ordering::Greater,
        (None, None) => {
            let words = |it: &Row| it.text(sort.column, made).to_lowercase();
            words(a).cmp(&words(b))
        }
    };
    let by = if sort.is_descending { by.reverse() } else { by };
    let name = |it: &Row| it.text(Col::Name, made).to_lowercase();
    by.then_with(|| name(a).cmp(&name(b)))
}

fn container_order(
    a: &ContainerSummary,
    b: &ContainerSummary,
    sort: Sort<Col>,
    made: &Made,
) -> Ordering {
    let row = |it: &ContainerSummary| Row::Container { container: it.clone(), in_group: true };
    order(&row(a), &row(b), sort, made)
}

/// Whether every term is in what is given — a negated one when it isn't:
/// the sections the page reads itself have no keys of their own.
fn words_match(filter: &Filter<DockerKey>, said: &[&str]) -> bool {
    let haystack = said.join(" ").to_lowercase();
    filter.matches_any(|term| haystack.contains(&term.value))
}
