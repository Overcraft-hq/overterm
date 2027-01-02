//! Swift's `apiRequestViewChecks`, their kept checks (docs/scenarios/176-api.md):
//! the environment in the address bar and in the response, a pick from the
//! chip its collection's; the variables nothing defines named under the
//! address; a token typed into the file moved to the isolated run's secret
//! store and still sent; a request's own timeout and redirects as Bruno's
//! settings keys; an HTTPS host's certificate let through in Overterm's
//! folder; Copy as cURL and Prettify saying why they did nothing.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::FakeEcho;
use overterm_platform::Folder;
use overterm_platform::secrets::SecretName;

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("The API client's request view says what it uses and why it can't", steps)
        .given(given)
}

struct Shop {
    path: PathBuf,
    echo: FakeEcho,
}

const TOKEN: &str = "sk_test_e2eTokenValue123";

fn given(given: &mut Given) -> Result<(), String> {
    let echo = FakeEcho::start().map_err(|error| format!("the echo server: {error}"))?;
    let path = shop(given.root(), &echo.url()).map_err(|error| format!("the checkout: {error}"))?;
    let base = echo.url();
    let files = [
        ("api/environments/Staging.bru", format!("vars {{\n  baseUrl: {base}\n}}\n")),
        (
            "api/echo.bru",
            "meta {\n  name: Echo\n  type: http\n  seq: 3\n}\n\nget {\n  url: {{baseUrl}}/echo\n  body: none\n  auth: none\n}\n".into(),
        ),
        (
            "api/token.bru",
            format!("meta {{\n  name: Token\n  type: http\n  seq: 4\n}}\n\nget {{\n  url: {{{{baseUrl}}}}/echo\n  body: none\n  auth: bearer\n}}\n\nauth:bearer {{\n  token: {TOKEN}\n}}\n"),
        ),
        (
            "api/broken.bru",
            "meta {\n  name: Broken\n  type: http\n  seq: 5\n}\n\npost {\n  url: {{baseUrl}}/echo\n  body: json\n  auth: none\n}\n\nbody:json {\n  {\"hello\": }\n}\n".into(),
        ),
    ];
    for (file, text) in files {
        std::fs::write(path.join(file), text).map_err(|error| format!("{file}: {error}"))?;
    }
    given.keep(Shop { path, echo });
    Ok(())
}

fn open(run: &mut Run<'_>, file: &str, name: &str) -> bool {
    let _ = run.drive().press(&format!("api.row.api/{file}.bru"));
    let name = name.to_owned();
    run.eventually(Duration::from_secs(5), move |drive: &mut dyn Drive| text(&drive.view(), "api.request") == name)
}

/// A menu the press opens, and its line pressed.
fn pick(run: &mut Run<'_>, press: &str, line: &str) {
    let _ = run.drive().press(press);
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press(&format!("menu.{line}"));
    run.drive().settle(Duration::from_millis(200));
}

fn saved(run: &mut Run<'_>) -> bool {
    let _ = run.drive().press("api.save");
    run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("api.request").is_some_and(|it| !it.is("unsaved"))
    })
}

