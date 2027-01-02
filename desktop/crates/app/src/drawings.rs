//! What the window's pages hold, as diagrams for the notes: a compose stack, a Terraform
//! plan, a Kubernetes object's tree. Out of what a page shows at that moment: nothing is
//! asked of Docker, of a cluster or of terraform for it. Where the words go is the notes'
//! to say, and they mask them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, Task, prelude::*};
use overterm_docker::compose::{self, COMPOSE_FILE_NAMES, ComposeProject, ComposeService};
use overterm_docker::graph;
use overterm_docker::models::ContainerState;
use overterm_docker_page::DockerRail;
use overterm_kube_detail::tree::{Relation, Tree};
use overterm_kubernetes::Kubernetes;
use overterm_notes_view::{Arrow, Box, Diagram, Diagrams, Drawer, code_link};
use overterm_terraform::address;
use overterm_terraform::plan::{Action, Plan};
use overterm_terraform_view::Plans;

const NO_STACK: &str = "No compose stack of this checkout is on screen: show the Docker panel on it first, then draw it.";
const NO_PLAN: &str =
    "No Terraform plan is on screen: plan a root first, and draw it while its plan shows.";
const NO_CHANGE: &str = "This plan changes nothing: there is nothing to draw.";
const NO_TREE: &str = "No Kubernetes tree is on screen: open an object’s Tree tab on the Kubernetes page first, then draw it.";

/// More of a compose file isn't read: one that is written by hand is far smaller.
const LONGEST_FILE: u64 = 1 << 20;
/// A box has room for so many of a service's ports.
const PORTS: usize = 4;

pub fn of(rail: &DockerRail, plans: &Plans, kubernetes: &Kubernetes, cx: &App) -> Diagrams {
    let (rail, plans, kubernetes) = (rail.clone(), plans.clone(), kubernetes.clone());
    Diagrams {
        stack: Rc::new(move |cx| {
            let there = rail.stack(cx).filter(|(_, project)| !project.services.is_empty());
            let Some((checkout, project)) = there else {
                return Task::ready(Err(NO_STACK.to_owned()));
            };
            cx.background_spawn(async move {
                let lines = lines(&project, &checkout);
                Ok(stack(&project, &lines))
            })
        }),
        plan: Rc::new(move |cx| {
            Task::ready(match plans.shown(cx) {
                None => Err(NO_PLAN.to_owned()),
                Some((it, place)) => {
                    plan(&it, &place.root, &place.workspace).ok_or_else(|| NO_CHANGE.to_owned())
                }
            })
        }),
        tree: Rc::new(move |cx| {
            let there = kubernetes.shown_tree(cx);
            Task::ready(there.map(|it| tree(&it)).ok_or_else(|| NO_TREE.to_owned()))
        }),
        drawer: Drawer::new(Rc::new(|_, _| ()), cx),
    }
}

/// A box a service, and an arrow to each that it waits for. `lines`: where its file has
/// each of them.
fn stack(project: &ComposeProject, lines: &BTreeMap<String, String>) -> Diagram {
    let services: Vec<_> = project.services.iter().filter(|it| !it.name.is_empty()).collect();
    let id = |name: &str| {
        services.iter().position(|it| it.name == name).map(|at| format!("service-{at}"))
    };
    let boxes = services.iter().enumerate().map(|(at, it)| Box {
        id: format!("service-{at}"),
        lines: said(it, project.working_dir.as_deref()),
        link: lines.get(&it.name).cloned(),
    });
    let arrows = services.iter().enumerate().flat_map(|(at, it)| {
        let of_files = it.spec.iter().flat_map(|it| &it.depends_on);
        let wanted: BTreeSet<&String> = it.depends_on.iter().chain(of_files).collect();
        let to = wanted.into_iter().filter_map(|it| id(it));
        to.map(move |to| Arrow {
            from: format!("service-{at}"),
            to,
            label: Some("depends on".into()),
        })
    });
    Diagram::new(&format!("Compose: {}", project.name), boxes.collect(), arrows.collect())
}

/// Its name, what it runs, its ports, and how many of it run.
fn said(service: &ComposeService, folder: Option<&str>) -> Vec<String> {
    let mut lines = vec![service.name.clone()];
    let spec = service.spec.as_ref();
    let of_container = || service.containers.first().map(|it| it.image.clone());
    let image = spec.and_then(|it| it.image.clone()).or_else(of_container);
    if let Some(image) = image.filter(|it| !it.is_empty()) {
        lines.push(image);
    } else if let Some(context) = spec.and_then(|it| it.build_context.as_deref()) {
        lines.push(format!("built from {}", compose::relative(context, folder, None)));
    }
    let ports = graph::ports(service, None);
    if !ports.is_empty() {
        let more = if ports.len() > PORTS { " …" } else { "" };
        lines.push(ports[..ports.len().min(PORTS)].join(", ") + more);
    }
    let lasting: Vec<_> = service.containers.iter().filter(|it| !it.is_one_off()).collect();
    if !lasting.is_empty() {
        let running = lasting.iter().filter(|it| it.container_state() == ContainerState::Running);
        lines.push(format!("{} of {} running", running.count(), lasting.len()));
    }
    lines
}

