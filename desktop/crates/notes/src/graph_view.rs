//! The graph drawn, and what the pointer does in it.

use std::collections::HashSet;

use gpui::accesskit::{Action, Role, Toggled};
use gpui::{
    Bounds, Context, CursorStyle, Div, FontWeight, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, PinchEvent, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, SharedString, TextAlign, TextRun, Window, canvas, div, point, prelude::*, px,
    quad, rgb, size,
};
use overterm_window::{Icon, button, icon, panel_header, push, tip};

use crate::graph::{FARTHEST, FOLDERS, GRAPH, GraphView, radius};

/// The folders' colours: fixed hues that read on a light ground and a dark one.
const COLORS: [u32; FOLDERS] =
    [0x6b9ef2, 0x78c785, 0xe69952, 0xeb788c, 0xc785e0, 0x5cc2c7, 0xd9b84a];
const NAME: Pixels = px(10.5);
const LINE: Pixels = px(14.0);
/// All names are written of so few notes, or so close.
const FEW: usize = 30;
const CLOSE: f32 = 1.6;
/// So many are told of to who can't see it.
const SPOKEN: usize = 200;
/// A press that moves less is one on a note.
const STILL: f32 = 3.0;

/// One note as it is drawn.
struct Dot {
    at: Point<Pixels>,
    radius: Pixels,
    ink: Hsla,
    is_written: bool,
    /// Around one that the filter found.
    ring: Option<(Hsla, Pixels)>,
    name: Option<(SharedString, Hsla, FontWeight)>,
}

struct Drawing {
    dots: Vec<Dot>,
    lines: Vec<(Point<Pixels>, Point<Pixels>)>,
    line: Hsla,
    /// From the one under the pointer.
    lit: Vec<(Point<Pixels>, Point<Pixels>)>,
    lit_line: Hsla,
}

