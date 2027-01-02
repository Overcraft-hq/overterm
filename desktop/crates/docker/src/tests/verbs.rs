//! What is done to the selection: at once, or asked first, through the
//! engine or typed into a tab — never a `docker` run here.

use gpui::{Modifiers, TestAppContext};
use overterm_window::Confirmation;

use super::Stage;
use crate::rows::{Col, Section};

impl Stage {
    pub fn confirming(&mut self) -> Option<Confirmation> {
        self.window.update(&mut self.cx, |it, _, cx| it.confirmation(cx).cloned()).unwrap()
    }

    /// What is asked, once it is.
    pub fn question(&mut self) -> String {
        self.until("something is asked", |it| it.confirming().is_some());
        self.confirming().unwrap().title.to_string()
    }

    pub fn answer(&mut self, answer: &'static str) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let at = self.cx.debug_bounds(answer).unwrap_or_else(|| panic!("no {answer}")).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }

    pub(super) fn sent(&self, method: &str, path: &str) -> usize {
        let requests = self.fake.engine.requests();
        requests.iter().filter(|it| it.method == method && it.path.contains(path)).count()
    }

    /// The menu's lines for the selection, greyed ones with why.
    fn menu(&mut self) -> Vec<(String, Option<String>)> {
        self.update(|it, _, cx| {
            let chosen = overterm_resource_list::chosen_names(it);
            it.verbs(&chosen, cx).into_iter().map(|it| (it.title, it.refused)).collect()
        })
    }
}

#[gpui::test]
fn start_and_stop_go_at_once(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("cache");
    stage.keys("s");
    assert!(stage.confirming().is_none(), "a stop isn't asked");
    stage.until("stopped", |it| it.cell("cache", Col::State).starts_with("Exited"));
    assert_eq!(stage.sent("POST", "/containers/r1/stop"), 1);
    stage.keys("s");
    stage.until("started", |it| it.cell("cache", Col::State).starts_with("Up"));
    assert_eq!(stage.sent("POST", "/containers/r1/start"), 1);
    stage.keys("r");
    stage.until("restarted", |it| it.sent("POST", "/containers/r1/restart") == 1);
    stage.keys("p");
    stage.until("paused", |it| it.sent("POST", "/containers/r1/pause") == 1);
}

#[gpui::test]
fn a_removal_is_asked_and_cancel_keeps_it(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("shop-worker-1");
    stage.keys("backspace");
    assert_eq!(stage.question(), "Remove “shop-worker-1”?");
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.lines, ["Their volumes stay."]);
    assert!(asked.scope.is_some_and(|it| it.contains("test")), "it says which engine");
    stage.answer("say no");
    assert!(stage.confirming().is_none());
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(stage.sent("DELETE", "/containers/k1"), 0, "Cancel removes nothing");
    stage.keys("backspace");
    stage.question();
    stage.answer("say yes");
    stage.until("removed", |it| !it.containers().contains(&"shop-worker-1".to_owned()));
    assert_eq!(stage.sent("DELETE", "/containers/k1"), 1);
}

#[gpui::test]
fn a_running_one_is_stopped_first_and_kill_asks(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("cache");
    stage.keys("backspace");
    stage.question();
    assert_eq!(
        stage.confirming().unwrap().lines,
        ["Running ones are stopped first. Their volumes stay."]
    );
    stage.answer("say no");
    let menu = stage.menu();
    let kill = menu.iter().find(|it| it.0 == "Kill…").expect("Kill");
    assert_eq!(kill.1, None);
    stage.update(|it, window, cx| {
        let chosen = overterm_resource_list::chosen_names(it);
        let kill = it.verbs(&chosen, cx).into_iter().find(|it| it.title == "Kill…").unwrap();
        it.run(kill.does, window, cx);
    });
    assert_eq!(stage.question(), "Kill “cache”?");
    stage.answer("say yes");
    stage.until("killed", |it| it.sent("POST", "/containers/r1/kill") == 1);
    // Stopped, it can't be killed: greyed, with why.
    stage.until("stopped", |it| it.cell("cache", Col::State).starts_with("Exited"));
    let menu = stage.menu();
    let kill = menu.iter().find(|it| it.0 == "Kill…").expect("Kill");
    assert_eq!(kill.1.as_deref(), Some("It isn't running."));
}

