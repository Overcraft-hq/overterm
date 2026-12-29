//! TAIL in a Kafka console (Swift's `KafkaTopicTail`): once the driver has
//! checked the topic, its new records followed as a log in the result's
//! place — by offset from each partition's leader, never as a consumer
//! group, so nobody's position moves. Stop, or another run, drops the
//! stream, which ends its task.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{AppContext as _, Context, Entity, Task, WeakEntity, Window};
use overterm_database::console::kafka::TailStart;
use overterm_database_drivers::Opened;
use overterm_database_kafka::KafkaDriver;
use overterm_database_kafka::tail::{self, TailEvent};
use overterm_log_pane::{Following, LogPane};
use overterm_logs::{FollowEvent, FollowState};
use overterm_window::{ChromeTheme, Workspace};

/// How long what comes is gathered before it is drawn.
const APART: Duration = Duration::from_millis(120);

/// A topic followed.
pub struct Tail {
    pub pane: Entity<LogPane>,
    /// What the tab says: the topic, its partitions, where it began.
    pub said: String,
    /// A note the stream sent: a partition skipped ahead.
    pub note: Option<String>,
    /// Following; dropped, the stream ends.
    task: Option<Task<()>>,
}

/// What the follower tells the tab, in order.
enum Heard {
    Follow(FollowEvent),
    Told(TailEvent),
}

impl Tail {
    /// `topic` followed from `start` over the driver's own connections, its
    /// lines into a new log pane; `None` where the driver isn't Kafka's.
    pub fn begin<T: 'static>(
        opened: &Arc<Opened>,
        (topic, partition, start): (String, Option<i32>, TailStart),
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        window: &mut Window,
        cx: &mut Context<T>,
        place: fn(&mut T) -> Option<&mut Tail>,
    ) -> Option<Tail> {
        let driver = opened.driver.as_any()?.downcast_ref::<KafkaDriver>()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |it| i64::try_from(it.as_millis()).unwrap_or(i64::MAX));
        let start = tail::resolved(start, now);
        let (tells, mut told) = mpsc::unbounded::<Heard>();
        let telling = tells.clone();
        let source = driver.tail(
            &topic,
            partition,
            start,
            Arc::new(move |event| {
                let _ = telling.unbounded_send(Heard::Told(event));
            }),
        );
        let pane = cx.new(|cx| {
            let mut pane = LogPane::new("database", workspace, window, cx);
            pane.apply(&theme, cx);
            pane.set_following(Following::Opening, cx);
            pane
        });
        let following = cx.background_spawn(async move {
            let mut state = FollowState::new();
            overterm_logs::follow(&source, 0, &mut state, |it| {
                let _ = tells.unbounded_send(Heard::Follow(it));
            })
            .await;
        });
        let shown = pane.clone();
        let task = cx.spawn(async move |this, cx| {
            let _following = following;
            while let Some(first) = told.next().await {
                let mut heard = vec![first];
                cx.background_executor().timer(APART).await;
                while let Ok(more) = told.try_recv() {
                    heard.push(more);
                }
                let kept = this.update(cx, |this, cx| {
                    let mut notes = Vec::new();
                    shown.update(cx, |pane, cx| {
                        for event in heard {
                            match event {
                                Heard::Follow(FollowEvent::Following(true)) => {
                                    pane.set_following(Following::Following, cx)
                                }
                                Heard::Follow(FollowEvent::Following(false)) => {
                                    pane.set_following(Following::Opening, cx)
                                }
                                Heard::Follow(FollowEvent::Lines(lines)) => pane.merge(lines, cx),
                                Heard::Told(TailEvent::Note(note)) => notes.push(note),
                                Heard::Told(_) => {}
                            }
                        }
                    });
                    if let (Some(note), Some(tail)) = (notes.pop(), place(this)) {
                        tail.note = Some(note);
                    }
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
            }
            shown.update(cx, |pane, cx| {
                pane.set_following(Following::Stopped("The topic's stream ended.".into()), cx)
            });
        });
        let said = format!("TAIL {topic}: read as no consumer group — nobody's offset moves.");
        Some(Tail { pane, said, note: None, task: Some(task) })
    }

    pub fn is_following(&self) -> bool {
        self.task.is_some()
    }

    /// The stream dropped: what it read stays.
    pub fn stop(&mut self, cx: &mut gpui::App) {
        if self.task.take().is_some() {
            self.pane
                .update(cx, |it, cx| it.set_following(Following::Stopped("Stopped.".into()), cx));
        }
    }
}
