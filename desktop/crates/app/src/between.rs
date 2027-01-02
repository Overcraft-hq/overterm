//! What Kubernetes and the databases ask of each other: a pod's older log lines are read from
//! a saved Loki connection.

use std::rc::Rc;

use gpui::{App, Entity, Task};
use overterm_database_page::Databases;
use overterm_kubernetes::Clusters;

pub fn join(clusters: &Entity<Clusters>, databases: &Entity<Databases>, cx: &mut App) {
    let (saved, reads) = (databases.downgrade(), databases.downgrade());
    let given = overterm_kubernetes::Databases {
        saved: Rc::new(move |cx| {
            saved.upgrade().map(|it| it.read(cx).connections()).unwrap_or_default()
        }),
        reads: Rc::new(move |id, plan, cx| {
            let seconds = |nanos: i64| nanos as f64 / 1e9;
            let times = (seconds(plan.start), seconds(plan.end), plan.limit);
            match reads.upgrade() {
                Some(reads) => Databases::logs(&reads, &id, plan.query, times, cx),
                None => Task::ready(Err("The app is ending.".into())),
            }
        }),
    };
    clusters.update(cx, |it, _| it.databases = Some(given));
}