#[gpui::test]
fn a_shell_is_greyed_when_it_doesnt_run(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("shop-worker-1");
    let menu = stage.menu();
    for title in ["Shell", "Shell in a Tab"] {
        let shell = menu.iter().find(|it| it.0 == title).unwrap();
        let why = Some("shop-worker-1 isn't running: a shell needs it running");
        assert_eq!(shell.1.as_deref(), why);
    }
    let titles: Vec<&str> = menu.iter().map(|it| it.0.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Start",
            "Restart",
            "Pause",
            "Kill…",
            "Ask an Agent Why…",
            "Shell",
            "Shell in a Tab",
            "Follow Logs in a Tab",
            "Settings…",
            "Rename…",
            "Save as Image…",
            "Copy Name",
            "Copy ID",
            "Copy Row as TSV",
            "Copy Row as CSV",
            "Export List as CSV…",
            "Remove…"
        ]
    );
}

#[gpui::test]
fn a_projects_up_is_typed_and_its_down_asked(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("shop");
    stage.keys("u");
    let typed = stage.typed();
    assert_eq!(typed.len(), 1);
    assert!(typed[0].line.starts_with("docker compose -p shop"), "{}", typed[0].line);
    assert!(typed[0].line.ends_with(" up -d"), "{}", typed[0].line);
    stage.keys("shift-d");
    assert_eq!(stage.question(), "Down “shop”?");
    stage.answer("say no");
    assert_eq!(stage.typed().len(), 1, "Cancel types nothing");
    stage.keys("shift-d");
    stage.question();
    stage.answer("say yes");
    assert_eq!(stage.typed()[1].line, "docker compose -p shop down");
    // A container's row has no project's verbs.
    stage.choose("cache");
    stage.keys("u");
    assert_eq!(stage.said().as_deref(), Some("u is a compose project's: select its row"));
    assert!(stage.fake.engine.requests().iter().all(|it| !it.path.contains("compose")));
}

#[gpui::test]
fn images_volumes_and_networks_are_removed_when_nothing_uses_them(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.update(|it, window, cx| it.go(Section::Images, window, cx));
    stage.until("images", |it| it.names() == ["fake:latest"]);
    // Every container here was made from it, and some run.
    stage.choose("fake:latest");
    stage.keys("backspace");
    assert_eq!(stage.said().as_deref(), Some("A running container uses it."));
    assert!(stage.confirming().is_none());

    stage.update(|it, window, cx| it.go(Section::Volumes, window, cx));
    stage.until("volumes", |it| it.names().contains(&"cache".to_owned()));
    stage.choose("cache");
    stage.keys("backspace");
    assert_eq!(stage.question(), "Remove the volume “cache”?");
    assert_eq!(
        stage.confirming().unwrap().lines,
        ["Their data is deleted, and can't be brought back."]
    );
    stage.answer("say yes");
    stage.until("removed", |it| it.sent("DELETE", "/volumes/cache") == 1);

    stage.update(|it, window, cx| it.go(Section::Networks, window, cx));
    stage.until("networks", |it| it.names().len() == 2);
    assert_eq!(stage.names(), ["shop_default", "bridge"], "the projects' first, Docker's own last");
    stage.choose("bridge");
    stage.keys("backspace");
    assert_eq!(stage.said().as_deref(), Some("It is Docker's own."));
    stage.choose("shop_default");
    stage.keys("backspace");
    assert_eq!(stage.question(), "Remove the network “shop_default”?");
    stage.answer("say yes");
    stage.until("removed", |it| it.sent("DELETE", "/networks/n2") == 1);
}

#[gpui::test]
fn what_the_engine_refuses_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("cache");
    stage.fake.engine.remove("r1");
    stage.keys("r");
    stage.until("said", |it| it.update(|it, _, _| it.problem.clone()).is_some());
    let problem = stage.update(|it, _, _| it.problem.clone()).unwrap();
    assert!(problem.starts_with("Restart cache: No such container"), "{problem}");
    stage.keys("escape");
    assert_eq!(stage.update(|it, _, _| it.problem.clone()), None);
}

impl Stage {
    /// Types into the sheet's field, as a person would.
    fn type_in_sheet(&mut self, at: usize, text: &str) {
        let sheet = self.update(|it, _, _| it.asked.as_ref().map(|it| it.sheet.clone()));
        let sheet = sheet.expect("a sheet");
        self.cx.update(|_, cx| {
            let field = sheet.read(cx).fields[at].1.clone();
            field.update(cx, |it, cx| it.set_text(text, cx));
            sheet.update(cx, |_, cx| cx.emit(crate::ask::AskEvent::Changed));
        });
        self.cx.run_until_parked();
    }

