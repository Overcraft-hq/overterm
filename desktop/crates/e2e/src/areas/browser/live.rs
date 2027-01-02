//! Swift's `browserHistoryChecks` and `browserDownloadChecks`, with a real
//! page (docs/scenarios/179-browser.md): a page of the scenario's own
//! 127.0.0.1 server loads in the column, its visit is in History by its
//! title, and an attachment downloads to the run's Downloads folder under its
//! name, said under the page.

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::time::Duration;

use overterm_platform::Folder;

use crate::{Drive, Given, Run, Scenario, System, View};

pub fn scenario() -> Scenario {
    Scenario::new("A real page loads, is kept in History, and a file downloads", steps)
        .window()
        // The one system whose page lies in the window.
        .only(&[System::Mac])
        .given(given)
}

/// The server's address, for the steps.
struct Server(String);

const PAGE: &str = "<!doctype html><title>Hello from the scenario</title><p>forty-two</p>";
const FILE: &str = "the report, forty-two bytes of it, no more.";

/// A page at `/`, an attachment at `/report`, until the run ends.
fn given(given: &mut Given) -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let address = format!("http://{}/", listener.local_addr().map_err(|error| error.to_string())?);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut asked = [0; 4096];
                let _ = stream.read(&mut asked);
                let answer = if asked.starts_with(b"GET /report") {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=\"report.txt\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{FILE}",
                        FILE.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                        PAGE.len()
                    )
                };
                let _ = stream.write_all(answer.as_bytes());
            });
        }
    });
    given.keep(Server(address));
    Ok(())
}

fn text(view: &View, id: &str) -> Option<String> {
    view.find(id).map(|it| it.text.clone())
}

fn steps(run: &mut Run<'_>) {
    let Some(Server(address)) = run.fake::<Server>() else {
        run.check("the scenario's server", false, String::new);
        return;
    };
    let address = address.clone();
    let _ = run.drive().press("icon.browser");
    let _ = run.drive().press("browser.newPage");
    run.drive().type_text(&format!("{address}\r"));
    let loaded = run.eventually(Duration::from_secs(20), |drive: &mut dyn Drive| {
        text(&drive.view(), "browser.page.0").as_deref() == Some(address.as_str())
    });
    let view = run.view();
    run.check("the page loads in the column", loaded, || view.to_string());

    // Its visit, once its title is in.
    let _ = run.drive().press("browser.history");
    let kept = run.eventually(Duration::from_secs(20), |drive: &mut dyn Drive| {
        let view = drive.view();
        let found = view.nodes().into_iter().any(|it| it.id.starts_with("browser.history.") && it.text.starts_with("Hello from the scenario"));
        if !found {
            // Read again: the History view lists what the file holds when it opens.
            let _ = drive.press("browser.history");
            let _ = drive.press("browser.history");
        }
        found
    });
    let view = run.view();
    run.check("its visit is in History by its title", kept, || view.to_string());
    let _ = run.drive().press("browser.history");

    let _ = run.drive().press("browser.newPage");
    run.drive().type_text(&format!("{address}report\r"));
    let downloaded = run.eventually(Duration::from_secs(20), |drive: &mut dyn Drive| {
        drive.view().nodes().into_iter().any(|it| it.id.starts_with("browser.download.") && it.text == "report.txt — Downloaded")
    });
    let view = run.view();
    run.check("an attachment downloads, said under the page", downloaded, || view.to_string());
    let file = run.drive().platform().folders().path(Folder::Downloads).join("report.txt");
    let written = std::fs::read_to_string(&file).unwrap_or_default();
    run.check("into the run's Downloads folder, whole", written == FILE, || file.display().to_string());
}
