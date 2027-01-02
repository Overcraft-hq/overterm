//! The cards drawn.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point,
    Render, SharedString, Stateful, Window, canvas, div, prelude::*, px,
};
use jiff::Timestamp;
use overterm_activity::ports::Listening;
use overterm_activity::text::{folder_name, size};
use overterm_agents::attention::Mark;
use overterm_agents::card::{Card, flat};
use overterm_agents::told::ago;
use overterm_chart_view::cells;
use overterm_inbox::elsewhere;
use overterm_layout::TabId;
use overterm_window::{
    ChromeTheme, Entry, Icon, MenuItem, button, color, icon, plain, push, status, tip,
};

use crate::cards::{Cards, Drawn, Shows, Uses, percent};
use crate::grid;

/// So many of an agent's ports have a pill of their own.
const PORTS: usize = 4;

fn small(theme: &ChromeTheme) -> Div {
    div().text_size(px(11.0)).text_color(theme.text2)
}

/// Its state, as its tab has it.
fn state(card: &Card, theme: &ChromeTheme) -> AnyElement {
    let (glyph, side, tone) = match card.attention.mark() {
        Mark::Waiting => (Icon::WAITS, 12.0, theme.orange_text),
        Mark::Failed => (Icon::FAILED, 12.0, color(status::FAILED)),
        _ if card.attention.is_working() => (Icon::ARC, 11.0, color(status::WORKING)),
        Mark::Done => (Icon::DONE, 12.0, theme.green_text),
        Mark::None => (Icon::DISC, 6.0, theme.idle),
    };
    let glyph = icon(glyph, px(side), tone);
    div()
        .flex()
        .flex_none()
        .size(px(14.0))
        .items_center()
        .justify_center()
        .child(glyph)
        .into_any_element()
}

/// `localhost:5173`, which a press opens where a browser can.
fn port(it: &Listening, theme: &ChromeTheme) -> Stateful<Div> {
    let (number, url, hovered) = (it.port, it.url(), theme.row_hovered);
    let says = match &url {
        Some(url) => format!("Open {url}: {}, {}", it.process, it.said_reach()),
        None => format!("{} on {}, {}", it.process, it.endpoint(), it.said_reach()),
    };
    div()
        .id(("port", usize::from(number)))
        .debug_selector(move || format!("port {number}"))
        .flex_none()
        .px(px(6.0))
        .rounded_full()
        .bg(theme.icon)
        .font(plain())
        .text_size(px(10.5))
        .text_color(theme.text)
        .child(format!(":{number}"))
        .tooltip(tip(says, theme))
        .when_some(url, |it, url| {
            it.role(Role::Link)
                .aria_label(format!("Open port {number}"))
                .cursor_pointer()
                .hover(move |style| style.bg(hovered))
                .on_click(move |_, _, cx| {
                    // The card's own press leads to its tab.
                    cx.stop_propagation();
                    cx.open_url(&url);
                })
        })
}

fn uses(uses: &Uses, theme: &ChromeTheme) -> Div {
    let strip = |values: &std::sync::Arc<[Option<f64>]>, whole: Option<f64>, says: &'static str| {
        let has_any = values.iter().any(Option::is_some);
        has_any.then(|| {
            let strip = cells(values.clone(), whole, theme).w(px(60.0)).h(px(12.0));
            div().id(says).flex_none().child(strip).tooltip(tip(says, theme))
        })
    };
    let numbers =
        [uses.now.cpu.map(|it| format!("CPU {}", percent(it))), uses.now.memory.map(size)];
    let numbers = numbers.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let numbers = (!numbers.is_empty()).then(|| {
        let says = "It and all that it started: CPU, 100% is one core, and memory";
        div().id("uses").flex_none().child(numbers).tooltip(tip(says, theme))
    });
    let more = uses.now.ports.len().saturating_sub(PORTS);
    small(theme)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .children(numbers)
        .children(strip(&uses.cpu, Some(100.0), "CPU over the last 15 minutes, of one core"))
        .children(strip(&uses.memory, None, "Memory over the last 15 minutes, of its own highest"))
        .children(uses.now.ports.iter().take(PORTS).map(|it| port(it, theme)))
        .children((more > 0).then(|| div().flex_none().child(format!("+{more}"))))
}

