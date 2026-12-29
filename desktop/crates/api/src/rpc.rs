//! A gRPC request's call (Swift's `GRPCRun`): the request made into a plan as
//! the core makes it (`overterm_api::grpc::make`), the server's methods read
//! by reflection or the collection's .proto files through protoc, then one
//! call, start to end, its replies shown as they come. Each on a thread of
//! its own: a stream may go on as long as the server keeps it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Task};
use overterm_api::grpc::{self, Plan};
use overterm_api::protobuf::{Registry, Value};
use overterm_api_script::grpc::{Outcome, connect, reflection};
use overterm_api_script::protoc::Protoc;
use overterm_platform::Folder;

use crate::hub::{Apis, Ask};

/// A server's methods, by where they come from (`Plan::schema_key`).
#[derive(Clone, Debug)]
pub enum Schema {
    Reading,
    Read(Arc<Registry>),
    Failed(String),
}

/// A request's call: going on, or how it ended.
#[derive(Clone, Debug, Default)]
pub struct Call {
    pub running: bool,
    /// The replies as they came.
    pub received: Vec<Value>,
    pub outcome: Option<Outcome>,
    pub error: Option<String>,
    token: u64,
}

/// What the page keeps of gRPC: the schemas read, each request's call.
#[derive(Default)]
pub struct Rpc {
    pub schemas: HashMap<String, Schema>,
    pub calls: HashMap<PathBuf, Call>,
    tasks: HashMap<String, Task<()>>,
    calling: HashMap<PathBuf, Task<()>>,
    tokens: u64,
}

impl Apis {
    /// The request as Invoke would call it, read now — the secret store too.
    pub fn grpc_plan(&self, ask: &Ask) -> Result<Plan, String> {
        let setup = self.setup(ask);
        let context = crate::send::context(&setup);
        let home = self.platform.folders().path(Folder::Home);
        let mut plan = grpc::make(&ask.file, &context, ask.collection.as_ref(), Some(home))
            .map_err(|it| it.message)?;
        plan.verify_tls = self.wishes.verify_tls;
        Ok(plan)
    }

    /// The methods of the request's server, as last read; `None` before.
    pub fn grpc_schema(&self, ask: &Ask) -> Option<Schema> {
        let plan = self.grpc_plan(ask).ok()?;
        self.rpc.schemas.get(&plan.schema_key()).cloned()
    }

    fn protoc(&self) -> Option<Protoc> {
        Some(Protoc {
            runner: self.runner.clone()?,
            environment: self.platform.environment(),
            program: None,
            scratch: self.platform.folders().path(Folder::Temporary).to_path_buf(),
        })
    }

    /// Reads the server's methods, unless they were read or are being read
    /// (or `again`).
    pub fn read_grpc_schema(&mut self, ask: &Ask, again: bool, cx: &mut Context<Self>) {
        let Ok(plan) = self.grpc_plan(ask) else { return };
        if plan.address.is_empty() && plan.proto_files.is_empty() {
            return;
        }
        let key = plan.schema_key();
        if !again && matches!(self.rpc.schemas.get(&key), Some(Schema::Read(_) | Schema::Reading)) {
            return;
        }
        let net = match self.network() {
            Ok(net) => net,
            Err(why) => {
                self.rpc.schemas.insert(key, Schema::Failed(why));
                return cx.notify();
            }
        };
        let protoc = self.protoc();
        let (answer, read) = futures::channel::oneshot::channel();
        let reads = move || {
            let _ = answer.send(registry(&net, &plan, protoc.as_ref()));
        };
        if let Err(why) = std::thread::Builder::new().name("api grpc schema".into()).spawn(reads) {
            self.rpc.schemas.insert(key, Schema::Failed(format!("Couldn't read: {why}")));
            return cx.notify();
        }
        self.rpc.schemas.insert(key.clone(), Schema::Reading);
        let told = key.clone();
        let task = cx.spawn(async move |this, cx| {
            let schema = match read.await {
                Ok(Ok(registry)) => Schema::Read(Arc::new(registry)),
                Ok(Err(why)) => Schema::Failed(why),
                Err(_) => Schema::Failed("The read ended before it was answered.".into()),
            };
            let _ = this.update(cx, |this, cx| {
                this.rpc.schemas.insert(told, schema);
                cx.notify();
            });
        });
        self.rpc.tasks.insert(key, task);
        cx.notify();
    }

