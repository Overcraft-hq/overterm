//! What a cluster uses, for all windows that look at it: the samples that were taken while
//! somebody looked, and its Prometheus where the person said that there is one.
//!
//! - **One for each cluster**, however many pages show it: what one has read another shows
//!   too, and nothing is asked twice.
//! - **Prometheus is the person's choice** ([`Use`]): it is looked for or asked only where
//!   the context's settings say so, and only once a chart is on screen.
//! - **Who shows nothing asks for nothing.** A page says what it shows, again whenever that
//!   is another; it is forgotten with the page.

use std::collections::HashMap;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, Context as Cx, Entity, EntityId, Task, prelude::*};
use overterm_kube::settings::{ContextSettings, Metrics};
use overterm_kube::{Client, Kept};
use overterm_kube_metrics::asked::{Measured, Shown as Sampled};
use overterm_kube_metrics::polls::Polls;
use overterm_kube_prometheus::find::{Found, Search};
use overterm_kube_prometheus::reads::{Reads, Shown as Read};
use overterm_kube_prometheus::service::Service;
use overterm_kube_prometheus::turns::Asker;
use overterm_kube_rows::wire::Occasion;

/// Answers that come at once are drawn at once.
const APART: Duration = Duration::from_millis(100);
/// A search that failed is made again no sooner, unless a person asks for it.
const AGAIN: Duration = Duration::from_secs(60);

/// What the person set for a context.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Use {
    #[default]
    Off,
    /// It is looked for in the usual places.
    Detect,
    At(Service),
    /// What is set isn't a Service.
    Invalid(String),
}

impl Use {
    pub fn of(settings: &ContextSettings) -> Self {
        match (settings.metrics, &settings.prometheus) {
            (Some(Metrics::Nothing | Metrics::Server), _) => Self::Off,
            (_, Some(text)) => match Service::of_setting(text) {
                Some(service) => Self::At(service),
                None => Self::Invalid(format!(
                    "The context's prometheus setting isn't namespace/service:port: {text}"
                )),
            },
            (Some(Metrics::Prometheus | Metrics::Auto), None) => Self::Detect,
            (None, None) => Self::Off,
        }
    }
}

/// What is run for as long as this is held.
struct Runs<A> {
    kept: Kept<A>,
    _runs: Task<()>,
}

#[derive(Default)]
enum Prometheus {
    #[default]
    Off,
    /// None can be asked, and why.
    None(String),
    Looking(Runs<Search>),
    /// It couldn't be looked for, at this time.
    Failed(String, Duration),
    There(Runs<Reads>),
}

/// How it stands with a cluster's Prometheus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// The person said nothing of one.
    Off,
    Looking,
    There,
    /// Why it can't be asked.
    Not(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub samples: Vec<Sampled>,
    pub reads: Vec<Read>,
}

pub struct Numbers {
    polls: Runs<Polls>,
    measured: Measured,
    of: Use,
    prometheus: Prometheus,
    shown: HashMap<EntityId, Wanted>,
    tells: mpsc::UnboundedSender<()>,
    _told: Task<()>,
}

