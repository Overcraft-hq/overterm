//! Swift's `browserHistoryChecks`, `browserDeviceModeChecks` and the Shields
//! part of `browserPageBasicsChecks`, what can be asked without a page on
//! screen (docs/scenarios/179-browser.md): a typed address is a page of the
//! tab; History lists the visits Overterm's own file holds, opens one and
//! clears them; Device Mode is on, turned, another device, off; Shields are
//! on for a site and its shield turns them off for it, written to
//! `browser.shieldsOff`; the site menu says what a site may use, as the
//! permissions' file written before the app opened holds it, and a Block
//! from it is kept there (Swift's `browserSitePermissionsChecks`, its
//! menu's part). A page itself is `browser::live`'s, in a real window.

use std::time::Duration;

use overterm_browser::history_store::HistoryStore;
use overterm_platform::Folder;

use crate::{Drive, Given, Run, Scenario, System, View};

pub fn scenario() -> Scenario {
    Scenario::new("Pages, History, Device Mode, Shields and site permissions in the browser column", steps)
        // Elsewhere a typed address opens in the person's own browser.
        .only(&[System::Mac])
        .given(given)
}

/// Where the app keeps what sites may use.
fn permissions_file(folders: &overterm_platform::Folders) -> std::path::PathBuf {
    folders.path(Folder::Support).join("browser-site-permissions.json")
}

/// Two visits in the history's file, where the app keeps it; a site's
/// notifications allowed and its location blocked, in Swift's format.
fn given(given: &mut Given) -> Result<(), String> {
    let mut book = overterm_browser::permissions::Book::default();
    use overterm_browser::permissions::{Decision, Kind};
    book.set(Decision::Allow, Kind::Notifications, "https://maps.example", "default");
    book.set(Decision::Block, Kind::Location, "https://maps.example", "default");
    let file = permissions_file(given.platform().folders());
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    overterm_platform::kept::write(&file, book.to_json().as_bytes()).map_err(|error| error.to_string())?;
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

    // The site menu: what the file holds for the site, Ask for the rest.
    let _ = run.drive().press("browser.newPage");
    run.drive().type_text("https://maps.example/\r");
    let _ = run.drive().press("browser.site");
    let said = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "browser.site.notifications").as_deref() == Some("Notifications: Allow")
            && text(&view, "browser.site.location").as_deref() == Some("Location: Block")
    });
    let view = run.view();
    run.check("the site menu says what the file holds for the site", said, || view.to_string());
    run.check(
        "screen sharing is asked",
        text(&view, "browser.site.screen").as_deref() == Some("Screen Sharing: Ask"),
        || view.to_string(),
    );
    let ahead = run.drive().press("browser.site.screen.allow");
    run.check("screen sharing is never allowed ahead", ahead.is_err(), || format!("{ahead:?}"));
    let _ = run.drive().press("browser.site.screen.block");
    let file = permissions_file(run.drive().platform().folders());
    let kept = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let written = std::fs::read_to_string(&file).unwrap_or_default();
        let book = overterm_browser::permissions::Book::from_json(&written).unwrap_or_default();
        use overterm_browser::permissions::{Decision, Kind};
        text(&drive.view(), "browser.site.screen").as_deref() == Some("Screen Sharing: Block")
            && book.decision(Kind::Screen, "https://maps.example", "default") == Decision::Block
            && book.decision(Kind::Notifications, "https://maps.example", "default") == Decision::Allow
    });
    let view = run.view();
    run.check("a Block from it is kept in the file, the rest with it", kept, || {
        format!("{view}\n{}", std::fs::read_to_string(&file).unwrap_or_default())
    });
}