impl Cards {
    fn head(&self, it: &Drawn, at: usize, cx: &Context<Self>) -> Div {
        let (theme, card, tab) = (&self.theme, &it.card, it.id);
        let number = (at < 9).then(|| {
            let words = div().font(plain()).text_size(px(10.0)).text_color(theme.text3);
            words.flex_none().child((at + 1).to_string())
        });
        let group = it.group.as_ref().map(|(name, color)| {
            let dot = div().id("group").flex_none().size(px(7.0)).rounded(px(2.0)).bg(*color);
            dot.tooltip(tip(name.clone(), theme))
        });
        let quiet = || div().flex_none().text_size(px(11.0)).text_color(theme.text3);
        let panes = (card.panes > 1).then(|| quiet().child(format!("{} panes", card.panes)));
        let agent = card.agent.map(|agent| {
            let ink = if card.is_running { theme.text2 } else { theme.text3 };
            quiet().text_color(ink).child(agent.name())
        });
        let shows = self.has_activity(cx).then(|| {
            button(
                ("activity of", tab.number()),
                Icon::ACTIVITY,
                px(20.0),
                "Show in Activity",
                theme,
            )
            .debug_selector(move || format!("activity {}", tab.number()))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.shows(Shows::Activity(tab), window, cx);
            }))
        });
        let title = div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD);
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .children(number)
            .child(state(card, theme))
            .children(group)
            .child(title.child(card.title.clone()))
            .children(panes)
            .children(agent)
            .children(shows)
    }

    fn whereabouts(&self, it: &Drawn) -> Stateful<Div> {
        let (theme, card) = (&self.theme, &it.card);
        let folder = card.folder.as_deref().map(|it| folder_name(it).to_owned());
        let branch = card.branch.clone().map(|branch| {
            let name = div().min_w_0().text_ellipsis_middle().child(branch);
            let glyph = icon(Icon::BRANCH, px(11.0), theme.text3);
            div().flex().min_w_0().items_center().gap(px(4.0)).child(glyph).child(name)
        });
        let window = it.window.map(|at| div().flex_none().child(format!("Window {at}")));
        let row = small(theme).flex().items_center().gap(px(8.0));
        let folder = div().flex_none().max_w_1_2().truncate().children(folder);
        row.child(folder)
            .children(branch)
            .children(window)
            .id("whereabouts")
            .when_some(card.folder.clone(), |it, folder| it.tooltip(tip(folder, theme)))
    }

    /// What waits: its words, for how long, and the ways to answer.
    fn asks(&self, it: &Drawn, cx: &Context<Self>) -> Vec<AnyElement> {
        let (theme, card) = (&self.theme, &it.card);
        let mark = card.attention.mark();
        let tone = match mark {
            Mark::Waiting => theme.orange_text,
            Mark::Failed => color(status::FAILED),
            Mark::Done | Mark::None => return Vec::new(),
        };
        let words = card.question.as_ref().map(|it| it.text.as_str()).filter(|it| !it.is_empty());
        let words = words.or(card.attention.words()).map(|words| {
            let words = div().line_clamp(3).text_ellipsis().text_color(tone).child(flat(words));
            words.font_weight(FontWeight::MEDIUM).into_any_element()
        });
        let since = card.attention.waiting_since().filter(|_| mark == Mark::Waiting);
        let now = cx.background_executor().now();
        let waited = since.map(|since| {
            let words = overterm_agents::attention::waited(now.saturating_duration_since(since));
            small(theme).text_color(theme.orange_text).child(words).into_any_element()
        });
        let asked = self.asked.get(&it.id).map(|it| it.0.clone().into_any_element());
        let says = elsewhere(&it.answer).or(self.says.get(&it.id).copied());
        let says = says.map(|says| small(theme).child(says).into_any_element());
        [words, waited, asked, says].into_iter().flatten().collect()
    }

    /// What it does, by its log; else by its screen, with a word that it is that.
    fn does(&self, card: &Card) -> Vec<AnyElement> {
        let theme = &self.theme;
        let mut all = Vec::new();
        if let Some(says) = card.status.clone() {
            all.push(small(theme).italic().line_clamp(2).child(says).into_any_element());
        }
        if card.shows_screen() {
            let line = |it: &String| div().truncate().child(it.clone());
            if !card.screen.is_empty() {
                let lines = div().font(plain()).text_size(px(10.5)).text_color(theme.text2);
                all.push(lines.children(card.screen.iter().map(line)).into_any_element());
            }
            let note = card.note().filter(|_| card.question.is_none());
            all.extend(note.map(|it| {
                small(theme).text_color(theme.text3).line_clamp(2).child(it).into_any_element()
            }));
            return all;
        }
        let Some(doing) = &card.doing else {
            let is_working = card.attention.is_working();
            let words = if is_working { "A command is running" } else { "Shell" };
            all.push(small(theme).child(words).into_any_element());
            return all;
        };
        if let Some(title) = &doing.title {
            let title = div().truncate().font_weight(FontWeight::MEDIUM).child(flat(title));
            all.push(title.into_any_element());
        }
        if let Some(request) = &doing.request {
            let request = format!("You: {}", flat(request));
            all.push(small(theme).line_clamp(2).text_ellipsis().child(request).into_any_element());
        }
        if let Some(tool) = &doing.tool {
            let ink = if tool.is_running { theme.text } else { theme.text2 };
            let tool = div().font(plain()).text_color(ink).child(flat(&tool.words));
            all.push(tool.text_size(px(11.0)).truncate().into_any_element());
        } else if let Some(reply) = &doing.reply {
            let reply = div().line_clamp(3).text_ellipsis().child(flat(reply));
            all.push(reply.into_any_element());
        }
        if let Some(updated) = doing.updated {
            let since = Timestamp::now().duration_since(updated);
            // A log written on a clock that is ahead of ours is of now.
            let long = since.try_into().unwrap_or_default();
            all.push(small(theme).text_color(theme.text3).child(ago(long)).into_any_element());
        }
        all
    }

    fn card_drawn(&self, at: usize, it: &Drawn, cx: &Context<Self>) -> AnyElement {
        let (theme, card, tab) = (&self.theme, &it.card, it.id);
        let is_highlighted = self.highlighted == Some(tab);
        let edge = match (is_highlighted, card.attention.mark()) {
            (true, _) => theme.accent,
            (_, Mark::Waiting) => color(status::SIGNAL).opacity(0.8),
            _ => theme.border,
        };
        let task = card.task.as_ref().map(|task| {
            let says: SharedString = task.clone().into();
            let words = small(theme).text_color(theme.text).line_clamp(2).text_ellipsis();
            words.child(format!("Task: {}", flat(task))).id("task").tooltip(tip(says, theme))
        });
        let left = (card.left_behind > 0).then(|| {
            let says = "Processes that its agent left running when it ended: Activity, Left Behind";
            let left = push(format!("Left {} behind", card.left_behind), false, theme)
                .debug_selector(move || format!("left behind {}", tab.number()))
                .tooltip(tip(says, theme))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.shows(Shows::LeftBehind(tab), window, cx);
                }));
            div().flex().child(left)
        });
        let has_place = card.folder.is_some() || card.branch.is_some() || it.window.is_some();
        let hovered = theme.row_hovered;
        div()
            .id(("agent card", tab.number()))
            .debug_selector(move || format!("card {}", tab.number()))
            .role(Role::ListItem)
            .aria_label(card.spoken(cx.background_executor().now()))
            .aria_selected(is_highlighted)
            .flex()
            .flex_col()
            .min_w_0()
            .min_h(px(96.0))
            .gap(px(7.0))
            .p(px(12.0))
            .rounded(px(9.0))
            .border_1()
            .border_color(edge)
            .bg(theme.row_selected)
            .hover(move |it| it.bg(hovered))
            .child(self.head(it, at, cx))
            .when(has_place, |card| card.child(self.whereabouts(it)))
            .children(task)
            .children(self.asks(it, cx))
            .children(self.does(card))
            .children(it.uses.as_ref().map(|it| uses(it, theme)))
            .children(left)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.highlighted = Some(tab);
                this.go(tab, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.highlighted = Some(tab);
                    this.menu(tab, event.position, window, cx);
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    fn menu(&self, tab: TabId, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(it) = self.cards.iter().flatten().find(|it| it.id == tab) else { return };
        let cards = cx.weak_entity();
        let does = |name: String, does: fn(&Self, TabId, &mut Window, &mut Context<Self>)| {
            let cards = cards.clone();
            MenuItem::new(name, move |window, cx| {
                let _ = cards.update(cx, |it, cx| does(it, tab, window, cx));
            })
        };
        let mut entries: Vec<Entry> = Vec::new();
        for choice in it.card.question.iter().flat_map(|it| &it.choices) {
            let (cards, number) = (cards.clone(), choice.number);
            // The card says why, where it can't be taken yet.
            let takes = MenuItem::new(format!("{number}. {}", choice.label), move |_, cx| {
                let _ = cards.update(cx, |it, cx| it.choose(tab, number, cx));
            });
            entries.push(takes.into());
        }
        if !entries.is_empty() {
            entries.push(Entry::Line);
        }
        entries.push(does("Go to Tab".into(), |it, tab, _, cx| it.go(tab, cx)).into());
        if self.has_activity(cx) {
            let shows = |it: &Self, tab: TabId, window: &mut Window, cx: &mut Context<Self>| {
                it.shows(Shows::Activity(tab), window, cx);
            };
            entries.push(does("Show in Activity".into(), shows).into());
        }
        if it.card.agent.is_some() && self.has_notes(cx) {
            let saves = |it: &Self, tab: TabId, window: &mut Window, cx: &mut Context<Self>| {
                it.shows(Shows::Session(tab), window, cx);
            };
            entries.push(does("Save Session to Note".into(), saves).into());
        }
        if it.card.left_behind > 0 {
            let name = format!("Show the {} It Left Behind", it.card.left_behind);
            let shows = |it: &Self, tab: TabId, window: &mut Window, cx: &mut Context<Self>| {
                it.shows(Shows::LeftBehind(tab), window, cx);
            };
            entries.push(does(name, shows).into());
        }
        let workspace = self.workspace();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    /// Says how many cards stand beside each other in the room that there is.
    fn measured(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (this, known) = (cx.weak_entity(), self.columns);
        let measure = move |place: gpui::Bounds<Pixels>, _: &mut Window, cx: &mut gpui::App| {
            let columns = grid::columns(place.size.width.into());
            if columns != known {
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.columns = columns;
                        cx.notify();
                    });
                });
            }
        };
        canvas(measure, |_, (), _, _| ()).absolute().size_full()
    }
}

