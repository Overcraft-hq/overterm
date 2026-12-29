//! A collection's mock server while it runs (Swift's `APIMockSession` and
//! `APIWorkspace+Mock`): where it listens, what it answers from — the
//! collection's saved examples, and an OpenAPI document's when one was
//! picked —, what it was sent, and whether a variable points at it (Use
//! Mock: for the session only, never written to an environment's file).
//! The server is the core's (`overterm_api_script::mock_server`), on
//! 127.0.0.1 only; stopped by Stop, and when the page's hub goes.

use std::path::{Path, PathBuf};

use gpui::{Context, Task};
use overterm_api::collection::Collection;
use overterm_api::import::parse_document;
use overterm_api::mock::{self, Route};
use overterm_api::openapi::is_openapi;
use overterm_api_script::mock_server::{HOST, LogEntry, MockServer};

use crate::hub::Apis;

/// What Use Mock set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub variable: String,
    /// The environment whose value was overridden; `None`: a runtime
    /// variable.
    pub environment: Option<String>,
    /// What was there before — given back by Stop Using.
    pub previous: Option<String>,
}

pub struct Mock {
    pub name: String,
    pub server: MockServer,
    /// The OpenAPI document served too, if one was picked.
    pub openapi: Option<PathBuf>,
    /// The variable the collection's requests put their server in — what
    /// Use Mock offers to point here.
    pub variable: String,
    /// What it was sent, newest last, as the server last told.
    pub log: Vec<LogEntry>,
    pub using: Option<Use>,
}

impl Mock {
    pub fn url(&self) -> String {
        self.server.url()
    }

    /// The strip's line under where it listens.
    pub fn summary(&self) -> String {
        let routes = self.server.routes();
        let served = routes.iter().filter(|it| !it.examples.is_empty()).count();
        let examples: usize = routes.iter().map(|it| it.examples.len()).sum();
        let plural = if examples == 1 { "" } else { "s" };
        let mut text = format!(
            "{served} of {} requests answer, from {examples} example{plural}",
            routes.len()
        );
        if let Some(name) = self.openapi.as_ref().and_then(|it| it.file_name()) {
            text += &format!(" and {}", name.to_string_lossy());
        }
        if served == 0 {
            text += " — send a request, then Save as Example on its response";
        }
        if let Some(using) = &self.using {
            let place = using.environment.as_deref().unwrap_or("the runtime variables");
            text += &format!(". {{{{{}}}}} points here in {place} this session", using.variable);
        }
        text
    }

    /// Where it listens, as the strip says it.
    pub fn title(&self) -> String {
        format!("Mock on {HOST}:{}", self.server.port())
    }
}

/// The routes a mock of `collection` serves and the variable its requests
/// put their server in. Reads the files.
pub fn routes(
    collection: &Collection,
    openapi: Option<&Path>,
) -> Result<(Vec<Route>, String), String> {
    let mut routes = mock::routes_in(collection);
    let urls: Vec<String> = collection
        .tree
        .all_requests()
        .into_iter()
        .filter_map(|it| std::fs::read_to_string(&it.path).ok())
        .map(|text| overterm_api::bru::BruFile::parse(&text).url())
        .collect();
    let variable = mock::server_variable(urls.iter().map(String::as_str));
    if let Some(path) = openapi {
        let name = path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        let text =
            std::fs::read_to_string(path).map_err(|why| format!("Couldn't read {name}: {why}"))?;
        let document = parse_document(&text)
            .filter(is_openapi)
            .ok_or_else(|| format!("{name} isn't an OpenAPI document."))?;
        routes = mock::with_openapi(routes, &document);
    }
    Ok((routes, variable))
}

impl Apis {
    /// The mock running for the collection at `root`, if one is.
    pub fn mock(&self, root: &Path) -> Option<&Mock> {
        self.mocks.get(root)
    }