/// `compose.yaml:3` for each service that the checkout's own files name.
fn lines(project: &ComposeProject, checkout: &Path) -> BTreeMap<String, String> {
    let mut files: Vec<PathBuf> = project.config_files.iter().map(PathBuf::from).collect();
    if let Some(folder) = project.working_dir.as_deref().filter(|_| files.is_empty()) {
        files = COMPOSE_FILE_NAMES.iter().map(|it| Path::new(folder).join(it)).collect();
    }
    let mut found = BTreeMap::new();
    for file in files {
        // None for one out of the checkout: an override of Overterm's own, another's file.
        if code_link(&file, checkout, 1..=1).is_none() {
            continue;
        }
        let Some(text) = text_of(&file) else { continue };
        for service in project.services.iter().filter(|it| !it.name.is_empty()) {
            let line = line_of(&service.name, &text).filter(|_| !found.contains_key(&service.name));
            let link = line.and_then(|line| code_link(&file, checkout, line..=line));
            if let Some(link) = link {
                found.insert(service.name.clone(), link.trim_matches('`').to_owned());
            }
        }
    }
    found
}

fn text_of(file: &Path) -> Option<String> {
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    File::open(file).ok()?.take(LONGEST_FILE).read_to_string(&mut text).ok()?;
    Some(text)
}

/// The line, from 1, with this name under the file's `services:`.
fn line_of(service: &str, text: &str) -> Option<usize> {
    let mut lines = text.lines().enumerate().skip_while(|(_, it)| !it.starts_with("services:"));
    lines.next()?;
    let mut indent = None;
    for (at, line) in lines {
        let inner = line.trim();
        if inner.is_empty() || inner.starts_with('#') {
            continue;
        }
        let depth = line.len() - line.trim_start_matches(' ').len();
        if depth == 0 {
            return None;
        }
        if depth != *indent.get_or_insert(depth) {
            continue;
        }
        let key = inner.split(':').next().unwrap_or_default().trim_end();
        let bare = |quote| key.strip_prefix(quote).and_then(|it: &str| it.strip_suffix(quote));
        if bare('"').or_else(|| bare('\'')).unwrap_or(key) == service {
            return Some(at + 1);
        }
    }
    None
}

/// A box for what it changes, and an arrow to each of the others that its block reads.
/// None where it changes nothing.
fn plan(plan: &Plan, root: &str, workspace: &str) -> Option<Diagram> {
    let changes: Vec<_> = plan
        .changes
        .iter()
        .filter(|it| !matches!(it.action, Action::None | Action::Read))
        .collect();
    if changes.is_empty() {
        return None;
    }
    // A block's instances are boxes of their own. Those that aren't drawn have no arrow.
    let mut of_block: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, it) in changes.iter().enumerate().take(Diagram::MOST) {
        of_block.entry(&it.block).or_default().push(at);
    }
    let boxes = changes.iter().enumerate().map(|(at, it)| {
        let mut does = it.action.word().to_owned();
        if let Some(key) = &it.deposed {
            does += &format!(" · left behind by a replacement ({key})");
        }
        if let Some(before) = it.previous_address.as_ref().filter(|_| it.is_move()) {
            does += &format!(" · moved from {before}");
        }
        if it.import.is_some() {
            does += " · imported";
        }
        Box { id: format!("change-{at}"), lines: vec![it.address.clone(), does], link: None }
    });
    let mut arrows = BTreeSet::new();
    for (block, from) in &of_block {
        let module = address::module(block);
        let reads = plan.references.get(*block).into_iter().flat_map(|it| it.values().flatten());
        for read in reads {
            let read = match module {
                Some(module) => format!("{module}.{read}"),
                None => read.clone(),
            };
            for to in read_block(&read, &of_block) {
                arrows.extend(from.iter().flat_map(|from| to.iter().map(|to| (*from, *to))));
            }
        }
    }
    let arrows = arrows.into_iter().map(|(from, to)| Arrow {
        from: format!("change-{from}"),
        to: format!("change-{to}"),
        label: None,
    });
    let place = match root {
        "" | "." => String::new(),
        root => format!(" {root}"),
    };
    let title = format!("Terraform plan{place} @{workspace}");
    Some(Diagram::new(&title, boxes.collect(), arrows.collect()))
}

/// The instances of the block that `aws_vpc.main.id` or `aws_vpc.main["a"].id` is of.
fn read_block<'a>(
    read: &'a str,
    of_block: &'a BTreeMap<&str, Vec<usize>>,
) -> impl Iterator<Item = &'a Vec<usize>> {
    let ends = read.match_indices(['.', '[']).map(|(at, _)| at).chain([read.len()]);
    ends.filter_map(|end| of_block.get(&read[..end]))
}

/// A box for each that is in it, by its kind and its name and how it is, in the app's own
/// words: what the cluster says of it may hold anything. An arrow from each to those under
/// it.
fn tree(tree: &Tree) -> Diagram {
    let (mut boxes, mut arrows) = (Vec::new(), Vec::new());
    // The one above each depth, as they are gone through.
    let mut above: Vec<usize> = Vec::new();
    for (at, (depth, node)) in tree.lines().into_iter().enumerate() {
        above.truncate(depth);
        if let Some(from) = above.last() {
            let is_said =
                matches!(node.relation, Relation::Uses | Relation::Selects | Relation::Routes);
            arrows.push(Arrow {
                from: format!("object-{from}"),
                to: format!("object-{at}"),
                label: is_said.then(|| node.relation.word().to_owned()),
            });
        }
        above.push(at);
        let namespace = node.link.as_ref().and_then(|it| it.namespace.as_deref());
        let is = [Some(node.health.word()), namespace.filter(|it| !it.is_empty())];
        let is: Vec<&str> = is.into_iter().flatten().collect();
        let lines = vec![format!("{} {}", node.kind, node.name), is.join(" · ")];
        boxes.push(Box { id: format!("object-{at}"), lines, link: None });
    }
    let root = &tree.root;
    Diagram::new(&format!("Kubernetes: {} {}", root.kind, root.name), boxes, arrows)
}

#[cfg(test)]
mod tests;
