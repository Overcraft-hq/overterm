//! The lines that are typed in the app's terminals, for who says of a `kubectl` where it goes,
//! and which of them is a shell in a pod now (`kubectl exec -it`): its copies are Overterm's
//! secrets, as a pinned terminal's are.

use std::collections::HashSet;
use std::path::PathBuf;

use ghostty_vt::{CommandStep, Event};
use gpui::{App, Entity, EntityId, Global};
use overterm_activity::snapshot::Snapshot;
use overterm_kube::typed::TOOLS;
use overterm_kubernetes::Clusters;
use overterm_layout::Kind;
use overterm_platform::is_this_machine;
use overterm_terminal::{PaneEvent, TerminalPane};

/// The terminals whose shell runs a shell in a pod now.
#[derive(Default)]
struct InPods(HashSet<EntityId>);

impl Global for InPods {}

/// Whether the terminal runs a shell in a pod now, by the line its shell said it began.
pub fn is_in_pod(terminal: EntityId, cx: &App) -> bool {
    cx.try_global::<InPods>().is_some_and(|it| it.0.contains(&terminal))
}

fn in_pod(terminal: EntityId, is: bool, cx: &mut App) {
    if !is && !cx.has_global::<InPods>() {
        return;
    }
    let pods = &mut cx.default_global::<InPods>().0;
    if is {
        pods.insert(terminal);
    } else {
        pods.remove(&terminal);
    }
}

/// Tells `clusters` of each line in `pane`, which begins in `folder`.
pub fn follow(
    clusters: &Entity<Clusters>,
    pane: &Entity<TerminalPane>,
    mut folder: PathBuf,
    cx: &mut App,
) {
    clusters.update(cx, |it, cx| it.hears_of(pane, cx));
    let clusters = clusters.downgrade();
    cx.subscribe(pane, move |pane, event: &PaneEvent, cx| match event {
        PaneEvent::Said(Event::Directory(it)) => {
            let is_here = is_this_machine(it.host.as_deref().unwrap_or_default());
            if it.path.is_absolute() && is_here {
                folder.clone_from(&it.path);
            }
        }
        PaneEvent::Said(Event::Command(mark)) => {
            let id = pane.entity_id();
            // A shell that says nothing of the line has begun another one all the same.
            let command = match &mark.step {
                CommandStep::Output { command } => command,
                CommandStep::End { .. } => return in_pod(id, false, cx),
                _ => return,
            };
            let line = command.as_deref().unwrap_or_default();
            in_pod(id, Kind::of(None, line, false) == Kind::Pod, cx);
            let _ = clusters.update(cx, |it, cx| it.line_began(id, line, &folder, cx));
        }
        _ => {}
    })
    .detach();
    let id = pane.entity_id();
    cx.observe_release(pane, move |_, cx| in_pod(id, false, cx)).detach();
}

/// The words of those in the pane of that name that go by a kubeconfig, as they were read for
/// whoever looked at the computer last: nobody reads it for this.
pub fn running<'a>(read: &'a Snapshot, tag: &str) -> impl Iterator<Item = &'a str> {
    let placed = read.pane(tag).into_iter().flat_map(|it| it.placed());
    placed.filter_map(|id| {
        let program = read.program(id)?;
        let name = program.executable();
        let name = name.strip_suffix(".exe").unwrap_or(name);
        TOOLS.contains(&name).then(|| Some(program.command.as_ref()?.text()))?
    })
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use overterm_window::Workspace;

    use crate::editing::Editing;
    use crate::host::{First, workspace};

    /// The settings mark one context; the kubeconfig isn't there at all.
    #[gpui::test]
    fn a_typed_line_warns_of_a_marked_context(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let marks = r#"{ "kubernetes.contexts": { "acme": { "class": "production" } } }"#;
        let editing = cx.update(|cx| Editing::isolated_with(Some(marks), cx));
        let made = editing.clone();
        let first = First::Terminal(None);
        let window = cx.add_window(|window, cx| workspace(&made, first, window, cx));
        cx.run_until_parked();
        let begins = |line: &str, cx: &mut TestAppContext| {
            let bytes = format!("\x1b]133;C;cmdline_url={line}\x07");
            let pane = window
                .update(cx, |it: &mut Workspace, window, cx| {
                    let pane = it.front_terminal().unwrap().clone();
                    pane.update(cx, |pane, cx| pane.feed(bytes.as_bytes(), window, cx));
                    pane
                })
                .unwrap();
            cx.run_until_parked();
            let id = pane.entity_id();
            let words = editing.clusters.read_with(cx, |it, _| it.warns_of(id, true));
            words.map(|it| it.word.to_string())
        };
        assert_eq!(begins("ls", cx), None);
        let said = begins("kubectl%20--context%20acme%20get%20po", cx);
        assert_eq!(said.unwrap(), "kubectl: acme · PRODUCTION");
        // The Start card's T2 hears of it by the same rule.
        let production = editing.clusters.read_with(cx, |it, _| it.typed_production());
        assert_eq!(production.as_deref(), Some("acme"));
        assert_eq!(begins("kubectl%20--context%20dev%20get%20po", cx), None);
        // A shell in a pod: its copies are secrets while it runs.
        let in_pod = |cx: &mut TestAppContext| {
            let id = window
                .read_with(cx, |it: &Workspace, _| it.front_terminal().unwrap().entity_id())
                .unwrap();
            cx.read(|cx| super::is_in_pod(id, cx))
        };
        assert!(!in_pod(cx));
        begins("kubectl%20exec%20-it%20web-0%20--%20sh", cx);
        assert!(in_pod(cx), "kubectl exec -it is a shell in a pod");
        begins("ls", cx);
        assert!(!in_pod(cx));
        editing.launch.processes.shutdown(std::time::Duration::from_millis(200));
    }
}