    /// Start Mock Server: the collection's requests served on 127.0.0.1 at
    /// a free port, from its saved examples — and an OpenAPI document's,
    /// when one is named. Answers once it listens, or why not.
    pub fn start_mock(
        &mut self,
        collection: &Collection,
        openapi: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let root = collection.root.clone();
        if self.mocks.contains_key(&root) {
            return Task::ready(Ok(()));
        }
        let (told, mut heard) = futures::channel::mpsc::unbounded::<()>();
        let (collection, document) = (collection.clone(), openapi.clone());
        let starts = cx.background_executor().spawn(async move {
            let (routes, variable) = routes(&collection, document.as_deref())?;
            let tell = move |_: &LogEntry| {
                let _ = told.unbounded_send(());
            };
            let server = MockServer::start(routes, 0, tell)
                .map_err(|why| format!("The mock couldn't listen: {why}"))?;
            Ok::<_, String>((server, variable, collection.name))
        });
        cx.spawn(async move |this, cx| {
            let (server, variable, name) = starts.await?;
            let listened = root.clone();
            this.update(cx, |this, cx| {
                let mock = Mock { name, server, openapi, variable, log: Vec::new(), using: None };
                this.mocks.insert(root.clone(), mock);
                let hears = cx.spawn(async move |this, cx| {
                    use futures::StreamExt as _;
                    while heard.next().await.is_some() {
                        while heard.try_recv().is_ok() {}
                        let alive = this.update(cx, |this, cx| {
                            if let Some(mock) = this.mocks.get_mut(&listened) {
                                mock.log = mock.server.log();
                                cx.notify();
                            }
                        });
                        if alive.is_err() {
                            break;
                        }
                    }
                });
                this._mocks.insert(root, hears);
                cx.notify();
            })
            .map_err(|_| "The page went before the mock started.".to_owned())
        })
    }

    /// Stops a collection's mock; what Use Mock set is given back first.
    pub fn stop_mock(&mut self, root: &Path, cx: &mut Context<Self>) {
        self.stop_using_mock(root, cx);
        if let Some(mut mock) = self.mocks.remove(root) {
            mock.server.stop();
        }
        self._mocks.remove(root);
        cx.notify();
    }

    pub fn clear_mock_log(&mut self, root: &Path, cx: &mut Context<Self>) {
        if let Some(mock) = self.mocks.get_mut(root) {
            mock.server.clear_log();
            mock.log.clear();
            cx.notify();
        }
    }

    /// Reads the running mocks' routes again — the collections' files
    /// changed, an example saved.
    pub fn refresh_mocks(&mut self, collections: &[Collection], cx: &mut Context<Self>) {
        for collection in collections {
            let Some(mock) = self.mocks.get(&collection.root) else { continue };
            let (collection, openapi) = (collection.clone(), mock.openapi.clone());
            let read = cx.background_executor().spawn(async move {
                routes(&collection, openapi.as_deref()).map(|it| (collection.root, it.0))
            });
            cx.spawn(async move |this, cx| {
                let Ok((root, routes)) = read.await else { return };
                let _ = this.update(cx, |this, cx| {
                    if let Some(mock) = this.mocks.get(&root) {
                        mock.server.set_routes(routes);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// Use Mock: `variable` points at the mock in `environment` for this
    /// session only — a value over the environment's, never written to its
    /// file — or as a runtime variable with no environment. Given back by
    /// Stop Using, and when the mock stops.
    pub fn use_mock(
        &mut self,
        root: &Path,
        variable: &str,
        environment: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.stop_using_mock(root, cx);
        let Some(url) = self.mocks.get(root).map(Mock::url) else { return };
        let left = self.left.entry(root.to_owned()).or_default();
        let previous = match &environment {
            Some(name) => {
                left.environment.entry(name.clone()).or_default().insert(variable.into(), url)
            }
            None => left.runtime.insert(variable.into(), url),
        };
        if let Some(mock) = self.mocks.get_mut(root) {
            mock.using = Some(Use { variable: variable.into(), environment, previous });
        }
        cx.notify();
    }

    /// Puts back what Use Mock replaced — only while it is still the
    /// mock's: a script may have set it since.
    pub fn stop_using_mock(&mut self, root: &Path, cx: &mut Context<Self>) {
        let Some(mock) = self.mocks.get_mut(root) else { return };
        let Some(using) = mock.using.take() else { return };
        let url = mock.url();
        let Some(left) = self.left.get_mut(root) else { return };
        let values = match &using.environment {
            Some(name) => left.environment.entry(name.clone()).or_default(),
            None => &mut left.runtime,
        };
        if values.get(&using.variable) == Some(&url) {
            match using.previous {
                Some(previous) => values.insert(using.variable, previous),
                None => values.remove(&using.variable),
            };
        }
        cx.notify();
    }
}
