//! What a [`forward`](crate::forward) asks of the cluster, and the `kubectl` of one.

use futures::channel::oneshot;
use overterm_kube_detail::object::Place;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::{Kind, escaped};
use overterm_kube_rows::problem::{Problem, Why};
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_platform::process::{
    Cancel, ProcessError, Ready, Service, ServiceError, ServiceStart,
};
use serde_json::Value;

use super::changes::Waits;
use super::{Kubectls, Unanswered, Ways};
use crate::change::{May, said, spoken};
use crate::forward::{
    Failed, Forwards, Line, Offered, Points, Target, To, access, behind, first, in_endpoints,
    in_slices, last_line, name, of_a_workload, pinned, selector, unfit,
};
use crate::{Context, Kubectl, told};

/// The longest answer that is read.
const LONGEST: usize = 16 << 20;
/// How long `kubectl` may take to listen: it asks the cluster for the pod before.
const START: std::time::Duration = std::time::Duration::from_secs(30);
/// Of a workload's pods so many are looked at: one of them that is ready is enough.
const PODS: usize = 100;

impl Failed {
    pub(super) fn for_good(why: impl Into<String>) -> Self {
        Self { why: why.into(), is_for_good: true }
    }

    fn for_now(why: impl Into<String>) -> Self {
        Self { why: why.into(), is_for_good: false }
    }
}

impl Ways {
    /// Why a review said lately that this person may not.
    pub fn refused_forward(&self, context: &Context, target: &Target) -> Option<String> {
        self.refused_access(context, &access(), &target.reviewed())
    }

