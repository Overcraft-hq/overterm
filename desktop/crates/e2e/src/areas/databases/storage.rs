//! Swift's `storageScenario`, its kept checks (docs/scenarios/173-databases.md):
//! an S3 connection to the fake opens, its buckets are listed, a bucket's
//! folders and files, a folder's files, and a JSON file and a log are
//! previewed. Then its writes: New Bucket, a file and a folder dropped and
//! uploaded, a download and a cancelled one, the transfers dismissed, Copy…
//! and Move…, New Folder, a folder's delete; a read-only connection uploads
//! nothing. Its secret key never shows.

use std::time::Duration;

use overterm_fakes::databases::s3::FakeS3;
use overterm_platform::Folder;

use super::saved::{self, text};
use crate::{Drive, Given, Run, Scenario};

const ID: &str = "0A1B2C3D-0000-4000-8000-0000000000F1";
const READ_ONLY: &str = "0A1B2C3D-0000-4000-8000-0000000000F2";
const SECRET: &str = "made-up-secret-access-key";

pub fn scenario() -> Scenario {
    Scenario::new(
        "An S3 connection lists and previews its files, uploads, downloads, copies, moves and deletes them",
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
        }, {
            "id": READ_ONLY, "name": "Shelf", "kind": "s3", "host": "127.0.0.1",
            "port": s3.port(), "sslMode": "disable", "user": "AKIDMADEUP", "pathStyle": true,
            "readOnly": true,
        }]),
    )?;
    given.keep(s3);
    Ok(())
}

fn steps(run: &mut Run<'_>) {
    let Some(s3) = run.fake::<FakeS3>() else {
        return run.check("its fake is there", false, String::new);
    };
    let kept = saved::password(run.drive().platform(), ID, SECRET)
        .and_then(|()| saved::password(run.drive().platform(), READ_ONLY, SECRET));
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

    writes(run, s3);
    read_only(run, s3);
    let view = run.view();
    let unseen = !view.to_string().contains(SECRET) && !saved::file(run.drive().platform()).contains(SECRET);
    run.check("its secret key is neither on the page nor in connections.json", unseen, || {
        view.to_string()
    });
}

/// Whether the storage view comes to say `words`, not as a problem.
fn said(run: &mut Run<'_>, words: &str) -> bool {
    let words = words.to_owned();
    run.eventually(Duration::from_secs(10), move |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("database.storage.said").is_some_and(|it| it.text == words && !it.is("problem"))
    })
}

/// A name given in the field a verb opened: `name` typed over its
/// suggestion, then Return.
fn named(run: &mut Run<'_>, verb: &str, name: Option<&str>) -> bool {
    let _ = run.drive().press(verb);
    let asked = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("database.storage.naming").is_some()
    });
    if let Some(name) = name {
        run.drive().type_text(name);
    }
    let _ = run.drive().key("enter");
    asked
}

/// The transfers listed now: each one's id and words.
fn transfers(run: &mut Run<'_>) -> Vec<(String, String)> {
    let view = run.view();
    view.nodes()
        .into_iter()
        .filter(|it| it.role == "transfer")
        .map(|it| (it.id.clone(), it.text.clone()))
        .collect()
}

