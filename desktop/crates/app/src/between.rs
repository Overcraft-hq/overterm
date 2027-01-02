//! What Kubernetes and the databases ask of each other: a pod's older log lines are read from
//! a saved Loki connection, and a saved connection to a pod is reached by its forward, which is
//! started again where a person connects.

use std::rc::Rc;

use futures::channel::oneshot;
use gpui::{App, Entity, Task};
use overterm_database_page::Databases;
use overterm_kubernetes::{Agrees, Clusters};
use overterm_window::{Confirmation, Workspace};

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
    let (clusters, agrees): (_, Agrees) = (clusters.downgrade(), Rc::new(agrees));
    databases.update(cx, |it, _| {
        it.set_reaches(Rc::new(move |connection, by_a_person, cx| {
            let clusters = clusters.upgrade()?;
            overterm_kubernetes::reaches(&clusters, connection, by_a_person, agrees.clone(), cx)
        }));
    });
}

/// Asks in the window that is in front: the person has just connected there. One that is asked
/// something already, or none at all, is a no.
fn agrees(asks: Confirmation, cx: &mut App) -> Task<bool> {
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    let Some(front) = front else { return Task::ready(false) };
    let (says, said) = oneshot::channel();
    cx.defer(move |cx| {
        let _ = front.update(cx, |it, window, cx| {
            if it.confirmation(cx).is_none() {
                it.confirm(
                    asks,
                    move |yes, _, _| {
                        let _ = says.send(yes);
                    },
                    window,
                    cx,
                );
            }
        });
    });
    cx.spawn(async move |_| said.await.unwrap_or(false))
}
