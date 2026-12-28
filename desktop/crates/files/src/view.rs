//! The rows drawn, and what the pointer and the keys do to them.

use std::ops::Range;
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, ExternalPaths, FontWeight, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Render, SharedString, Stateful, Window, div, prelude::*, px,
    uniform_list,
};
use gpui_base::Scrollbar;
use overterm_window::{Icon, button, icon, panel_header, tip};

use crate::marks::Mark;
use crate::moves::Copying;
use crate::panel::FilesPanel;
use crate::tree::Row;
use crate::verbs::What;

const ROW: Pixels = px(26.0);
const INDENT: f32 = 14.0;
/// How much of the accent is behind what something can be dropped on.
const TAKING: f32 = 0.25;
const FAINT: f32 = 0.45;

impl Row {
    /// What is said of it to who can't see it.
    pub fn words(&self, mark: Option<&Mark>, failure: Option<&str>) -> SharedString {
        let entry = self.entry();
        let mut words = vec![entry.name.to_string()];
        if entry.is_folder {
            words.push(if self.is_open { "folder, expanded" } else { "folder, collapsed" }.into());
        }
        if let Some(link) = &entry.link {
            let missing = if link.is_broken { ", missing" } else { "" };
            words.push(format!("link to {}{missing}", link.to));
        }
        words.extend(mark.map(|it| it.says.to_string()).filter(|it| !it.is_empty()));
        words.extend(failure.map(ToOwned::to_owned));
        words.join(", ").into()
    }
}

impl FilesPanel {
    /// In a folder drawn faintly (one git ignores): faint as well.
    pub(crate) fn in_faint(&self, path: &Path) -> bool {
        let Some(root) = self.tree.root() else { return false };
        let above = path.ancestors().skip(1).take_while(|it| it.starts_with(root) && *it != root);
        above.into_iter().any(|it| self.marks.get(it).is_some_and(|mark| mark.is_faint))
    }

    /// The line that a new name is typed in: its place, and how deep it is.
    pub(crate) fn new_line(&self) -> Option<(usize, usize)> {
        let What::New { folder, .. } = &self.naming.as_ref()?.what else { return None };
        if self.tree.root() == Some(folder) {
            return Some((0, 0));
        }
        let rows = self.tree.rows();
        let at = rows.iter().position(|it| it.is_open && it.path() == *folder)?;
        Some((at + 1, rows[at].depth + 1))
    }

    fn press(
        &mut self,
        row: &Row,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let path = row.path();
        self.tree.select(path.clone());
        if row.entry().is_folder {
            self.toggle(row, cx);
        } else if event.click_count() < 2 {
            self.open(&path, window, cx);
        } else if event.click_count() == 2 {
            self.open_elsewhere(&path, false, window, cx);
        }
        #[cfg(target_os = "macos")]
        self.follow_with_quick_look(cx);
        cx.notify();
    }

    fn toggle(&mut self, row: &Row, cx: &mut Context<Self>) {
        self.tree.toggle(&row.path());
        self.read(cx);
    }

