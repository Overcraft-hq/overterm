//! The API client's tools for agents, on the server the app runs for them
//! (`overterm-bridge`; Swift's `APIMCP`): an agent lists its checkout's
//! collection, sends its requests (a gRPC one as gRPC) or one of its own,
//! runs the collection, compares a response with its baseline, reads a
//! schema — the person seeing the same results on the page. A read goes;
//! anything else, and every run, is asked first, the tab and the agent
//! named; a production environment is refused unless the person lets
//! agents ask (`api.agentProduction`), then asked with its name typed.
//! Every secret value the checkout's collections could fill in is taken out
//! of what an agent is told.
//!
//! A call runs on a thread of its own; what it needs of the page — the
//! environment picked, the marks, the secrets, a send recorded where the
//! person sees it — is done on the interface's thread ([`ForAgents::ask`]).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{App, Context, Entity};
use overterm_api::bru::BruFile;
use overterm_api::collection::{Collection, Item};
use overterm_api_script::agent::{self, Decision, Does};
use overterm_api_script::execution::RunResult;
use overterm_api_script::history::{self, Entry};
use overterm_bridge::{Answer, Call, Feature, Plan, Question, Tool, ToolError};

use crate::hub::{Apis, Ask};

const OFF: &str = "The API client isn't available to agents — Settings ▸ API Client.";
const INSTRUCTIONS: &str = "The API client of your checkout's Bruno collection: api_collections lists its requests, api_send runs one with its tests (a gRPC one as gRPC), api_request sends a one-off, api_run runs the collection, api_schema reads a GraphQL or gRPC request's schema, api_compare checks a response against its baseline — use it to check an endpoint you changed.";

/// What the person set for agents and the API client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgentWishes {
    /// `api.enabled` and `api.agentControl`.
    pub is_on: bool,
    /// `api.agentProduction`: agents may ask to send to production.
    pub production: bool,
}

/// The checkout of a pane, by its name.
pub type Checkout = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

type Job = Box<dyn FnOnce(&mut Apis, &mut Context<Apis>) + Send>;

/// The page's hub as the agents' calls reach it.
#[derive(Clone)]
pub struct ForAgents {
    jobs: mpsc::UnboundedSender<Job>,
}

