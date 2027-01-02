//! Swift's `redisScenario`, its kept checks a fake can answer
//! (docs/scenarios/173-databases.md): a Redis connection saved with its
//! password opens with it, its console runs a command as typed — no
//! semicolon — and ⌘↩ the line at the caret, the Server page reads INFO,
//! db0's keys are scanned with their types into folders, a hash's field is
//! edited, a string read whole, a new key made and listed, Pub/Sub hears
//! what is published, and the password is never in `connections.json` nor
//! on the page.

use std::time::Duration;

use overterm_fakes::databases::redis::FakeRedis;

use super::saved::{self, text};
use crate::{Drive, Given, Run, Scenario};

const ID: &str = "0A1B2C3D-0000-4000-8000-0000000000E1";
const PASSWORD: &str = "made-up-redis-password";

pub fn scenario() -> Scenario {
    Scenario::new(
        "A Redis connection opens with its password, runs a command and lists and reads its keys",
        steps,
    )
    .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    let redis = FakeRedis::start(Some(PASSWORD)).map_err(|error| format!("the fake: {error}"))?;
    saved::connections(
        given,
        serde_json::json!([{
            "id": ID, "name": "Cache", "kind": "redis", "host": "127.0.0.1",
            "port": redis.port(), "sslMode": "disable",
        }]),
    )?;
    given.keep(redis);
    Ok(())
}

fn steps(run: &mut Run<'_>) {
    let Some(redis) = run.fake::<FakeRedis>() else {
        return run.check("its fake is there", false, String::new);
    };
    let kept = saved::password(run.drive().platform(), ID, PASSWORD);
    run.check("its password is saved where the app keeps it", kept.is_ok(), || {
        format!("{kept:?}")
    });
    if !saved::opened(run, ID, "Cache") {
        return;
    }
    let signed_in = redis.asked().iter().any(|it| it.first().is_some_and(|it| it == "AUTH"));
    run.check("it signed in with its password", signed_in, || format!("{:?}", redis.asked()));

    let ran = saved::ran(run, "GET greeting");
    let view = run.view();
    run.check("a command typed in the console runs", ran, || view.to_string());
    let said = text(&view, "database.console.result")
        .is_some_and(|it| it.contains("hello from the fake"));
    run.check("and its answer is shown", said, || view.to_string());
    let get = vec!["GET".to_owned(), "greeting".to_owned()];
    let sent = redis.asked().contains(&get);
    run.check("no semicolon is added", sent, || format!("{:?}", redis.asked()));

    let _ = run.drive().press("database.console.editor");
    run.drive().type_text("\nSTRLEN greeting");
    let _ = run.drive().key("secondary-enter");
    let strlen = vec!["STRLEN".to_owned(), "greeting".to_owned()];
    let at_caret = run.eventually(Duration::from_secs(10), |_: &mut dyn Drive| {
        redis.asked().contains(&strlen)
    });
    let gets = redis.asked().iter().filter(|it| **it == get).count();
    let view = run.view();
    run.check("⌘↩ runs the line at the caret", at_caret && gets == 1, || {
        format!("{:?}\n{view}", redis.asked())
    });

    let _ = run.drive().press("database.console.server");
    let info = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.server.overview").is_some_and(|it| it.contains("7.2.4"))
    });
    let asked_info = redis.asked().iter().any(|it| it.first().is_some_and(|it| it == "INFO"));
    let view = run.view();
    run.check("the server's page reads INFO", info && asked_info, || view.to_string());
    let _ = run.drive().press("database.console.server");

    let _ = run.drive().press("database.console.keys");
    let listed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "database.redis.folder.user:").as_deref() == Some("user · 2")
            && text(&view, "database.redis.key.greeting").as_deref() == Some("greeting · string")
            && view.find("database.redis.key.user:1").is_none()
    });
    let view = run.view();
    run.check("db0's keys are scanned with their types, laid out as folders", listed, || {
        view.to_string()
    });
    let _ = run.drive().press("database.redis.folder.user:");
    let opened = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.redis.key.user:1").as_deref() == Some("user:1 · hash")
    });
    let view = run.view();
    run.check("a folder opens to its keys", opened, || view.to_string());

    let _ = run.drive().press("database.redis.key.user:1");
    let hash = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.redis.opened.value")
            .is_some_and(|it| it.contains("name\tAda") && it.contains("plan\tpro"))
    });
    let view = run.view();
    run.check("a key opens, read as a hash", hash, || view.to_string());
    edits(run, redis);

    let file = saved::file(run.drive().platform());
    let kept_out = !file.is_empty() && !file.contains(PASSWORD);
    run.check("the password isn't in connections.json", kept_out, || file.clone());
    let view = run.view();
    let unseen = !view.to_string().contains(PASSWORD);
    run.check("nor anywhere on the page", unseen, || view.to_string());
}