fn writes(run: &mut Run<'_>, s3: &FakeS3) {
    let made = named(run, "database.storage.new-bucket", Some("media"));
    let bucket = made
        && run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
            drive.view().find("database.bucket.media").is_some()
        });
    let view = run.view();
    run.check("New Bucket makes one", bucket && s3.buckets().contains(&"media".to_owned()), || {
        format!("{:?}\n{view}", s3.buckets())
    });

    let home = run.drive().platform().folders().path(Folder::Home).join("Uploads");
    let folder = home.join("pics");
    let written = std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(home.join("notes.txt"), "made-up notes"))
        .and_then(|()| std::fs::write(folder.join("a.txt"), "made-up picture"));
    run.check("files to drop are made", written.is_ok(), || format!("{written:?}"));
    let _ = run.drive().press("database.bucket.logs");
    let offered = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.storage.drop").is_some()
    });
    let view = run.view();
    run.check("an open bucket takes a drop", offered, || view.to_string());
    let dropped = format!(
        "database.storage.drop:{}|{}",
        home.join("notes.txt").display(),
        folder.display()
    );
    let _ = run.drive().press(&dropped);
    let uploaded = run.eventually(Duration::from_secs(15), |_: &mut dyn Drive| {
        s3.file("logs", "notes.txt").as_deref() == Some(b"made-up notes".as_slice())
            && s3.file("logs", "pics/a.txt").as_deref() == Some(b"made-up picture".as_slice())
    });
    run.check("a dropped file and folder are uploaded", uploaded, || format!("{:?}", s3.asked()));
    let done = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        let rows: Vec<_> = view.nodes().into_iter().filter(|it| it.role == "transfer").collect();
        rows.len() == 2 && rows.iter().all(|it| it.text.ends_with("· Done"))
    });
    let listed = transfers(run);
    run.check("each with its transfer, done", done, || format!("{listed:?}"));

    let _ = run.drive().press("database.file.readme.txt");
    let _ = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.storage.file.download").is_some()
    });
    let _ = run.drive().press("database.storage.file.download");
    let saved_to = run.drive().platform().folders().path(Folder::Home).join("Downloads/readme.txt");
    let downloaded = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.nodes().into_iter().any(|it| it.role == "transfer" && it.text == "readme.txt · Done")
    });
    let file = std::fs::read_to_string(&saved_to).unwrap_or_default();
    let listed = transfers(run);
    run.check(
        "a download is a transfer of its own, done with its file",
        downloaded && file == "the shop's logs",
        || format!("{file:?} {listed:?}"),
    );

    let _ = run.drive().press("database.folder.2026/");
    let _ = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.file.2026/app.log").is_some()
    });
    let _ = run.drive().press("database.file.2026/app.log");
    let _ = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.storage.file").is_some_and(|it| it.contains("listening"))
    });
    let _ = run.drive().press("database.storage.file.download");
    let cancel = transfers(run)
        .into_iter()
        .find(|(_, words)| words.starts_with("app.log"))
        .map(|(id, _)| format!("{id}.cancel"));
    if let Some(cancel) = &cancel {
        let _ = run.drive().press(cancel);
    }
    let ended = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().nodes().into_iter().any(|it| {
            it.role == "transfer" && (it.text == "app.log · Cancelled" || it.text == "app.log · Done")
        })
    });
    let listed = transfers(run);
    run.check("Cancel ends a download — or it was done first", cancel.is_some() && ended, || {
        format!("{listed:?}")
    });

    for (id, _) in transfers(run) {
        let _ = run.drive().press(&format!("{id}.dismiss"));
    }
    let dismissed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().nodes().into_iter().all(|it| it.role != "transfer")
    });
    let listed = transfers(run);
    run.check("finished transfers are dismissed", dismissed, || format!("{listed:?}"));

    let _ = run.drive().press("database.bucket.logs");
    let _ = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.file.readme.txt").is_some()
    });
    let _ = run.drive().press("database.file.readme.txt");
    let _ = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.storage.file.copy").is_some()
    });
    let asked = named(run, "database.storage.file.copy", None);
    let copied = asked
        && said(run, "Copied to readme copy.txt.")
        && s3.file("logs", "readme copy.txt").as_deref() == Some(b"the shop's logs".as_slice())
        && s3.file("logs", "readme.txt").is_some();
    run.check("Copy… makes a second file on the server", copied, || format!("{:?}", s3.asked()));

    let _ = run.drive().press("database.file.readme copy.txt");
    let _ = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.storage.file").is_some_and(|it| {
            it.children.iter().any(|it| it.text == "readme copy.txt")
        })
    });
    let asked = named(run, "database.storage.file.move", Some("archive/readme.txt"));
    let moved = asked
        && said(run, "Moved to archive/readme.txt.")
        && s3.file("logs", "archive/readme.txt").is_some()
        && s3.file("logs", "readme copy.txt").is_none();
    run.check("Move… puts it in another folder and the old key goes", moved, || {
        format!("{:?}", s3.asked())
    });

    let asked = named(run, "database.storage.new-folder", Some("drafts"));
    let folder = asked
        && run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
            drive.view().find("database.folder.drafts/").is_some()
        });
    let view = run.view();
    run.check("New Folder makes one", folder && s3.file("logs", "drafts/").is_some(), || {
        view.to_string()
    });

    let _ = run.drive().press("database.folder.2026/");
    let _ = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.storage.delete-folder").is_some()
    });
    let _ = run.drive().press("database.storage.delete-folder");
    let asked = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("confirmation").is_some()
    });
    let view = run.view();
    run.check("a folder's delete is asked first", asked, || view.to_string());
    let _ = run.drive().press("confirmation.yes");
    let deleted = run.eventually(Duration::from_secs(10), |_: &mut dyn Drive| {
        s3.file("logs", "2026/orders.json").is_none() && s3.file("logs", "2026/app.log").is_none()
    });
    run.check("a folder's delete takes every file in it", deleted, || format!("{:?}", s3.asked()));
    let gone = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("database.folder.2026/").is_none() && view.find("database.file.readme.txt").is_some()
    });
    let view = run.view();
    run.check("and it goes", gone, || view.to_string());
}

fn read_only(run: &mut Run<'_>, s3: &FakeS3) {
    if !saved::opened(run, READ_ONLY, "Shelf") {
        return;
    }
    let _ = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.bucket.logs").is_some()
    });
    let _ = run.drive().press("database.bucket.logs");
    let open = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.file.readme.txt").is_some()
    });
    let view = run.view();
    let offers = view.find("database.storage.drop").is_some()
        || view.find("database.storage.new-bucket").is_some()
        || view.find("database.storage.new-folder").is_some();
    run.check("a read-only connection offers no upload", open && !offers, || view.to_string());
    let path = run.drive().platform().folders().path(Folder::Home).join("Uploads/notes.txt");
    let puts = |s3: &FakeS3| s3.asked().iter().filter(|(method, _)| method == "PUT").count();
    let before = puts(s3);
    let _ = run.drive().press(&format!("database.storage.drop:{}", path.display()));
    let refused = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("database.storage.said").is_some_and(|it| it.is("problem"))
    });
    run.check("a read-only connection uploads nothing", refused && puts(s3) == before, || {
        format!("{:?}", s3.asked())
    });
}
