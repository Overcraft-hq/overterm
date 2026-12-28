//! The view drawn.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, Render,
    SharedString, Window, div, prelude::*, px,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_checkpoints::restore::Interrupted;
use overterm_checkpoints::{Checkpoint, Since};
use overterm_git::diff::Kind;
use overterm_git::status::{self, ChangedFile};
use overterm_usage::edits::{Edit, Source};
use overterm_window::{
    ChromeTheme, Icon, button, color, icon, panel_header, plain, push, status as tones, tip,
};

use crate::{CHECKPOINTS, Diff, Does, FILES, List};

/// `3 files  +12 −4`
fn counts(files: &[ChangedFile]) -> String {
    let sum = |of: fn(&ChangedFile) -> Option<i64>| files.iter().filter_map(of).sum::<i64>();
    let (added, removed) = (sum(|it| it.added), sum(|it| it.removed));
    let files = if files.len() == 1 { "1 file".into() } else { format!("{} files", files.len()) };
    format!("{files}  +{added} −{removed}")
}

/// Who said why, for who rests on it.
fn who(edit: &Edit) -> String {
    let agent = edit.agent.name();
    match edit.reason.source {
        Source::Said => format!("{agent} said this before it changed the file"),
        Source::Asked => format!("What {agent} was asked before it changed the file"),
        Source::Title => format!("What {agent}’s session is called"),
    }
}