fn edits(run: &mut Run<'_>, redis: &FakeRedis) {
    let view = run.view();
    let row = view.nodes().into_iter().find(|it| {
        it.id.starts_with("database.redis.opened.row.") && it.text == "name\tAda"
    });
    let Some(row) = row.map(|it| it.id.clone()) else {
        return run.check("the hash's field is listed", false, || view.to_string());
    };
    let _ = run.drive().press(&row);
    let editing = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.redis.opened.editing").as_deref() == Some("Ada")
    });
    run.drive().type_text("Grace");
    let _ = run.drive().key("enter");
    let hset: Vec<String> = ["HSET", "user:1", "name", "Grace"].map(str::to_owned).to_vec();
    let written = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        redis.asked().contains(&hset)
            && text(&drive.view(), "database.redis.opened.value")
                .is_some_and(|it| it.contains("name\tGrace"))
    });
    run.check("an edited field is written", editing && written, || {
        format!("{:?}", redis.asked())
    });

    let _ = run.drive().press("database.redis.opened.back");
    let _ = run.drive().press("database.redis.key.greeting");
    let whole = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "database.redis.opened").as_deref() == Some("greeting · string")
            && text(&view, "database.redis.opened.value").as_deref() == Some("hello from the fake")
    });
    let view = run.view();
    run.check("a string is read whole", whole, || view.to_string());

    let _ = run.drive().press("database.redis.opened.back");
    let _ = run.drive().press("database.redis.new");
    let form = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("database.redis.form").is_some()
    });
    run.drive().type_text("fresh");
    let _ = run.drive().press("database.redis.form.value");
    run.drive().type_text("made-up value");
    let _ = run.drive().press("database.redis.form.add");
    let made = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.redis.key.fresh").as_deref() == Some("fresh · string")
    });
    let kept = redis.key("fresh").is_some();
    let view = run.view();
    run.check("a made key joins the browser", form && made && kept, || view.to_string());
    pubsub(run, redis);
}

fn pubsub(run: &mut Run<'_>, redis: &FakeRedis) {
    let _ = run.drive().press("database.console.pubsub");
    let shown = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.pubsub.channels").as_deref() == Some("*")
    });
    let _ = run.drive().press("database.pubsub.listen");
    let psubscribe = vec!["PSUBSCRIBE".to_owned(), "*".to_owned()];
    let listening = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.pubsub").as_deref() == Some("Listening on *")
            && redis.asked().contains(&psubscribe)
    });
    let view = run.view();
    run.check("Pub/Sub listens on a pattern", shown && listening, || {
        format!("{:?}\n{view}", redis.asked())
    });
    let _ = run.drive().press("database.pubsub.channel");
    run.drive().type_text("orders");
    let _ = run.drive().press("database.pubsub.message");
    run.drive().type_text("made-up order 7");
    let _ = run.drive().press("database.pubsub.publish");
    let heard = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "database.pubsub.heard.0").as_deref() == Some("orders · made-up order 7")
            && text(&view, "database.pubsub.said").as_deref()
                == Some("Published to orders: heard by 1 listener.")
    });
    let view = run.view();
    run.check("Pub/Sub hears what is published", heard, || view.to_string());
    let _ = run.drive().press("database.pubsub.listen");
    let stopped = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.pubsub").as_deref() == Some("Not listening")
    });
    let view = run.view();
    run.check("and stops listening when asked", stopped, || view.to_string());
}
