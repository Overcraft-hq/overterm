//! The API client (issue-tracker #176). A scenario is a file here, named below;
//! what the Swift scenarios asked is in docs/scenarios.

crate::scenarios![
    page,
    requests,
    mcp,
    mcp_asks,
    mcp_oauth,
    production,
    api_websocket,
    api_graphql,
    api_grpc,
    api_settings,
    api_request,
    api_response
];

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{Drive, Run, View};

/// A checkout the scenario makes in the run's folder, with a collection whose
/// Local environment points at `base`: two requests in a folder — one
/// answered, one a 404 its assertion doesn't expect.
pub fn shop(root: &Path, base: &str) -> std::io::Result<PathBuf> {
    let shop = root.join("work").join("shop");
    let files = [
        ("api/bruno.json", "{\n  \"version\": \"1\",\n  \"name\": \"Shop\",\n  \"type\": \"collection\"\n}\n".to_owned()),
        ("api/environments/Local.bru", format!("vars {{\n  baseUrl: {base}\n}}\n")),
        ("api/users/folder.bru", "meta {\n  name: Users\n}\n".to_owned()),
        (
            "api/users/list.bru",
            "meta {\n  name: List users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users\n  body: none\n  auth: none\n}\n\nassert {\n  res.status: eq 200\n}\n".to_owned(),
        ),
        (
            "api/users/missing.bru",
            "meta {\n  name: Missing user\n  type: http\n  seq: 2\n}\n\nget {\n  url: {{baseUrl}}/missing\n  body: none\n  auth: none\n}\n\nassert {\n  res.status: eq 200\n}\n".to_owned(),
        ),
    ];
    for (path, text) in files {
        let path = shop.join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(&shop))?;
        std::fs::write(path, text)?;
    }
    std::fs::create_dir_all(shop.join(".git"))?;
    Ok(shop)
}

/// The text of the node with this id.
pub fn text(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

/// The tab moved into `checkout`, typed in its terminal, then the API
/// client shown over it, its collection read.
pub fn opened(run: &mut Run<'_>, checkout: &Path) -> bool {
    run.drive().type_text(&format!("cd '{}'\r", checkout.display()));
    let moved = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().all("pane").iter().any(|it| it.text.ends_with("shop"))
    });
    let view = run.view();
    run.check("the tab is in the checkout", moved, || view.to_string());
    let _ = run.drive().press("icon.api");
    run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("api.row.api").is_some()
    })
}
