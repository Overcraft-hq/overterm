//! Swift's `dockerScenario` beyond `docker::engine`, and the parts of it the
//! app has (docs/scenarios/169-docker.md): the page, the list
//! by the keyboard, a container's detail — its log, let go as the tab
//! leaves it, its Inspect with its
//! secrets hidden, its Events —, CPU and memory read only while Containers
//! shows, the filter bar and the `:` command bar, Images, Volumes and
//! Networks from the engine, New Volume… refusing a taken name before the
//! engine and making a free one through it, New Network… refusing a name
//! Docker wouldn't take and making a good one, Kill asked first and sent as SIGKILL, greyed
//! for what doesn't run, a removal asked first and nothing removed on
//! Cancel. All against the fake engine the scenario starts for the app.

use std::time::Duration;

use overterm_fakes::docker::{FakeContainer, FakeEngine};

use super::engine::{emitted, engine, sent, shop, text};
use crate::{Drive, Given, Run, Scenario, View};

const SOON: Duration = Duration::from_secs(10);

pub fn scenario() -> Scenario {
    Scenario::new(
        "The Docker page by the keyboard: a container's detail, usage, filters, Kill and Remove",
        steps,
    )
    .given(given)
}

fn containers() -> Vec<FakeContainer> {
    let mut all = shop();
    let cache = all.iter_mut().find(|it| it.id == "r1").expect("the cache");
    cache.env = vec!["REDIS_PASSWORD=hunter2".into(), "MODE=lru".into()];
    cache.log = vec![(false, "Ready to accept connections".into())];
    cache.usage = (12.5, 64 << 20);
    all
}

fn given(given: &mut Given) -> Result<(), String> {
    engine(given, containers())?;
    // A followed log stays open, as an engine's does: whether it is let go shows.
    if let Some(engine) = given.fake::<FakeEngine>() {
        engine.hold_logs();
    }
    Ok(())
}

/// The ids of the rows listed, in order.
fn rows(view: &View) -> Vec<String> {
    view.all("row").iter().map(|it| it.id.clone()).filter(|it| it.starts_with("docker.")).collect()
}

fn chosen(view: &View) -> Vec<String> {
    view.all("row")
        .iter()
        .filter(|it| it.id.starts_with("docker.") && it.is("selected"))
        .map(|it| it.id.clone())
        .collect()
}

fn on_tab(view: &View, word: &str) -> bool {
    view.find(&format!("docker.tab.{word}")).is_some_and(|it| it.is("selected"))
}

fn stats_asked(engine: &FakeEngine) -> usize {
    engine.requests().iter().filter(|it| it.path.contains("/stats")).count()
}

