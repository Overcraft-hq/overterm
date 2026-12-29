//! What the app's other parts have on this computer that a reading of it can't tell: the
//! ports of containers, of databases' tunnels and of the agents' bridge. Each is shown on
//! its own page and ended by its own verb.

use std::collections::HashMap;
use std::sync::Weak;

use gpui::{App, Entity, EntityId, Task, Window};
use overterm_activity::context::{self, Published, Tunnel};
use overterm_activity::ports::{Container, PortOwner};
use overterm_activity::process::Id;
use overterm_activity::sockets::Protocol;
use overterm_activity::system;
use overterm_bridge::Bridge;
use overterm_database_page::{DATABASE, Databases};
use overterm_docker_page::{Docker, Here};
use overterm_kubernetes::show_forwards;
use overterm_platform::process::{ProcessId, Processes};
use overterm_window::Workspace;

use crate::settings::Settings;

#[derive(Clone)]
pub struct Owners {
    pub docker: Entity<Docker>,
    pub databases: Entity<Databases>,
    /// Where agents reach the app.
    pub bridge: Weak<Bridge>,
    pub settings: Entity<Settings>,
    pub disk: overterm_disk_page::Reads,
    pub reserved: crate::tasks::Reserved,
    pub started: Started,
    /// The apps that run, by their bundles: [`system::running_apps`], or none in a run
    /// that is to know nothing of the person's.
    pub apps: fn() -> HashMap<u32, String>,
}

/// What Overterm itself started and said what for.
#[derive(Clone)]
pub struct Started {
    processes: Processes,
    /// By the names that readings have for them, which take a question each.
    known: HashMap<ProcessId, Option<Id>>,
}

impl Started {
    pub fn new(processes: &Processes) -> Self {
        Self { processes: processes.clone(), known: HashMap::new() }
    }

    fn purposes(&mut self) -> HashMap<Id, String> {
        let now = self.processes.purposes();
        self.known.retain(|known, _| now.iter().any(|(id, _)| id == known));
        let named = now.into_iter().filter_map(|(id, what)| {
            Some(((*self.known.entry(id).or_insert_with(|| system::id_of(id)))?, what))
        });
        named.collect()
    }
}

impl Owners {
    pub fn fill(&mut self, known: &mut context::Context, cx: &App) {
        let docker = self.docker.read(cx);
        known.published = docker.running_here().flat_map(|it| published(&it)).collect();
        let tunnels = self.databases.read(cx).tunnels().into_iter();
        let tunnels = tunnels.map(|it| Tunnel { pid: it.pid, port: it.port, name: it.name });
        known.tunnels = tunnels.collect();
        known.bridge_port = self.bridge.upgrade().and_then(|it| it.port());
        known.registered = self.started.purposes();
        known.running_apps = (self.apps)();
        known.app_services = self.settings.read(cx).is_on("activity.appServices");
    }

    pub fn containers(&self, cx: &App) -> Vec<Container> {
        self.docker.read(cx).running_here().map(|it| container(&it)).collect()
    }

    pub fn follow(&self, page: EntityId, is_shown: bool, reads_use: bool, cx: &mut App) {
        self.docker.update(cx, |it, cx| it.follow_here(page, is_shown, reads_use, cx));
    }

    pub fn may_stop(&self, container: &str, cx: &App) -> Result<Option<String>, String> {
        self.docker.read(cx).may_stop_here(container)
    }

    pub fn stop(&self, container: &str, cx: &App) -> Task<Result<(), String>> {
        self.docker.read(cx).stop_here(container, cx)
    }

    pub fn disconnect(&self, pid: u32, cx: &mut App) -> Result<(), String> {
        self.databases.update(cx, |it, cx| it.disconnect_tunnel(pid, cx))
    }
}

/// Of those that have a page; nothing is changed there.
pub fn show(owner: &PortOwner, window: &mut Window, cx: &mut App) {
    match owner {
        PortOwner::Container { name, .. } => {
            overterm_docker_page::show_container(name.clone(), window, cx);
        }
        PortOwner::Forward(_) => on_window(window, cx, show_forwards),
        PortOwner::Tunnel(_) => on_window(window, cx, |it, window, cx| {
            it.show_page(DATABASE.id, window, cx);
        }),
        _ => {}
    }
}

/// Once the window isn't at work.
fn on_window(
    window: &mut Window,
    cx: &mut App,
    does: impl FnOnce(&mut Workspace, &mut Window, &mut gpui::Context<Workspace>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        if let Some(workspace) = window.root::<Workspace>().flatten() {
            workspace.update(cx, |it, cx| does(it, window, cx));
        }
    });
}

fn published(here: &Here<'_>) -> Vec<Published> {
    let it = here.container;
    let mut all: Vec<Published> = Vec::new();
    for port in it.ports.iter().flatten() {
        let protocol = match port.kind.as_str() {
            "tcp" => Protocol::Tcp,
            "udp" => Protocol::Udp,
            _ => continue,
        };
        let Some(number) = port.public_port.and_then(|it| u16::try_from(it).ok()) else { continue };
        let one = Published {
            container: it.name(),
            project: it.compose_project().map(str::to_owned),
            address: port.ip.clone().unwrap_or_default(),
            port: number,
            protocol,
        };
        if number != 0 && !all.contains(&one) {
            all.push(one);
        }
    }
    all
}

