//! The panel drawn, and what the pointer and the keys do in it.

use std::ops::Range;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, ExternalPaths, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Render, SharedString, Window, div, prelude::*, px, uniform_list,
};
use gpui_base::Scrollbar;
use overterm_layout::Symbol;
use overterm_notes::names;
use overterm_notes::vault::Kind;
use overterm_window::{ChromeTheme, Icon, button, icon, panel_header, push, tip};

use crate::inside::Inside;
use crate::panel::Shown;
use crate::rows::Line;
use crate::verbs::IN_ICLOUD;

const ROW: Pixels = px(26.0);
const INDENT: f32 = 14.0;
/// How much of the accent is behind what something can be dropped on.
const TAKING: f32 = 0.25;

/// What goes with the pointer. It is dragged as what another program drops here,
/// which the terminals take already: they type its path.
struct Dragged {
    title: SharedString,
    theme: ChromeTheme,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .px(px(8.0))
            .py(px(4.0))
            .max_w(px(260.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.menu)
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(self.title.clone())
    }
}

fn picture(kind: Kind) -> Icon {
    match kind {
        Kind::Folder => Icon::FOLDER,
        Kind::Note => Symbol::Page.into(),
        Kind::Drawing => Symbol::Pencil.into(),
        Kind::Canvas => Icon::GRID,
        Kind::Base => Symbol::Columns.into(),
        _ => Icon::FILE,
    }
}

impl Shown {
    /// A folder opens or closes, anything else is opened.
    pub fn press(&mut self, line: &Line, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        if line.is_folder() {
            if !self.open.remove(&line.path) {
                self.open.insert(line.path.clone());
            }
            self.lay(cx);
        } else {
            self.open(&line.path, window, cx);
        }
    }

    fn step(&mut self, by: isize) {
        let last = self.lines.len().saturating_sub(1);
        let to = match self.at() {
            Some(at) => at.saturating_add_signed(by).min(last),
            None if by < 0 => last,
            None => 0,
        };
        self.selected = self.lines.get(to).map(|it| it.path.clone());
    }

