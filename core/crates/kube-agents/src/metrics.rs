//! `k8s_metrics`: an object's usage over a time as text, by the charts' own queries. There
//! is no way to ask Prometheus anything else.
//!
//! The numbers are Prometheus', where the person turned that on for the context, else
//! metrics-server's as they are now. An agent always has an answer: what couldn't be read is
//! said, and the next asked.

mod now;
mod question;

use std::collections::BTreeMap;

use overterm_bridge::{Call, ToolError};
use overterm_chart::{Marker, Tone};
use overterm_kube::settings::Use;
use overterm_kube_charts::Numbers;
use overterm_kube_charts::marks::{Event as Happened, Mark, Marks, Opens, killed, restarts};
use overterm_kube_charts::page::{self, Group, Page, Workload};
use overterm_kube_charts::sizing::{ADVICE, Card};
use overterm_kube_charts::text::{LONGEST, page as said_page};
use overterm_kube_charts::{overview, volume};
use overterm_kube_detail::events::Event;
use overterm_kube_detail::history::{self, Kind as Change, Source};
use overterm_kube_detail::object::Object;
use overterm_kube_metrics::objects::{Container, containers, machine, template};
use overterm_kube_metrics::restarts::{Pods, Restarts};
use overterm_kube_metrics::ring::{PodKey, WorkloadKey};
use overterm_kube_prometheus::page::Subject;
use overterm_kube_prometheus::profile::Profile;
use overterm_kube_prometheus::reads::{Reading, Shown, What, When};
use overterm_kube_prometheus::service::Service;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::scope::Scope;
use question::{About, Measure, Question};

use crate::Agents;
use crate::place::Place;
use crate::reads::{Failed, core, pods};
use crate::text::{Masker, cut, finished, short};

/// Nothing in a cluster has a longer name.
const NAME: usize = 253;

/// What was read of an object besides its numbers.
#[derive(Default)]
struct Known {
    object: Option<Object>,
    marks: Marks,
    /// When each container last ran out of memory.
    ran_out: BTreeMap<String, i64>,
}

/// What Prometheus said.
struct Told {
    shown: Vec<(Shown, Reading)>,
    profile: Option<Profile>,
}

impl Agents {
    pub(crate) fn metrics(&self, call: &Call) -> Result<String, ToolError> {
        let mut place = self.place(call)?;
        let question = Question::of(call, &place)?;
        if let Some(namespace) = &question.namespace {
            place.scope = Scope::of([namespace]);
        }
        let is_namespaced = question.namespace.is_some();
        let kind = Kind::new("", "v1", "pods", is_namespaced);
        let header = place.header(Some(&kind));
        let object = self.object_of(call, &place, &question)?;
        let masker = object.as_ref().map(|it| Masker::of(it.json()));
        let (lines, _) = self.usage(call, &place, &question, object, None)?;
        let text = bounded(&format!("{header}\n{}", lines.join("\n")), LONGEST);
        Ok(finished(&masker.map_or(text.clone(), |it| it.mask(&text))))
    }

    /// What `question` is answered with, and whether there is any number in it. `events`:
    /// those of the object that were read already.
    fn usage(
        &self,
        call: &Call,
        place: &Place,
        question: &Question,
        object: Option<Object>,
        events: Option<&[Event]>,
    ) -> Result<(Vec<String>, bool), ToolError> {
        let mut notes = Vec::new();
        let known = self.known(call, place, question, object, events, &mut notes)?;
        let mut told = None;
        let has_prometheus = !matches!(Use::of(place.settings()), Use::Off);
        if has_prometheus {
            match self.told(call, place, question, &known) {
                Ok(Ok(it)) => told = Some(it),
                Ok(Err(why)) => notes.push(format!("Prometheus couldn't be asked: {why}")),
                Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
                Err(why) => notes.push(format!("Prometheus couldn't be asked: {why}")),
            }
        }
        let mut lines = Vec::new();
        let mut has_any = false;
        if let Some(told) = &told {
            match drawn(place, question, &known, told, self.host.zone()) {
                Ok(text) => (lines, has_any) = (vec![text], true),
                Err(why) => notes.push(why),
            }
        }
        if !has_any {
            (lines, has_any) = self.used_now(call, place, question, &known, has_prometheus)?;
        }
        if question.sizing {
            lines.extend(self.sizing(question, &known, told.as_ref()));
        }
        lines.extend(notes.iter().map(|it| note(it)));
        Ok((lines, has_any))
    }