fn undefined(drive: &mut dyn Drive) -> String {
    text(&drive.view(), "api.undefined")
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());
    let _ = run.drive().press("api.environment.Local");

    // The environment beside the URL, and the one a response went to.
    let open_now = open(run, "echo", "Echo");
    let view = run.view();
    run.check(
        "the address bar names the environment Send uses",
        open_now && text(&view, "api.request.environment") == "Local",
        || view.to_string(),
    );
    let _ = run.drive().press("api.request.environment");
    let menu = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let view = run.view();
    run.check(
        "…the menu offers its collection's environments",
        menu && ["No Environment", "Local", "Staging"].iter().all(|it| view.find(&format!("menu.{it}")).is_some()),
        || view.to_string(),
    );
    let _ = run.drive().key("escape");
    let _ = run.drive().press("api.send");
    let went = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| text(&drive.view(), "api.went").ends_with("/echo · Local"));
    let view = run.view();
    run.check("the response says where it went", went, || view.to_string());
    pick(run, "api.request.environment", "Staging");
    let view = run.view();
    run.check(
        "a pick from the chip is its collection's pick",
        text(&view, "api.environments") == "Staging" && text(&view, "api.request.environment") == "Staging",
        || view.to_string(),
    );
    run.check("…and the response still says where it went", text(&view, "api.went").ends_with("· Local"), || view.to_string());
    let _ = run.drive().press("api.environment.Local");

    // What isn't defined, said before Send.
    let view = run.view();
    run.check("nothing is undefined with Local picked", view.find("api.undefined").is_none(), || view.to_string());
    let _ = run.drive().press("api.url");
    let _ = run.drive().key("end");
    run.drive().type_text("/{{orderId}}");
    let named = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| undefined(drive) == "Not defined: {{orderId}}");
    let view = run.view();
    run.check("a variable nothing defines is named under the address bar", named, || view.to_string());
    let _ = run.drive().press("api.environment.none");
    let both = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        undefined(drive) == "Not defined: {{baseUrl}}, {{orderId}}"
    });
    let view = run.view();
    run.check("…and with no environment, the environment's too", both, || view.to_string());
    let _ = run.drive().press("api.environment.Local");
    let _ = run.drive().press("api.url");
    let _ = run.drive().key("end");
    for _ in 0.."/{{orderId}}".len() {
        let _ = run.drive().key("backspace");
    }
    let none = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("api.undefined").is_none());
    let view = run.view();
    run.check("…and none once it is gone", none && text(&view, "api.url") == "{{baseUrl}}/echo", || view.to_string());

    // A credential typed into the file, offered to the secret store.
    open(run, "token", "Token");
    let _ = run.drive().press("api.tab.Auth");
    let view = run.view();
    run.check(
        "a token typed as it is is offered a secret of the environment",
        text(&view, "api.secret.offer") == "Move to a Secret of “Local”",
        || view.to_string(),
    );
    let _ = run.drive().press("api.secret.move");
    let wrote = saved(run);
    let file = std::fs::read_to_string(shop.path.join("api/token.bru")).unwrap_or_default();
    run.check(
        "…moved, the file holds {{token}} and not the value",
        wrote && file.contains("  token: {{token}}\n") && !file.contains(TOKEN),
        || file.clone(),
    );
    let platform = run.drive().platform().clone();
    let name = SecretName::new(
        format!("{}.api-secrets", platform.app().id),
        format!("{}|Local|token", shop.path.join("api").display()),
    );
    let stored = platform.secrets().read(&name).ok().flatten().and_then(|it| it.expose_text().map(str::to_owned));
    run.check("…and the secret store holds the value", stored.as_deref() == Some(TOKEN), || format!("{stored:?}"));
    let _ = run.drive().press("api.send");
    let bearer = format!("Bearer {TOKEN}");
    let sent = run.eventually(Duration::from_secs(10), |_| {
        shop.echo.echoed().iter().any(|it| it.authorization.as_deref() == Some(bearer.as_str()))
    });
    run.check("…so it is still sent", sent, || format!("{:?}", shop.echo.asked()));
    let view = run.view();
    run.check("…and nothing is offered any more", view.find("api.secret.offer").is_none(), || view.to_string());

    // The request's own timeout and redirects, in Bruno's settings block.
    open(run, "echo", "Echo");
    let _ = run.drive().press("api.tab.Settings");
    pick(run, "api.settings.redirects", "Don't follow");
    let _ = run.drive().press("api.settings.timeout");
    run.drive().type_text("4000");
    run.drive().settle(Duration::from_millis(300));
    let wrote = saved(run);
    let file = std::fs::read_to_string(shop.path.join("api/echo.bru")).unwrap_or_default();
    run.check(
        "a request's timeout and redirects are Bruno's settings keys",
        wrote && file.contains("  timeout: 4000\n") && file.contains("  followRedirects: false\n"),
        || file.clone(),
    );
    let _ = run.drive().press("api.settings.redirects");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let view = run.view();
    let apps = view.nodes().into_iter().find(|it| it.id.starts_with("menu.App's")).map(|it| it.id.clone());
    if let Some(apps) = apps {
        let _ = run.drive().press(&apps);
    }
    let _ = run.drive().press("api.settings.timeout");
    let _ = run.drive().key("secondary-a");
    let _ = run.drive().key("backspace");
    run.drive().settle(Duration::from_millis(300));
    let wrote = saved(run);
    let file = std::fs::read_to_string(shop.path.join("api/echo.bru")).unwrap_or_default();
    run.check(
        "…back to the app's, the keys go",
        wrote && !file.contains("timeout:") && !file.contains("followRedirects"),
        || file.clone(),
    );

    // A host's certificate let through for this collection.
    let collection: Vec<Vec<u8>> = ["api/bruno.json", "api/environments/Local.bru"]
        .iter()
        .map(|it| std::fs::read(shop.path.join(it)).unwrap_or_default())
        .collect();
    let _ = run.drive().press("api.url");
    let _ = run.drive().key("secondary-a");
    run.drive().type_text("https://dev.overterm.test/echo");
    let host = "dev.overterm.test's TLS certificate";
    let known = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.settings.tls") == format!("☐ Don't check {host}")
    });
    let view = run.view();
    run.check("the HTTPS host is known before Send, its certificate checked by default", known, || view.to_string());
    let _ = run.drive().press("api.settings.tls");
    let view = run.view();
    run.check("let through, it is said", text(&view, "api.settings.tls") == format!("☑ Don't check {host}"), || view.to_string());
    let kept = platform.folders().path(Folder::Support).join("API/RelaxedTLS.json");
    let kept_text = std::fs::read_to_string(&kept).unwrap_or_default();
    let now: Vec<Vec<u8>> = ["api/bruno.json", "api/environments/Local.bru"]
        .iter()
        .map(|it| std::fs::read(shop.path.join(it)).unwrap_or_default())
        .collect();
    run.check(
        "…kept in Overterm's folder, not the collection's",
        kept_text.contains("dev.overterm.test") && now == collection,
        || format!("{}: {kept_text}", kept.display()),
    );
    let _ = run.drive().press("api.settings.tls");
    let view = run.view();
    run.check("checked again", text(&view, "api.settings.tls") == format!("☐ Don't check {host}"), || view.to_string());

    // Said inline, never a beep alone.
    let _ = run.drive().press("api.tab.Auth");
    pick(run, "api.mode", "Digest Auth");
    pick(run, "api.request.more", "Copy as cURL");
    let view = run.view();
    let said = text(&view, "api.request.said");
    run.check("Copy as cURL says why it copied nothing", said.contains("Digest"), || view.to_string());
    pick(run, "api.mode", "No Auth");
    let view = run.view();
    run.check("…and the line goes once the request changes", view.find("api.request.said").is_none(), || view.to_string());
    open(run, "broken", "Broken");
    pick(run, "api.request.more", "Prettify Body");
    let view = run.view();
    run.check(
        "Prettify says the JSON's error",
        text(&view, "api.request.said") == "The body isn't JSON as it is: nothing changed.",
        || view.to_string(),
    );
    run.check(
        "…and leaves the body as it was",
        view.find("api.request").is_some_and(|it| !it.is("unsaved")),
        || view.to_string(),
    );
}
