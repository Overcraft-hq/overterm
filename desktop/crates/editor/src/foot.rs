//! The line at the pane's foot: Vim's last one, what came of a question, the
//! problem the caret is on or else who last changed its line, how many problems
//! there are, and how it stands with the language server and the program beside it.
//! A pane with neither Vim's keys nor a server or such a program for its file, nor a
//! commit that has it, has none until there is something to say.

use gpui::{AnyElement, Context, Role, SharedString, div, prelude::*, px};

use crate::helping::Stands;
use crate::pane::{EditorEvent, EditorPane};
use crate::problems::{self, ProblemsOf};

impl EditorPane {
    pub(crate) fn foot(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (look, vim, server) = (&self.look, self.last_line(), self.server_words());
        let said = self.said.as_ref();
        let helper = self.helping.stands.clone();
        let is_silent = vim.is_none() && server.is_none() && said.is_none();
        if is_silent && helper.is_none() && !self.tells_who() {
            return None;
        }
        // What Vim says, or is typed to it, has the place to itself.
        let is_free = vim.as_ref().is_none_or(|vim| vim.is_mode);
        let caret = self.view.read(cx).cursor();
        let said = said.filter(|_| is_free);
        let problem = self.problem_at(caret).filter(|_| is_free && said.is_none());
        let count = self.problem_count();

        let line = vim.as_ref().map(|vim| {
            div()
                .id("vim")
                .role(Role::Status)
                .aria_label(vim.label.clone())
                .flex()
                .when(!is_free, |line| line.flex_1())
                .min_w_0()
                .text_color(if vim.is_mode { look.dim } else { look.text })
                // Longer than there is room for, a line shows its end.
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .overflow_hidden()
                        .when(vim.is_typed, |line| line.justify_end())
                        .child(div().flex_none().whitespace_nowrap().child(vim.words.clone())),
                )
                .when(vim.is_typed, |line| {
                    line.child(div().flex_none().w(px(7.)).h(px(16.)).bg(look.caret))
                })
        });
        let problem = problem.map(|problem| {
            let words = problems::words(problem);
            div()
                .id("problem")
                .role(Role::Status)
                .aria_label(words.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(problems::color(problem.severity, look))
                .child(words)
        });
        let said = said.map(|words| {
            div()
                .id("said")
                .role(Role::Status)
                .aria_label(words.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .child(words.clone())
        });
        let is_filled = !is_free || problem.is_some() || said.is_some();
        let who = if is_filled { None } else { self.who_line(cx) };
        let is_filled = is_filled || who.is_some();
        let pending = vim.as_ref().map(|vim| vim.pending.clone());
        let count = count.map(|count| {
            self.button("problems", count.clone(), "Problems in This File")
                .aria_label(SharedString::from(format!("{count}, show them")))
                .flex_none()
                .on_click(cx.listener(|pane, _, window, cx| {
                    pane.list_problems(ProblemsOf::File, window, cx);
                }))
        });
        let server = server.map(|(short, whole)| {
            self.button("server", short, "Language Server")
                .aria_label(SharedString::from(whole))
                .flex_shrink_1()
                .min_w_0()
                .truncate()
                .on_click(cx.listener(|pane, _, window, cx| pane.ask_about_server(window, cx)))
        });
        let helper = helper.map(|Stands { short, whole }| {
            self.button("helper", short, "How It Stands with the Program")
                .aria_label(whole)
                .debug_selector(|| "helper".into())
                .flex_shrink_1()
                .min_w_0()
                .truncate()
                .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorEvent::HelperPressed)))
        });
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                .h(px(24.))
                .px(px(12.))
                .border_t_1()
                .border_color(look.border)
                .text_size(px(12.))
                .line_height(px(18.))
                .children(line)
                .children(said)
                .children(problem)
                .children(who)
                .when(!is_filled, |foot| foot.child(div().flex_1()))
                .children(pending.map(|keys| {
                    div().flex_none().whitespace_nowrap().text_color(look.dim).child(keys)
                }))
                .children(count)
                .children(helper)
                .children(server)
                .into_any_element(),
        )
    }
}
