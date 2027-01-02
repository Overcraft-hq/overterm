//! Redis's Pub/Sub in the console's place (Swift's server page Pub/Sub):
//! channels listened to — a name with `*`, `?` or `[` a pattern — on a
//! connection of their own, what they hear listed newest first; and a
//! message published to a channel, on the console's connection.
//!
//! - **It listens only while asked**: Listen starts it, Stop or leaving the
//!   console's place ends it and closes its connection.
//! - A read-only connection publishes nothing; on production a publish is
//!   asked first, the connection's name typed.

use std::collections::VecDeque;

use gpui::{
    AppContext as _, Context, Entity, Render, Subscription, Task, Window, div, prelude::*, px,
};
use overterm_database::connection::Connection;
use overterm_database_redis::{Heard, Listening, RedisDriver};
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, Confirmation, push};

use crate::asker::Asker;
use crate::session::Session;

/// Messages kept at most, the oldest let go.
pub const KEPT: usize = 500;

pub struct PubSub {
    session: Entity<Session>,
    theme: ChromeTheme,
    asker: Asker,
    /// The channels listened to, a space or a comma between them.
    pub channels: Entity<Field>,
    /// Where a message is published, and the message.
    pub channel: Entity<Field>,
    pub message: Entity<Field>,
    /// What was heard, newest first.
    pub heard: VecDeque<Heard>,
    /// The channels being listened to, while they are.
    pub listening: Option<Vec<String>>,
    /// What listening or a publish said: done, or why not.
    pub said: Option<(String, bool)>,
    /// The connection's name, whether it is production, whether it only reads.
    connection: (String, bool, bool),
    held: Option<(Listening, Task<()>)>,
    publishing: Option<Task<()>>,
    _hears: Vec<Subscription>,
}

/// The names a field holds: split on spaces and commas.
pub fn names(text: &str) -> Vec<String> {
    text.split([' ', ',', '\t', '\n']).filter(|it| !it.is_empty()).map(str::to_owned).collect()
}

impl PubSub {
    pub fn new(
        session: Entity<Session>,
        connection: &Connection,
        (theme, asker): (ChromeTheme, Asker),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let channels = cx.new(|cx| {
            let mut field = Field::new("Channels — orders.* listens on a pattern", cx);
            field.set_text("*", cx);
            field
        });
        let channel = cx.new(|cx| Field::new("Channel", cx));
        let message = cx.new(|cx| Field::new("Message", cx));
        let hears = vec![
            here::subscribe(&channels, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Entered(_) => this.listen(cx),
                said => crate::history::clipboard(field, said, cx),
            }),
            here::subscribe(&channel, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Entered(_) => this.publish(cx),
                said => crate::history::clipboard(field, said, cx),
            }),
            here::subscribe(&message, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Entered(_) => this.publish(cx),
                said => crate::history::clipboard(field, said, cx),
            }),
        ];
        Self {
            session,
            theme,
            asker,
            channels,
            channel,
            message,
            heard: VecDeque::new(),
            listening: None,
            said: None,
            connection: (connection.name.clone(), connection.is_production, connection.read_only),
            held: None,
            publishing: None,
            _hears: hears,
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        cx.notify();
    }

    /// Whether a message may be published here.
    pub fn publishes(&self) -> bool {
        !self.connection.2
    }

    fn tell(&mut self, words: impl Into<String>, failed: bool, cx: &mut Context<Self>) {
        self.said = Some((words.into(), failed));
        cx.notify();
    }

    fn driver(&self, cx: &gpui::App) -> Option<std::sync::Arc<overterm_database_drivers::Opened>> {
        self.session
            .read(cx)
            .opened()
            .filter(|it| it.driver.as_any().is_some_and(|it| it.is::<RedisDriver>()))
    }

    /// The field's channels listened to, in place of any before.
    pub fn listen(&mut self, cx: &mut Context<Self>) {
        let channels = names(self.channels.read(cx).text());
        if channels.is_empty() {
            return self.tell("Name a channel to listen on.", true, cx);
        }
        let Some(opened) = self.driver(cx) else {
            return self.tell("The connection isn't open.", true, cx);
        };
        let Some(driver) = opened.driver.as_any().and_then(|it| it.downcast_ref::<RedisDriver>())
        else {
            return;
        };
        self.held = None;
        let (tell, mut told) = futures::channel::mpsc::unbounded();
        let listening = driver.listen(&channels, move |it| {
            let _ = tell.unbounded_send(it.map_err(|it| it.to_string()));
        });
        let hearing = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(heard) = told.next().await {
                let going = this.update(cx, |this, cx| match heard {
                    Ok(heard) => {
                        this.heard.push_front(heard);
                        this.heard.truncate(KEPT);
                        cx.notify();
                        true
                    }
                    Err(why) => {
                        this.held = None;
                        this.listening = None;
                        this.tell(why, true, cx);
                        false
                    }
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        });
        self.held = Some((listening, hearing));
        self.said = None;
        self.listening = Some(channels);
        cx.notify();
    }

    /// Listening stopped, its connection closed; what was heard kept.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.held = None;
        self.listening = None;
        cx.notify();
    }

    /// The message published to the channel — asked first on production.
    pub fn publish(&mut self, cx: &mut Context<Self>) {
        let (name, production, read_only) = self.connection.clone();
        if read_only {
            return self.tell("This connection only reads.", true, cx);
        }
        let channel = self.channel.read(cx).text().trim().to_owned();
        let message = self.message.read(cx).text().to_owned();
        if channel.is_empty() {
            return self.tell("Name the channel to publish to.", true, cx);
        }
        let go = move |this: &mut Self, cx: &mut Context<Self>| {
            let Some(opened) = this.driver(cx) else {
                return this.tell("The connection isn't open.", true, cx);
            };
            let words = vec!["PUBLISH".to_owned(), channel.clone(), message];
            let work = cx.background_spawn(async move {
                let Some(driver) =
                    opened.driver.as_any().and_then(|it| it.downcast_ref::<RedisDriver>())
                else {
                    return Err("This connection isn't Redis.".to_owned());
                };
                driver.command(words, None).await.map_err(|it| it.to_string())
            });
            this.publishing = Some(cx.spawn(async move |this, cx| {
                let answer = work.await;
                let _ = this.update(cx, |this, cx| {
                    this.publishing = None;
                    match answer {
                        Ok(overterm_database::redis::Value::Integer(count)) => {
                            let who = match count {
                                1 => "1 listener".to_owned(),
                                count => format!("{count} listeners"),
                            };
                            this.tell(
                                format!("Published to {channel}: heard by {who}."),
                                false,
                                cx,
                            );
                        }
                        Ok(overterm_database::redis::Value::Error(why)) | Err(why) => {
                            this.tell(why, true, cx);
                        }
                        Ok(other) => this.tell(other.text().unwrap_or_default(), false, cx),
                    }
                });
            }));
        };
        if production {
            let asked = Confirmation {
                title: format!("Publish to “{}”?", self.channel.read(cx).text().trim()).into(),
                scope: Some(format!("Production · {name}").into()),
                lines: vec!["Whatever listens on it gets the message.".into()],
                typed: Some(name.into()),
                is_grave: true,
                button: "Publish".into(),
                ..Confirmation::default()
            };
            self.asker.clone().ask(asked, go, cx);
        } else {
            go(self, cx);
        }
    }
}

