//! What each container of a pod uses, in words: how much of what it asks for and of what it
//! may use that is.

use crate::objects::{Container, Share};
use crate::samples::Pod;
use crate::usage::{Usage, cpu, memory, percent};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub container: String,
    /// `120m · 40% of 300m requested · 12% of its 1000m limit`.
    pub cpu: String,
    pub memory: String,
    /// Within a tenth of what memory it may use: past it, it is killed.
    pub is_near_limit: bool,
}

/// The containers in the pod's order, then those that it doesn't name: one that somebody
/// put into it to look around.
pub fn lines(of: &[Container], sample: &Pod) -> Vec<Line> {
    let used = |name: &str| sample.containers.iter().find(|it| it.0 == name).map(|it| it.1);
    let named = of.iter().filter_map(|it| Some(line(&it.name, used(&it.name)?, it.asks, it.may)));
    let others = sample.containers.iter().filter(|(name, _)| of.iter().all(|it| it.name != *name));
    let mut others: Vec<_> = others.collect();
    others.sort_by(|a, b| a.0.cmp(&b.0));
    let nothing = Share::default();
    named
        .chain(others.into_iter().map(|(name, used)| line(name, *used, nothing, nothing)))
        .collect()
}

fn line(name: &str, used: Usage, asks: Share, may: Share) -> Line {
    let said = |used: f64, asks: Option<f64>, may: Option<f64>, said: fn(f64) -> String| {
        let of = |total: Option<f64>| Some((percent(used, total)?, said(total?)));
        let asks = of(asks).map(|(part, of)| format!(" · {part}% of {of} requested"));
        let may = of(may).map(|(part, of)| format!(" · {part}% of its {of} limit"));
        said(used) + &asks.unwrap_or_default() + &may.unwrap_or_default()
    };
    Line {
        container: name.into(),
        cpu: said(used.cpu, asks.cpu, may.cpu, cpu),
        memory: said(used.memory, asks.memory, may.memory, memory),
        is_near_limit: may.memory.is_some_and(|may| may > 0.0 && used.memory >= may * 0.9),
    }
}

#[cfg(test)]
mod tests {
    use overterm_kube_rows::row::RowId;

    use super::*;
    use crate::samples::Taken;

    #[test]
    fn a_containers_use_is_said_against_what_it_asks_for_and_may_use() {
        const MEGA: f64 = 1_048_576.0;
        let container = |name: &str, asks, may| Container {
            name: name.into(),
            asks,
            may,
            restarts: 0,
            ended: None,
        };
        let share = |cpu, memory: Option<f64>| Share { cpu, memory: memory.map(|it| it * MEGA) };
        let used = |cpu, memory| Usage { cpu, memory: memory * MEGA };
        let containers = [
            container("app", share(Some(0.1), Some(128.0)), share(None, Some(256.0))),
            container("proxy", Share::default(), Share::default()),
            container("ended", Share::default(), Share::default()),
        ];
        let id = RowId::new(Some("shop"), "cart");
        let of = [("probe", 0.0, 1.0), ("proxy", 0.01, 12.0), ("app", 0.25, 240.0)];
        let of = of.map(|(name, cpu, memory)| (name.to_owned(), used(cpu, memory)));
        let sample = Pod { id, taken: Taken::default(), containers: of.into(), revision: None };
        let said = lines(&containers, &sample);
        let all: Vec<_> = said.iter().map(|it| (&*it.container, it.is_near_limit)).collect();
        assert_eq!(all, [("app", true), ("proxy", false), ("probe", false)]);
        assert_eq!(said[0].cpu, "250m · 250% of 100m requested");
        assert_eq!(said[0].memory, "240Mi · 188% of 128Mi requested · 94% of its 256Mi limit");
        assert_eq!((&*said[1].cpu, &*said[1].memory), ("10m", "12Mi"));
    }
}
