//! Swift's `browserHistoryChecks`, `browserDeviceModeChecks` and the Shields
//! part of `browserPageBasicsChecks`, what can be asked without a page on
//! screen (docs/scenarios/179-browser.md): a typed address is a page of the
//! tab; History lists the visits Overterm's own file holds, opens one and
//! clears them; Device Mode is on, turned, another device, off; Shields are
//! on for a site and its shield turns them off for it, written to
//! `browser.shieldsOff`. A page itself is `browser::live`'s, in a real window.

use std::time::Duration;

use overterm_browser::history_store::HistoryStore;
use overterm_platform::Folder;

use crate::{Drive, Given, Run, Scenario, System, View};

pub fn scenario() -> Scenario {
    Scenario::new("Pages, History, Device Mode and Shields in the browser column", steps)
        // Elsewhere a typed address opens in the person's own browser.
        .only(&[System::Mac])
        .given(given)
}

/// Two visits in the history's file, where the app keeps it.
fn given(given: &mut Given) -> Result<(), String> {
    let file = given.platform().folders().path(Folder::Support).join("BrowserHistory.sqlite");
    let store = HistoryStore::open(&file);
    if !store.is_open() {
        return Err(format!("{} couldn't be made", file.display()));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs_f64();
    store.record("http://localhost:5173/", "Vite App", "default", true, now - 60.0);
    // A name that is never anybody's (RFC 2606): in a real window the page
    // goes nowhere, so it is where it was asked to go, not where a server
    // sent it.
    store.record("https://docs.example/gpui/", "gpui - Rust", "default", false, now - 3600.0 * 30.0);
    Ok(())
}

fn text(view: &View, id: &str) -> Option<String> {
    view.find(id).map(|it| it.text.clone())
}

/// A page's address as the row says it, the same address whether or not a
/// real page added the root's `/`.
fn page_is(view: &View, id: &str, address: &str) -> bool {
    text(view, id).is_some_and(|it| it.strip_suffix('/').unwrap_or(&it) == address.trim_end_matches('/'))
}

/// The History view's rows: their ids and words.
fn history(view: &View) -> Vec<(String, String)> {
    let rows = view.nodes().into_iter().filter(|it| it.id.starts_with("browser.history.") && it.role == "row");
    rows.map(|it| (it.id.clone(), it.text.clone())).collect()
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.browser");
    let shown = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("aside.browser").is_some());
    let view = run.view();
    run.check("the browser shows beside the terminal", shown, || view.to_string());

    let _ = run.drive().press("browser.newPage");
    run.drive().type_text("localhost:5173\r");
    let typed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        page_is(&drive.view(), "browser.page.0", "http://localhost:5173")
    });
    let view = run.view();
    run.check("a typed address is a page of the tab", typed, || view.to_string());

    // History: what the file holds, newest first.
    let _ = run.drive().press("browser.history");
    let listed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| history(&drive.view()).len() == 2);
    let view = run.view();
    let rows = history(&view);
    run.check("History lists the visits the file holds", listed, || view.to_string());
    let words: Vec<&str> = rows.iter().map(|it| it.1.as_str()).collect();
    run.check(
        "newest first, each by its title and address",
        words == ["Vite App — localhost:5173/", "gpui - Rust — docs.example/gpui/"],
        || format!("{words:?}"),
    );
    if let Some((id, _)) = rows.get(1) {
        let _ = run.drive().press(id);
    }
    let opened = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        page_is(&view, "browser.page.0", "https://docs.example/gpui/") && view.find("browser.history.list").is_none()
    });
    let view = run.view();
    run.check("a row opens its page, History put away", opened, || view.to_string());
    let _ = run.drive().press("browser.history");
    let _ = run.drive().press("browser.history.clear.all");
    let cleared = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("browser.history.list").is_some() && history(&drive.view()).is_empty()
    });
    let view = run.view();
    run.check("Clear History takes them all", cleared, || view.to_string());
    let _ = run.drive().press("browser.history");

    // Device Mode, the page's own.
    let _ = run.drive().press("browser.device");
    let view = run.view();
    let on = text(&view, "browser.device");
    run.check("Device Mode opens at an iPhone", on.as_deref() == Some("iPhone — 393 × 852"), || view.to_string());
    let _ = run.drive().press("browser.device.rotate");
    let _ = run.drive().press("browser.device.iPad");
    let view = run.view();
    let turned = text(&view, "browser.device");
    run.check("turned, another device keeps the turn", turned.as_deref() == Some("iPad — 1180 × 820"), || {
        view.to_string()
    });
    let _ = run.drive().press("browser.device");
    let view = run.view();
    run.check("and goes off", view.find("browser.device").is_none(), || view.to_string());

    // Shields: on for a site; its shield turns them off for it.
    let _ = run.drive().press("browser.newPage");
    run.drive().type_text("https://news.example.com/\r");
    let on = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "browser.shields").as_deref() == Some("on")
    });
    let view = run.view();
    run.check("Shields are on for a site of the web", on, || view.to_string());
    let _ = run.drive().press("browser.shields");
    let settings = run.drive().platform().folders().path(Folder::Settings).join("settings.json");
    let off = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let written = std::fs::read_to_string(&settings).unwrap_or_default();
        text(&drive.view(), "browser.shields").as_deref() == Some("off") && written.contains("news.example.com")
    });
    let view = run.view();
    run.check("its shield turns them off for it, written to browser.shieldsOff", off, || {
        format!("{view}\n{}", std::fs::read_to_string(&settings).unwrap_or_default())
    });
    let _ = run.drive().press("browser.newPage");
    run.drive().type_text("localhost:3000\r");
    let view = run.view();
    run.check("a local server has none", view.find("browser.shields").is_none(), || view.to_string());
}