impl List {
    fn header(&self, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let says = "What changed in this checkout since an agent’s turn";
        let again = button("read again", Icon::REFRESH, px(20.0), "Read it again", theme)
            .on_click(cx.listener(|this, _, _, cx| this.reads(cx)));
        let close = button("close the checkpoints", Icon::CLOSE, px(20.0), "Close", theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        panel_header(CHECKPOINTS.name, says, theme).child(again).child(close)
    }

    fn small(&self) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text2)
    }

    fn restores(
        &self,
        words: &'static str,
        to: &Checkpoint,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let to = to.clone();
        push(words, false, &self.theme).debug_selector(move || words.into()).on_click(cx.listener(
            move |this, _, window, cx| {
                this.does(Does::Restore(Box::new(to.clone())), window, cx);
            },
        ))
    }

    /// Since when, and the way back to it.
    fn since(&self, since: &Since, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let label = since.one.label(Timestamp::now(), &TimeZone::system());
        let label: SharedString = format!("Since {}", lowered(&label)).into();
        let (hovered, ring) = (theme.row_hovered, theme.accent);
        let menu = cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
            this.menu(event.position(), window, cx);
        });
        let pick = div()
            .id("the checkpoint")
            .debug_selector(|| "the checkpoint".into())
            .role(Role::Button)
            .aria_label(format!("{label}. Compare with another checkpoint"))
            .tab_index(0)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(4.0))
            .px(px(6.0))
            .h(px(24.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(move |style| style.border_color(ring))
            .hover(move |style| style.bg(hovered))
            .tooltip(tip("Compare with another checkpoint", theme))
            .child(div().min_w_0().truncate().child(label))
            .child(icon(Icon::DOWN, px(10.0), theme.text3))
            .on_click(menu);
        let restores = (!since.files.is_empty()).then(|| self.restores("Restore…", &since.one, cx));
        let kept = match since.all.len() {
            1 => "1 checkpoint".to_owned(),
            many => format!("{many} checkpoints"),
        };
        let line = format!("{} · {kept}", counts(&since.files));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(3.0))
            .px(px(8.0))
            .pb(px(6.0))
            .child(div().flex().items_center().gap(px(6.0)).child(pick).children(restores))
            .child(self.small().px(px(7.0)).child(line))
    }

    /// Neither the one nor the other until the person says so.
    fn interrupted(&self, it: &Interrupted, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let words = format!(
            "Overterm was closed while “{}” was put back: some files are as they were then, \
             others aren’t.",
            it.to.title()
        );
        let leaves = push("Leave It", false, theme).debug_selector(|| "Leave It".into()).on_click(
            cx.listener(|this, _, window, cx| this.does(Does::LeaveInterrupted, window, cx)),
        );
        let verbs = div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .child(self.restores("Finish…", &it.to, cx))
            .child(self.restores("Undo…", &it.before, cx))
            .child(leaves);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(6.0))
            .mx(px(12.0))
            .mb(px(8.0))
            .p(px(8.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .child(div().text_color(theme.orange_text).child(words))
            .child(verbs)
    }

    fn reason(&self, at: usize, edit: &Edit, is_open: bool) -> impl IntoElement + use<> {
        let text = edit.reason.text.trim();
        let text = if is_open {
            text.to_owned()
        } else {
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let said = div().flex_1().min_w_0().child(text);
        self.small()
            .id(("a reason", at))
            .flex()
            .gap(px(5.0))
            .child(div().flex_none().text_color(self.theme.text3).child(edit.agent.name()))
            .child(if is_open { said } else { said.line_clamp(2).text_ellipsis() })
            .tooltip(tip(who(edit), &self.theme))
    }

    /// The newest reason, and the others once the file is open.
    pub(crate) fn why(&self, file: &str, is_open: bool) -> Vec<AnyElement> {
        let edits = self.why.edits.get(file).map(Vec::as_slice).unwrap_or_default();
        let shown = if is_open { edits } else { &edits[..edits.len().min(1)] };
        let mut lines: Vec<_> = shown
            .iter()
            .enumerate()
            .map(|(at, it)| self.reason(at, it, is_open).into_any_element())
            .collect();
        let more = edits.len() - shown.len();
        if more > 0 {
            let words =
                if more == 1 { "1 reason more".into() } else { format!("{more} reasons more") };
            lines.push(self.small().text_color(self.theme.text3).child(words).into_any_element());
        }
        if let Some(unread) = self.why.unread().filter(|_| edits.is_empty()) {
            lines.push(self.small().text_color(self.theme.text3).child(unread).into_any_element());
        }
        lines
    }

    fn row(&self, at: usize, file: &ChangedFile, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let open = self.open.as_ref().filter(|it| it.file == file.path);
        let is_marked = self.marked.as_ref() == Some(&file.path);
        let count = |sign: &str, many: Option<i64>, tone: Hsla| {
            let many = many.filter(|it| *it > 0)?;
            Some(div().flex_none().text_color(tone).child(format!("{sign}{many}")))
        };
        let name = match &file.original {
            Some(before) => format!("{before} → {}", file.path),
            None => file.path.clone(),
        };
        let line = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex_none()
                    .w(px(12.0))
                    .text_color(tone(file.kind, theme))
                    .child(file.kind.letter()),
            )
            .child(
                div().flex_1().min_w_0().font(plain()).text_ellipsis_middle().child(name.clone()),
            )
            .children(count("+", file.added, theme.green_text))
            .children(count("−", file.removed, color(tones::FAILED)));
        let hovered = theme.row_hovered;
        let (path, selector) = (file.path.clone(), format!("changed {}", file.path));
        let head = div()
            .id(("the head", at))
            .debug_selector(move || selector.clone())
            .role(Role::Button)
            .aria_label(format!("{name}, {}", file.kind.name()))
            .aria_expanded(open.is_some())
            .flex()
            .flex_col()
            .gap(px(3.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .when(is_marked, |it| it.bg(theme.row_selected))
            .hover(move |it| it.bg(hovered))
            .child(line)
            .children(self.why(&file.path, open.is_some()))
            .on_click(cx.listener(move |this, _, _, cx| this.press(&path, cx)));
        let lines = open.map(|it| self.lines(it.diff.as_ref()));
        div()
            .id(("a file", at))
            .role(Role::ListItem)
            .flex()
            .flex_none()
            .flex_col()
            .child(head)
            .children(lines)
            .into_any_element()
    }

    fn lines(&self, diff: Option<&Result<Diff, String>>) -> Div {
        let theme = &self.theme;
        let block = div().mx(px(8.0)).my(px(4.0)).p(px(8.0)).rounded(px(6.0)).bg(theme.term);
        let dim = |words: String| self.small().text_color(theme.text3).child(words);
        let diff = match diff {
            None => return block.child(dim("Reading…".into())),
            Some(Err(why)) => return block.child(dim(why.clone())),
            Some(Ok(diff)) => diff,
        };
        if diff.lines.is_empty() {
            return block.child(dim("No lines to show: it isn’t text, or only its name or \
                                    rights are others."
                .into()));
        }
        let drawn = diff.lines.iter().map(|line| {
            let (sign, ink) = match line.kind {
                Kind::Added => ("+", theme.green_text),
                Kind::Removed => ("−", color(tones::FAILED)),
                Kind::Hunk | Kind::Meta => ("", theme.text3),
                Kind::Context => (" ", theme.text2),
            };
            div().text_color(ink).child(format!("{sign}{}", line.text))
        });
        let drawn = div().font(plain()).text_size(px(11.0)).children(drawn);
        let cut = diff.is_cut.then(|| dim("There is more of it than is shown here.".into()));
        block.child(drawn).children(cut)
    }

    /// What stands there instead of files.
    pub(crate) fn empty(&self) -> Option<String> {
        let Some(read) = &self.read else {
            let words =
                if self.front.is_some() { "Reading…" } else { "This tab is in no folder." };
            return Some(words.to_owned());
        };
        match &read.since {
            None => Some(read.note.clone().unwrap_or_default()),
            Some(since) if since.files.is_empty() => {
                Some("Nothing changed since this checkpoint.".to_owned())
            }
            Some(_) => None,
        }
    }
}

/// In the middle of a sentence.
fn lowered(label: &str) -> String {
    let mut letters = label.chars();
    letters.next().map(|it| it.to_lowercase().chain(letters).collect()).unwrap_or_default()
}

fn tone(kind: status::Kind, theme: &ChromeTheme) -> Hsla {
    match kind {
        status::Kind::Added | status::Kind::Untracked => theme.green_text,
        status::Kind::Deleted | status::Kind::Conflicted => color(tones::FAILED),
        _ => theme.orange_text,
    }
}

impl Render for List {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let read = self.read.as_ref();
        let since = read.and_then(|it| it.since.as_deref());
        // With files under it, it says why the last checkpoint wasn't taken.
        let note = read.filter(|_| since.is_some()).and_then(|it| it.note.clone());
        let note = note.map(|it| {
            self.small()
                .flex_none()
                .px(px(15.0))
                .pb(px(6.0))
                .text_color(theme.orange_text)
                .child(it)
        });
        let rows: Vec<_> =
            self.files().iter().enumerate().map(|(at, it)| self.row(at, it, cx)).collect();
        let more = since.map_or(0, |it| it.files.len()).saturating_sub(FILES);
        let more =
            (more > 0).then(|| self.small().px(px(8.0)).child(format!("and {more} files more")));
        let empty = self.empty();
        let empty = empty.map(|it| div().px(px(15.0)).text_color(theme.text3).child(it));
        div()
            .id("the changes")
            .debug_selector(|| "the changes".into())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    window.prevent_default();
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .text_color(theme.text)
            .font_weight(FontWeight::NORMAL)
            .child(self.header(cx))
            .children(
                read.and_then(|it| it.interrupted.as_ref()).map(|it| self.interrupted(it, cx)),
            )
            .children(since.map(|it| self.since(it, cx)))
            .children(note)
            .children(empty)
            .child(
                div()
                    .id("the files")
                    .role(Role::List)
                    .aria_label("Changed files")
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(2.0))
                    .px(px(4.0))
                    .pb(px(8.0))
                    .overflow_y_scroll()
                    .children(rows)
                    .children(more),
            )
    }
}
