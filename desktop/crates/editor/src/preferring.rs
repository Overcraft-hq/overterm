//! What a person can set, taken by a pane that is open: they needn't open the
//! file again to see what it does.

use std::time::Duration;

use gpui::{Context, Focusable as _, Window};

use crate::marks::Marks;
use crate::pane::{EditorPane, Options};

const AGAIN: Duration = Duration::from_millis(200);

impl EditorPane {
    /// As `wanted` has it: Vim's keys, the tab's width, wrapping and the lines at
    /// its indentation, how lines are counted, the marks beside them, the
    /// language servers, what is offered and formatted. The rest of its options
    /// is its owner's.
    pub fn prefer(&mut self, wanted: &Options, window: &mut Window, cx: &mut Context<Self>) {
        self.set_vim(wanted.vim.clone(), window, cx);
        self.set_completions(wanted.completions);
        self.set_format_on_save(wanted.format_on_save);
        if self.options.relative_line_numbers != wanted.relative_line_numbers {
            self.set_relative_line_numbers(wanted.relative_line_numbers, cx);
        }
        if self.options.servers.is_some() != wanted.servers.is_some() {
            self.set_servers(wanted.servers.clone(), cx);
        }
        if self.options.git_marks != wanted.git_marks {
            self.options.git_marks = wanted.git_marks;
            if wanted.git_marks {
                self.has_marks(cx);
            } else {
                self.close_change(cx);
                self.marks = Marks::default();
            }
        }
        if self.options.wraps != wanted.wraps {
            self.options.wraps = wanted.wraps;
            self.set_wraps(self.wants_wrap(self.language()), window, cx);
        }
        if self.options.indent_guides != wanted.indent_guides {
            self.options.indent_guides = wanted.indent_guides;
            let guides = wanted.indent_guides && !self.is_line();
            self.view.update(cx, |view, cx| view.set_indent_guides(guides, window, cx));
        }
        if self.options.tab_width != wanted.tab_width {
            self.options.tab_width = wanted.tab_width;
            self.see_anew(window, cx);
        }
        cx.notify();
    }

    /// The view is made with its tab's width and keeps it: another one, as in
    /// another window. Not while the file is being saved, which that would end.
    fn see_anew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stays().is_some() {
            cx.spawn_in(window, async move |pane, cx| {
                cx.background_executor().timer(AGAIN).await;
                let _ = Self::in_window(&pane, cx, |pane, window, cx| pane.see_anew(window, cx));
            })
            .detach();
            return;
        }
        let has_keyboard = self.view.focus_handle(cx).is_focused(window);
        self.leave_window(window, cx);
        self.enter_window(window, cx);
        if has_keyboard {
            self.take_keyboard(window, cx);
        }
    }
}