    /// Whether this person may, by the cluster's review. With what they are to be told where
    /// nobody knows.
    pub fn may_forward(
        &self,
        context: &Context,
        target: &Target,
    ) -> impl Future<Output = Result<Option<String>, String>> + Send + 'static {
        let (ways, context, place) = (self.clone(), context.clone(), target.reviewed());
        async move {
            ways.is_asked(&context)?;
            let access = access();
            let may = ways.reviews(&context, &access, std::slice::from_ref(&place)).await.pop();
            match may {
                Some(May::No(why)) => Err(access.refused(&place, why.as_deref())),
                may => Ok(may.and_then(|it| it.note(&access))),
            }
        }
    }

    /// The ports that `target` says it has.
    pub fn offers(
        &self,
        context: &Context,
        target: &Target,
    ) -> impl Future<Output = Result<Vec<Offered>, String>> + Send + 'static {
        let (ways, context, target) = (self.clone(), context.clone(), target.clone());
        async move {
            let place = target.place();
            let object = ways.object(&context, &place).await.map_err(|it| it.why)?;
            let object = object.ok_or_else(|| format!("{target} isn't there any more."))?;
            Ok(Offered::all(&target, &object))
        }
    }

    /// Whom `target` means now. `before`: the pod that it meant last, kept if it still does.
    pub fn points(
        &self,
        context: &Context,
        target: &Target,
        port: u16,
        before: Option<&str>,
    ) -> impl Future<Output = Result<Points, Failed>> + Send + 'static {
        let (ways, context, target) = (self.clone(), context.clone(), target.clone());
        let before = before.map(ToOwned::to_owned);
        async move {
            ways.is_asked(&context).map_err(Failed::for_good)?;
            let Some(object) = ways.object(&context, &target.place()).await? else {
                return Ok(Points::Gone(format!("{target} is gone")));
            };
            match target.to {
                To::Pod => Ok(match unfit(&object, false) {
                    Some(why) => Points::Nowhere(why),
                    None => Points::At(pinned(&object, port)),
                }),
                To::Service => {
                    ways.behind(&context, &target, &object, port, before.as_deref()).await
                }
                To::Deployment | To::StatefulSet => {
                    let Some(selector) = selector(&object) else {
                        let why = format!("{target} has no selector that can be read");
                        return Ok(Points::Gone(why));
                    };
                    let pods = Kind::pods().path(Some(&target.namespace));
                    let all = ways.list(&context, &pods, &selector).await?.unwrap_or_default();
                    Ok(match of_a_workload(&all, before.as_deref()) {
                        Some(pod) => Points::At(pinned(pod, port)),
                        None => Points::Nowhere(format!("{target} has no ready pod")),
                    })
                }
            }
        }
    }

    async fn behind(
        &self,
        context: &Context,
        target: &Target,
        service: &Value,
        port: u16,
        before: Option<&str>,
    ) -> Result<Points, Failed> {
        if !Offered::all(target, service).iter().any(|it| it.port == port) {
            return Ok(Points::Gone(format!("{target} has no port {port} any more")));
        }
        let namespace = Some(&*target.namespace);
        let slices = Kind::new("discovery.k8s.io", "v1", "endpointslices", true).path(namespace);
        let of_it = format!("kubernetes.io/service-name={}", target.name);
        let mut names = match self.list(context, &slices, &of_it).await? {
            Some(slices) => in_slices(&slices),
            // A cluster that serves none has the older kind.
            None => {
                let kind = Kind::new("", "v1", "endpoints", true);
                let place = Place::new(kind, "Endpoints", namespace, &target.name);
                self.object(context, &place).await?.map(|it| in_endpoints(&it)).unwrap_or_default()
            }
        };
        first(&mut names, before);
        // While a rollout renames the port, some pods have it and others don't.
        let mut without = None;
        for name in &names {
            let place = Place::new(Kind::pods(), "Pod", namespace, name);
            let Some(pod) = self.object(context, &place).await? else { continue };
            if unfit(&pod, true).is_some() {
                continue;
            }
            match behind(service, port, &pod) {
                Some(port) => return Ok(Points::At(pinned(&pod, port))),
                None => without = without.or(Some(name)),
            }
        }
        Ok(Points::Nowhere(match without {
            Some(pod) => format!("pod {pod} has no port that {target}:{port} goes to"),
            None => format!("{target} has no ready endpoint"),
        }))
    }

    /// Why the forward `line` of `target` is to go elsewhere now. `None`: it isn't, or
    /// nobody knows.
    pub fn leads_nowhere(
        &self,
        context: &Context,
        target: &Target,
        line: &Line,
    ) -> impl Future<Output = Option<String>> + Send + 'static {
        let (ways, context, to) = (self.clone(), context.clone(), line.to.clone());
        let place = Place::new(Kind::pods(), "Pod", Some(&line.namespace), &to.pod);
        let ready = target.has_pods();
        async move {
            match ways.object(&context, &place).await.ok()? {
                None => Some(format!("pod {} went", to.pod)),
                Some(pod) if pinned(&pod, to.port).uid != to.uid => {
                    Some(format!("pod {} was made anew", name(&pod)))
                }
                Some(pod) => unfit(&pod, ready),
            }
        }
    }

    /// Starts one, on a thread of its own. It ends if nobody waits for it any more.
    pub fn forward(
        &self,
        context: &Context,
        line: Line,
    ) -> impl Future<Output = Result<Box<dyn Forwards>, Failed>> + Send + 'static {
        let (ways, context) = (self.clone(), context.clone());
        async move {
            ways.is_asked(&context).map_err(Failed::for_good)?;
            let (says, said) = oneshot::channel();
            let cancel = Cancel::new();
            let mut waits = Waits(Some(cancel.clone()));
            let opens = ways.0.opens.clone();
            let starts = move || drop(says.send(opens.forward(&context, &line, &cancel)));
            let thread = std::thread::Builder::new().name("overterm-kube".into()).spawn(starts);
            let nobody = || Failed::for_now("kubectl couldn't be started");
            thread.map_err(|_| nobody())?;
            let started = said.await.unwrap_or_else(|_| Err(nobody()));
            waits.0 = None;
            started
        }
    }

    /// The context is still the one that was meant.
    pub(super) fn is_asked(&self, context: &Context) -> Result<(), String> {
        let all = self.lock();
        let contexts = all.rules.contexts();
        if contexts.as_asked(context).is_some() {
            return Ok(());
        }
        let name = &context.name;
        Err(match contexts.get(name) {
            Some(_) => format!("{name} is another cluster, user or class now"),
            None => format!("{name} is no longer in the kubeconfig"),
        })
    }

    /// An object that says where it leads: never one that holds what is secret.
    pub fn leads_from(
        &self,
        context: &Context,
        place: &Place,
    ) -> impl Future<Output = Result<Value, String>> + Send + 'static {
        let (ways, context, place) = (self.clone(), context.clone(), place.clone());
        async move {
            let is_plain = place.is_pod()
                || matches!(&*place.kind.group, "apps" | "batch" | "networking.k8s.io");
            if !is_plain {
                return Err("It isn't read for this.".into());
            }
            ways.is_asked(&context)?;
            let object = ways.object(&context, &place).await.map_err(|it| it.why)?;
            object.ok_or_else(|| format!("{} isn't there any more.", spoken(&place)))
        }
    }

    /// `None`: it isn't there.
    pub(super) async fn object(
        &self,
        context: &Context,
        place: &Place,
    ) -> Result<Option<Value>, Failed> {
        self.read(context, place.path(), &spoken(place)).await
    }

    /// `None`: the cluster has no such kind.
    async fn list(
        &self,
        context: &Context,
        path: &str,
        labels: &str,
    ) -> Result<Option<Value>, Failed> {
        let path = format!("{path}?labelSelector={}&limit={PODS}", escaped(labels));
        self.read(context, path, "its pods").await
    }

    async fn read(
        &self,
        context: &Context,
        path: String,
        what: &str,
    ) -> Result<Option<Value>, Failed> {
        let couldnt = |why: String| format!("Couldn't read {what}: {why}");
        let ask = Ask { path, accept: "application/json" };
        let answer = match self.get_at_most(LONGEST, context, For::Asked, ask).await {
            Ok(answer) => answer,
            Err(why) => {
                let is_for_good = match &why {
                    Unanswered::NoWay(problem) => problem.stops(),
                    Unanswered::TooLong { .. } => true,
                };
                return Err(Failed { why: couldnt(why.said(&context.name)), is_for_good });
            }
        };
        match answer.code {
            200..300 => match serde_json::from_slice(&answer.body) {
                Ok(object) => Ok(Some(object)),
                Err(_) => Err(Failed::for_now(couldnt("the answer can't be read".into()))),
            },
            404 => Ok(None),
            code => {
                let retry = answer.retry_after.as_deref();
                let why = couldnt(said(&Status::of_answer(code, retry, &answer.body)));
                Err(Failed { why, is_for_good: matches!(code, 401 | 403) })
            }
        }
    }
}

