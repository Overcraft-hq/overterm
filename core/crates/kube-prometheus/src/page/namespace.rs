//! What a namespace asks: its pods together, and by workload.

use super::owners::{of_namespace, with_owners};
use super::{Planner, Query, Ranking, Topic, requests};
use crate::query::{Resource, all, duration, is, union};

impl Planner<'_> {
    pub(super) fn namespace(&mut self, name: &str, ranking: Option<&Ranking>) {
        let profile = self.profile;
        let scope = is("namespace", name);
        let by = of_namespace(profile);
        let has_rules = profile.has_container_rules();
        self.plan.by = by;
        self.reads(has_rules);
        let length = self.page.span.length();
        let too_much = match has_rules {
            true => None,
            false => profile.is_namespace_too_much(name, length),
        };
        let usage = self.usage(&scope, has_rules);
        if let Some(why) = &too_much {
            self.refuse(Topic::Cpu, why);
            self.refuse(Topic::Memory, why);
        } else {
            self.add(Topic::Cpu, "cpu", format!("sum({})", usage.cpu));
            self.add(Topic::Memory, "memory", format!("sum({})", usage.memory));
            match by {
                Some(by) => {
                    for (topic, id, usage) in [
                        (Topic::Cpu, "cpu-largest", &usage.cpu),
                        (Topic::Memory, "memory-largest", &usage.memory),
                    ] {
                        let names = ranking.and_then(|ranking| ranking.names(topic));
                        let Some(names) = names else { continue };
                        // They are written as `Deployment/api`.
                        let mut names: Vec<_> = names
                            .iter()
                            .map(|name| name.split_once('/').map_or(&**name, |(_, name)| name))
                            .collect();
                        names.sort_unstable();
                        names.dedup();
                        let owners = with_owners(name, by, Some(&names), profile);
                        let query = format!(
                            "sum by (workload_type,workload)(({usage}) * on(namespace,pod) \
                             group_left(workload,workload_type) {owners})"
                        );
                        self.add(topic, id, query);
                    }
                }
                None if self.has_states()
                    && (self.wants(Topic::Cpu) || self.wants(Topic::Memory)) =>
                {
                    self.note(
                        "kube-state-metrics has no pod owners here: the namespace's total, not by \
                         workload.",
                    );
                }
                None => {}
            }
        }
        if self.has_states() {
            self.states_of_namespace(&scope);
            self.idle(&scope, too_much, length);
        }
    }

    fn states_of_namespace(&mut self, scope: &str) {
        let states = self.profile.states(scope);
        let phases = format!(
            "sum by (phase)(max by (namespace,pod,phase)(kube_pod_status_phase{{{states}}}) == 1)"
        );
        self.add(Topic::Phases, "phases", phases);
        if self.profile.may_have("kube_resourcequota") {
            let states = all(&[
                &*states,
                "resource=~\"requests.cpu|cpu|requests.memory|memory\"",
                "type=~\"hard|used\"",
            ]);
            // Of several quotas the tightest holds.
            let quota = format!(
                "min by (resource,type)(max by (resourcequota,resource,type)\
                 (kube_resourcequota{{{states}}}))"
            );
            self.add(Topic::Quota, "quota", quota);
        }
    }

    /// What was asked for and not used, on the mean of the stretch. That is a query inside a
    /// query, so without rules only of a day.
    fn idle(&mut self, scope: &str, too_much: Option<String>, length: i64) {
        if let Some(why) = too_much {
            return self.refuse(Topic::Idle, why);
        }
        let has_rules = self.profile.has_container_rules();
        if !has_rules && length > 24 * 3_600 {
            let why = "What's requested but idle needs recording rules past 24h: pick 24h or less.";
            return self.refuse(Topic::Idle, why);
        }
        if !self.wants(Topic::Idle) {
            return;
        }
        // A mean is asked for: no highest of anything.
        let usage = self.profile.usage(scope, has_rules, self.step(), str::to_owned);
        let (over, step) = (duration(length), duration(self.step()));
        let idle = |resource, used: &str| {
            let requests = requests(self.profile, resource, scope, scope);
            format!("avg_over_time(({requests} - sum({used}))[{over}:{step}])")
        };
        let text = union(&[
            (idle(Resource::Cpu, &usage.cpu), "cpu"),
            (idle(Resource::Memory, &usage.memory), "memory"),
        ]);
        let query = Query { id: "idle".into(), topic: Topic::Idle, text, is_instant: true };
        self.plan.queries.push(query);
    }
}