impl GraphView {
    fn drawing(&self, bounds: Bounds<Pixels>, is_filtered: bool) -> Drawing {
        let (graph, theme, laid) = (&self.graph, &self.theme, self.laid(bounds));
        let folders = graph.folders(FOLDERS);
        let found: HashSet<usize> = self.found.iter().copied().collect();
        let (hovered, picked) = (self.hovered, self.stood_on());
        let beside = hovered.map(|it| self.beside(it)).unwrap_or_default();
        let places: Vec<_> = graph.nodes.iter().map(|it| laid.place(it.x, it.y)).collect();
        let names_all = self.sight.zoom > CLOSE || graph.nodes.len() <= FEW;
        let dot = |(at, node): (usize, &overterm_notes::graph::Node)| {
            let is_current = node.is_written && Some(&node.path) == self.current.as_ref();
            let is_hovered = hovered == Some(at);
            let is_found = found.contains(&at);
            let is_picked = picked == Some(at);
            let is_faded = hovered.is_some() && !is_hovered && !beside.contains(&at)
                || is_filtered && !is_found;
            let own = match node.folder() {
                "" => theme.text,
                folder => match folders.iter().position(|it| *it == folder) {
                    Some(at) => rgb(COLORS[at]).into(),
                    None => theme.text3,
                },
            };
            let ink = match is_current || is_hovered || is_picked {
                true => theme.accent_text,
                false => own.opacity(if is_faded { 0.2 } else { 0.75 }),
            };
            let ring = is_found.then(|| match is_picked {
                true => (theme.accent_text, px(2.0)),
                false => (theme.accent_text.opacity(0.6), px(1.0)),
            });
            let is_named =
                is_current || is_hovered || beside.contains(&at) || is_found || names_all;
            let name = is_named.then(|| {
                let ink = if is_faded { theme.text3.opacity(0.4) } else { theme.text };
                let is_strong = is_current || is_picked;
                let weight = if is_strong { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
                (SharedString::from(node.name().to_owned()), ink, weight)
            });
            let radius = radius(node);
            Dot { at: places[at], radius, ink, is_written: node.is_written, ring, name }
        };
        let is_lit = |&&(a, b): &&(usize, usize)| hovered.is_some_and(|it| it == a || it == b);
        let (lit, lines): (Vec<_>, Vec<_>) = graph.edges.iter().partition(is_lit);
        let ends = |all: Vec<&(usize, usize)>| {
            all.into_iter().map(|&(a, b)| (places[a], places[b])).collect()
        };
        Drawing {
            dots: graph.nodes.iter().enumerate().map(dot).collect(),
            lines: ends(lines),
            line: theme.text3.opacity(if is_filtered { 0.15 } else { 0.35 }),
            lit: ends(lit),
            lit_line: theme.accent_text.opacity(0.8),
        }
    }

    fn head(&self, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let says = self.title(cx).unwrap_or_else(|| GRAPH.name.to_owned());
        let small = || div().flex_none().text_size(px(10.5)).text_color(theme.text3);
        let count = match self.graph.nodes.len() {
            _ if self.is_laying() => Some("Drawing…".to_owned()),
            0 => None,
            count => Some(count.to_string()),
        };
        let count = count.map(|it| {
            small()
                .id("count")
                .debug_selector(|| "graph count".into())
                .child(it)
                .tooltip(tip("Notes in the graph", theme))
        });
        let fit = button("fit", Icon::FOCUS, px(20.0), "All of it in sight", theme)
            .on_click(cx.listener(|this, _, _, cx| this.fit(cx)));
        let close = button("close the graph", Icon::CLOSE, px(20.0), "Close", theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        panel_header(GRAPH.name, says, theme).children(count).child(fit).child(close)
    }

    /// One that is on or off.
    fn choice(
        &self,
        words: &'static str,
        says: &'static str,
        is_on: bool,
        change: fn(&mut crate::graph::Wants),
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        push(words, is_on, &self.theme)
            .debug_selector(move || format!("graph {words}"))
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .h(px(20.0))
            .text_size(px(11.0))
            .tooltip(tip(says, &self.theme))
            .on_click(cx.listener(move |this, _, _, cx| this.want(change, cx)))
    }

    fn choices(&self, cx: &Context<Self>) -> Div {
        let wants = self.wants;
        let which = [
            self.choice(
                "This Note",
                "The note in front and what it is linked with",
                !wants.is_whole,
                |it| it.is_whole = false,
                cx,
            ),
            self.choice("Whole Vault", "Every note", wants.is_whole, |it| it.is_whole = true, cx),
        ];
        let more = if wants.is_whole {
            let says = "Also notes that link nothing and that nothing links";
            self.choice("Orphans", says, wants.unlinked, |it| it.unlinked = !it.unlinked, cx)
                .into_any_element()
        } else {
            const WORDS: [&str; FARTHEST] = ["1 link away", "2 links away", "3 links away"];
            let words = WORDS[wants.depth.clamp(1, FARTHEST) - 1];
            let next = |it: &mut crate::graph::Wants| it.depth = it.depth % FARTHEST + 1;
            let says = "How far from the note: press for one more, up to three";
            push(words, false, &self.theme)
                .debug_selector(|| "graph depth".into())
                .h(px(20.0))
                .text_size(px(11.0))
                .tooltip(tip(says, &self.theme))
                .on_click(cx.listener(move |this, _, _, cx| this.want(next, cx)))
                .into_any_element()
        };
        let says = "Also what links name and nobody has written yet";
        let unwritten =
            self.choice("Unwritten", says, wants.unwritten, |it| it.unwritten = !it.unwritten, cx);
        let row = div().flex().flex_none().flex_wrap().gap(px(4.0)).px(px(10.0)).pb(px(6.0));
        row.children(which).child(more).child(unwritten)
    }

    fn finder(&self, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let is_typed = !self.query(cx).is_empty();
        let found = is_typed.then(|| {
            let words = match self.found.len() {
                0 => "None".to_owned(),
                count => format!("{count} found"),
            };
            div()
                .id("found")
                .role(Role::Status)
                .aria_label(words.clone())
                .flex_none()
                .text_color(theme.text3)
                .child(words)
        });
        let field = div()
            .id("find a note")
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let is_down = match event.keystroke.key.as_str() {
                    _ if event.keystroke.modifiers.modified() => return,
                    "up" => false,
                    "down" => true,
                    _ => return,
                };
                this.step(is_down, cx);
                cx.stop_propagation();
            }))
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(24.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .bg(theme.icon)
            .text_size(px(11.5))
            .tooltip(tip("Find a note by name: ↑↓ go through what is found, ↩ opens it", theme))
            .child(icon(Icon::SEARCH, px(12.0), theme.text3))
            .child(div().flex_1().min_w_0().child(self.filter.clone()))
            .children(found);
        div().flex_none().px(px(10.0)).pb(px(6.0)).child(field)
    }

