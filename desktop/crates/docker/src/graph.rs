//! A compose project's Graph tab (Swift's `ComposeGraphView`, DOCK-N8): its
//! services in columns by what waits for what, the edges drawn under them —
//! from a waiting service's left side to its dependency's right, an
//! arrowhead there —; a node pressed opens its service's first container.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FontWeight, PathBuilder, Pixels, canvas, div, point,
    prelude::*, px,
};
use overterm_docker::compose::ComposeProject;
use overterm_docker::graph::{Graph, Kind};
use overterm_window::tip;

use crate::list::{dotted, tone_color};
use crate::page::DockerPage;
use crate::rows::{Name, Tone};

const WIDTH: f32 = 170.0;
const HEIGHT: f32 = 54.0;
const COLUMN_GAP: f32 = 64.0;
const ROW_GAP: f32 = 16.0;
const MARGIN: f32 = 16.0;

pub fn tone(kind: Kind) -> Tone {
    match kind {
        Kind::Good => Tone::Running,
        Kind::Pending => Tone::Waiting,
        Kind::Failed => Tone::Failed,
        Kind::Idle => Tone::Stopped,
    }
}

/// The graph's size, its margins in.
fn size(graph: &Graph) -> (f32, f32) {
    let (layers, rows) = (graph.layers() as f32, graph.rows() as f32);
    (
        MARGIN * 2.0 + layers * WIDTH + (layers - 1.0).max(0.0) * COLUMN_GAP,
        MARGIN * 2.0 + rows * HEIGHT + (rows - 1.0).max(0.0) * ROW_GAP,
    )
}

/// A node's top-left corner.
fn corner(layer: usize, row: usize) -> (f32, f32) {
    (MARGIN + layer as f32 * (WIDTH + COLUMN_GAP), MARGIN + row as f32 * (HEIGHT + ROW_GAP))
}

/// The edges, in the canvas's bounds.
fn paint_edges(graph: &Graph, bounds: Bounds<Pixels>, ink: gpui::Hsla, window: &mut gpui::Window) {
    let at = |name: &str| {
        graph.node(name).map(|it| {
            let (x, y) = corner(it.layer, it.row);
            (x, y + HEIGHT / 2.0)
        })
    };
    let (left, top) = (bounds.origin.x, bounds.origin.y);
    let place = |x: f32, y: f32| point(left + px(x), top + px(y));
    for edge in &graph.edges {
        let (Some(from), Some(to)) = (at(&edge.from), at(&edge.to)) else { continue };
        let start = (from.0, from.1);
        let end = (to.0 + WIDTH, to.1);
        let bend = ((start.0 - end.0).abs() / 2.0).max(24.0);
        let mut path = PathBuilder::stroke(px(1.2));
        path.move_to(place(start.0, start.1));
        path.cubic_bezier_to(
            place(end.0, end.1),
            place(start.0 - bend, start.1),
            place(end.0 + bend, end.1),
        );
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
        let mut head = PathBuilder::fill();
        head.move_to(place(end.0, end.1));
        head.line_to(place(end.0 + 7.0, end.1 - 4.0));
        head.line_to(place(end.0 + 7.0, end.1 + 4.0));
        head.close();
        if let Ok(head) = head.build() {
            window.paint_path(head, ink);
        }
    }
}

impl DockerPage {
    pub(crate) fn graph_of(&self, project: &ComposeProject, cx: &gpui::App) -> Graph {
        Graph::of(project, self.hub.read(cx).snapshot.published_host.as_deref())
    }

    pub(crate) fn graph_tab(&self, project: &ComposeProject, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let graph = self.graph_of(project, cx);
        if graph.nodes.is_empty() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(theme.text3)
                .child("No services.")
                .into_any_element();
        }
        let (width, height) = size(&graph);
        let ink = theme.text3;
        let edges = graph.clone();
        let mut nodes = Vec::new();
        for (at, node) in graph.nodes.iter().enumerate() {
            let container = project
                .services
                .iter()
                .find(|it| it.name == node.name)
                .and_then(|it| it.containers.iter().find(|it| !it.is_one_off()))
                .map(|it| it.id.clone());
            let (x, y) = corner(node.layer, node.row);
            let below =
                if node.ports.is_empty() { node.word.clone() } else { node.ports.join(", ") };
            let help = if node.ports.is_empty() {
                format!("{} — {}", node.name, node.word)
            } else {
                format!("{} — {} — {}", node.name, node.word, node.ports.join(", "))
            };
            let tone = tone(node.kind);
            let pressable = container.is_some();
            nodes.push(
                div()
                    .id(("docker graph node", at))
                    .role(Role::Button)
                    .aria_label(format!("{}, {}", node.name, node.word))
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(WIDTH))
                    .h(px(HEIGHT))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(4.0))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .bg(theme.row_selected)
                    .border_1()
                    .border_color(if tone == Tone::Stopped {
                        theme.border
                    } else {
                        tone_color(tone, &theme)
                    })
                    .when(pressable, |it| it.cursor_pointer().hover(|it| it.bg(theme.row_hovered)))
                    .child(
                        dotted(node.name.clone(), tone, theme.text, &theme)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(theme.text2)
                            .child(below),
                    )
                    .tooltip(tip(&help, &theme))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(id) = &container {
                            this.open_detail(Name::Container(id.clone()), cx);
                        }
                    })),
            );
        }
        div()
            .id("docker.project.graph")
            .size_full()
            .overflow_scroll()
            .child(
                div()
                    .relative()
                    .w(px(width))
                    .h(px(height))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| paint_edges(&edges, bounds, ink, window),
                        )
                        .absolute()
                        .left_0()
                        .top_0()
                        .w(px(width))
                        .h(px(height)),
                    )
                    .children(nodes),
            )
            .into_any_element()
    }
}
