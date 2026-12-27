//! What the API panel can start from when the checkout has no collection —
//! or wants another (Swift's `APIDiscovery`): an OpenAPI document, a Postman
//! collection or a .http file in the checkout, and an API a tab is serving,
//! found by asking its ports where frameworks publish their OpenAPI document
//! (`overterm-api-script`'s `discovery`). Nothing is imported: it is offered.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::collection::CONFIG_NAME;

/// What a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    OpenApi,
    Postman,
    Http,
}

impl Kind {
    /// As Swift's raw value: `openAPI`, `postman`, `http`.
    pub fn raw(self) -> &'static str {
        match self {
            Kind::OpenApi => "openAPI",
            Kind::Postman => "postman",
            Kind::Http => "http",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::OpenApi => "OpenAPI",
            Kind::Postman => "Postman",
            Kind::Http => "HTTP file",
        }
    }
}

/// Something to start from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    File {
        path: PathBuf,
        kind: Kind,
    },
    /// `spec` answered with an OpenAPI document titled `title`; `base` is the server.
    Server {
        base: String,
        spec: String,
        title: String,
    },
}

impl Source {
    pub fn id(&self) -> String {
        match self {
            Source::File { path, .. } => path.display().to_string(),
            Source::Server { spec, .. } => spec.clone(),
        }
    }

    pub fn title(&self) -> String {
        match self {
            Source::File { path, kind } => {
                let name = path
                    .file_name()
                    .map(|it| it.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("{}: {name}", kind.title())
            }
            Source::Server { base, title, .. } => {
                let parts = crate::url::components(base);
                let host = parts
                    .as_ref()
                    .and_then(|it| it.host.clone())
                    .filter(|it| !it.is_empty())
                    .unwrap_or_else(|| "localhost".into());
                let port = parts.and_then(|it| it.port).unwrap_or_default();
                format!("{title} on {host}:{port}")
            }
        }
    }
}

/// Where frameworks serve their document: FastAPI, Springdoc, NestJS,
/// ASP.NET (Swashbuckle), Express's swagger-jsdoc setups, Rails' rswag.
pub const SPEC_PATHS: [&str; 10] = [
    "/openapi.json",
    "/v3/api-docs",
    "/swagger.json",
    "/api-docs",
    "/swagger/v1/swagger.json",
    "/api/openapi.json",
    "/docs/openapi.json",
    "/api-docs.json",
    "/openapi.yaml",
    "/api/swagger.json",
];

/// Folders a dependency or a build keeps, never looked in.
const SKIPPED: [&str; 9] =
    ["node_modules", "build", "dist", "target", "vendor", "Pods", "DerivedData", ".git", "bruno"];

/// The most files offered.
const MOST: usize = 20;

/// A file this big or bigger isn't offered.
const LARGEST: u64 = 20_000_000;

/// By name first; a JSON or YAML file only if its start says what it is.
pub fn kind_of(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let ending = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[dot + 1..],
        _ => "",
    };
    if ending == "http" || ending == "rest" {
        return Some(Kind::Http);
    }
    if name.ends_with(".postman_collection.json") {
        return Some(Kind::Postman);
    }
    if !["json", "yaml", "yml"].contains(&ending) {
        return None;
    }
    let base = &name[..name.len() - ending.len() - 1];
    let named = base == "openapi"
        || base == "swagger"
        || base.ends_with(".openapi")
        || base.ends_with("-openapi")
        || base == "api-docs";
    if !named {
        return None;
    }
    let mut head = Vec::new();
    File::open(path).ok()?.take(4096).read_to_end(&mut head).ok()?;
    let head = String::from_utf8_lossy(&head);
    (head.contains("openapi") || head.contains("swagger")).then_some(Kind::OpenApi)
}

/// Files in the checkout, at most `depth` folders down, not in dependency
/// or build folders nor inside a collection — twenty at most, each folder's
/// in name order.
pub fn find_files(root: &Path, depth: usize) -> Vec<Source> {
    fn walk(folder: &Path, level: usize, depth: usize, found: &mut Vec<Source>) {
        if found.len() >= MOST {
            return;
        }
        let Ok(read) = fs::read_dir(folder) else { return };
        let mut children: Vec<_> = read
            .filter_map(Result::ok)
            .filter(|it| !it.file_name().to_string_lossy().starts_with('.'))
            .collect();
        children.sort_by_key(|it| it.file_name());
        for child in children {
            let path = child.path();
            let name = child.file_name().to_string_lossy().into_owned();
            // A link is followed, as `contentsOfDirectory`'s values are.
            let Ok(facts) = fs::metadata(&path) else { continue };
            if facts.is_dir() {
                // Inside a collection there is nothing to import.
                if level < depth
                    && !SKIPPED.contains(&name.as_str())
                    && !path.join(CONFIG_NAME).exists()
                {
                    walk(&path, level + 1, depth, found);
                }
                continue;
            }
            if facts.len() >= LARGEST {
                continue;
            }
            if let Some(kind) = kind_of(&path) {
                found.push(Source::File { path, kind });
            }
        }
    }
    let mut found = Vec::new();
    walk(root, 0, depth, &mut found);
    found
}
