//! The line over the text: where the file is, and which function or type the
//! caret is in. What a file has in it is asked when its text rests, and looked
//! up when the caret does: no key waits for either.

use std::ops::Range;
use std::path::Component;
use std::time::Duration;

use gpui::{
    AnyElement, Context, HighlightStyle, MouseButton, Role, SharedString, StyledText, Task, div,
    prelude::*, px,
};
use overterm_lsp::Symbol;
use overterm_text::Splice;

use crate::bridge::Since;
use crate::keys;
use crate::pane::EditorPane;
use crate::problems::on_a_line;

/// The text rests when nothing was done to it for so long, and the caret.
const TEXT_RESTS: Duration = Duration::from_millis(500);
const CARET_RESTS: Duration = Duration::from_millis(60);
/// Moving more places than this by as many edits would be noticed: the symbols
/// are let go then, until they are asked for again.
const MOVED: usize = 200_000;
/// A path of more parts has some left out.
const PARTS: usize = 6;
const BETWEEN: &str = "  ›  ";

#[derive(Default)]
pub(crate) struct Breadcrumb {
    /// Where they were before `since`.
    symbols: Vec<Symbol>,
    since: Since,
    /// The one the caret is in.
    within: Option<SharedString>,
    asking: Option<Task<()>>,
    looking: Option<Task<()>>,
}

impl Breadcrumb {
    // Where `tests::measure` is.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub fn count(&self) -> usize {
        self.symbols.len()
    }
}

impl EditorPane {
    pub(crate) fn has_breadcrumb(&self) -> bool {
        self.options.breadcrumb && !self.is_line() && self.file().is_some()
    }

    /// The text is another, or who knows it is. What was asked before that is
    /// let go, so an answer is always about the text there is.
    pub(crate) fn breadcrumb_asks(&mut self, cx: &mut Context<Self>) {
        if !self.has_breadcrumb() {
            return;
        }
        self.breadcrumb.asking = Some(cx.spawn(async move |pane, cx| {
            cx.background_executor().timer(TEXT_RESTS).await;
            let Ok(symbols) = pane.update(cx, |pane, cx| pane.symbols(cx)) else { return };
            let symbols = match symbols {
                // One that is busy may know them the next time.
                Some(symbols) => symbols.await.ok(),
                None => Some(Vec::new()),
            };
            let Some(symbols) = symbols else { return };
            let _ = pane.update(cx, |pane, cx| {
                (pane.breadcrumb.symbols, pane.breadcrumb.since) = (symbols, Since::default());
                pane.look_around_caret(cx);
            });
        }));
    }

    pub(crate) fn breadcrumb_follows(&mut self, splices: &[Splice], cx: &mut Context<Self>) {
        if !self.has_breadcrumb() {
            return;
        }
        let all = &mut self.breadcrumb;
        if all.symbols.len().saturating_mul(all.since.count() + splices.len()) > MOVED {
            // What the caret was in is as good as known meanwhile.
            all.symbols.clear();
            all.since = Since::default();
            all.looking = None;
        }
        if !all.symbols.is_empty() {
            all.since.push(splices);
        }
        self.breadcrumb_asks(cx);
        self.breadcrumb_looks(cx);
    }

    /// The caret is elsewhere.
    pub(crate) fn breadcrumb_looks(&mut self, cx: &mut Context<Self>) {
        if self.breadcrumb.symbols.is_empty() {
            return;
        }
        self.breadcrumb.looking = Some(cx.spawn(async move |pane, cx| {
            cx.background_executor().timer(CARET_RESTS).await;
            let _ = pane.update(cx, |pane, cx| pane.look_around_caret(cx));
        }));
    }

    pub(crate) fn look_around_caret(&mut self, cx: &mut Context<Self>) {
        let caret = self.view.read(cx).cursor();
        let all = &mut self.breadcrumb;
        let since = std::mem::take(&mut all.since);
        if since.count() > 0 {
            for symbol in &mut all.symbols {
                symbol.range = since.carry(&symbol.range);
            }
        }
        let is_in = |one: &&Symbol| one.range.start <= caret && caret <= one.range.end;
        let around = all.symbols.iter().filter(is_in);
        // The innermost begins last.
        let around = around.max_by_key(|one| (one.range.start, one.depth));
        let within = around.map(|one| SharedString::from(on_a_line(&one.name)));
        if within != all.within {
            all.within = within;
            cx.notify();
        }
    }

    /// The file's folders from its checkout's top, and its name.
    fn path_parts(&self) -> Vec<String> {
        let mut parts: Vec<String> = match self.place_in_checkout() {
            Some((top, path)) => {
                let name = top.file_name().unwrap_or(top.as_os_str());
                let name = name.to_string_lossy().into_owned();
                std::iter::once(name).chain(path.split('/').map(str::to_owned)).collect()
            }
            None => {
                let names = self.file().into_iter().flat_map(|file| file.components());
                let name = |part: Component| match part {
                    Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                    _ => None,
                };
                let names: Vec<_> = names.filter_map(name).collect();
                names[names.len().saturating_sub(3)..].to_vec()
            }
        };
        if parts.len() > PARTS {
            parts.splice(1..parts.len() - (PARTS - 2), ["…".to_owned()]);
        }
        parts.iter().map(|part| on_a_line(part)).collect()
    }

    /// The whole line, and what of it stands out: the file, and what is in it.
    pub(crate) fn breadcrumb_words(&self) -> (String, Vec<Range<usize>>) {
        let mut parts = self.path_parts();
        let file = parts.len().saturating_sub(1);
        parts.extend(self.breadcrumb.within.as_ref().map(ToString::to_string));
        let (mut words, mut strong) = (String::new(), Vec::new());
        for (at, part) in parts.iter().enumerate() {
            if at > 0 {
                words += BETWEEN;
            }
            let start = words.len();
            words += part;
            if at >= file {
                strong.push(start..words.len());
            }
        }
        (words, strong)
    }

    pub(crate) fn breadcrumb_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Until it is read it isn't known in which checkout it is.
        if !self.has_breadcrumb() || self.is_reading() {
            return None;
        }
        let look = &self.look;
        let (words, strong) = self.breadcrumb_words();
        let label = format!("{}, Go to Symbol in File", words.replace(BETWEEN, ", "));
        let style = HighlightStyle { color: Some(look.text), ..Default::default() };
        let text =
            StyledText::new(words).with_highlights(strong.into_iter().map(|one| (one, style)));
        Some(
            div()
                .id("breadcrumb")
                .role(Role::Button)
                .aria_label(SharedString::from(label))
                .flex()
                .flex_none()
                .items_center()
                .h(px(26.))
                .px(px(12.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(look.dim)
                // The text keeps the keyboard.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(|pane, _, window, cx| {
                    pane.list_symbols(&keys::GoToSymbol, window, cx);
                }))
                // Longer than there is room for, it shows its end.
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .overflow_hidden()
                        .justify_end()
                        .child(div().flex_none().whitespace_nowrap().child(text)),
                )
                .into_any_element(),
        )
    }
}