    /// Opens a folder, or goes to the first in an open one.
    fn step_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.at().and_then(|at| self.lines.get(at)).cloned();
        let Some(line) = line.filter(Line::is_folder) else { return };
        if !line.is_open {
            return self.press(&line, window, cx);
        }
        let next = self.at().and_then(|at| self.lines.get(at + 1));
        if next.is_some_and(|it| it.depth > line.depth) {
            self.step(1);
        }
    }

    /// Closes an open folder, or goes to the one that the line is in.
    fn step_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.at().and_then(|at| self.lines.get(at)).cloned() else { return };
        // While something is looked for, every folder that has it is open.
        let is_free = self.query(cx).is_empty();
        if line.is_folder() && line.is_open && is_free {
            return self.press(&line, window, cx);
        }
        let above = names::folder(&line.path);
        if !above.is_empty() && line.folder.is_none() {
            self.selected = Some(above.to_owned());
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let page = {
            let height = self.scroll.0.borrow().base_handle.bounds().size.height;
            isize::try_from((height / ROW) as usize).unwrap_or(1).max(2) - 1
        };
        let line = self.at().and_then(|at| self.lines.get(at)).cloned();
        let is_trash = if cfg!(target_os = "macos") {
            key == "backspace" && held == gpui::Modifiers::command()
        } else {
            key == "delete" && !held.modified()
        };
        match (key, line) {
            (_, Some(line)) if is_trash => self.ask_to_trash(&line, window, cx),
            ("enter", Some(line)) if held == gpui::Modifiers::alt() => {
                if let Some(book) = self.book() {
                    let place = book.read(cx).root().join(&line.path);
                    self.insert(place, window, cx);
                }
            }
            _ if held.modified() => return,
            ("down" | "j", _) => self.step(1),
            ("up" | "k", _) => self.step(-1),
            ("pagedown", _) => self.step(page),
            ("pageup", _) => self.step(-page),
            ("home", _) => self.step(isize::MIN / 2),
            ("end", _) => self.step(isize::MAX / 2),
            ("right" | "l", _) => self.step_in(window, cx),
            ("left" | "h", _) => self.step_out(window, cx),
            #[cfg(target_os = "macos")]
            ("space", _) => self.toggle_quick_look(window, cx),
            ("enter", Some(line)) => self.press(&line, window, cx),
            ("f2", Some(line)) => self.ask_rename(&line.path, window, cx),
            ("m", line) => {
                let list = self.scroll.0.borrow().base_handle.clone();
                let (bounds, offset) = (list.bounds(), list.offset());
                let below = bounds.top() + offset.y + ROW * (self.at().unwrap_or(0) + 1) as f32;
                let below = below.clamp(bounds.top(), bounds.bottom().max(bounds.top()));
                let at = gpui::point(bounds.left() + px(24.0), below);
                self.row_menu(line.as_ref(), at, window, cx);
            }
            ("/", _) => {
                let filter = gpui::Focusable::focus_handle(&self.filter, cx);
                window.focus(&filter, cx);
            }
            ("escape", _) => self.ask(window, cx, |it, window, cx| it.focus_front(window, cx)),
            _ => return,
        }
        cx.stop_propagation();
        self.is_moved(cx);
    }

    fn is_moved(&mut self, cx: &mut Context<Self>) {
        self.show_selection();
        #[cfg(target_os = "macos")]
        self.follow_with_quick_look(cx);
        cx.notify();
    }

    /// By an arrow that was pressed in the system's preview.
    #[cfg(target_os = "macos")]
    pub fn move_by(
        &mut self,
        arrow: overterm_quick_look::Arrow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use overterm_quick_look::Arrow;
        match arrow {
            Arrow::Up => self.step(-1),
            Arrow::Down => self.step(1),
            Arrow::Left => self.step_out(window, cx),
            Arrow::Right => self.step_in(window, cx),
        }
        self.is_moved(cx);
    }

    /// The arrows walk the list while the filter is typed in, before the field takes them
    /// for its line's ends.
    fn filter_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_typed_in = gpui::Focusable::focus_handle(&self.filter, cx).is_focused(window);
        if !is_typed_in
            || self.filter.read(cx).is_composing()
            || event.keystroke.modifiers.modified()
        {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => self.step(1),
            "up" => self.step(-1),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        self.is_moved(cx);
    }

    // Drawing.

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        range.filter_map(|at| Some(self.row(self.lines.get(at)?, cx))).collect()
    }

    fn row(&self, line: &Line, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let is_selected = self.selected.as_ref() == Some(&line.path);
        let is_current = self.current.as_ref() == Some(&line.path);
        let color = if is_current || is_selected { theme.text } else { theme.text2 };
        let is_written = matches!(
            line.kind,
            Kind::Folder | Kind::Note | Kind::Drawing | Kind::Canvas | Kind::Base
        );
        let (hovered, taking) = (theme.row_hovered, theme.accent.opacity(TAKING));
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
            });
        let chevron = if line.is_open { Icon::DOWN } else { Icon::MORE };
        let folded = div()
            .flex_none()
            .w(px(10.0))
            .when(line.is_folder(), |it| it.child(icon(chevron, px(10.0), color)));
        let folder = line.folder.clone().filter(|it| !it.is_empty()).map(|it| {
            let after = div().min_w_0().text_ellipsis_middle().whitespace_nowrap();
            after.text_size(px(10.0)).text_color(theme.text3).child(it)
        });
        let away = line.is_away.then(|| {
            let after = div().flex_none().text_size(px(10.0)).text_color(theme.text3);
            after.child("in iCloud")
        });
        let (pressed, menu) = (line.clone(), line.clone());
        let (title, dragged_theme) = (SharedString::from(line.title.clone()), *theme);
        let place = self.book().map(|it| it.read(cx).root().join(&line.path));
        let dragged = ExternalPaths(place.into_iter().collect());
        // On a note: beside it.
        let into =
            if line.is_folder() { line.path.clone() } else { names::folder(&line.path).to_owned() };
        div()
            .id(SharedString::from(line.path.clone()))
            .debug_selector({
                let path = line.path.clone();
                move || format!("note {path}")
            })
            .group("row")
            .relative()
            .flex()
            .items_center()
            .gap(px(4.0))
            .w_full()
            .h(ROW)
            .pl(px(8.0 + INDENT * line.depth as f32))
            .pr(px(8.0))
            .text_size(px(12.0))
            .role(Role::TreeItem)
            .aria_label(line.words())
            .aria_selected(is_selected)
            .aria_level(line.depth + 1)
            .when(line.is_folder(), |it| it.aria_expanded(line.is_open))
            .text_color(color)
            .when(!is_written, |it| it.opacity(0.7))
            .child(ground)
            .child(folded)
            .child(div().flex_none().child(icon(picture(line.kind), px(14.0), color)))
            .child(
                div()
                    .min_w_0()
                    .text_ellipsis_middle()
                    .whitespace_nowrap()
                    .child(line.title.clone()),
            )
            .children(folder)
            .children(away)
            .on_drag(dragged, move |_, _, _, cx| {
                let title = title.clone();
                cx.new(|_| Dragged { title, theme: dragged_theme })
            })
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(taking))
            .on_drop(cx.listener(move |this, dropped: &ExternalPaths, window, cx| {
                cx.stop_propagation();
                this.dropped(dropped, &into, window, cx);
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.focus, cx);
                this.selected = Some(pressed.path.clone());
                this.press(&pressed, window, cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    this.selected = Some(menu.path.clone());
                    this.row_menu(Some(&menu), event.position, window, cx);
                    cx.notify();
                }),
            )
            .tooltip(tip(line.path.clone(), theme))
            .into_any_element()
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let book = self.book();
        let book = book.as_ref().map(|it| it.read(cx));
        let title = book.map_or_else(|| "Notes".into(), |it| it.title());
        let says = book.map(|it| it.root().to_string_lossy().into_owned()).unwrap_or_default();
        let is_docs = book.is_some_and(|it| it.is_docs());
        let side = px(22.0);
        let vaults = button("vaults", Icon::DOWN, side, "Vaults", theme).on_click(cx.listener(
            |this, event: &ClickEvent, window, cx| this.vault_menu(event.position(), window, cx),
        ));
        let header = panel_header(title, says, theme).child(vaults);
        if book.is_none() {
            return header;
        }
        let new = button("new", Icon::PLUS, side, "New Note", theme).on_click(cx.listener(
            |this, event: &ClickEvent, window, cx| this.new_menu(event.position(), window, cx),
        ));
        // Today's note is the vault's, not a checkout's.
        let daily = (!is_docs).then(|| {
            button("daily", Icon::CALENDAR, side, "Today’s Note", theme)
                .on_click(cx.listener(|this, _, window, cx| this.open_daily(window, cx)))
        });
        let close = button("collapse", Icon::COLLAPSE, side, "Close All Folders", theme).on_click(
            cx.listener(|this, _, _, cx| {
                this.open.clear();
                this.lay(cx);
            }),
        );
        let again = button("refresh", Icon::REFRESH, side, "Read Again", theme).on_click(
            cx.listener(|this, _, _, cx| {
                this.failed = None;
                if let Some(book) = this.book() {
                    book.update(cx, |it, cx| it.read_again(cx));
                }
                cx.notify();
            }),
        );
        header.child(new).children(daily).child(close).child(again)
    }

    fn search(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let clear = (!self.query(cx).is_empty()).then(|| {
            button("clear", Icon::CLOSE, px(16.0), "Clear", theme).on_click(cx.listener(
                |this, _, _, cx| {
                    this.filter.update(cx, |it, cx| it.set_text("", cx));
                    this.lay(cx);
                },
            ))
        });
        div()
            .flex_none()
            .mx(px(8.0))
            .mb(px(4.0))
            .px(px(8.0))
            .h(px(24.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .rounded(px(6.0))
            .bg(theme.icon)
            .text_size(px(12.0))
            .child(icon(Icon::SEARCH, px(12.0), theme.text3))
            .child(div().flex_1().min_w_0().child(self.filter.clone()))
            .children(clear)
    }

    fn picked_tag(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (theme, tag) = (&self.theme, self.tag.as_ref()?);
        let all = button("every note", Icon::CLOSE, px(16.0), "Show Every Note", theme).on_click(
            cx.listener(|this, _, _, cx| {
                this.tag = None;
                this.lay(cx);
            }),
        );
        let words = div().min_w_0().truncate().child(format!("#{tag}"));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.0))
                .px(px(14.0))
                .pb(px(4.0))
                .text_size(px(11.0))
                .text_color(theme.accent_text)
                .child(words)
                .child(all),
        )
    }

    /// Words in the list's place, and a button that goes on from there.
    fn says(&self, words: Vec<(String, bool)>, does: Option<AnyElement>) -> AnyElement {
        let theme = &self.theme;
        let lines = words.into_iter().map(|(words, is_first)| {
            div()
                .text_size(px(if is_first { 12.0 } else { 11.5 }))
                .text_color(if is_first { theme.text2 } else { theme.text3 })
                .child(words)
        });
        div()
            .px(px(12.0))
            .pt(px(8.0))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(10.0))
            .children(lines)
            .children(does)
            .into_any_element()
    }

    fn search_inside(&mut self, words: String, window: &Window, cx: &mut Context<Self>) {
        let Some(inside) = self.book().map(Inside::of) else { return };
        let searches = self.files.searches.clone();
        self.ask(window, cx, move |it, window, cx| searches(it, inside, words, window, cx));
    }

    fn no_vault(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.hub.read(cx).wishes.is_on {
            let words = "Notes are off in Settings ▸ Notes.".to_owned();
            return self.says(vec![(words, true)], None);
        }
        let choose = push("Choose Folder…", true, &self.theme)
            .debug_selector(|| "choose vault".into())
            .text_size(px(12.0))
            .on_click(cx.listener(|this, _, window, cx| this.choose_vault(window, cx)));
        let words = vec![
            ("No vault is chosen yet".to_owned(), true),
            ("A vault is a folder of Markdown notes. An Obsidian vault opens as it is — Obsidian, your phone and Overterm share it.".to_owned(), false),
        ];
        let in_icloud = overterm_notes::obsidian::in_icloud(&self.hub.read(cx).platform);
        let in_icloud = in_icloud.map(|_| {
            push(IN_ICLOUD, false, &self.theme)
                .debug_selector(|| "use icloud".into())
                .text_size(px(12.0))
                .on_click(cx.listener(|this, _, _, cx| this.use_icloud(cx)))
        });
        let does = div().flex().flex_col().items_start().gap(px(6.0)).child(choose);
        self.says(words, Some(does.children(in_icloud).into_any_element()))
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(book) = self.book() else { return self.no_vault(cx) };
        let book = book.read(cx);
        if let Some(why) = &book.problem {
            let root = book.root().to_string_lossy().into_owned();
            let words = vec![
                ("The vault’s folder can’t be read.".to_owned(), true),
                (format!("{root}: {why}"), false),
            ];
            let choose = push("Choose Folder…", false, &self.theme)
                .text_size(px(12.0))
                .on_click(cx.listener(|this, _, window, cx| this.choose_vault(window, cx)));
            return self.says(words, Some(choose.into_any_element()));
        }
        let Some(tree) = &book.tree else {
            return self.says(vec![("Reading…".to_owned(), false)], None);
        };
        if tree.root.children.is_empty() {
            let new = push("New Note", true, &self.theme).text_size(px(12.0)).on_click(
                cx.listener(|this, _, window, cx| this.ask_new_note(None, None, window, cx)),
            );
            let words = vec![
                ("No notes yet".to_owned(), true),
                ("A note is a Markdown file in this folder. An Obsidian vault opens as it is — Obsidian, your phone and Overterm share it.".to_owned(), false),
            ];
            return self.says(words, Some(new.into_any_element()));
        }
        let query = self.query(cx);
        if self.lines.is_empty() && !query.is_empty() {
            // The filter names notes; what they say is the window's search's.
            let words = format!("Search Contents for “{}”", overterm_masking::excerpt(&query, 40));
            let search = push(&words, false, &self.theme)
                .debug_selector(|| "search contents".into())
                .text_size(px(12.0))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.search_inside(query.clone(), window, cx);
                }));
            let words = vec![(format!("No note is named “{}”", self.query(cx)), true)];
            return self.says(words, Some(search.into_any_element()));
        }
        let thumb = self.theme.idle;
        div()
            .id("tree")
            .role(Role::Tree)
            .aria_label("Notes")
            .relative()
            .size_full()
            .child(
                uniform_list("rows", self.lines.len(), cx.processor(Self::rows))
                    .track_scroll(&self.scroll)
                    .size_full(),
            )
            .child(Scrollbar::vertical(&self.scroll).styles(move |styles| {
                styles.thumb(|it| it.bg(thumb)).thumb_hover(|it| it.bg(thumb))
            }))
            .into_any_element()
    }

    /// What didn't work, or isn't so.
    fn note(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = &self.theme;
        let deaf = self.book().and_then(|it| it.read(cx).deaf.clone());
        let deaf = deaf.map(|why| format!("Changes aren’t followed here: {why}"));
        let note = self.failed.clone().or(deaf)?;
        Some(
            div()
                .id("notes failed")
                .role(Role::Status)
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
}

impl Render for Shown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Where the keys go, told apart from the row that is selected.
        let ring = self.focus.is_focused(window).then(|| {
            let ring = div().absolute().top_0().left_0().size_full();
            ring.border_1().border_color(self.theme.accent.opacity(0.5))
        });
        let has_tree = self.book().is_some_and(|it| it.read(cx).tree.is_some());
        let taking = self.theme.accent.opacity(TAKING);
        let list = div()
            .id("notes")
            .flex_1()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.row_menu(None, event.position, window, cx);
                }),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.selected = None;
                cx.notify();
            }))
            // Under the rows: the vault's top.
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(taking))
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, window, cx| {
                this.dropped(dropped, "", window, cx);
            }))
            .child(self.list(cx));
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_weight(FontWeight::NORMAL)
            .track_focus(&self.focus)
            .key_context("Notes")
            .on_key_down(cx.listener(Self::key))
            .capture_key_down(cx.listener(Self::filter_key))
            .child(self.header(cx))
            .when(has_tree, |it| it.child(self.search(cx)))
            .children(self.picked_tag(cx))
            .child(list)
            .children(self.note(cx))
            .when(has_tree, |it| it.child(self.lower(window, cx)))
            .children(ring)
    }
}
