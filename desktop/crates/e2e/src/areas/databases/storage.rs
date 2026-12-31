//! Swift's `storageScenario`, its kept checks that read
//! (docs/scenarios/173-databases.md): an S3 connection to the fake opens, its
//! buckets are listed, a bucket's folders and files, a folder's files, and a
//! JSON file and a log are previewed. Its secret key never shows.

use std::time::Duration;

use overterm_fakes::databases::s3::FakeS3;

use super::saved::{self, text};
use crate::{Drive, Given, Run, Scenario};

const ID: &str = "0A1B2C3D-0000-4000-8000-0000000000F1";
const SECRET: &str = "made-up-secret-access-key";

pub fn scenario() -> Scenario {
    Scenario::new(
        "An S3 connection lists its buckets, a folder's files and previews a file",
        steps,
    )
    .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    let s3 = FakeS3::start().map_err(|error| format!("the fake: {error}"))?;
    saved::connections(
        given,
        serde_json::json!([{
            "id": ID, "name": "Files", "kind": "s3", "host": "127.0.0.1", "port": s3.port(),
            "sslMode": "disable", "user": "AKIDMADEUP", "pathStyle": true,
        }]),
    )?;
    given.keep(s3);
    Ok(())
}

fn steps(run: &mut Run<'_>) {
    let Some(s3) = run.fake::<FakeS3>() else {
        return run.check("its fake is there", false, String::new);
    };
    let kept = saved::password(run.drive().platform(), ID, SECRET);
    run.check("its secret key is saved where the app keeps it", kept.is_ok(), || {
        format!("{kept:?}")
    });
    if !saved::opened(run, ID, "Files") {
        return;
    }
    let buckets = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("database.bucket.logs").is_some() && view.find("database.bucket.assets").is_some()
    });
    let view = run.view();
    run.check("its buckets are listed", buckets, || view.to_string());

    let _ = run.drive().press("database.bucket.logs");
    let top = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("database.folder.2026/").is_some() && view.find("database.file.readme.txt").is_some()
    });
    let view = run.view();
    run.check("a bucket shows its folders and files", top, || view.to_string());

    let _ = run.drive().press("database.folder.2026/");
    let folder = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("database.file.2026/orders.json").is_some()
            && view.find("database.file.2026/app.log").is_some()
            && view.find("database.file.readme.txt").is_none()
    });
    let view = run.view();
    run.check("a folder shows its own files", folder, || view.to_string());

    let _ = run.drive().press("database.file.2026/orders.json");
    let json = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.storage.file").is_some_and(|it| it.contains("\"order\""))
    });
    let view = run.view();
    run.check("a JSON file is previewed", json, || view.to_string());

    let _ = run.drive().press("database.file.2026/app.log");
    let log = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.storage.file").is_some_and(|it| it.contains("listening on 8080"))
    });
    let view = run.view();
    run.check("a log is previewed as text", log, || view.to_string());

    let reads = s3.asked().iter().any(|(method, path)| method == "GET" && path == "/logs/2026/app.log");
    run.check("the file was read from the fake", reads, || format!("{:?}", s3.asked()));
    let view = run.view();
    let unseen = !view.to_string().contains(SECRET) && !saved::file(run.drive().platform()).contains(SECRET);
    run.check("its secret key is neither on the page nor in connections.json", unseen, || {
        view.to_string()
    });
}
