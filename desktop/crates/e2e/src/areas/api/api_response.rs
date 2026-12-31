//! Swift's `apiResponseBodyChecks` and `apiResponsePreviewChecks`, their kept
//! checks (docs/scenarios/176-api.md): a JSON body is text, offered a .json
//! name to be saved as; in a draft, an image body is shown as one, bytes of
//! no kind said with their size and never decoded, a PDF opened in a tab of
//! its own where the app's preview lays it out; the draft, closed, is gone.
//! Save Body As… writing the bytes as they came is `overterm-api-page`'s
//! `tests/send.rs`: the system's dialog is no scenario's to answer.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::FakeEcho;
use overterm_platform::Folder;

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("The API client shows a response's body by what it is", steps).given(given)
}

struct Shop {
    path: PathBuf,
    _echo: FakeEcho,
}

fn given(given: &mut Given) -> Result<(), String> {
    let echo = FakeEcho::start().map_err(|error| format!("the echo server: {error}"))?;
    let path = shop(given.root(), &echo.url()).map_err(|error| format!("the checkout: {error}"))?;
    given.keep(Shop { path, _echo: echo });
    Ok(())
}

/// The address typed over, then sent; the answer's kind awaited.
fn send(run: &mut Run<'_>, path: &str, kind: &str) -> bool {
    let _ = run.drive().press("api.url");
    let _ = run.drive().key("secondary-a");
    run.drive().type_text(&format!("{{{{baseUrl}}}}{path}"));
    let _ = run.drive().press("api.send");
    let kind = kind.to_owned();
    run.eventually(Duration::from_secs(10), move |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.went").contains(&format!("{path} · ")) && text(&view, "api.response.kind") == kind
    })
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());
    let _ = run.drive().press("api.environment.Local");

    // JSON: text, offered a .json name.
    let _ = run.drive().press("api.row.api/users/list.bru");
    let _ = run.drive().press("api.send");
    let answered = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.response.kind") == "text"
    });
    let view = run.view();
    run.check(
        "the response's body is text, indented",
        answered && text(&view, "api.response").starts_with("{\n  \"method\": \"GET\""),
        || view.to_string(),
    );
    run.check(
        "the server's JSON gets a .json name",
        text(&view, "api.response.name") == "response.json",
        || view.to_string(),
    );

    // The previews, in a draft.
    let _ = run.drive().press("api.menu.api");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press("menu.New Request");
    let drafted = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.request") == "New Request"
    });
    let view = run.view();
    run.check("the previews' request opens", drafted, || view.to_string());

    let picture = send(run, "/e2e/picture", "image");
    let view = run.view();
    run.check("an image/png body is an image", picture, || view.to_string());
    run.check(
        "…shown as one, not as text",
        view.find("api.response.picture").is_some() && view.find("api.response").is_none(),
        || view.to_string(),
    );

    let blob = send(run, "/e2e/blob", "binary");
    let view = run.view();
    run.check("bytes of no kind are binary", blob, || view.to_string());
    run.check(
        "…said with their size, never decoded as text",
        text(&view, "api.response.said") == "Binary, 6 bytes, application/octet-stream: not shown as text"
            && view.find("api.response").is_none(),
        || view.to_string(),
    );

    let document = send(run, "/e2e/document", "pdf");
    let view = run.view();
    run.check("a PDF body is a PDF", document && text(&view, "api.response.said").starts_with("A PDF, "), || {
        view.to_string()
    });
    let responses = run.drive().platform().folders().path(Folder::Support).join("api-responses");
    let _ = run.drive().press("api.response.open");
    let tab = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().all("tab").iter().any(|it| it.id.starts_with("tab.") && it.text == "response.pdf")
    });
    let written = std::fs::read(responses.join("response.pdf")).unwrap_or_default();
    let view = run.view();
    run.check(
        "…opened in a tab of its own, for the app's preview, the bytes as they came",
        tab && written.starts_with(b"%PDF-1.4"),
        || view.to_string(),
    );

    // Nothing left dirty: the draft closed unsaved, and gone.
    if run.view().find("page.api").is_none() {
        let _ = run.drive().press("icon.api");
    }
    let drafts = run.drive().platform().folders().path(Folder::Support).join("api-drafts");
    let view = run.view();
    let draft = view.nodes().into_iter().find(|it| it.id.starts_with("api.open.") && it.text == "New Request").map(|it| it.id.clone());
    if let Some(draft) = draft {
        let _ = run.drive().press(&format!("{draft}.close"));
        if run.eventually(Duration::from_secs(2), |drive: &mut dyn Drive| drive.view().find("confirmation").is_some()) {
            let _ = run.drive().press("confirmation.yes");
        }
    }
    let gone = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        !drive.view().nodes().iter().any(|it| it.id.starts_with("api.open.") && it.text == "New Request")
    });
    let left = std::fs::read_dir(&drafts).map(|it| it.count()).unwrap_or(0);
    let view = run.view();
    run.check("the previews' draft is discarded", gone && left == 0, || format!("{left} drafts left; {view}"));
}
