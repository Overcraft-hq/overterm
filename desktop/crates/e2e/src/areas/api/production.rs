//! Swift's `apiProductionChecks`, their kept checks (docs/scenarios/176-api.md):
//! an environment named like production isn't; the person's mark makes one
//! production, said by the chip, kept out of the collection's files; a POST
//! to it is asked first with the environment's name to type, nothing sent
//! meanwhile nor on Cancel; the name typed, it goes; the mark taken off.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::FakeEcho;

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("The API client asks before a POST to an environment marked production", steps)
        .given(given)
}

struct Shop {
    path: PathBuf,
    echo: FakeEcho,
}

const CREATE: &str = "meta {\n  name: Create user\n  type: http\n  seq: 3\n}\n\npost {\n  url: {{baseUrl}}/users\n  body: json\n  auth: none\n}\n\nbody:json {\n  {\"name\": \"Ada\"}\n}\n";

fn given(given: &mut Given) -> Result<(), String> {
    let echo = FakeEcho::start().map_err(|error| format!("the echo server: {error}"))?;
    let path = shop(given.root(), &echo.url()).map_err(|error| format!("the checkout: {error}"))?;
    let write = |file: &str, text: &str| {
        std::fs::write(path.join(file), text).map_err(|error| format!("{file}: {error}"))
    };
    write("api/users/create.bru", CREATE)?;
    write("api/environments/Production.bru", &format!("vars {{\n  baseUrl: {}\n}}\n", echo.url()))?;
    given.keep(Shop { path, echo });
    Ok(())
}

fn posts(shop: &Shop) -> usize {
    shop.echo.asked().iter().filter(|it| it.method == "POST").count()
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());
    let files = |shop: &Shop| {
        ["api/bruno.json", "api/environments/Local.bru", "api/environments/Production.bru"]
            .map(|it| std::fs::read(shop.path.join(it)).unwrap_or_default())
    };
    let before = files(shop);

    let _ = run.drive().press("api.environment.Production");
    let view = run.view();
    let chip = text(&view, "api.environments");
    run.check("an environment named like production isn't, nothing marked", chip == "Production", || view.to_string());

    let _ = run.drive().press("api.environment.Local");
    let _ = run.drive().press("api.environments");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press("menu.Mark “Local” as Production");
    let marked = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.environments") == "Local · Production"
    });
    let view = run.view();
    run.check("marked, the chip says production", marked, || view.to_string());
    run.check("…kept out of the collection's files, byte for byte", files(shop) == before, String::new);

    let _ = run.drive().press("api.row.api/users/create.bru");
    let open = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.request") == "Create user"
    });
    let view = run.view();
    run.check("the POST opens", open, || view.to_string());
    let _ = run.drive().press("api.send");
    let asked = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("confirmation").is_some_and(|it| it.text.contains("Local"))
    });
    let view = run.view();
    run.check("a POST to production is asked first", asked, || view.to_string());
    let held = view.find("confirmation.yes").is_some_and(|it| it.is("disabled"));
    run.check("…with the environment's name to type", held, || view.to_string());
    run.check("…and nothing sent meanwhile", posts(shop) == 0, || format!("{:?}", shop.echo.asked()));
    let _ = run.drive().press("confirmation.no");
    run.drive().settle(Duration::from_millis(500));
    run.check("Cancel sends nothing", posts(shop) == 0, || format!("{:?}", shop.echo.asked()));

    let _ = run.drive().press("api.send");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("confirmation").is_some());
    run.drive().type_text("Local\r");
    let went = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.status") == "200 OK"
    });
    let view = run.view();
    run.check("the name typed, it goes — to production", went && posts(shop) == 1, || view.to_string());

    let _ = run.drive().press("api.environments");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press("menu.“Local” Isn’t Production");
    let unmarked = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.environments") == "Local"
    });
    let view = run.view();
    run.check("…and the mark taken off again", unmarked, || view.to_string());
}