    fn press_right(
        &mut self,
        row: Option<&Row>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        if let Some(row) = row {
            self.tree.select(row.path());
        }
        self.open_menu(row, event.position, window, cx);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming.is_some() || !self.focus.is_focused(window) {
            return;
        }
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let page = {
            let height = self.scroll.0.borrow().base_handle.bounds().size.height;
            isize::try_from((height / ROW) as usize).unwrap_or(1).max(2) - 1
        };
        let selected = self.tree.selected().map(|(_, row)| row.clone());
        let is_trash = if cfg!(target_os = "macos") {
            key == "backspace" && held == gpui::Modifiers::command()
        } else {
            key == "delete" && !held.modified()
        };
        match (key, selected) {
            (_, Some(row)) if is_trash => self.ask_to_trash(&row.path(), window, cx),
            ("enter", Some(row)) if held == gpui::Modifiers::alt() => {
                self.insert(&row.path(), window, cx);
            }
            _ if held.modified() => return,
            ("down" | "j", _) => self.tree.step(1),
            ("up" | "k", _) => self.tree.step(-1),
            ("pagedown", _) => self.tree.step(page),
            ("pageup", _) => self.tree.step(-page),
            ("home", _) => self.tree.step(isize::MIN / 2),
            ("end", _) => self.tree.step(isize::MAX / 2),
            ("right" | "l", _) => self.tree.step_in(),
            ("left" | "h", _) => self.tree.step_out(),
            ("enter", Some(row)) if row.entry().is_folder => self.toggle(&row, cx),
            ("enter", Some(row)) => self.open(&row.path(), window, cx),
            #[cfg(target_os = "macos")]
            ("space", _) => self.toggle_quick_look(window, cx),
            ("f2", Some(row)) => {
                self.begin_naming(What::Rename { path: row.path() }, window, cx);
            }
            ("m", row) => {
                let list = self.scroll.0.borrow().base_handle.clone();
                let (bounds, offset) = (list.bounds(), list.offset());
                let at = self.tree.selected().map_or(0, |(at, _)| at);
                let below = bounds.top() + offset.y + ROW * (at + 1) as f32;
                let below = below.clamp(bounds.top(), bounds.bottom());
                let at = gpui::point(bounds.left() + px(24.0), below);
                self.open_menu(row.as_ref(), at, window, cx);
            }
            ("escape", _) => self.ask(window, cx, |it, window, cx| it.focus_front(window, cx)),
            _ => return,
        }
        cx.stop_propagation();
        #[cfg(target_os = "macos")]
        self.follow_with_quick_look(cx);
        self.show_selection();
        self.read(cx);
        cx.notify();
    }

    // Drawing.

    fn lines(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let new = self.new_line();
        let line = |at: usize| match new {
            Some((place, depth)) if at == place => self.new_row(depth).into_any_element(),
            Some((place, _)) if at > place => self.row(at - 1, cx),
            _ => self.row(at, cx),
        };
        range.map(line).collect()
    }

    fn line(&self, id: SharedString, depth: usize) -> Stateful<gpui::Div> {
        div()
            .id(id)
            .relative()
            .flex()
            .items_center()
            .gap(px(4.0))
            .w_full()
            .h(ROW)
            .pl(px(8.0 + INDENT * depth as f32))
            .pr(px(8.0))
            .text_size(px(12.0))
    }

