//! A menu that opens where it is asked for. GPUI has none of the system's, so
//! the window draws its own: with the pointer or the keyboard, one level
//! inside another.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, BoxShadow, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, Hsla,
    KeyDownEvent, Pixels, Point, SharedString, Window, anchored, black, deferred, div, prelude::*,
    px, relative, white,
};

use crate::icons::{Icon, icon};
use crate::theme::ChromeTheme;

/// A menu, whatever is in it.
const NARROWEST: Pixels = px(190.0);

type Run = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
enum Does {
    Run(Run),
    Open(Vec<Entry>),
}

/// One line of a menu that can be chosen.
#[derive(Clone)]
pub struct MenuItem {
    label: SharedString,
    key: Option<String>,
    dot: Option<Hsla>,
    checked: bool,
    disabled: bool,
    /// Shortened in the middle: both of its ends say something.
    is_path: bool,
    does: Does,
}

impl MenuItem {
    pub fn new(
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self::of(label, Does::Run(Rc::new(run)))
    }

    /// A menu of its own, beside the line.
    pub fn open(label: impl Into<SharedString>, entries: Vec<Entry>) -> Self {
        Self::of(label, Does::Open(entries))
    }

    /// What the lines after it are about, not one to choose.
    pub fn path(path: impl Into<SharedString>) -> Self {
        Self { is_path: true, ..Self::new(path, |_, _| {}).enabled(false) }
    }

    fn of(label: impl Into<SharedString>, does: Does) -> Self {
        let label = label.into();
        let (checked, disabled, is_path) = (false, false, false);
        Self { label, key: None, dot: None, checked, disabled, is_path, does }
    }

    /// The key that does the same.
    #[must_use]
    pub fn key(mut self, key: Option<String>) -> Self {
        self.key = key;
        self
    }

    /// Only where the key would do it to the same.
    #[must_use]
    pub fn key_if(mut self, is_it: bool) -> Self {
        self.key = self.key.filter(|_| is_it);
        self
    }

    #[must_use]
    pub fn dot(mut self, color: Hsla) -> Self {
        self.dot = Some(color);
        self
    }

    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Greyed where it can't be done.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.disabled = !enabled;
        self
    }
}

#[derive(Clone)]
pub enum Entry {
    Item(MenuItem),
    Line,
}

impl From<MenuItem> for Entry {
    fn from(item: MenuItem) -> Self {
        Self::Item(item)
    }
}