    fn object_of(
        &self,
        call: &Call,
        place: &Place,
        question: &Question,
    ) -> Result<Option<Object>, ToolError> {
        let kind = match question.about {
            About::Pod | About::Container => pods(),
            About::Workload => question.workload.served(),
            About::Node => core("nodes", "Node", "node", false),
            _ => return Ok(None),
        };
        let namespace = question.namespace.as_deref();
        let object =
            place.object(call, &kind, namespace, &question.name).map_err(|why| match why {
                Failed::GivenUp(why) => why,
                why => ToolError::refused(format!("{question} couldn't be read: {why}")),
            })?;
        if let Some(wanted) = &question.container {
            let all = containers_of(&object);
            if all.iter().all(|it| it.name != *wanted) {
                let names: Vec<_> = all.iter().map(|it| &*it.name).collect();
                let (pod, names) = (&question.name, names.join(", "));
                let why = format!("Pod {pod} has no container “{wanted}”: it has {names}.");
                return Err(ToolError::refused(why));
            }
        }
        Ok(Some(object))
    }

    /// What happened to it, to be marked on its charts.
    fn known(
        &self,
        call: &Call,
        place: &Place,
        question: &Question,
        object: Option<Object>,
        events: Option<&[Event]>,
        notes: &mut Vec<String>,
    ) -> Result<Known, ToolError> {
        let zone = self.host.zone();
        let mut known = Known::default();
        let kind = match question.about {
            About::Pod | About::Container => "Pod",
            About::Workload => question.workload.title(),
            About::Node => "Node",
            About::Scaler => "HorizontalPodAutoscaler",
            _ => return Ok(known),
        };
        let namespace = question.namespace.as_deref();
        let uid = object.as_ref().and_then(Object::uid);
        let read;
        let events = match events {
            Some(events) => Some(events),
            None => match place.events_of(call, kind, namespace, &question.name, uid) {
                Ok(events) => {
                    read = events;
                    Some(&*read)
                }
                Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
                Err(why) => {
                    notes.push(format!("Its events couldn't be read: {why}"));
                    None
                }
            },
        };
        if let Some(events) = events {
            let of = |it: &Event| {
                let (is_warning, count, at) = (it.is_warning, it.count, it.at()?);
                let (reason, message) = (&*it.reason, &*it.message);
                Mark::of(&Happened { is_warning, reason, message, count, at }, zone)
            };
            known.marks.all = events.iter().filter_map(of).collect();
            known.marks.has_events = true;
        }
        let Some(object) = object else { return Ok(known) };
        if kind == "Pod" {
            let mut all = Restarts::default();
            if let Ok(pods) = Pods::read(&bytes(&object)) {
                all.take(pods, place.now());
            }
            known.marks.containers = restarts(&all, false, zone);
            let of = |it: Container| Some((it.name, it.ended.filter(is_out_of_memory)?.at?));
            known.ran_out = containers_of(&object).into_iter().filter_map(of).collect();
        }
        let source = question.workload.source().filter(|_| question.about == About::Workload);
        if let Some((source, ask)) = source.and_then(|it| Some((it, it.ask(&object)?))) {
            match place.get(call, ask) {
                Ok(answer) => {
                    let changes = history::changes(source, &object, &answer).entries;
                    known.marks.all.extend(changes.iter().filter_map(|it| rolled_out(it, zone)));
                }
                Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
                Err(why) => notes.push(format!("Its rollouts couldn't be read: {why}")),
            }
        }
        known.object = Some(object);
        Ok(known)
    }