impl ForAgents {
    /// Over the app's API client: what the calls ask done on the
    /// interface's thread.
    pub fn new(hub: &Entity<Apis>, cx: &mut App) -> Self {
        let (jobs, mut taken) = mpsc::unbounded::<Job>();
        let hub = hub.downgrade();
        cx.spawn(async move |cx| {
            while let Some(job) = taken.next().await {
                if hub.update(cx, |it, cx| job(it, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        ForAgents { jobs }
    }

    /// `work` done on the interface's thread; what it tells waited for.
    fn ask<T: Send + 'static>(
        &self,
        call: &Call,
        work: impl FnOnce(&mut Apis, &mut Context<Apis>, oneshot::Sender<T>) + Send + 'static,
    ) -> Result<T, ToolError> {
        let (tell, told) = oneshot::channel();
        let job: Job = Box::new(move |hub, cx| work(hub, cx, tell));
        self.jobs.unbounded_send(job).map_err(|_| ToolError::refused("The API client is gone."))?;
        call.wait(told)?.map_err(|_| ToolError::refused("The API client didn't answer."))
    }
}

/// What the page says of a checkout's collections now.
struct Known {
    picked: Vec<Option<String>>,
    production: Vec<Vec<String>>,
    /// Else each of them counts as production.
    are_marks_read: bool,
    secrets: Vec<String>,
}

struct Tools {
    hub: ForAgents,
    checkout: Checkout,
    wishes: Arc<dyn Fn() -> AgentWishes + Send + Sync>,
}

/// Its tools; `wishes` are asked at every list and call.
pub fn agent_feature(
    hub: ForAgents,
    wishes: impl Fn() -> AgentWishes + Send + Sync + 'static,
    checkout: Checkout,
) -> Feature {
    let wishes: Arc<dyn Fn() -> AgentWishes + Send + Sync> = Arc::new(wishes);
    let on = wishes.clone();
    let tools = Arc::new(Tools { hub, checkout, wishes });
    let mut feature = Feature::new("API client", move || on().is_on, OFF)
        .instructions(INSTRUCTIONS)
        .in_containers();
    for definition in agent::definitions() {
        let (name, description, schema) =
            (definition.name, definition.description, definition.schema.clone());
        let tools = tools.clone();
        let tool = match definition.does {
            Does::Reads => {
                Tool::reads(name, description, schema, move |call| tools.collections(call))
            }
            Does::ReadsOutside => {
                Tool::reads_outside(name, description, schema, move |call| tools.schema(call))
            }
            Does::SendsOutside => {
                Tool::acts_outside(name, description, schema, move |call| tools.plan(name, call))
            }
        };
        feature = feature.tool(tool);
    }
    feature
}

/// A collection's environment for an agent's call: the one named — which it
/// must have; a typo for staging must never run on what is picked — or the
/// one picked, fixed now.
fn choice(
    collection: &Collection,
    named: Option<&str>,
    picked: Option<&String>,
) -> Result<Option<String>, ToolError> {
    let Some(named) = named else { return Ok(picked.cloned()) };
    if collection.environments.iter().any(|it| it.name == named) {
        return Ok(Some(named.to_owned()));
    }
    let known: Vec<&str> = collection.environments.iter().map(|it| it.name.as_str()).collect();
    let listed =
        if known.is_empty() { ".".into() } else { format!(". It has: {}.", known.join(", ")) };
    Err(ToolError::refused(format!("“{}” has no environment “{named}”{listed}", collection.name)))
}

/// What a call to `collection` in `environment` is, to the person and the
/// gate.
struct Target {
    collection: Option<Collection>,
    environment: Option<String>,
    production: bool,
    /// Else it is only taken for production.
    are_marks_read: bool,
}

impl Tools {
    /// The calling pane's checkout's collections, read now.
    fn read(&self, call: &Call) -> Vec<Collection> {
        (self.checkout)(call.pane())
            .map(|top| crate::page::read_collections(&top))
            .unwrap_or_default()
    }

    fn known(&self, call: &Call, collections: &[Collection]) -> Result<Known, ToolError> {
        let collections = collections.to_vec();
        self.hub.ask(call, move |hub, _, tell| {
            let picked = collections.iter().map(|it| hub.environment(it)).collect();
            let production = collections
                .iter()
                .map(|collection| {
                    collection
                        .environments
                        .iter()
                        .filter(|it| hub.is_marked(&it.name, collection))
                        .map(|it| it.name.clone())
                        .collect()
                })
                .collect();
            let secrets = hub.all_secret_values(&collections);
            let _ = tell.send(Known {
                picked,
                production,
                are_marks_read: hub.are_marks_read(),
                secrets,
            });
        })
    }

    fn collections(&self, call: &Call) -> Result<Answer, ToolError> {
        let collections = self.read(call);
        let known = self.known(call, &collections)?;
        let listed: Vec<(&Collection, Option<String>, Vec<String>)> = collections
            .iter()
            .zip(known.picked)
            .zip(known.production)
            .map(|((collection, picked), production)| (collection, picked, production))
            .collect();
        Ok(Answer::text(agent::describe(&listed)))
    }

    fn redacted(text: &str, known: &Known) -> String {
        let secrets: Vec<&str> = known.secrets.iter().map(String::as_str).collect();
        agent::redact(text, &secrets)
    }

    /// The target of a call to `collection`: its environment, whether that
    /// is production.
    fn target(
        &self,
        call: &Call,
        collections: &[Collection],
        known: &Known,
        collection: Option<&Collection>,
    ) -> Result<Target, ToolError> {
        let Some(collection) = collection else {
            return Ok(Target {
                collection: None,
                environment: None,
                production: false,
                are_marks_read: known.are_marks_read,
            });
        };
        let at = collections.iter().position(|it| it.root == collection.root);
        let picked = at.and_then(|at| known.picked[at].as_ref());
        let environment = choice(collection, call.text("environment"), picked)?;
        let production = match (&environment, at) {
            (Some(name), Some(at)) => known.production[at].contains(name),
            _ => false,
        };
        Ok(Target {
            collection: Some(collection.clone()),
            environment,
            production,
            are_marks_read: known.are_marks_read,
        })
    }

    /// Go, ask or refuse (Swift's `gate`): `run` sent at once, or after the
    /// person's yes, or never.
    fn gate(
        &self,
        tool: &str,
        method: Option<&str>,
        target: &Target,
        title: String,
        detail: String,
        run: impl FnOnce(&Call) -> Result<Answer, ToolError> + 'static,
    ) -> Result<Plan, ToolError> {
        let allowed = (self.wishes)().production;
        match agent::decide(tool, method, target.production, allowed) {
            Decision::Go => return Ok(Plan::only_reads(run)),
            Decision::Refuse => {
                let name = target.environment.clone().unwrap_or_default();
                return Err(ToolError::refused(agent::refusal(&name)));
            }
            Decision::Ask => {}
        }
        Ok(Plan::ask(self.question(target, title, detail), move |call, _| run(call)))
    }

    fn question(&self, target: &Target, title: String, detail: String) -> Question {
        let scope = match (&target.collection, &target.environment) {
            (Some(collection), Some(name)) if target.production => {
                Some(crate::marks::scope(name, &collection.name, target.are_marks_read))
            }
            (Some(collection), Some(name)) => {
                Some(format!("Environment “{name}” · collection “{}”", collection.name))
            }
            (Some(collection), None) => {
                Some(format!("No environment · collection “{}”", collection.name))
            }
            _ => None,
        };
        let typed = target.environment.clone().filter(|_| target.production);
        let mut detail = overterm_settings::visible::displayed(&detail);
        if let Some(name) = &typed {
            detail.push_str(&format!("\n\nType “{name}” to send it."));
        }
        let mut question = Question::new(title, detail, "Send It").or_says(agent::DECLINED);
        question.cancel = "Don't Send".into();
        question.scope = scope;
        question.production = target.production;
        question.destroys = target.production;
        if let Some(name) = typed {
            question = question.typed(name);
        }
        question
    }

    /// A request named by `request`: found inside a collection, read.
    fn request(
        &self,
        call: &Call,
        tool: &str,
        collections: &[Collection],
    ) -> Result<(PathBuf, BruFile, Collection), ToolError> {
        let target = call.text("request").filter(|it| !it.is_empty()).ok_or_else(|| {
            ToolError::arguments(format!(
                "{tool} needs “request”: a path or a name from api_collections."
            ))
        })?;
        let path = agent::find(target, collections).ok_or_else(|| {
            ToolError::refused(format!("No request “{target}” — api_collections lists them."))
        })?;
        let name = path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        let text = std::fs::read_to_string(&path)
            .map_err(|_| ToolError::refused(format!("{name} can't be read.")))?;
        let collection = collections
            .iter()
            .find(|it| path.starts_with(&it.root))
            .cloned()
            .ok_or_else(|| ToolError::refused(format!("No request “{target}”.")))?;
        Ok((path, BruFile::parse(&text), collection))
    }

    fn plan(self: &Arc<Self>, tool: &'static str, call: &Call) -> Result<Plan, ToolError> {
        let collections = self.read(call);
        let known = Arc::new(self.known(call, &collections)?);
        match tool {
            "api_send" => self.send(call, &collections, known),
            "api_request" => self.one_off(call, &collections, known),
            "api_run" => self.run(call, &collections, known),
            "api_compare" => self.compare(call, &collections, known),
            _ => Err(ToolError::arguments(format!("Unknown tool: {tool}"))),
        }
    }

    fn send(
        self: &Arc<Self>,
        call: &Call,
        collections: &[Collection],
        known: Arc<Known>,
    ) -> Result<Plan, ToolError> {
        let (path, file, collection) = self.request(call, "api_send", collections)?;
        let target = self.target(call, collections, &known, Some(&collection))?;
        let name = if file.name().is_empty() { file_name(&path) } else { file.name() };
        let limit = agent::limit(call.arguments());
        if file.is_websocket() {
            // A socket is a conversation a person holds in its tab.
            return Err(ToolError::refused(format!(
                "“{name}” is a WebSocket request: it is opened in its tab in the API client, not sent by api_send."
            )));
        }
        let tools = self.clone();
        if file.is_grpc() {
            // Called as gRPC, never sent as HTTP. Its method says nothing of
            // whether it writes: asked, as a POST is.
            let detail = format!("{} at {}", file.grpc_method(), file.grpc_url());
            let title = format!("An agent wants to call gRPC “{name}”");
            let (environment, address) = (target.environment.clone(), file.grpc_url());
            let ask = Ask { path, file, collection: Some(collection) };
            return self.gate("api_send", Some("GRPC"), &target, title, detail, move |call| {
                let called = tools.hub.ask(call, move |hub, cx, tell| {
                    let task = hub.grpc_for_agent(&ask, environment, cx);
                    cx.spawn(async move |_, _| {
                        let _ = tell.send(task.await);
                    })
                    .detach();
                })?;
                let report = match called {
                    Ok(outcome) => agent::grpc_report(&outcome, None, &address, limit),
                    Err(why) => {
                        agent::grpc_report(&Default::default(), Some(&why), &address, limit)
                    }
                };
                Ok(Answer::text(Self::redacted(&report, &known)))
            });
        }
        let method = file.method().to_uppercase();
        let title = format!("An agent wants to send {method} “{name}”");
        let detail = format!("{method} {}", file.url());
        let environment = target.environment.clone();
        let ask = Ask { path, file, collection: Some(collection) };
        self.gate("api_send", Some(&method), &target, title, detail, move |call| {
            let result = tools.sent(call, ask, environment, true)?;
            Ok(Answer::text(Self::redacted(&agent::report(&result, limit), &known)))
        })
    }

    /// `ask` sent in `environment` as the page sends it; `record`: its
    /// result kept where the person sees it.
    fn sent(
        &self,
        call: &Call,
        ask: Ask,
        environment: Option<String>,
        record: bool,
    ) -> Result<RunResult, ToolError> {
        self.hub.ask(call, move |hub, cx, tell| {
            let task = hub.send_for_agent(ask, environment, record, cx);
            cx.spawn(async move |_, _| {
                let _ = tell.send(task.await);
            })
            .detach();
        })
    }

    fn one_off(
        self: &Arc<Self>,
        call: &Call,
        collections: &[Collection],
        known: Arc<Known>,
    ) -> Result<Plan, ToolError> {
        let file = agent::one_off_request(call.arguments())
            .ok_or_else(|| ToolError::arguments("api_request needs “url”."))?;
        // The checkout's collection — the one with that environment, if one
        // is named — never the person's own My Requests.
        let named = call.text("environment");
        let collection = collections
            .iter()
            .find(|it| named.is_none_or(|name| it.environments.iter().any(|e| e.name == name)))
            .or(collections.first())
            .cloned();
        let target = self.target(call, collections, &known, collection.as_ref())?;
        let method = file.method().to_uppercase();
        let address = file.url();
        let title = format!("An agent wants to send {method} to {address}");
        let mut detail = format!("{method} {address}");
        if let Some(block) = file.body_mode().block()
            && let Some(body) = file.text_block(&block)
        {
            detail.push_str(&format!("\n\n{body}"));
        }
        let limit = agent::limit(call.arguments());
        let tools = self.clone();
        let environment = target.environment.clone();
        let place = collection.as_ref().map(|it| it.root.join("Agent request.bru"));
        let ask = Ask { path: place.unwrap_or_default(), file, collection };
        self.gate("api_request", Some(&method), &target, title, detail, move |call| {
            let result = tools.sent(call, ask, environment, false)?;
            Ok(Answer::text(Self::redacted(&agent::report(&result, limit), &known)))
        })
    }

    fn run(
        self: &Arc<Self>,
        call: &Call,
        collections: &[Collection],
        known: Arc<Known>,
    ) -> Result<Plan, ToolError> {
        let collection = collections
            .first()
            .cloned()
            .ok_or_else(|| ToolError::refused("This checkout has no Bruno collection."))?;
        let (item, title) = match call.text("folder").filter(|it| !it.is_empty()) {
            Some(folder) => {
                let found = agent::find_folder(folder, &collection)
                    .ok_or_else(|| ToolError::refused(format!("No folder “{folder}”.")))?;
                let title = found.name.clone();
                (found, title)
            }
            None => (collection.tree.clone(), collection.name.clone()),
        };
        if let Some(running) = self.running(call)? {
            return Err(ToolError::refused(agent::run_busy(&running)));
        }
        let target = self.target(call, collections, &known, Some(&collection))?;
        let requests: Vec<&Item> =
            item.all_requests().into_iter().filter(|it| !it.is_folder()).collect();
        let count = requests.len();
        let mut listed: Vec<String> = requests
            .iter()
            .take(30)
            .map(|it| format!("{} {}", it.method.as_deref().unwrap_or("GET"), it.name))
            .collect();
        if count > 30 {
            listed.push(format!("… and {} more", count - 30));
        }
        let noun = if count == 1 { "1 request".to_owned() } else { format!("{count} requests") };
        let question_title = format!("An agent wants to run “{title}” ({noun})");
        let tools = self.clone();
        let environment = target.environment.clone();
        self.gate("api_run", None, &target, question_title, listed.join("\n"), move |call| {
            // Read again after the question: a run started while it waited.
            if let Some(running) = tools.running(call)? {
                return Err(ToolError::refused(agent::run_busy(&running)));
            }
            let entries = tools.hub.ask(call, move |hub, cx, tell| {
                let task = hub.run_for_agent(&collection, &item, environment, cx);
                cx.spawn(async move |_, _| {
                    let _ = tell.send(task.await);
                })
                .detach();
            })?;
            let entries = entries.map_err(ToolError::refused)?;
            Ok(Answer::text(Self::redacted(&agent::summary(&entries, &title), &known)))
        })
    }

    /// The title of an agent's run going on, if one is.
    fn running(&self, call: &Call) -> Result<Option<String>, ToolError> {
        self.hub.ask(call, |hub, _, tell| {
            let _ = tell.send(hub.agent_run.clone());
        })
    }

    fn compare(
        self: &Arc<Self>,
        call: &Call,
        collections: &[Collection],
        known: Arc<Known>,
    ) -> Result<Plan, ToolError> {
        let (path, file, collection) = self.request(call, "api_compare", collections)?;
        if file.is_grpc() {
            return Err(ToolError::refused(
                "api_compare compares HTTP requests; api_send calls a gRPC one.",
            ));
        }
        let target = self.target(call, collections, &known, Some(&collection))?;
        let name = if file.name().is_empty() { file_name(&path) } else { file.name() };
        let method = file.method().to_uppercase();
        let title = format!("An agent wants to send {method} “{name}” to compare it");
        let detail = format!("{method} {}", file.url());
        let ignored = agent::names(call.arguments(), "ignore");
        let headers = agent::names(call.arguments(), "headers");
        let keep = call.flag("keep_as_baseline");
        let tools = self.clone();
        let environment = target.environment.clone();
        self.gate("api_compare", Some(&method), &target, title, detail, move |call| {
            let at = path.clone();
            let (kept, previous) = tools.hub.ask(call, move |hub, _, tell| {
                let kept = hub.baselines.get(&at).cloned();
                let previous = hub.history.get(&at).and_then(|it| it.first().cloned());
                let _ = tell.send((kept, previous));
            })?;
            let ask = Ask { path: path.clone(), file, collection: Some(collection) };
            let result = tools.sent(call, ask, environment, true)?;
            let latest = Entry::new(&result, jiff::Timestamp::now());
            let time = |at: jiff::Timestamp| crate::response::time(at);
            let (said, keeping) = history::compare(
                &latest,
                kept.as_ref(),
                previous.as_ref(),
                ignored,
                headers,
                keep,
                time,
            );
            if let Some(baseline) = keeping {
                tools.hub.ask(call, move |hub, cx, tell| {
                    hub.baselines.insert(path, baseline);
                    cx.notify();
                    let _ = tell.send(());
                })?;
            }
            Ok(Answer::text(Self::redacted(&said, &known)))
        })
    }

    /// `api_schema`: read as a GET is — at once, but production closed
    /// unless the person lets agents ask, then asked.
    fn schema(self: &Arc<Self>, call: &Call) -> Result<Answer, ToolError> {
        let collections = self.read(call);
        let known = self.known(call, &collections)?;
        let (path, file, collection) = self.request(call, "api_schema", &collections)?;
        let target = self.target(call, &collections, &known, Some(&collection))?;
        let name = if file.name().is_empty() { file_name(&path) } else { file.name() };
        let allowed = (self.wishes)().production;
        match agent::decide("api_schema", Some("GET"), target.production, allowed) {
            Decision::Go => {}
            Decision::Refuse => {
                let name = target.environment.clone().unwrap_or_default();
                return Err(ToolError::refused(agent::refusal(&name)));
            }
            Decision::Ask => {
                let title = format!("An agent wants to read the schema of “{name}”");
                let detail = if file.is_grpc() { file.grpc_url() } else { file.url() };
                if call.ask(self.question(&target, title, detail)).is_err() {
                    return Err(ToolError::refused(agent::DECLINED));
                }
            }
        }
        let environment = target.environment.clone();
        let ask = Ask { path, file, collection: Some(collection) };
        let read = self.hub.ask(call, move |hub, cx, tell| {
            let task = hub.schema_for_agent(&ask, environment, cx);
            cx.spawn(async move |_, _| {
                let _ = tell.send(task.await);
            })
            .detach();
        })?;
        match read {
            Ok(text) => Ok(Answer::text(Self::redacted(&text, &known))),
            Err(why) => Err(ToolError::refused(Self::redacted(&why, &known))),
        }
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
}

// MARK: What the page does for an agent

impl Apis {
    /// Every secret value a run of `collections` could fill in — each
    /// environment's from the store, and what scripts set on one — to keep
    /// out of what agents are told.
    pub fn all_secret_values(&self, collections: &[Collection]) -> Vec<String> {
        let mut out = Vec::new();
        for collection in collections {
            for environment in &collection.environments {
                let Some(file) = crate::send::environment_file(collection, &environment.name)
                else {
                    continue;
                };
                for name in file.secret_names() {
                    out.extend(self.secrets.value(&collection.root, &environment.name, &name));
                }
            }
            if let Some(left) = self.left.get(&collection.root) {
                for set in left.environment.values() {
                    out.extend(set.values().cloned());
                }
            }
        }
        out.retain(|it| !it.is_empty());
        out.sort();
        out.dedup();
        out
    }

    /// A send as an agent asks it: `environment` fixed; `record`, its result
    /// kept where the person sees it, as a send of theirs is.
    pub fn send_for_agent(
        &mut self,
        ask: Ask,
        environment: Option<String>,
        record: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Task<RunResult> {
        let setup = self.setup_in(&ask, environment);
        let root = ask.collection.as_ref().map(|it| it.root.clone()).unwrap_or_default();
        let client = match self.client(&root) {
            Ok(client) => client,
            Err(why) => {
                return gpui::Task::ready(RunResult { error: Some(why), ..RunResult::default() });
            }
        };
        let run = setup.clone();
        let work = cx
            .background_executor()
            .spawn(async move { overterm_api_script::execution::run_request(&run, &*client) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            if record {
                let _ = this.update(cx, |this, cx| {
                    this.record_sent(&ask.path, &root, &setup, result.clone(), cx);
                });
            }
            result
        })
    }

    /// A gRPC request called for an agent, in `environment`, fixed.
    pub fn grpc_for_agent(
        &mut self,
        ask: &Ask,
        environment: Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<overterm_api_script::grpc::Outcome, String>> {
        let plan = match self.grpc_plan_in(ask, environment) {
            Ok(plan) => plan,
            Err(why) => return gpui::Task::ready(Err(why)),
        };
        let net = match self.network() {
            Ok(net) => net,
            Err(why) => return gpui::Task::ready(Err(why)),
        };
        let protoc = self.protoc();
        let timeout = std::time::Duration::from_secs_f64(self.wishes.timeout.max(1.0));
        cx.background_executor().spawn(async move {
            let known = if plan.proto_files.is_empty() {
                None
            } else {
                Some(crate::rpc::registry(&net, &plan, protoc.as_ref())?)
            };
            let cancel = overterm_net::Cancel::new();
            overterm_api_script::grpc::call(&net, &plan, known, timeout, None, &cancel)
                .map(|(outcome, _)| outcome)
                .map_err(|it| it.message)
        })
    }

    /// A GraphQL request's schema by introspection, or a gRPC server's
    /// services and messages, as text — for an agent, in `environment`.
    pub fn schema_for_agent(
        &mut self,
        ask: &Ask,
        environment: Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<String, String>> {
        if ask.file.is_grpc() {
            let plan = match self.grpc_plan_in(ask, environment) {
                Ok(plan) => plan,
                Err(why) => return gpui::Task::ready(Err(why)),
            };
            let net = match self.network() {
                Ok(net) => net,
                Err(why) => return gpui::Task::ready(Err(why)),
            };
            let protoc = self.protoc();
            return cx.background_executor().spawn(async move {
                let registry = crate::rpc::registry(&net, &plan, protoc.as_ref())?;
                Ok(grpc_schema_text(&registry))
            });
        }
        if !crate::form::is_graphql(&ask.file) {
            return gpui::Task::ready(Err(
                "api_schema reads a GraphQL or gRPC request's schema; this is neither.".into(),
            ));
        }
        let setup = self.setup_in(ask, environment);
        let plan = match crate::graphql::introspection(ask, &setup) {
            Ok(plan) => plan,
            Err(why) => return gpui::Task::ready(Err(why)),
        };
        let root = ask.collection.as_ref().map(|it| it.root.clone()).unwrap_or_default();
        let client = match self.client(&root) {
            Ok(client) => client,
            Err(why) => return gpui::Task::ready(Err(why)),
        };
        let options = setup.options.clone();
        cx.background_executor().spawn(async move {
            use overterm_api_script::execution::Sender as _;
            let response = client.send(&plan, &options)?;
            match crate::graphql::read(response.status, &response.body) {
                crate::graphql::Known::Read(schema) => Ok(crate::graphql::text(&schema)),
                crate::graphql::Known::Failed(why) => Err(why),
                crate::graphql::Known::Reading => Err("The schema wasn't read.".into()),
            }
        })
    }

    /// `item`'s requests run for an agent, in order, as the Runner runs
    /// them; their results kept where the person sees them. One agent's run
    /// at a time.
    pub fn run_for_agent(
        &mut self,
        collection: &Collection,
        item: &Item,
        environment: Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<Vec<overterm_api_script::runner::Entry>, String>> {
        if let Some(running) = &self.agent_run {
            return gpui::Task::ready(Err(agent::run_busy(running)));
        }
        let snapshot = self.snapshot_in(collection, environment);
        let client = match self.client(&collection.root) {
            Ok(client) => client,
            Err(why) => return gpui::Task::ready(Err(why)),
        };
        self.agent_run = Some(item.name.clone());
        let mut runner = overterm_api_script::runner::Runner::new(
            &[item],
            collection,
            overterm_api_script::runner::Options::default(),
        );
        let work = cx.background_executor().spawn(async move {
            let mut snapshot = snapshot;
            let mut execute = |entry: &overterm_api_script::runner::Entry| -> RunResult {
                let text = std::fs::read_to_string(&entry.path).unwrap_or_default();
                let file = BruFile::parse(&text);
                let setup = snapshot.setup(&file, &entry.path);
                let result = overterm_api_script::execution::run_request(&setup, &*client);
                snapshot.left.keep(&setup, &result);
                result
            };
            runner.run(
                &mut |entry| execute(entry),
                &mut |delay| std::thread::sleep(std::time::Duration::from_millis(delay)),
                &|| false,
                &mut |_| {},
            );
            (runner, snapshot.left)
        });
        let root = collection.root.clone();
        cx.spawn(async move |this, cx| {
            let (runner, left) = work.await;
            let entries = runner.entries.clone();
            let results: Vec<(PathBuf, RunResult)> =
                runner.entries.into_iter().filter_map(|it| Some((it.path, it.result?))).collect();
            let _ = this.update(cx, |this, cx| {
                this.agent_run = None;
                this.ran(&root, left, results, cx);
            });
            Ok(entries)
        })
    }
}

/// A gRPC server's services, their methods and each message's fields, as an
/// agent reads them.
fn grpc_schema_text(registry: &overterm_api::protobuf::Registry) -> String {
    let mut lines = Vec::new();
    for service in &registry.services {
        lines.push(format!("service {} {{", service.full_name));
        for method in &service.methods {
            let input = if method.client_streaming { "stream " } else { "" };
            let output = if method.server_streaming { "stream " } else { "" };
            lines.push(format!(
                "  rpc {}({input}{}) returns ({output}{});",
                method.name,
                method.input.trim_start_matches('.'),
                method.output.trim_start_matches('.')
            ));
        }
        lines.push("}".into());
    }
    let mut messages: BTreeMap<&String, &overterm_api::protobuf::Message> = BTreeMap::new();
    for (name, message) in &registry.messages {
        messages.insert(name, message);
    }
    for (name, message) in messages {
        if message.is_map_entry {
            continue;
        }
        let fields: Vec<String> =
            message.fields.iter().map(|it| format!("{} = {}", it.name, it.number)).collect();
        lines.push(format!("message {} {{ {} }}", name.trim_start_matches('.'), fields.join("; ")));
    }
    lines.join("\n")
}
