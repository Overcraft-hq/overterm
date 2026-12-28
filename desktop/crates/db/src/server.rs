//! A connection's Server page (Swift's `DatabaseServerModel`): what is
//! running, the slow statements, who waits on whom, the sizes, the headline
//! numbers — each tab its own read through the driver's `Monitoring`.
//!
//! - **It reads only while it shows.** The tab shown is read again every few
//!   seconds; Slow Queries and Sizes, heavier, when they open and on Refresh.
//!   Hidden, nothing is read.
//! - It only reads: stopping a session is for a later version of this page.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Entity, Render, SharedString, Task, Window, div, prelude::*, px};
use overterm_database::monitoring::{
    LockWait, MonitorPart, Monitored, ServerOverview, Session as Running, Sizes, SlowQuery,
    duration,
};
use overterm_database_drivers::Opened;
use overterm_window::{ChromeTheme, push};

use crate::session::Session;

/// How often the tab shown is read again.
pub const INTERVAL: Duration = Duration::from_secs(5);

/// What a tab read.
#[derive(Clone, Debug)]
pub enum Read {
    Overview(ServerOverview),
    Activity(Monitored<Vec<Running>>),
    Slow(Monitored<Vec<SlowQuery>>),
    Locks(Monitored<Vec<LockWait>>),
    Sizes(Monitored<Sizes>),
}

pub struct Server {
    pub session: Entity<Session>,
    pub parts: Vec<MonitorPart>,
    pub part: MonitorPart,
    pub read: Option<Read>,
    pub error: Option<String>,
    pub is_shown: bool,
    /// How many reads have been made: for the tests.
    pub reads: usize,
    theme: ChromeTheme,
    _reading: Option<Task<()>>,
}

impl Server {
    pub fn new(session: Entity<Session>, theme: ChromeTheme, cx: &mut Context<Self>) -> Self {
        let parts = session
            .read(cx)
            .opened()
            .and_then(|it| it.driver.monitoring().map(|it| it.parts()))
            .unwrap_or_default();
        let part = parts.first().copied().unwrap_or(MonitorPart::Overview);
        Self {
            session,
            parts,
            part,
            read: None,
            error: None,
            is_shown: false,
            reads: 0,
            theme,
            _reading: None,
        }
    }

    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        match is_shown {
            true => self.follow(cx),
            false => self._reading = None,
        }
        cx.notify();
    }

    pub fn show(&mut self, part: MonitorPart, cx: &mut Context<Self>) {
        self.part = part;
        self.read = None;
        if self.is_shown {
            self.follow(cx);
        }
        cx.notify();
    }

    /// Reads the tab shown, then again every few seconds while it shows; the
    /// heavy ones once.
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = self.session.read(cx).opened() else {
            self.error = Some("The connection isn't open.".into());
            return;
        };
        let part = self.part;
        let again =
            matches!(part, MonitorPart::Overview | MonitorPart::Activity | MonitorPart::Locks);
        self._reading = Some(cx.spawn(async move |this, cx| {
            loop {
                let reading = opened.clone();
                let read = cx.background_spawn(async move { read(&reading, part).await }).await;
                let kept = this.update(cx, |this, cx| {
                    this.reads += 1;
                    match read {
                        Ok(read) => (this.read, this.error) = (Some(read), None),
                        Err(why) => this.error = Some(why),
                    }
                    cx.notify();
                });
                if kept.is_err() || !again {
                    return;
                }
                cx.background_executor().timer(INTERVAL).await;
            }
        }));
    }
}

async fn read(opened: &Arc<Opened>, part: MonitorPart) -> Result<Read, String> {
    let monitoring = opened.driver.monitoring().ok_or("This engine has no Server page.")?;
    let said = |it: overterm_database::result::DatabaseError| it.to_string();
    Ok(match part {
        MonitorPart::Overview => Read::Overview(monitoring.overview().await.map_err(said)?),
        MonitorPart::Activity => Read::Activity(monitoring.activity().await.map_err(said)?),
        MonitorPart::SlowQueries => Read::Slow(monitoring.slow_queries().await.map_err(said)?),
        MonitorPart::Locks => Read::Locks(monitoring.locks().await.map_err(said)?),
        MonitorPart::Sizes => Read::Sizes(monitoring.sizes().await.map_err(said)?),
    })
}