    /// Whose colour is whose.
    fn legend(&self) -> Option<impl IntoElement + use<>> {
        let theme = &self.theme;
        let folders = self.graph.folders(FOLDERS);
        if folders.is_empty() {
            return None;
        }
        let has_other = {
            let mut others = self.graph.nodes.iter().map(|it| it.folder());
            others.any(|it| !it.is_empty() && !folders.contains(&it))
        };
        let one = |name: &str, ink: Hsla| {
            let dot = div().flex_none().size(px(7.0)).rounded_full().bg(ink);
            let name = div().min_w_0().truncate().child(name.to_owned());
            div().flex().min_w_0().items_center().gap(px(4.0)).child(dot).child(name)
        };
        let words = format!("The folders’ colours: {}", folders.join(", "));
        let all = folders.iter().zip(COLORS).map(|(it, ink)| one(it, rgb(ink).into()));
        let all = all.chain(has_other.then(|| one("Other", theme.text3)));
        Some(
            div()
                .id("folders")
                .role(Role::Group)
                .aria_label(words)
                .flex()
                .flex_none()
                .flex_wrap()
                .gap_x(px(10.0))
                .gap_y(px(2.0))
                .px(px(10.0))
                .py(px(5.0))
                .text_size(px(10.5))
                .text_color(theme.text2)
                .children(all),
        )
    }

    /// The notes for who can't see them, each where it is drawn: the one in front first,
    /// what the filter found, then the most linked.
    fn spoken(&self, cx: &Context<Self>) -> Div {
        let laid = self.laid(Bounds::new(Point::default(), self.bounds.size));
        let order = self.graph.reading_order(self.current.as_deref(), &self.found, SPOKEN);
        let all = order.into_iter().map(|at| {
            let node = &self.graph.nodes[at];
            let around = radius(node) + px(4.0);
            let place = laid.place(node.x, node.y) - point(around, around);
            let it = div().id(("note", at)).aria_label(node.spoken()).absolute();
            let it = it.left(place.x).top(place.y).size(around * 2.0);
            if !node.is_written {
                return it.role(Role::Label);
            }
            let opens = cx.weak_entity();
            it.role(Role::Button).on_a11y_action(Action::Click, move |_, window, cx| {
                let _ = opens.update(cx, |it, cx| it.open(at, window, cx));
            })
        });
        div().absolute().inset_0().children(all)
    }