    fn row(&self, at: usize, cx: &Context<Self>) -> AnyElement {
        let Some(row) = self.tree.rows().get(at) else { return div().into_any_element() };
        let theme = &self.theme;
        let (entry, path) = (row.entry(), row.path());
        let is_selected = self.tree.selection() == Some(path.as_path());
        let color = if is_selected { theme.text } else { theme.text2 };
        let failure = self.tree.failure_of(row);
        let mark = self.marks.get(&path);
        let marked = mark.and_then(|it| it.color).map(|color| color(theme));
        let is_faint = !is_selected && (mark.is_some_and(|it| it.is_faint) || self.in_faint(&path));
        let (pressed, menu) = (row.clone(), row.clone());
        let full: SharedString = path.to_string_lossy().into_owned().into();
        let (hovered, taking) = (theme.row_hovered, theme.accent.opacity(TAKING));
        let what = What::Rename { path: path.clone() };
        let naming = self.naming.as_ref().filter(|it| it.what == what);
        let name = match naming {
            Some(naming) => self.field(naming.field.clone().into_any_element()),
            _ => div()
                .min_w_0()
                .text_ellipsis_middle()
                .whitespace_nowrap()
                .when_some(marked.filter(|_| !entry.is_folder), Styled::text_color)
                .child(SharedString::from(entry.name.clone()))
                .into_any_element(),
        };
        let after = |text: String, color: Hsla| {
            div()
                .flex_1()
                .min_w_0()
                .text_ellipsis_middle()
                .whitespace_nowrap()
                .text_size(px(11.0))
                .text_color(color)
                .child(text)
        };
        let dot = marked
            .filter(|_| entry.is_folder)
            .map(|color| div().flex_none().size(px(5.0)).rounded_full().bg(color));
        let link = entry.link.as_ref().map(|link| {
            let color = if link.is_broken { theme.orange_text } else { theme.text3 };
            after(format!("→ {}", link.to), color)
        });
        // Under what is drawn, in from the panel's edges.
        let ground = div()
            .absolute()
            .top_0()
            .left(px(4.0))
            .right(px(4.0))
            .h_full()
            .rounded(px(6.0))
            .when(is_selected, |it| it.bg(theme.row_selected))
            .when(!is_selected, |it| {
                it.group_hover("row", move |style: gpui::StyleRefinement| style.bg(hovered))
            })
            .when(entry.is_folder, |it| {
                it.group_drag_over::<ExternalPaths>("row", move |style| style.bg(taking))
            });
        let chevron = if row.is_open { Icon::DOWN } else { Icon::MORE };
        let folded = div()
            .flex_none()
            .w(px(10.0))
            .when(entry.is_folder, |it| it.child(icon(chevron, px(10.0), color)));
        let kind = if entry.is_folder { Icon::FOLDER } else { Icon::FILE };
        let line = self.line(full.clone(), row.depth);
        // A name being typed is selected with the pointer.
        let line = if naming.is_none() { self.can_be_dragged(line, row, cx) } else { line };
        let line = if entry.is_folder { self.takes_drops(line, path, cx) } else { line };
        line.group("row")
            .role(Role::TreeItem)
            .aria_label(row.words(mark, failure))
            .aria_selected(is_selected)
            .aria_level(row.depth + 1)
            .when(entry.is_folder, |it| it.aria_expanded(row.is_open))
            .text_color(color)
            .when(is_faint, |it| it.opacity(FAINT))
            .child(ground)
            .child(folded)
            .child(div().flex_none().child(icon(kind, px(14.0), color)))
            .child(name)
            .children(dot)
            .children(link)
            .children(failure.map(|why| after(why.to_owned(), theme.orange_text)))
            .on_click(cx.listener(move |this, event, window, cx| {
                this.press(&pressed, event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event, window, cx| {
                    this.press_right(Some(&menu), event, window, cx);
                }),
            )
            .tooltip(tip(full, theme))
            .into_any_element()
    }

    /// The line for the name of something that isn't there yet.
    fn new_row(&self, depth: usize) -> impl IntoElement + use<> {
        let Some(naming) = &self.naming else { return div().into_any_element() };
        let is_folder = matches!(naming.what, What::New { is_folder: true, .. });
        let kind = if is_folder { Icon::FOLDER } else { Icon::FILE };
        self.line("new".into(), depth)
            .child(div().flex_none().w(px(10.0)))
            .child(div().flex_none().child(icon(kind, px(14.0), self.theme.text2)))
            .child(self.field(naming.field.clone().into_any_element()))
            .into_any_element()
    }

    fn field(&self, field: AnyElement) -> AnyElement {
        let is_wrong = self.failed.is_some();
        let edge = if is_wrong { self.theme.orange_text } else { self.theme.accent };
        div()
            .id("name")
            .flex_1()
            .min_w_0()
            .h(px(20.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .rounded(px(4.0))
            .bg(self.theme.term)
            .border_1()
            .border_color(edge)
            .overflow_hidden()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(field)
            .into_any_element()
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let root = self.tree.root();
        let name = root.map(|it| match it.file_name() {
            _ if it == self.home => "~".into(),
            Some(name) => name.to_string_lossy().into_owned(),
            None => it.to_string_lossy().into_owned(),
        });
        let says = root.map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        let side = px(22.0);
        let refresh = button("refresh", Icon::REFRESH, side, "Read Again", theme)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let close = button("collapse", Icon::COLLAPSE, side, "Close All Folders", theme).on_click(
            cx.listener(|this, _, _, cx| {
                this.tree.close_all();
                this.read(cx);
                cx.notify();
            }),
        );
        let header = panel_header(name.unwrap_or_else(|| "Files".into()), says, theme);
        let Some(root) = root else { return header };
        let taking = theme.accent.opacity(TAKING);
        // It has no row of its own to drop something on.
        self.takes_drops(header, root.to_owned(), cx)
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(taking))
            .child(refresh)
            .child(close)
    }

    /// What didn't work, or isn't so, below the rows.
    fn note(&self) -> Option<impl IntoElement + use<>> {
        let theme = &self.theme;
        let deaf = self.deaf.as_ref().filter(|_| self.tree.failure().is_none());
        let deaf = deaf.map(|why| format!("Changes aren't followed here: {why}"));
        let note = self.failed.clone().or(deaf)?;
        Some(
            div()
                .flex_none()
                .px(px(12.0))
                .py(px(8.0))
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.0))
                .text_color(theme.orange_text)
                .child(note),
        )
    }

    /// What is still being copied, each with a way to end it.
    fn copies(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let line = |at: usize, it: &Copying| {
            let (stop, words) = (it.stop.clone(), format!("Copying “{}”…", it.name));
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .px(px(12.0))
                .py(px(8.0))
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.0))
                .text_color(theme.text2)
                .child(div().flex_1().min_w_0().text_ellipsis_middle().child(words))
                .child(
                    div()
                        .id(("stop", at))
                        .role(Role::Button)
                        .aria_label("Stop Copying")
                        .cursor_pointer()
                        .text_color(theme.accent_text)
                        .child("Stop")
                        .on_click(cx.listener(move |_, _, _, _| stop.store(true, Relaxed))),
                )
                .into_any_element()
        };
        let long = self.copying.iter().enumerate().filter(|(_, it)| it.is_long);
        long.map(|(at, it)| line(at, it)).collect()
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.tree.rows().len() + usize::from(self.new_line().is_some());
        let says = match self.tree.failure() {
            Some(why) => Some(why.to_owned()),
            None if self.tree.root().is_none() => Some("No folder in front.".into()),
            None if rows == 0 && self.tree.is_read() => Some("This folder is empty.".into()),
            None => None,
        };
        if let Some(says) = says {
            return div()
                .px(px(12.0))
                .py(px(8.0))
                .text_size(px(12.0))
                .text_color(self.theme.text3)
                .child(says)
                .into_any_element();
        }
        let thumb = self.theme.idle;
        div()
            .id("tree")
            .role(Role::Tree)
            .relative()
            .size_full()
            .child(
                uniform_list("rows", rows, cx.processor(Self::lines))
                    .track_scroll(&self.scroll)
                    .size_full(),
            )
            .child(Scrollbar::vertical(&self.scroll).styles(move |styles| {
                styles.thumb(|it| it.bg(thumb)).thumb_hover(|it| it.bg(thumb))
            }))
            .into_any_element()
    }
}

impl Render for FilesPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Where the keys go, told apart from the row that is selected.
        let ring = self.focus.is_focused(window).then(|| {
            let ring = div().absolute().top_0().left_0().size_full();
            ring.border_1().border_color(self.theme.accent.opacity(0.5))
        });
        let list = div()
            .id("files")
            .flex_1()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, window, cx| this.press_right(None, event, window, cx)),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                if this.naming.is_none() {
                    window.focus(&this.focus, cx);
                }
            }))
            .child(self.list(cx));
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_weight(FontWeight::NORMAL)
            .track_focus(&self.focus)
            .key_context("Files")
            .on_key_down(cx.listener(Self::key))
            .on_drag_move(Self::drag_moved)
            .child(self.header(cx))
            .child(list)
            .children(self.copies(cx))
            .children(self.note())
            .children(ring)
    }
}