impl Numbers {
    pub fn new(client: &Client, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Cx<Self>| {
            let (tells, mut told) = mpsc::unbounded::<()>();
            let _told = cx.spawn(async move |this, cx| {
                while told.next().await.is_some() {
                    while told.try_recv().is_ok() {}
                    if this.update(cx, |this, cx| this.heard(cx)).is_err() {
                        return;
                    }
                    cx.background_executor().timer(APART).await;
                }
            });
            let (kept, runs) = client.metrics(tell(&tells));
            let polls = Runs { kept, _runs: cx.background_executor().spawn(runs) };
            Self {
                polls,
                measured: Measured::Unknown,
                of: Use::Off,
                prometheus: Prometheus::Off,
                shown: HashMap::new(),
                tells,
                _told,
            }
        })
    }

    /// Whether the cluster has a metrics-server, as its discovery says; none is asked where
    /// the person wants no numbers.
    pub fn measure(&mut self, measured: Measured) {
        if self.measured != measured {
            self.measured = measured;
            self.polls.kept.with(|polls, now| polls.measure(measured, now));
        }
    }

    pub fn measured(&self) -> Measured {
        self.measured
    }

    pub fn polls(&self) -> &Kept<Polls> {
        &self.polls.kept
    }

    pub fn reads(&self) -> Option<&Kept<Reads>> {
        match &self.prometheus {
            Prometheus::There(reads) => Some(&reads.kept),
            _ => None,
        }
    }

    pub fn stands(&self) -> Stands {
        match &self.prometheus {
            Prometheus::Off => Stands::Off,
            Prometheus::Looking(_) => Stands::Looking,
            Prometheus::There(_) => Stands::There,
            Prometheus::None(why) | Prometheus::Failed(why, _) => Stands::Not(why.clone()),
        }
    }

    /// Goes by what the person set, now that a chart of it is on screen. `client`: by which
    /// it is asked.
    pub fn look_for(&mut self, set: &ContextSettings, client: &Client, cx: &mut Cx<Self>) {
        let wanted = Use::of(set);
        let now = self.polls.kept.now().since;
        let is_due = matches!(&self.prometheus, Prometheus::Failed(_, at) if *at + AGAIN <= now);
        if self.of == wanted && !is_due {
            return;
        }
        self.of = wanted;
        self.prometheus = match &self.of {
            Use::Off => Prometheus::Off,
            Use::Invalid(why) => Prometheus::None(why.clone()),
            Use::At(service) => self.at(service.clone(), client, cx),
            Use::Detect => {
                let (kept, runs) = client.search(tell(&self.tells));
                Prometheus::Looking(Runs { kept, _runs: cx.background_executor().spawn(runs) })
            }
        };
        cx.notify();
    }

    fn at(&self, service: Service, client: &Client, cx: &mut Cx<Self>) -> Prometheus {
        let (kept, runs) = client.prometheus(service, tell(&self.tells));
        for (who, wanted) in &self.shown {
            let (who, reads) = (who.as_u64(), wanted.reads.clone());
            kept.with(|it, now| it.show(who, Asker::Page, reads, now));
        }
        Prometheus::There(Runs { kept, _runs: cx.background_executor().spawn(runs) })
    }

    /// What was found is asked from now on.
    pub fn found(&mut self, client: &Client, cx: &mut Cx<Self>) {
        let Prometheus::Looking(search) = &self.prometheus else { return };
        let now = search.kept.now().since;
        let Some(found) = search.kept.read(|it| it.found().cloned()) else { return };
        self.prometheus = match found {
            Found::Is(service, _) => self.at(service, client, cx),
            Found::Nowhere(why) => Prometheus::None(why),
            Found::Failed(why) => Prometheus::Failed(why, now),
        };
        cx.notify();
    }

    fn heard(&mut self, cx: &mut Cx<Self>) {
        cx.notify();
    }

    /// All that `who` shows from now on.
    pub fn show(&mut self, who: EntityId, wanted: Wanted) {
        if self.shown.get(&who).cloned().unwrap_or_default() == wanted {
            return;
        }
        let (id, Wanted { samples, reads }) = (who.as_u64(), wanted.clone());
        self.polls.kept.with(|polls, now| polls.show(id, samples, now));
        if let Some(kept) = self.reads() {
            kept.with(|it, now| it.show(id, Asker::Page, reads, now));
        }
        if wanted == Wanted::default() {
            self.shown.remove(&who);
        } else {
            self.shown.insert(who, wanted);
        }
    }

    /// A person asks for what failed to be tried again.
    pub fn retry(&mut self, cx: &mut Cx<Self>) {
        self.polls.kept.with(|polls, now| polls.retry(Occasion::Press, now));
        match &self.prometheus {
            Prometheus::There(reads) => {
                reads.kept.with(|it, now| it.retry(Occasion::Press, now));
            }
            // It is looked for anew once a page says that it shows a chart.
            Prometheus::None(_) | Prometheus::Failed(..) => self.of = Use::Off,
            Prometheus::Off | Prometheus::Looking(_) => {}
        }
        cx.notify();
    }
}

fn tell(tells: &mpsc::UnboundedSender<()>) -> impl Fn() + Send + Sync + 'static {
    let tells = tells.clone();
    move || drop(tells.unbounded_send(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(metrics: Option<Metrics>, prometheus: Option<&str>) -> Use {
        let prometheus = prometheus.map(ToOwned::to_owned);
        Use::of(&ContextSettings { metrics, prometheus, ..Default::default() })
    }

    #[test]
    fn prometheus_is_asked_only_where_the_person_said_so() {
        let service = Service::new("monitoring", "prometheus", "9090").unwrap();
        assert_eq!(set(None, None), Use::Off);
        assert_eq!(set(Some(Metrics::Server), Some("monitoring/prometheus:9090")), Use::Off);
        assert_eq!(set(Some(Metrics::Nothing), None), Use::Off);
        assert_eq!(set(Some(Metrics::Auto), None), Use::Detect);
        assert_eq!(set(Some(Metrics::Prometheus), None), Use::Detect);
        assert_eq!(set(None, Some("monitoring/prometheus:9090")), Use::At(service));
        let Use::Invalid(why) = set(None, Some("http://prometheus")) else { panic!() };
        assert!(why.contains("isn't namespace/service:port: http://prometheus"));
    }
}