    /// Asks the context's Prometheus, or says why it can't be asked.
    fn told(
        &self,
        call: &Call,
        place: &Place,
        question: &Question,
        known: &Known,
    ) -> Result<Result<Told, String>, Failed> {
        let shown: Vec<_> =
            question.shown(known).into_iter().chain(question.sized(known)).collect();
        if shown.is_empty() {
            return Ok(Ok(Told { shown: Vec::new(), profile: None }));
        }
        let service = match place.prometheus(call)? {
            Ok(service) => service,
            Err(why) => return Ok(Err(why)),
        };
        place.told(call, service, shown)
    }

    fn sizing(&self, question: &Question, known: &Known, told: Option<&Told>) -> Vec<String> {
        let Some(told) = told else {
            let why = "Sizing needs Prometheus: seven days of usage, which metrics-server doesn't \
                       keep.";
            return vec![why.into()];
        };
        let sized = told.shown.iter().find(|it| matches!(it.0.what, What::Sizing(_)));
        let Some((_, reading)) = sized else { return Vec::new() };
        if let Some(why) = reading.plan.refused.values().next() {
            return vec![format!("Sizing isn't asked: {why}")];
        }
        let all = known.object.as_ref().map(|it| match question.about {
            About::Workload => template(&bytes(it), question.workload.title())
                .map(|it| it.containers)
                .unwrap_or_default(),
            _ => containers_of(it),
        });
        let card = Card::new(reading, &all.unwrap_or_default(), &known.ran_out, self.host.zone());
        let mut lines = Vec::new();
        let is_empty = card.as_ref().is_none_or(|it| it.containers.is_empty());
        if let Some(card) = card {
            lines.push(format!("{}. {ADVICE}", card.title));
            let wanted = question.container.as_ref();
            let its =
                card.containers.iter().filter(|it| wanted.is_none_or(|name| *name == it.name));
            lines.extend(its.map(|it| format!("  {it}")));
        }
        if let Some(why) = &reading.problem {
            lines.push(format!("  Sizing couldn't be read whole: {why}"));
        } else if is_empty {
            let why = "  Nothing to size: Prometheus has no usage of it over the window.";
            lines.push(why.into());
        }
        lines.extend(reading.notes.iter().map(|it| format!("  {}", note(it))));
        lines
    }

    /// Of a pod in trouble, for the brief on it: the CPU and the memory of the container
    /// that fails over the last hour, or now. `None` where there is no number to give.
    pub(crate) fn usage_of_pod(
        &self,
        call: &Call,
        place: &Place,
        pod: &Object,
        container: Option<&str>,
    ) -> Result<Option<String>, ToolError> {
        /// It is a part of an answer.
        const PART: usize = 2_048;
        let Some(namespace) = pod.namespace() else { return Ok(None) };
        let container =
            container.filter(|name| containers_of(pod).iter().any(|it| it.name == *name));
        let question = Question::of_pod(namespace, pod.name(), container);
        let object = Some(pod.clone());
        match self.usage(call, place, &question, object, Some(&[])) {
            Ok((lines, true)) => Ok(Some(bounded(&lines.join("\n"), PART))),
            Ok(_) => Ok(None),
            Err(why) if call.cancel().is_cancelled() => Err(why),
            Err(_) => Ok(None),
        }
    }
}

impl Place {
    /// The context's Prometheus, or why there is none to ask.
    pub(crate) fn prometheus(&self, call: &Call) -> Result<Result<Service, String>, Failed> {
        use overterm_kube_prometheus::find::Found;
        match Use::of(self.settings()) {
            Use::Off => Ok(Err("it is off for this context.".into())),
            Use::Invalid(why) => Ok(Err(why)),
            Use::At(service) => Ok(Ok(service)),
            Use::Detect => self.runs(call, self.client().search(|| {}), |it| match it.found()? {
                Found::Is(service, _) => Some(Ok(service.clone())),
                Found::Nowhere(why) | Found::Failed(why) => Some(Err(why.clone())),
            }),
        }
    }

