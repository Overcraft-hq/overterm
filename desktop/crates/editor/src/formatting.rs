//! The text as its language's formatter has it: asked for, or with each save
//! (`Options::format_on_save`). The language server does it, or the program beside it
//! that the file has (`helping`). A text that was edited meanwhile is left as it is.

use std::time::Duration;

use futures::future::{Either, select};
use gpui::{Context, Task, Window};
use overterm_lsp::{Answer, Fault};
use overterm_text::{Change, Edit, IndentStyle, Kind, position};

use crate::bridge::sorted;
use crate::helping::Wants;
use crate::keys;
use crate::pane::EditorPane;
use crate::problems::on_a_line;

/// A save waits no longer than this to be formatted.
const PATIENCE: Duration = Duration::from_secs(3);

const NOTHING: &str = "There is nothing to format";

impl EditorPane {
    /// What the text's formatter makes of it.
    fn formatted(&self) -> Option<Answer<Vec<Change>>> {
        let (width, with_spaces) = match self.indent {
            IndentStyle::Spaces(width) => (width, true),
            IndentStyle::Tabs => (self.options.tab_width, false),
        };
        let server = self.service.server.as_ref().filter(|_| self.can_edit())?;
        Some(server.formatting(u32::try_from(width).unwrap_or(4), with_spaces))
    }

    pub(crate) fn format_document(
        &mut self,
        _: &keys::FormatDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let version = self.document.buffer().version();
        if let Some(formatted) = self.helped_format(Wants::Person, cx) {
            self.formatting = Some(cx.spawn_in(window, async move |pane, cx| {
                let formatted = formatted.await;
                let _ = Self::in_window(&pane, cx, |pane, window, cx| match formatted {
                    Ok(changes) if changes.is_empty() => pane.say(NOTHING, cx),
                    Ok(changes) => pane.format(version, changes, window, cx),
                    Err(why) => pane.say(format!("Not formatted: {}", on_a_line(&why)), cx),
                });
            }));
            return;
        }
        let Some(answer) = self.formatted() else {
            return self.say_fault(&Fault::NoServer, cx);
        };
        self.formatting = Some(cx.spawn_in(window, async move |pane, cx| {
            let answer = answer.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| match answer {
                Ok(changes) if changes.is_empty() => pane.say(NOTHING, cx),
                Ok(changes) => pane.format(version, changes, window, cx),
                Err(fault) => pane.say_fault(&fault, cx),
            });
        }));
    }

    pub fn set_format_on_save(&mut self, wanted: bool) {
        self.options.format_on_save = wanted;
    }

    /// Before a save: done when the text is formatted, or stays as it is.
    pub(crate) fn format_first(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let version = self.document.buffer().version();
        if let Some(formatted) = self.helped_format(Wants::Save, cx) {
            return Some(cx.spawn_in(window, async move |pane, cx| {
                let late = cx.background_executor().timer(PATIENCE);
                let formatted = match select(formatted, late).await {
                    Either::Left((formatted, _)) => formatted,
                    Either::Right(_) => Err("it took too long".into()),
                };
                let _ = Self::in_window(&pane, cx, |pane, window, cx| match formatted {
                    Ok(changes) => pane.format(version, changes, window, cx),
                    Err(why) => {
                        let why = on_a_line(&why);
                        pane.say(format!("Saved as it is, not formatted: {why}"), cx);
                    }
                });
            }));
        }
        if !self.options.format_on_save {
            return None;
        }
        let answer = self.formatted()?;
        Some(cx.spawn_in(window, async move |pane, cx| {
            let late = cx.background_executor().timer(PATIENCE);
            let answer = match select(answer, late).await {
                Either::Left((answer, _)) => answer,
                Either::Right(_) => Err(Fault::TimedOut),
            };
            let _ = Self::in_window(&pane, cx, |pane, window, cx| match answer {
                Ok(changes) => pane.format(version, changes, window, cx),
                // How it stands with the server is at the foot already.
                Err(Fault::NoServer | Fault::Unable) => {}
                Err(fault) => {
                    let why = pane.fault_words(&fault);
                    pane.say(format!("Saved as it is, not formatted. {why}"), cx);
                }
            });
        }))
    }

    fn format(
        &mut self,
        version: u64,
        changes: Vec<Change>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.document.buffer().version() != version || changes.is_empty() {
            return;
        }
        let selections = sorted(&self.standing(cx));
        // Some give the whole text again: what a caret was in is gone, but
        // for its line.
        let text = self.text();
        let is_long = |change: &Change| {
            position::line(text, change.range.start) != position::line(text, change.range.end)
        };
        let caret = selections[0].start;
        let is_in = |change: &Change| change.range.start < caret && caret < change.range.end;
        let stays = changes.iter().any(|change| is_long(change) && is_in(change));
        let point = position::point(text, caret);
        self.edit(Edit::carrying(changes, &selections), Kind::Command, window, cx);
        if stays {
            let caret = position::from_point(self.text(), point);
            self.go(vec![(caret..caret, false)], cx);
        }
    }
}
