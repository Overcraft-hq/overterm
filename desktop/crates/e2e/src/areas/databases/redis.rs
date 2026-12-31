//! Swift's `redisScenario`, its kept checks a fake can answer
//! (docs/scenarios/173-databases.md): a Redis connection saved with its
//! password opens with it, its console runs a command, db0's keys are
//! scanned with their types, a hash and a string are read in the key's page,
//! and the password is never in `connections.json` nor on the page.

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

    let _ = run.drive().press("database.console.keys");
    let listed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "database.redis.key.user:1").as_deref() == Some("user:1 · hash")
            && text(&view, "database.redis.key.greeting").as_deref() == Some("greeting · string")
    });
    let view = run.view();
    run.check("db0's keys are scanned with their types", listed, || view.to_string());

    let _ = run.drive().press("database.redis.key.user:1");
    let hash = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.redis.opened.value")
            .is_some_and(|it| it.contains("name\tAda") && it.contains("plan\tpro"))
    });
    let view = run.view();
    run.check("a key opens, read as a hash", hash, || view.to_string());

    let file = saved::file(run.drive().platform());
    let kept_out = !file.is_empty() && !file.contains(PASSWORD);
    run.check("the password isn't in connections.json", kept_out, || file.clone());
    let view = run.view();
    let unseen = !view.to_string().contains(PASSWORD);
    run.check("nor anywhere on the page", unseen, || view.to_string());
}