    fn sheet_problem(&mut self) -> Option<String> {
        let sheet = self.update(|it, _, _| it.asked.as_ref().map(|it| it.sheet.clone()))?;
        self.cx.update(|_, cx| sheet.read(cx).problem.clone())
    }

    fn sheet_notes(&mut self) -> Vec<String> {
        let sheet = self.update(|it, _, _| it.asked.as_ref().map(|it| it.sheet.clone()));
        let sheet = sheet.expect("a sheet");
        self.cx.update(|_, cx| sheet.read(cx).notes.clone())
    }
}

#[gpui::test]
fn settings_are_changed_in_place_once_they_would_go(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("cache");
    stage.keys(",");
    stage.until("the sheet", |it| it.update(|it, _, _| it.asked.is_some()));
    stage.type_in_sheet(0, "4m");
    assert_eq!(stage.sheet_problem().as_deref(), Some("Docker's least is 6m."));
    stage.type_in_sheet(0, "512m");
    assert_eq!(stage.sheet_problem(), None);
    let notes = stage.sheet_notes();
    assert!(notes.iter().any(|it| it.starts_with("docker update --memory 512m")), "{notes:?}");
    assert_eq!(stage.sent("POST", "/containers/r1/update"), 0, "nothing before Apply");
    stage.answer("ask yes");
    stage.until("applied", |it| it.update(|it, _, _| it.asked.is_none()));
    assert_eq!(stage.sent("POST", "/containers/r1/update"), 1);
    let body = stage.fake.engine.requests().into_iter().find(|it| it.path.contains("/update"));
    let body: serde_json::Value = serde_json::from_slice(&body.unwrap().body).unwrap();
    assert_eq!(body["Memory"], 512 << 20);
    assert_eq!(stage.said().as_deref(), Some("cache: memory 512 MB."));
}

#[gpui::test]
fn a_rename_says_why_a_name_wont_do(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("cache");
    stage.update(|it, window, cx| {
        let container = it.opened_container(cx).or_else(|| it.lead_container(cx)).unwrap();
        it.ask_rename(container, window, cx);
    });
    stage.type_in_sheet(0, "a b");
    assert!(stage.sheet_problem().unwrap().starts_with("A container's name is two or more"));
    stage.type_in_sheet(0, "shop-db-1");
    assert_eq!(stage.sheet_problem(), None);
    stage.answer("ask yes");
    stage.until("refused", |it| it.sheet_problem().is_some());
    assert_eq!(stage.sheet_problem().as_deref(), Some("Another container is called “shop-db-1”."));
    stage.type_in_sheet(0, "redis-main");
    stage.answer("ask yes");
    stage.until("renamed", |it| it.update(|it, _, _| it.asked.is_none()));
    stage.until("listed", |it| it.names().iter().any(|it| it == "redis-main"));
    // A compose service's container is asked about first.
    stage.choose("shop-web-1");
    stage.update(|it, window, cx| {
        let container = it.lead_container(cx).unwrap();
        it.ask_rename(container, window, cx);
    });
    assert!(stage.update(|it, _, _| it.asked.is_none()), "asked before the sheet");
    stage.answer("say yes");
    assert!(stage.update(|it, _, _| it.asked.is_some()));
}

#[gpui::test]
fn a_container_is_saved_as_an_image_its_secrets_left_out(cx: &mut TestAppContext) {
    let mut containers = super::shop();
    containers[3].env = vec!["REDIS_PASSWORD=hunter22".into()];
    let mut stage = Stage::with(containers, cx);
    stage.toggle();
    stage.until("the containers are there", |it| it.containers().len() == 4);
    stage.choose("cache");
    stage.update(|it, window, cx| {
        let container = it.lead_container(cx).unwrap();
        it.ask_save_as_image(container, window, cx);
    });
    stage.until("the sheet", |it| it.update(|it, _, _| it.asked.is_some()));
    let about = stage.update(|it, _, cx| {
        it.asked.as_ref().and_then(|it| it.sheet.read(cx).about.clone()).unwrap_or_default()
    });
    assert!(about.contains("Its env's secrets (REDIS_PASSWORD) are left out."), "{about}");
    stage.type_in_sheet(0, "Shop/Cache:1");
    assert_eq!(stage.sheet_problem().as_deref(), Some("An image's name is lower-case."));
    stage.type_in_sheet(0, "shop/cache:1");
    stage.answer("ask yes");
    stage.until("saved", |it| it.said().is_some_and(|it| it.starts_with("cache is the image")));
    let commits = stage.fake.engine.requests().into_iter().filter(|it| it.path.contains("/commit"));
    assert_eq!(commits.count(), 2, "made anew where the store isn't known: the secret out of it");
}