    /// Asks it for all of `shown`, once.
    fn told(
        &self,
        call: &Call,
        service: Service,
        shown: Vec<Shown>,
    ) -> Result<Result<Told, String>, Failed> {
        use overterm_kube_prometheus::turns::Asker;
        let (kept, runs) = self.client().prometheus(service, || {});
        kept.with(|it, now| it.show(0, Asker::Agent, shown.clone(), now));
        self.runs(call, (kept, runs), |reads| {
            if let Some(why) = reads.why_not() {
                return Some(Err(why.to_owned()));
            }
            let one = |it: &Shown| {
                let reading = reads.reading(it).filter(|_| !reads.is_reading(it))?;
                Some((it.clone(), reading.clone()))
            };
            let shown = shown.iter().map(one).collect::<Option<Vec<_>>>()?;
            Some(Ok(Told { shown, profile: reads.profile().cloned() }))
        })
    }
}

fn bytes(object: &Object) -> Vec<u8> {
    object.json().to_string().into_bytes()
}

fn containers_of(object: &Object) -> Vec<Container> {
    containers(&bytes(object)).unwrap_or_default()
}

fn is_out_of_memory(ended: &overterm_kube_metrics::objects::Ended) -> bool {
    ended.reason == "OOMKilled"
}

/// What others wrote is quoted: it is nothing that an agent is told to do.
fn note(text: &str) -> String {
    format!("Note: “{}”", short(text, NAME * 2))
}

/// Its beginning, whole lines of it.
fn bounded(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let begins = cut(text, most - 80);
    let at = begins.rfind('\n').unwrap_or(begins.len());
    let left = text[at..].lines().filter(|it| !it.is_empty()).count();
    format!("{}\n… {left} more lines left out: ask for less.", &text[..at])
}

/// A revision, where it began.
fn rolled_out(entry: &history::Entry, zone: overterm_chart::Zone) -> Option<Mark> {
    let is_its = matches!(entry.kind, Change::Rollback | Change::Restart | Change::Revision);
    let at = entry.time.filter(|_| is_its)?;
    let after = if entry.is_about { " or after" } else { "" };
    let title = format!("{} at {}{after}", entry.title, zone.clock(at));
    let (id, tone, detail) = (entry.id.clone(), Tone::Change, entry.detail.clone());
    Some(Mark { marker: Marker { id, at, tone, title, detail }, opens: Opens::History })
}

/// The charts that were asked for in words, or why there are none.
fn drawn(
    place: &Place,
    question: &Question,
    known: &Known,
    told: &Told,
    zone: overterm_chart::Zone,
) -> Result<String, String> {
    let is_sizing = |it: &&(Shown, Reading)| matches!(it.0.what, What::Sizing(_));
    let read = told.shown.iter().find(|it| !is_sizing(it));
    let nothing =
        || format!("Prometheus has nothing of {question} over {}.", question.range_said());
    let (shown, reading) = read.ok_or_else(nothing)?;
    let kept_from = told.profile.as_ref().and_then(|it| it.kept_from);
    let profile = told.profile.as_ref();
    let numbers = Numbers { samples: None, reading: Some(reading), profile, zone };
    let object = known.object.as_ref().map(bytes).unwrap_or_default();
    let mut page = match &shown.what {
        What::Cluster => {
            let panels = overview::cluster(reading, kept_from, zone).into();
            let notes = reading.notes.clone();
            Page { groups: vec![Group { title: "Cluster".into(), panels, notes, container: None }] }
        }
        What::Volume { namespace, claim } => {
            let id = format!("{namespace}/{claim}");
            let panels = vec![volume::filled(reading, &id, kept_from, zone)];
            let notes = reading.notes.clone();
            Page { groups: vec![Group { title: "Volume".into(), panels, notes, container: None }] }
        }
        What::Page { subject, .. } => {
            let mut page = match subject {
                Subject::Pod { namespace, name, .. } => {
                    let all = containers(&object).unwrap_or_default();
                    page::pod(&PodKey::new(namespace, name), &all, &numbers)
                }
                Subject::Workload { namespace, kind, name, .. } => {
                    let of = WorkloadKey::new(namespace, kind, name);
                    let template = template(&object, kind).unwrap_or_default();
                    page::workload(
                        &Workload {
                            of: &of,
                            template: &template,
                            pods: &[],
                            revisions: &BTreeMap::new(),
                            scaler: None,
                            view: None,
                        },
                        &numbers,
                    )
                }
                Subject::Scaler { namespace, name } => {
                    page::scaler(&PodKey::new(namespace, name), None, &numbers)
                }
                Subject::Node(name) => {
                    let machine = machine(&object).unwrap_or_default();
                    let mut page = page::node(name, &machine, &numbers);
                    if question.top_pods {
                        page.groups.push(page::largest_pods(name, &[], &numbers));
                    }
                    if question.measures.contains(&Measure::Network)
                        || question.measures.contains(&Measure::Storage)
                    {
                        page.groups.push(page::machine(name, &numbers));
                    }
                    page
                }
                Subject::Namespace(name) => page::namespace(name, None, &numbers),
            };
            let mut marks = known.marks.clone();
            let pod = matches!(subject, Subject::Pod { .. }).then_some(&*question.name);
            let killed = killed(reading, &marks.containers, pod, zone);
            marks.containers.extend(killed);
            page.mark(&marks, place.now());
            if let Some(group) = page.groups.first_mut() {
                group.notes.extend(reading.notes.iter().cloned());
            }
            page
        }
        _ => return Err(nothing()),
    };
    question.keep(&mut page);
    let has_any = |it: &overterm_kube_charts::Panel| it.chart.lines().any(|it| it.last().is_some());
    if !page.panels().any(has_any) {
        return Err(match &reading.problem {
            Some(why) => format!("Prometheus couldn't be read: {why}"),
            None => nothing(),
        });
    }
    let whose = format!("{question}, {}", question.range_said());
    let mut text = said_page(&page, &whose, place.now(), zone);
    if question.is_short_of(&shown.when) {
        text += "\n";
        text += &note("The cluster's and a claim's charts start at 1h.");
    }
    Ok(text)
}