impl Render for Cards {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let dim = || div().text_size(px(12.0)).text_color(theme.text2);
        let columns = u16::try_from(self.columns).unwrap_or(1);
        let cards = self.cards.as_ref().map(|cards| {
            let drawn: Vec<_> =
                cards.iter().enumerate().map(|(at, it)| self.card_drawn(at, it, cx)).collect();
            let cards = div()
                .id("the cards")
                .debug_selector(|| "the cards".into())
                .role(Role::List)
                .aria_label("The tabs of every window")
                // The foot is under them, wherever they are.
                .flex_initial()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .grid()
                .grid_cols(columns)
                .items_start()
                .content_start()
                .gap(px(grid::GAP));
            cards.children(drawn)
        });
        // One line, not their rows again: those are a key away.
        let tasks = self.tasks_without_tab(cx);
        let tasks = (tasks > 0 && self.cards.is_some()).then(|| {
            let words = if tasks == 1 {
                "1 task without a tab".to_owned()
            } else {
                format!("{tasks} tasks without a tab")
            };
            let shows = push("Show", false, &theme).debug_selector(|| "show the tasks".into());
            let shows = shows.on_click(cx.listener(|this, _, window, cx| {
                this.show_tasks(window, cx);
            }));
            dim()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.0))
                .pt(px(14.0))
                .child(words)
                .child(shows)
        });
        let reading = self.cards.is_none().then(|| dim().child("Reading the tabs…"));
        let inside = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .max_w(px(grid::MOST))
            .child(self.measured(cx))
            .children(reading)
            .children(cards)
            .children(tasks);
        div()
            .id("the agents")
            .debug_selector(|| "the agents".into())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let is_own = this.focus.is_focused(window) && !event.keystroke.modifiers.modified();
                if is_own && this.key(&event.keystroke.key, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .p(px(16.0))
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(inside)
    }
}