    pub fn grpc_call(&self, path: &Path) -> Option<&Call> {
        self.rpc.calls.get(path)
    }

    /// Calls the request's method; its replies come into its call as they
    /// arrive. Production is the caller's to have asked.
    pub fn invoke(&mut self, ask: &Ask, cx: &mut Context<Self>) {
        self.rpc.tokens += 1;
        let token = self.rpc.tokens;
        let path = ask.path.clone();
        let failed = |this: &mut Self, why: String, cx: &mut Context<Self>| {
            let call = Call { error: Some(why), token, ..Call::default() };
            this.rpc.calls.insert(path.clone(), call);
            cx.notify();
        };
        let plan = match self.grpc_plan(ask) {
            Ok(plan) => plan,
            Err(why) => return failed(self, why, cx),
        };
        let net = match self.network() {
            Ok(net) => net,
            Err(why) => return failed(self, why, cx),
        };
        let key = plan.schema_key();
        let known = match self.rpc.schemas.get(&key) {
            Some(Schema::Read(registry)) => Some((**registry).clone()),
            _ => None,
        };
        let protoc = self.protoc();
        let timeout = Duration::from_secs_f64(self.wishes.timeout.max(1.0));
        let (tell, mut heard) = futures::channel::mpsc::unbounded::<Value>();
        let (answer, done) = futures::channel::oneshot::channel();
        let calls = move || {
            let known = match known {
                Some(registry) => Some(registry),
                None if !plan.proto_files.is_empty() => {
                    match registry(&net, &plan, protoc.as_ref()) {
                        Ok(registry) => Some(registry),
                        Err(why) => {
                            let _ = answer.send(Err(why));
                            return;
                        }
                    }
                }
                None => None,
            };
            let told = |value: &Value| {
                let _ = tell.unbounded_send(value.clone());
            };
            let called = overterm_api_script::grpc::call(&net, &plan, known, timeout, Some(&told));
            let _ = answer.send(called.map_err(|it| it.message));
        };
        if let Err(why) = std::thread::Builder::new().name("api grpc call".into()).spawn(calls) {
            return failed(self, format!("Couldn't call: {why}"), cx);
        }
        self.rpc.calls.insert(path.clone(), Call { running: true, token, ..Call::default() });
        let listened = path.clone();
        let task = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            let listen = async {
                while let Some(first) = heard.next().await {
                    let mut batch = vec![first];
                    while let Ok(more) = heard.try_recv() {
                        batch.push(more);
                    }
                    let _ = this.update(cx, |this, cx| {
                        if let Some(call) = this.rpc.calls.get_mut(&listened)
                            && call.token == token
                        {
                            call.received.extend(batch);
                            cx.notify();
                        }
                    });
                }
            };
            listen.await;
            let ended = done.await;
            let _ = this.update(cx, |this, cx| {
                let Some(call) = this.rpc.calls.get_mut(&listened) else { return };
                if call.token != token {
                    return;
                }
                call.running = false;
                match ended {
                    Ok(Ok((outcome, registry))) => {
                        call.received = outcome.received.clone();
                        call.outcome = Some(outcome);
                        this.rpc.schemas.insert(key, Schema::Read(Arc::new(registry)));
                    }
                    Ok(Err(why)) => call.error = Some(why),
                    Err(_) => call.error = Some("The call ended before it was answered.".into()),
                }
                cx.notify();
            });
        });
        self.rpc.calling.insert(path, task);
        cx.notify();
    }

    /// Lets the call go: what comes of it later is no one's.
    pub fn let_go(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.rpc.calling.remove(path);
        if let Some(call) = self.rpc.calls.get_mut(path)
            && call.running
        {
            call.running = false;
            call.token = 0;
            call.error = Some("Cancelled".into());
        }
        cx.notify();
    }
}

/// The methods `plan` names: its .proto files through protoc, else its
/// server's reflection.
fn registry(
    net: &overterm_net::Net,
    plan: &Plan,
    protoc: Option<&Protoc>,
) -> Result<Registry, String> {
    if !plan.proto_files.is_empty() {
        let Some(protoc) = protoc else {
            return Err("protoc can't be run here.".into());
        };
        let read = protoc.registry(&plan.proto_files, &plan.import_paths);
        return futures::executor::block_on(read).map_err(|it| it.message);
    }
    let (connection, prefix) = connect(net, plan).map_err(|it| it.message)?;
    reflection::registry(&connection, &plan.metadata, &prefix).map_err(|it| it.message)
}