/// A table's lines as the page shows them: its header, then a line a row.
pub fn lines(read: &Read) -> Result<Vec<Vec<String>>, String> {
    let gap = |gap: &overterm_database::monitoring::MonitorGap| {
        let fix = gap.fix.as_ref().map(|it| format!(" — {it}")).unwrap_or_default();
        format!("{}{fix}", gap.reason)
    };
    let seconds = |it: Option<f64>| it.map(duration).unwrap_or_default();
    let text = |it: &Option<String>| it.clone().unwrap_or_default();
    Ok(match read {
        Read::Overview(overview) => {
            let mut lines = vec![vec!["".to_owned(), "".to_owned(), "".to_owned()]];
            lines.extend(overview.facts.iter().map(|it| {
                vec![it.title.clone(), it.value.clone(), it.detail.clone().unwrap_or_default()]
            }));
            lines.extend(
                overview.notes.iter().map(|it| vec![it.clone(), String::new(), String::new()]),
            );
            lines
        }
        Read::Activity(Monitored::Value(sessions)) => {
            let mut lines =
                vec![["Session", "User", "State", "For", "Statement"].map(String::from).to_vec()];
            lines.extend(sessions.iter().map(|it| {
                vec![
                    it.id.clone(),
                    text(&it.user),
                    text(&it.state),
                    seconds(it.seconds),
                    text(&it.statement),
                ]
            }));
            lines
        }
        Read::Slow(Monitored::Value(queries)) => {
            let mut lines =
                vec![["Statement", "Calls", "Total", "Mean"].map(String::from).to_vec()];
            lines.extend(queries.iter().map(|it| {
                vec![
                    it.statement.clone(),
                    it.calls.to_string(),
                    duration(it.total),
                    duration(it.mean),
                ]
            }));
            lines
        }
        Read::Locks(Monitored::Value(waits)) => {
            let mut lines = vec![["Waiting", "Blocking", "Lock", "For"].map(String::from).to_vec()];
            lines.extend(waits.iter().map(|it| {
                vec![it.waiting.clone(), it.blocking.clone(), text(&it.lock), seconds(it.seconds)]
            }));
            lines
        }
        Read::Sizes(Monitored::Value(sizes)) => {
            let mut lines = vec![["Name", "Size", ""].map(String::from).to_vec()];
            for (title, entries) in [
                ("Databases", &sizes.databases),
                ("Tables", &sizes.tables),
                ("Indexes", &sizes.indexes),
            ] {
                if entries.is_empty() {
                    continue;
                }
                lines.push(vec![title.to_owned(), String::new(), String::new()]);
                lines.extend(entries.iter().map(|it| {
                    vec![it.name.clone(), it.size(), it.detail.clone().unwrap_or_default()]
                }));
            }
            lines.extend(
                sizes.notes.iter().map(|it| vec![it.clone(), String::new(), String::new()]),
            );
            lines
        }
        Read::Activity(Monitored::Unavailable(it))
        | Read::Slow(Monitored::Unavailable(it))
        | Read::Locks(Monitored::Unavailable(it)) => return Err(gap(it)),
        Read::Sizes(Monitored::Unavailable(it)) => return Err(gap(it)),
    })
}

impl Render for Server {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let tabs = self.parts.iter().map(|part| {
            let part = *part;
            push(part.title(), part == self.part, &theme)
                .on_click(cx.listener(move |this, _, _, cx| this.show(part, cx)))
        });
        let refresh =
            push("Refresh", false, &theme).on_click(cx.listener(|this, _, _, cx| this.follow(cx)));
        let body: gpui::AnyElement = match (&self.read, &self.error) {
            (_, Some(error)) => div()
                .p(px(10.0))
                .text_color(theme.orange_text)
                .child(error.clone())
                .into_any_element(),
            (None, None) if self.parts.is_empty() => div()
                .p(px(10.0))
                .text_color(theme.text3)
                .child("This engine has no Server page.")
                .into_any_element(),
            (None, None) => {
                div().p(px(10.0)).text_color(theme.text3).child("Reading…").into_any_element()
            }
            (Some(read), None) => match lines(read) {
                Err(gap) => div().p(px(10.0)).text_color(theme.text3).child(gap).into_any_element(),
                Ok(lines) => {
                    let rows = lines.into_iter().enumerate().map(|(at, cells)| {
                        let cells = cells.into_iter().enumerate().map(|(column, cell)| {
                            let width = if column == 0 { px(220.0) } else { px(140.0) };
                            div()
                                .w(width)
                                .flex_none()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(SharedString::from(cell))
                        });
                        div()
                            .flex()
                            .gap(px(8.0))
                            .px(px(10.0))
                            .py(px(2.0))
                            .when(at == 0, |it| it.text_color(theme.text3))
                            .children(cells)
                    });
                    div()
                        .id("server lines")
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .size_full()
                        .children(rows)
                        .into_any_element()
                }
            },
        };
        div()
            .id("server page")
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .children(tabs)
                    .child(div().flex_1())
                    .child(refresh),
            )
            .child(div().flex_1().min_h_0().child(body))
    }
}