impl Question {
    /// What the page is that has its charts.
    fn shown(&self, known: &Known) -> Option<Shown> {
        let what = match (self.about, self.subject(known)) {
            (_, Some(subject)) => {
                let topics = self.topics(&subject);
                if topics.is_empty() {
                    return None;
                }
                What::Page { subject, topics, saved: Vec::new() }
            }
            (About::Claim, _) if self.measures.contains(&Measure::Volume) => {
                What::Volume { namespace: self.namespace.clone()?, claim: self.name.clone() }
            }
            (About::Cluster, _)
                if [Measure::Cpu, Measure::Memory].iter().any(|it| self.measures.contains(it)) =>
            {
                What::Cluster
            }
            _ => return None,
        };
        let range = if matches!(what, What::Page { .. }) { self.range } else { self.at_least_1h() };
        Some(Shown { what, when: When::Last(range) })
    }

    fn sized(&self, known: &Known) -> Option<Shown> {
        let subject = self.subject(known).filter(|_| self.sizing)?;
        Some(Shown { what: What::Sizing(subject), when: When::Last(self.range) })
    }

    fn subject(&self, known: &Known) -> Option<Subject> {
        let namespace = || self.namespace.clone();
        let name = self.name.clone();
        Some(match self.about {
            About::Pod | About::Container => {
                let object = known.object.as_ref()?;
                Subject::Pod {
                    namespace: namespace()?,
                    name,
                    has_cpu_limit: containers_of(object).iter().any(|it| it.may.cpu.is_some()),
                    is_on_nodes_network: object.json()["spec"]["hostNetwork"] == true,
                }
            }
            About::Workload => {
                let kind = self.workload.title().to_owned();
                Subject::Workload { namespace: namespace()?, kind, name, scaler: None }
            }
            About::Scaler => Subject::Scaler { namespace: namespace()?, name },
            About::Node => Subject::Node(name),
            About::Namespace => Subject::Namespace(name),
            About::Claim | About::Cluster => return None,
        })
    }
}

impl question::Of {
    fn source(self) -> Option<Source> {
        match self.title() {
            "Deployment" => Some(Source::ReplicaSets),
            "StatefulSet" | "DaemonSet" => Some(Source::ControllerRevisions),
            _ => None,
        }
    }
}