fn steps(run: &mut Run<'_>) {
    let Some(engine) = run.fake::<FakeEngine>() else {
        return run.check("its engine is there", false, String::new);
    };

    // The page by its icon (⌥⌘P's, `docker::page`), the engine answering.
    let _ = run.drive().press("icon.docker");
    let answered = run.eventually(SOON, |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.engine").is_some_and(|it| it.contains("API 1.44"))
    });
    let view = run.view();
    run.check("the page shows, its engine answering", answered, || view.to_string());
    let listed = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("docker.container.r1").is_some()
    });
    let view = run.view();
    run.check("its containers are listed", listed, || view.to_string());

    // Usage: read while Containers shows, once a few seconds.
    let read = run.eventually(SOON, |_| stats_asked(engine) > 0);
    run.check("CPU and memory are read while Containers shows", read, || {
        format!("{:?}", engine.requests().iter().map(|it| &it.path).collect::<Vec<_>>())
    });
    let only_running = !engine
        .requests()
        .iter()
        .any(|it| it.path.contains("/containers/k1/stats"));
    run.check("only of the containers that run", only_running, String::new);
    let said = run.eventually(SOON, |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.container.r1").is_some_and(|it| it.contains('%'))
    });
    let view = run.view();
    run.check("the row says what it uses", said, || view.to_string());

    // The list by the keyboard.
    let _ = run.drive().press("docker.container.r1");
    let order = rows(&run.view());
    let at = order.iter().position(|it| it == "docker.container.r1");
    let _ = run.drive().key("up");
    let view = run.view();
    let above = at.and_then(|at| at.checked_sub(1)).map(|it| order[it].clone());
    let moved = above.is_some() && chosen(&view) == above.into_iter().collect::<Vec<_>>();
    run.check("↑ chooses the row above", moved, || view.to_string());
    let _ = run.drive().key("down");
    let view = run.view();
    let back = chosen(&view) == ["docker.container.r1"];
    run.check("↓ the one below", back, || view.to_string());

    // A container's detail.
    let _ = run.drive().key("enter");
    let view = run.view();
    let opened = text(&view, "docker.detail").as_deref() == Some("docker.container.r1");
    run.check("↩ opens the chosen container's detail", opened, || view.to_string());
    run.check("on its Overview", on_tab(&view, "overview"), || view.to_string());
    run.drive().type_text("l");
    let logged = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        on_tab(&view, "logs")
            && text(&view, "docker.logs").is_some_and(|it| it.starts_with("1 lines"))
    });
    let view = run.view();
    run.check("l shows its log, read from the engine", logged, || view.to_string());
    let followed = sent(engine, "GET", "/containers/r1/logs");
    run.check("followed through the engine", followed, String::new);
    let held = run.eventually(SOON, |_| engine.log_streams() > 0);
    run.check("its log stays followed while Logs shows", held, String::new);
    run.drive().type_text("y");
    let inspected = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        on_tab(&view, "inspect")
            && text(&view, "docker.inspect").is_some_and(|it| it.contains("REDIS_PASSWORD"))
    });
    let view = run.view();
    run.check("y shows its Inspect", inspected, || view.to_string());
    let let_go = run.eventually(SOON, |_| engine.log_streams() == 0);
    run.check("and its log is let go once the tab leaves Logs", let_go, || {
        format!("{} log streams open", engine.log_streams())
    });
    let hidden = text(&view, "docker.inspect").is_some_and(|it| !it.contains("hunter2"));
    run.check("its env's secrets hidden", hidden, || text(&view, "docker.inspect").unwrap_or_default());
    let kept = text(&view, "docker.inspect").is_some_and(|it| it.contains("MODE=lru"));
    run.check("the rest of its env said", kept, String::new);
    run.drive().type_text("i");
    let view = run.view();
    run.check("i is back on its Overview", on_tab(&view, "overview"), || view.to_string());
    let _ = run.drive().press("docker.tab.events");
    let _ = run.drive().key("escape");
    let view = run.view();
    run.check("Esc closes the detail", view.find("docker.detail").is_none(), || view.to_string());

    // The filter bar, then the command bar.
    run.drive().type_text("/");
    run.drive().type_text("cache");
    let narrowed = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        let shown: Vec<String> =
            rows(&view).into_iter().filter(|it| it.starts_with("docker.container.")).collect();
        shown == ["docker.container.r1"]
    });
    let view = run.view();
    run.check("/ filters the list as it is typed", narrowed, || view.to_string());
    let _ = run.drive().key("escape");
    let _ = run.drive().key("escape");
    let all = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("docker.container.w1").is_some()
    });
    let view = run.view();
    run.check("Esc in it empties it", all, || view.to_string());
    let asked = stats_asked(engine);

    run.drive().type_text(":");
    run.drive().type_text("images");
    let _ = run.drive().key("enter");
    let images = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("docker.section.images").is_some_and(|it| it.is("selected"))
            && view.all("row").iter().any(|it| it.text.starts_with("fake:latest"))
    });
    let view = run.view();
    run.check(":images shows Images, the engine's", images, || view.to_string());
    run.drive().settle(Duration::from_millis(3500));
    let since = stats_asked(engine);
    run.check("usage isn't read while another section shows", since <= asked + 1, || {
        format!("{asked} then {since}")
    });

    run.drive().type_text("n");
    let said = run.eventually(SOON, |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.said").is_some_and(|it| it.contains("go to Volumes (3)"))
    });
    let view = run.view();
    run.check("n elsewhere says where it makes something", said, || view.to_string());
    let _ = run.drive().key("escape");

    run.drive().type_text("3");
    let volumes = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().all("row").iter().any(|it| it.text.starts_with("data"))
    });
    let view = run.view();
    run.check("3 lists the engine's volumes", volumes, || view.to_string());
    // New Volume… (n on Volumes): a taken name refused before the engine, made through it.
    run.drive().type_text("n");
    let asked = run.eventually(SOON, |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.ask").is_some_and(|it| it.starts_with("New Volume"))
    });
    let view = run.view();
    run.check("n on Volumes asks a new volume's name", asked, || view.to_string());
    run.drive().type_text("data");
    let refused = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("docker.ask.done").is_some_and(|it| it.is("disabled"))
            && text(&view, "docker.ask").is_some_and(|it| it.lines().count() > 1)
    });
    let view = run.view();
    let unsent = !sent(engine, "POST", "/volumes/create");
    run.check("a taken name is refused before the engine", refused && unsent, || {
        view.to_string()
    });
    for _ in 0.."data".len() {
        let _ = run.drive().key("backspace");
    }
    run.drive().type_text("scratch");
    let ready = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "docker.ask.field.0").as_deref() == Some("scratch")
            && view.find("docker.ask.done").is_some_and(|it| !it.is("disabled"))
    });
    let _ = run.drive().press("docker.ask.done");
    let made = ready
        && run.eventually(SOON, |drive: &mut dyn Drive| {
            sent(engine, "POST", "/volumes/create") && drive.view().find("docker.ask").is_none()
        });
    let view = run.view();
    run.check("a free one is made through the engine", made, || view.to_string());

    run.drive().type_text("4");
    let networks = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().all("row").iter().any(|it| it.text.starts_with("shop_default"))
    });
    let view = run.view();
    run.check("4 its networks", networks, || view.to_string());
    // New Network… (n on Networks): a name Docker wouldn't take refused before
    // the engine, a good one made through it.
    run.drive().type_text("n");
    let asked = run.eventually(SOON, |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.ask").is_some_and(|it| it.starts_with("New Network"))
    });
    let view = run.view();
    run.check("n on Networks asks a new network's name", asked, || view.to_string());
    let bad = "-bad name";
    run.drive().type_text(bad);
    let refused = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("docker.ask.done").is_some_and(|it| it.is("disabled"))
            && text(&view, "docker.ask").is_some_and(|it| it.contains("isn't a network name"))
    });
    let view = run.view();
    let unsent = !sent(engine, "POST", "/networks/create");
    run.check("a name Docker wouldn't take is refused before the engine", refused && unsent, || {
        view.to_string()
    });
    for _ in 0..bad.len() {
        let _ = run.drive().key("backspace");
    }
    run.drive().type_text("scratchnet");
    let ready = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "docker.ask.field.0").as_deref() == Some("scratchnet")
            && view.find("docker.ask.done").is_some_and(|it| !it.is("disabled"))
    });
    let _ = run.drive().press("docker.ask.done");
    let made = ready
        && run.eventually(SOON, |drive: &mut dyn Drive| {
            let asked = engine.requests().into_iter().any(|it| {
                it.method == "POST"
                    && it.path.contains("/networks/create")
                    && String::from_utf8_lossy(&it.body).contains("scratchnet")
            });
            asked && drive.view().find("docker.ask").is_none()
        });
    let view = run.view();
    run.check("a good one is made through the engine", made, || view.to_string());

    // Kill: asked first, SIGKILL; greyed for what doesn't run.
    run.drive().type_text("1");
    let _ = run.drive().press("docker.container.k1.menu");
    let greyed = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("menu.Kill…").is_some_and(|it| it.is("disabled"))
    });
    let view = run.view();
    run.check("Kill is greyed for a container that doesn't run", greyed, || view.to_string());
    let _ = run.drive().key("escape");
    let _ = run.drive().press("docker.container.w1.menu");
    let offered = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("menu.Kill…").is_some_and(|it| !it.is("disabled"))
    });
    let view = run.view();
    run.check("and offered for one that runs", offered, || view.to_string());
    let _ = run.drive().press("menu.Kill…");
    let asks = run.eventually(SOON, |drive: &mut dyn Drive| {
        text(&drive.view(), "confirmation").is_some_and(|it| it.contains("Kill “shop-web-1”?"))
    });
    let view = run.view();
    run.check("Kill asks first", asks, || view.to_string());
    let unsent = !sent(engine, "POST", "/containers/w1/kill");
    run.check("nothing is sent before the answer", unsent, String::new);
    let _ = run.drive().press("confirmation.yes");
    // No signal named: the engine's own is SIGKILL.
    let killed = run.eventually(SOON, |_| {
        engine.requests().iter().any(|it| {
            it.method == "POST"
                && it.path.contains("/containers/w1/kill")
                && !it.path.contains("signal=")
        })
    });
    run.check("then sends SIGKILL through the engine", killed, || {
        format!("{:?}", engine.requests().iter().map(|it| &it.path).collect::<Vec<_>>())
    });

    // Its Events tab keeps what the engine said of it.
    let _ = run.drive().press("docker.container.w1");
    let _ = run.drive().key("enter");
    let _ = run.drive().press("docker.tab.events");
    engine.set_state("w1", "exited");
    let kept = emitted(run, engine, ("die", "w1"), SOON, |view| {
        text(view, "docker.events").is_some_and(|it| it.contains("Died"))
    });
    let view = run.view();
    run.check("its Events tab keeps its death", kept, || view.to_string());
    let _ = run.drive().key("escape");

    // A removal asked first; Cancel removes nothing.
    let _ = run.drive().press("docker.container.k1");
    let _ = run.drive().key("backspace");
    let asks = run.eventually(SOON, |drive: &mut dyn Drive| {
        text(&drive.view(), "confirmation").is_some_and(|it| it.contains("shop-worker-1"))
    });
    let view = run.view();
    run.check("⌫ asks before removing", asks, || view.to_string());
    let _ = run.drive().press("confirmation.no");
    run.drive().settle(Duration::from_millis(300));
    let kept = !sent(engine, "DELETE", "/containers/k1");
    let view = run.view();
    run.check("Cancel removes nothing", kept && view.find("docker.container.k1").is_some(), || {
        view.to_string()
    });
}