pub struct Menu {
    entries: Vec<Entry>,
    at: Point<Pixels>,
    theme: ChromeTheme,
    /// There is no room at its right for one inside it.
    leftwards: bool,
    /// What is chosen in each menu that is open, the outermost first.
    path: Vec<Option<usize>>,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for Menu {}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Menu {
    pub fn new(
        entries: Vec<Entry>,
        at: Point<Pixels>,
        theme: ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Another window in front: a menu isn't left standing.
        cx.on_blur(&focus, window, |_, _, cx| cx.emit(DismissEvent)).detach();
        let left = window.viewport_size().width - at.x;
        let leftwards = left < NARROWEST * 2.0 && at.x > left;
        Self { entries, at, theme, leftwards, path: vec![None], focus }
    }

    /// The entries of a level that is open.
    fn level(&self, level: usize) -> &[Entry] {
        let mut entries = self.entries.as_slice();
        for chosen in &self.path[..level] {
            match chosen.and_then(|it| entries.get(it)) {
                Some(Entry::Item(MenuItem { does: Does::Open(inner), .. })) => entries = inner,
                _ => return &[],
            }
        }
        entries
    }

    fn step(&mut self, by: isize) {
        let level = self.path.len() - 1;
        let entries = self.level(level);
        let can = |it: &usize| matches!(&entries[*it], Entry::Item(it) if !it.disabled);
        let able: Vec<usize> = (0..entries.len()).filter(can).collect();
        let Some(last) = able.len().checked_sub(1) else { return };
        let now = able.iter().position(|it| Some(*it) == self.path[level]);
        let next = match now {
            Some(now) => (now as isize + by).rem_euclid(able.len() as isize) as usize,
            None if by > 0 => 0,
            None => last,
        };
        self.path[level] = Some(able[next]);
    }

    /// Does what is chosen, or opens it.
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let level = self.path.len() - 1;
        let Some(chosen) = self.path[level] else { return };
        let Some(Entry::Item(item)) = self.level(level).get(chosen).cloned() else { return };
        match item.does {
            _ if item.disabled => {}
            Does::Open(_) => {
                self.path.push(None);
                self.step(1);
                cx.notify();
            }
            Does::Run(run) => {
                cx.emit(DismissEvent);
                // Once the menu is gone and the keyboard is back where it was.
                window.defer(cx, move |window, cx| run(window, cx));
            }
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing typed at a menu is for what is behind it.
        cx.stop_propagation();
        match event.keystroke.key.as_str() {
            "up" => self.step(-1),
            "down" => self.step(1),
            "enter" | "space" => return self.choose(window, cx),
            "right" => {
                let level = self.path.len() - 1;
                let chosen = self.path[level].and_then(|it| self.level(level).get(it));
                if matches!(chosen, Some(Entry::Item(MenuItem { does: Does::Open(_), .. }))) {
                    return self.choose(window, cx);
                }
            }
            "left" if self.path.len() > 1 => {
                self.path.pop();
            }
            "escape" if self.path.len() > 1 => {
                self.path.pop();
            }
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        cx.notify();
    }

    fn point(&mut self, level: usize, index: usize, cx: &mut Context<Self>) {
        let opens = matches!(
            self.level(level).get(index),
            Some(Entry::Item(MenuItem { does: Does::Open(_), disabled: false, .. }))
        );
        let same = self.path.get(level) == Some(&Some(index));
        if same && (!opens || self.path.len() > level + 1) {
            return;
        }
        self.path.truncate(level);
        self.path.push(Some(index));
        if opens {
            self.path.push(None);
        }
        cx.notify();
    }

    fn panel(&self, level: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let shadow = BoxShadow::new(px(0.), px(6.), black().opacity(0.28)).blur_radius(px(18.));
        let entries = self.level(level).iter().enumerate();
        div()
            .id(("menu", level))
            .role(Role::Menu)
            .occlude()
            .min_w(NARROWEST)
            .max_w(px(420.0))
            .p(px(5.0))
            .rounded(px(8.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .shadow(vec![shadow])
            .children(entries.map(|(index, entry)| match entry {
                Entry::Line => {
                    div().mx(px(8.0)).my(px(4.0)).h(px(1.0)).bg(theme.border).into_any_element()
                }
                Entry::Item(item) => self.line(level, index, item, cx),
            }))
            .into_any_element()
    }

    fn line(
        &self,
        level: usize,
        index: usize,
        item: &MenuItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let chosen = self.path.get(level) == Some(&Some(index)) && !item.disabled;
        let is_open = chosen && self.path.len() > level + 1;
        let (text, dim) = match (chosen, item.disabled) {
            (true, _) => (white(), white().opacity(0.8)),
            (_, true) => (theme.text3.opacity(0.7), theme.text3.opacity(0.7)),
            _ => (theme.text, theme.text3),
        };
        let mark = match item.dot {
            Some(color) => icon(Icon::DISC, px(9.0), color),
            None => icon(Icon::CHECK, px(10.0), if item.checked { text } else { text.opacity(0.) }),
        };
        let opens = matches!(item.does, Does::Open(_));
        let label = div().flex_1().min_w_0().overflow_hidden().child(item.label.clone());
        div()
            .id(("line", index))
            .role(Role::MenuItem)
            .aria_label(item.label.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(7.0))
            .h(px(24.0))
            .px(px(7.0))
            .rounded(px(5.0))
            .text_color(text)
            .when(chosen, |line| line.bg(theme.accent))
            .child(div().flex().justify_center().w(px(10.0)).child(mark))
            .child(match item.is_path {
                true => label.whitespace_nowrap().text_ellipsis_middle(),
                false => label.truncate(),
            })
            .children(item.key.clone().map(|key| div().pl(px(16.0)).text_color(dim).child(key)))
            .when(opens, |line| line.child(icon(Icon::MORE, px(8.0), dim)))
            .on_mouse_move(cx.listener(move |menu, _, _, cx| menu.point(level, index, cx)))
            .on_click(cx.listener(move |menu, _, window, cx| {
                menu.path.truncate(level);
                menu.path.push(Some(index));
                menu.choose(window, cx);
            }))
            .when(is_open, |line| {
                let inner = anchored().snap_to_window_with_margin(px(8.0));
                let (inner, place) = match self.leftwards {
                    true => (inner.anchor(gpui::Anchor::TopRight), 0.0),
                    false => (inner, 1.0),
                };
                let inner = deferred(inner.child(self.panel(level + 1, cx))).with_priority(3);
                line.child(div().absolute().top(px(-6.0)).left(relative(place)).child(inner))
            })
            .into_any_element()
    }

    /// Chooses the line of this name, as Return on it does.
    #[cfg(test)]
    pub fn press(&mut self, label: &str, window: &mut Window, cx: &mut Context<Self>) {
        let level = self.path.len() - 1;
        let is_it = |it: &Entry| matches!(it, Entry::Item(it) if it.label == label);
        let at = self.level(level).iter().position(is_it);
        self.path[level] = Some(at.unwrap_or_else(|| panic!("no {label} in {:?}", self.labels())));
        self.choose(window, cx);
    }

    /// The key beside each line of the innermost one.
    #[cfg(test)]
    pub fn keys(&self) -> Vec<Option<String>> {
        let key = |entry: &Entry| match entry {
            Entry::Line => None,
            Entry::Item(it) => Some(it.key.clone()),
        };
        self.level(self.path.len() - 1).iter().filter_map(key).collect()
    }

    /// What the innermost one that is open says: a line between two as `-`, and what
    /// can't be done in brackets.
    pub fn labels(&self) -> Vec<String> {
        let said = |entry: &Entry| match entry {
            Entry::Line => "-".into(),
            Entry::Item(it) if it.disabled => format!("({})", it.label),
            Entry::Item(it) => it.label.to_string(),
        };
        self.level(self.path.len() - 1).iter().map(said).collect()
    }
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = anchored().position(self.at).snap_to_window_with_margin(px(8.0));
        let menu = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .text_size(crate::card::TEXT)
            .child(place.child(self.panel(0, cx)));
        // A press beside it puts it away, and does nothing else.
        let away = |_: &mut Self, _: &gpui::MouseDownEvent, _: &mut Window, cx: &mut Context<_>| {
            cx.stop_propagation();
            cx.emit(DismissEvent);
        };
        let behind = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_any_mouse_down(cx.listener(away));
        deferred(div().absolute().top_0().left_0().size_full().child(behind).child(menu))
            .with_priority(2)
    }
}