#[gpui::test]
fn clean_up_lists_what_goes_before_the_engine_prunes(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.focus();
    stage.keys("c");
    assert_eq!(stage.question(), "Clean Up?");
    let lines: Vec<String> =
        stage.confirming().unwrap().lines.iter().map(ToString::to_string).collect();
    assert!(lines.contains(&"Stopped containers (1):".to_owned()), "{lines:?}");
    assert!(lines.contains(&"  shop-worker-1".to_owned()), "{lines:?}");
    assert!(lines.iter().any(|it| it.starts_with("Volumes stay")), "{lines:?}");
    assert_eq!(stage.sent("POST", "/prune"), 0, "nothing goes before the answer");
    stage.answer("say yes");
    stage.until("pruned", |it| it.said().is_some_and(|it| it.starts_with("Removed")));
    assert_eq!(stage.said().as_deref(), Some("Removed 1, freed 0 bytes."));
    for path in ["/containers/prune", "/images/prune", "/networks/prune", "/build/prune"] {
        assert_eq!(stage.sent("POST", path), 1, "{path}");
    }
    assert_eq!(stage.sent("POST", "/volumes/prune"), 0, "volumes stay");
}

#[gpui::test]
fn a_new_volume_is_named_checked_and_made(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.focus();
    stage.keys("n");
    assert_eq!(
        stage.said().as_deref(),
        Some("n makes a volume or a network: go to Volumes (3) or Networks (4)")
    );
    stage.keys("3");
    stage.until("volumes", |it| !it.names().is_empty());
    stage.keys("n");
    let typed = |stage: &mut Stage, name: &str| {
        let name = name.to_owned();
        stage.update(move |it, _, cx| {
            let sheet = it.asked.as_ref().expect("a sheet").sheet.clone();
            let field = sheet.read(cx).fields[0].1.clone();
            field.update(cx, |it, cx| it.set_text(&name, cx));
            it.sheet_changed(&sheet, cx);
            sheet.read(cx).problem.clone()
        })
    };
    assert_eq!(
        typed(&mut stage, "data").as_deref(),
        Some("A volume called “data” is there already.")
    );
    assert_eq!(typed(&mut stage, "fresh"), None);
    stage.update(|it, _, cx| it.sheet_done(cx));
    stage.until("made", |it| it.update(|it, _, _| it.asked.is_none()));
    assert_eq!(stage.sent("POST", "/volumes/create"), 1);
    assert_eq!(stage.said().as_deref(), Some("Made the volume “fresh”."));
}

#[gpui::test]
fn rows_are_copied_as_the_list_shows_them(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let text = stage.update(|it, _, cx| {
        let picked = [crate::rows::Name::Container("r1".into())];
        it.list_text(Some(&picked), overterm_database::export::Format::Csv, cx)
    });
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("Name,State,Image,Ports,CPU,Memory"));
    assert!(lines.next().unwrap().starts_with("cache,Up 2 minutes,redis:7,"), "{text}");
    assert_eq!(lines.next(), None);
    let titles: Vec<String> = stage.update(|it, _, cx| {
        it.verbs(&[crate::rows::Name::Container("r1".into())], cx)
            .into_iter()
            .map(|it| it.title)
            .collect()
    });
    for title in ["Copy Row as TSV", "Copy Row as CSV", "Export List as CSV…"] {
        assert!(titles.contains(&title.to_owned()), "{titles:?}");
    }
}