fn container(here: &Here<'_>) -> Container {
    let it = here.container;
    Container {
        id: it.id.clone(),
        name: it.name(),
        project: it.compose_project().map(str::to_owned),
        folder: here.folder.map(str::to_owned),
        cpu: here.usage.map(|it| it.cpu_percent),
        memory: here.usage.and_then(|it| u64::try_from(it.memory_bytes).ok()),
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use overterm_docker::models::{ContainerSummary, Port};

    use super::*;
    use crate::editing::Editing;
    use crate::host::tests::open_of;

    #[test]
    fn a_container_publishes_each_port_once() {
        let port = |ip: Option<&str>, public_port, kind: &str| Port {
            ip: ip.map(str::to_owned),
            private_port: 80,
            public_port,
            kind: kind.to_owned(),
        };
        let ports = vec![
            port(Some("0.0.0.0"), Some(8_080), "tcp"),
            port(Some("0.0.0.0"), Some(8_080), "tcp"),
            port(Some("::"), Some(8_080), "tcp"),
            port(None, Some(5_353), "udp"),
            port(None, None, "tcp"),
            port(None, Some(70_000), "tcp"),
            port(None, Some(9_000), "sctp"),
        ];
        let json = serde_json::json!({
            "Id": "w1", "Names": ["/shop-web-1"], "Image": "nginx", "Created": 0,
            "Labels": {"com.docker.compose.project": "shop"}, "State": "running", "Status": "Up",
        });
        let mut one: ContainerSummary = serde_json::from_value(json).unwrap();
        one.ports = Some(ports);
        let here = Here { container: &one, folder: Some("/work/shop"), usage: None };
        let said: Vec<_> =
            published(&here).into_iter().map(|it| (it.address, it.port, it.protocol)).collect();
        let tcp = Protocol::Tcp;
        let all = [("0.0.0.0", 8_080, tcp), ("::", 8_080, tcp), ("", 5_353, Protocol::Udp)];
        assert_eq!(said, all.map(|(ip, port, protocol)| (ip.to_owned(), port, protocol)));
        let listed = container(&here);
        assert_eq!((listed.name.as_str(), listed.project.as_deref()), ("shop-web-1", Some("shop")));
    }

    #[gpui::test]
    fn a_reading_goes_by_what_the_person_set(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        for (settings, is_asked) in [("{}", true), (r#"{"activity.appServices": false}"#, false)] {
            let editing = cx.update(|cx| Editing::isolated_with(Some(settings), cx));
            let context = editing.panes.update(cx, |it, cx| {
                it.tell(cx);
                it.readings().read(cx).sampler().context()
            });
            assert_eq!(context.app_services, is_asked, "{settings}");
            // Agents have a way in, which isn't a program's like another.
            assert!(context.bridge_port.is_some());
        }
    }

    #[cfg(unix)]
    #[gpui::test]
    fn what_was_started_here_says_what_for(cx: &mut TestAppContext) {
        use overterm_platform::process::{Command, Environment, Stream};
        cx.executor().allow_parking();
        let editing = cx.update(Editing::isolated);
        let command = Command::new("/bin/cat", Environment::empty()).stdin(Stream::Piped);
        let mut child = editing.launch.processes.spawn(command.purpose("an echo")).unwrap();
        let told = |cx: &mut TestAppContext| {
            editing.panes.update(cx, |it, cx| {
                it.tell(cx);
                it.readings().read(cx).sampler().context()
            })
        };
        let known: Vec<_> = told(cx).registered.clone().into_iter().collect();
        assert_eq!(known, [(system::id_of(child.id()).unwrap(), "an echo".to_owned())]);
        // Nothing of what the person has open.
        assert!(told(cx).running_apps.is_empty());
        drop(child.take_stdin());
        child.wait();
        assert!(told(cx).registered.is_empty());
    }

    #[gpui::test]
    fn an_owner_leads_to_its_page(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.txt");
        std::fs::write(&file, "one\n").unwrap();
        let editing = cx.update(Editing::isolated);
        let window = open_of(&editing, file, cx);
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        let container = PortOwner::Container { name: "db".to_owned(), project: None };
        for (owner, id) in [
            (container, "docker"),
            (PortOwner::Forward("svc/api".to_owned()), "kubernetes"),
            (PortOwner::Tunnel("orders".to_owned()), "database"),
            (PortOwner::Bridge, "database"),
        ] {
            inside.update(|window, cx| show(&owner, window, cx));
            inside.run_until_parked();
            let shown =
                window.update(&mut inside, |it, _, _| it.shown_page().map(|it| it.about().id));
            assert_eq!(shown.unwrap(), Some(id));
        }
        let gone = editing.databases.update(&mut inside, |it, cx| it.disconnect_tunnel(1, cx));
        assert!(gone.unwrap_err().contains("closed meanwhile"));
    }
}