impl Kubectls {
    pub(super) fn forwards(
        &self,
        context: &Context,
        line: &Line,
        cancel: &Cancel,
    ) -> Result<Box<dyn Forwards>, Failed> {
        let Self { platform, processes, environment, set, .. } = self;
        let kubectl = Kubectl::find(platform, environment, set.as_deref());
        let command = kubectl.and_then(|it| it.command(context, told::forward(line)));
        let start = ServiceStart {
            command: command.map_err(|it| Failed::for_good(it.said(&context.name)))?,
            ready: Ready::line(told::is_forwarding),
            timeout: START,
            removing: Vec::new(),
        };
        let service = Service::start(processes, start, cancel).map_err(|error| match error {
            ServiceError::Ended { said, exit } => {
                let why = last_line(&said);
                let why = why.unwrap_or_else(|| format!("kubectl port-forward ended ({exit})"));
                Failed { why, is_for_good: is_a_sign_in(&said) }
            }
            ServiceError::NotReady { .. } => {
                Failed::for_now("kubectl port-forward didn't listen within 30 seconds")
            }
            ServiceError::Process(ProcessError::Cancelled) => Failed::for_now("it was stopped"),
            ServiceError::Process(why) => {
                Failed::for_good(format!("kubectl couldn't start: {why}"))
            }
        })?;
        Ok(Box::new(service))
    }
}

/// Each try would run the program that signs in once more.
fn is_a_sign_in(printed: &str) -> bool {
    use Why::*;
    let is_known = matches!(
        Problem::of_start(printed),
        Problem::NotStarted(Some(
            Expired | TakenBack | Denied | NotKnown | NobodySignedIn | NoCredentials | NoProfile
        ))
    );
    is_known || printed.contains("getting credentials")
}

impl Forwards for Service {
    fn is_running(&self) -> bool {
        self.is_running()
    }

    fn pid(&self) -> u32 {
        self.child().id().pid()
    }

    fn said(&self) -> String {
        last_line(&self.stderr()).unwrap_or_default()
    }

    fn close(&self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;