#[gpui::test]
fn ask_why_hands_a_failed_containers_brief_to_an_agent(cx: &mut TestAppContext) {
    let mut containers = super::shop();
    let mut gone = overterm_docker::fake::FakeContainer::new("x1", "broken", "node:22");
    gone.state = "dead".into();
    gone.env = vec!["API_TOKEN=s3cr3t-value".into()];
    gone.log = vec![(true, "boom with s3cr3t-value".into())];
    containers.push(gone);
    let mut stage = Stage::with(containers, cx);
    stage.toggle();
    stage.until("listed", |it| it.containers().len() == 5);
    // One that is fine has nothing to ask about.
    stage.choose("cache");
    stage.keys("a");
    assert_eq!(stage.said().as_deref(), Some("Nothing went wrong with it: it isn't failing."));
    stage.choose("broken");
    stage.keys("a");
    stage.until("told", |it| !it.told().is_empty());
    let brief = stage.told().remove(0);
    assert_eq!(brief.question, "Why is broken dead?");
    assert_eq!(brief.subject, "broken is dead");
    assert!(brief.is_made);
    assert!(brief.text.starts_with("Container broken\n"), "{}", brief.text);
    let all = format!(
        "{}{}",
        brief.text,
        brief.parts.iter().map(|it| it.text.as_str()).collect::<String>()
    );
    assert!(all.contains("boom with ••••••") && !all.contains("s3cr3t-value"), "{all}");
    assert_eq!(brief.parts[0].title, "Last log line");
}

#[gpui::test]
fn the_pages_commands_show_it_and_do_their_work(cx: &mut TestAppContext) {
    use overterm_window::Panel as _;
    let mut stage = Stage::shown(cx);
    stage.toggle();
    assert!(!stage.update(|it, _, _| it.is_shown));
    let run = |stage: &mut Stage, id: &str| {
        let command = crate::DOCKER.commands.iter().find(|it| it.id == id).unwrap().id;
        let page = stage.page();
        stage.cx.update(|window, cx| crate::DockerPanel(page).run(command, window, cx));
        stage.cx.run_until_parked();
    };
    let titles: Vec<&str> = crate::DOCKER.commands.iter().map(|it| it.title).collect();
    assert_eq!(
        titles,
        ["Docker Switcher", "Check Images for Updates", "Clean Up…", "Export Docker List as CSV…"]
    );
    run(&mut stage, "docker.cleanUp");
    assert!(stage.update(|it, _, _| it.is_shown), "the page shows");
    assert_eq!(stage.question(), "Clean Up?");
    stage.answer("say no");
    run(&mut stage, "docker.checkUpdates");
    assert_eq!(stage.update(|it, _, _| it.section), Section::Images);
}

impl Stage {
    /// The tests' engine's own entry in `docker.engines`.
    pub(super) fn set_engine(&mut self, fields: serde_json::Value) {
        let endpoint = overterm_docker::endpoint::Endpoint {
            address: overterm_docker::endpoint::Endpoint::address_of(&self.fake.engine.host()),
            context: None,
            source: "test".into(),
        };
        let entries = serde_json::json!({ endpoint.host(): fields });
        let wishes = crate::Wishes {
            engines: overterm_docker::engines::EngineSettings::all(Some(&entries)),
            ..crate::Wishes::default()
        };
        self.hub.update(&mut self.cx, |it, cx| it.set(wishes, cx));
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn on_production_a_stop_is_asked_and_a_removal_wants_the_name(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.set_engine(serde_json::json!({"class": "production"}));
    stage.choose("cache");
    stage.keys("s");
    assert_eq!(stage.question(), "Stop “cache” on Docker Engine?");
    let asked = stage.confirming().unwrap();
    assert!(asked.scope.is_some_and(|it| it.starts_with("PRODUCTION · ")), "production said");
    assert_eq!(asked.typed, None, "a stop is a plain question");
    stage.answer("say no");
    assert_eq!(stage.sent("POST", "/containers/r1/stop"), 0);
    stage.choose("shop-worker-1");
    stage.keys("backspace");
    stage.question();
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.typed.as_deref(), Some("Docker Engine"), "the engine's name typed");
}

#[gpui::test]
fn a_read_only_engine_offers_only_what_reads(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.set_engine(serde_json::json!({"writable": false}));
    stage.choose("cache");
    let menu = stage.menu();
    let refused = |title: &str| menu.iter().find(|it| it.0 == title).and_then(|it| it.1.clone());
    let why = refused("Stop").expect("Stop greyed");
    assert!(why.contains("is read-only in Settings ▸ Docker ▸ Engines"), "{why}");
    assert!(refused("Remove…").is_some());
    assert_eq!(refused("Copy Name"), None, "a copy only reads");
    assert_eq!(refused("Follow Logs in a Tab"), None);
    stage.keys("s");
    assert!(stage.confirming().is_none());
    assert!(
        stage.said().is_some_and(|it| it.contains("read-only"))
            || stage.update(|it, _, _| it.problem.clone()).is_some()
    );
    assert_eq!(stage.sent("POST", "/containers/r1/stop"), 0);
}