    fn picture(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let is_filtered = !self.query(cx).is_empty();
        let paint = canvas(
            move |bounds, window, cx| {
                view.update(cx, |this, cx| {
                    if this.bounds != bounds {
                        this.bounds = bounds;
                        // What is told of them is where they are drawn.
                        cx.on_next_frame(window, |_, _, cx| cx.notify());
                    }
                    this.drawing(bounds, is_filtered)
                })
            },
            |bounds, drawing, window, cx| draw(drawing, bounds, window, cx),
        );
        let says = match self.current.is_some() || self.wants.is_whole {
            _ if !self.graph.nodes.is_empty() || self.is_laying() => None,
            false => Some("Open a note to see what it is linked with"),
            true => Some("No notes yet"),
        };
        let says = says.map(|words| {
            let words = div().text_size(px(12.0)).text_color(self.theme.text3).child(words);
            div().absolute().inset_0().flex().items_center().justify_center().child(words)
        });
        div()
            .id("graph")
            .debug_selector(|| "graph".into())
            .role(Role::Group)
            .aria_label("Notes graph")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when(self.hovered.is_some(), |it| it.cursor(CursorStyle::PointingHand))
            .child(paint.size_full())
            .child(self.spoken(cx))
            .children(says)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    // The keyboard stays where it is.
                    window.prevent_default();
                    this.drag = Some((event.position, this.sight.moved));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(Self::pointed))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::let_go))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
                if !is_over && this.hovered.take().is_some() {
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let down = match event.delta {
                    ScrollDelta::Pixels(by) => f32::from(by.y),
                    ScrollDelta::Lines(by) => by.y * 20.0,
                };
                this.zoom((down * 0.004).exp(), event.position, cx);
                cx.stop_propagation();
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                this.zoom(1.0 + event.delta.max(-0.9), event.position, cx);
            }))
    }

    fn pointed(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Let go of over something else, which this wasn't told.
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
        }
        if let Some((from, moved)) = self.drag {
            self.sight.moved = moved + (event.position - from);
            return cx.notify();
        }
        let hovered = self.node_at(event.position);
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.notify();
        }
    }

    fn let_go(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((from, moved)) = self.drag.take() else { return };
        let away = event.position - from;
        if f32::from(away.x).hypot(away.y.into()) > STILL {
            return;
        }
        // What the hand trembled is no drag.
        self.sight.moved = moved;
        if let Some(at) = self.node_at(event.position) {
            self.open(at, window, cx);
        }
        cx.notify();
    }
}

impl Render for GraphView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(self.theme.text)
            .child(self.head(cx))
            .child(self.choices(cx))
            .child(self.finder(cx))
            .child(self.picture(cx))
            .children(self.legend())
    }
}

fn draw(drawing: Drawing, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    for (lines, ink, wide) in
        [(&drawing.lines, drawing.line, 0.8), (&drawing.lit, drawing.lit_line, 1.4)]
    {
        let mut path = PathBuilder::stroke(px(wide));
        for (from, to) in lines {
            path.move_to(*from);
            path.line_to(*to);
        }
        if !lines.is_empty()
            && let Ok(path) = path.build()
        {
            window.paint_path(path, ink);
        }
    }
    let sight = bounds.dilate(px(80.0));
    for dot in drawing.dots.iter().filter(|it| sight.contains(&it.at)) {
        let mut round = |radius: Pixels, ground: Hsla, wide: Pixels, edge: Hsla| {
            let place = Bounds::centered_at(dot.at, size(radius * 2.0, radius * 2.0));
            let edge_style = gpui::BorderStyle::default();
            window.paint_quad(quad(place, radius, ground, wide, edge, edge_style));
        };
        let none = gpui::transparent_black();
        match dot.is_written {
            true => round(dot.radius, dot.ink, px(0.0), none),
            false => round(dot.radius, none, px(1.2), dot.ink),
        }
        if let Some((ink, wide)) = dot.ring {
            round(dot.radius + px(3.0), none, wide, ink);
        }
        let Some((name, ink, weight)) = &dot.name else { continue };
        // A name is the disk's, and a line is a line.
        let name = name.replace(|it: char| it.is_control(), " ");
        let mut font = window.text_style().font();
        font.weight = *weight;
        let run = TextRun {
            len: name.len(),
            font,
            color: *ink,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(name.into(), NAME, &[run], None);
        let at = point(dot.at.x - line.width() / 2.0, dot.at.y + dot.radius + px(2.0));
        let _ = line.paint(at, LINE, TextAlign::Left, None, window, cx);
    }
}