fn field_box(field: &Entity<Field>, theme: &ChromeTheme, width: f32) -> gpui::Div {
    div()
        .w(px(width))
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(theme.border)
        .child(field.clone())
}

impl Render for PubSub {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let listening = self.listening.is_some();
        let listen = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .child(field_box(&self.channels, &theme, 260.0))
            .child(if listening {
                push("Stop", false, &theme)
                    .debug_selector(|| "stop listening".into())
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
            } else {
                push("Listen", true, &theme)
                    .debug_selector(|| "listen".into())
                    .on_click(cx.listener(|this, _, _, cx| this.listen(cx)))
            })
            .child(div().text_color(theme.text3).child(match &self.listening {
                Some(channels) => format!("Listening on {}", channels.join(", ")),
                None => "Not listening".to_owned(),
            }));
        let publish = self.publishes().then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .child(field_box(&self.channel, &theme, 160.0))
                .child(field_box(&self.message, &theme, 260.0))
                .child(
                    push("Publish", false, &theme)
                        .debug_selector(|| "publish".into())
                        .on_click(cx.listener(|this, _, _, cx| this.publish(cx))),
                )
        });
        let said = self.said.clone().map(|(words, failed)| {
            div().text_color(if failed { theme.orange_text } else { theme.text3 }).child(words)
        });
        let rows = self.heard.iter().map(|heard| {
            div()
                .flex()
                .gap(px(8.0))
                .px(px(6.0))
                .py(px(2.0))
                .child(div().w(px(160.0)).flex_none().text_color(theme.text3).child(
                    match &heard.pattern {
                        Some(pattern) => format!("{} ({pattern})", heard.channel),
                        None => heard.channel.clone(),
                    },
                ))
                .child(
                    div().flex_1().min_w_0().font_family("monospace").child(heard.message.clone()),
                )
        });
        let empty = self.heard.is_empty().then(|| {
            div().text_color(theme.text3).child(if listening {
                "Nothing heard yet."
            } else {
                "Listen on channels to hear what is published to them."
            })
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .child(listen)
            .children(publish)
            .children(said)
            .child(
                div()
                    .id("heard")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(empty)
                    .children(rows),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fields_names_are_split_on_spaces_and_commas() {
        assert_eq!(names(" orders.*, news  jobs "), ["orders.*", "news", "jobs"]);
        assert!(names(" , ").is_empty());
    }
}
