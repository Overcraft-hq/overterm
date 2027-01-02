//! The graph at the right of the window: the note in front and what it is linked with, or
//! the whole vault, of the vault that the panel shows. What is in it and where each note
//! stands is the core's (`overterm_notes::graph`), laid out off the interface's thread; here
//! is what the person chose of it, looks for and points at. `graph_view` draws it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyView, App, Bounds, Context, Entity, FocusHandle, Focusable as _, Pixels, Point, Size,
    Subscription, Task, WeakEntity, Window, point, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_notes::graph::{Graph, Node, Shown as Of};
use overterm_notes::index::Index;
use overterm_text::Cancel;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

use crate::book::{Book, lets_go};
use crate::panel::{NotesPanel, Shown};

pub static GRAPH: About = About {
    id: "notes-graph",
    name: "Graph View",
    icon: Icon::GRAPH,
    key: Some(("alt-cmd-k", "ctrl-shift-x k")),
    stands: Stands::Right,
    commands: &[],
};

/// Links away from the note in front, at most.
pub(crate) const FARTHEST: usize = 3;
/// Folders with a colour of their own.
pub(crate) const FOLDERS: usize = 7;
const ZOOMS: (f32, f32) = (0.2, 8.0);
/// A graph of a few notes isn't drawn larger than this.
const LARGEST: f32 = 2.5;
/// Around the outermost, in the graph's own measure.
const AROUND: f32 = 30.0;

/// The graph as a window has it.
#[derive(Clone)]
pub struct GraphPanel(pub(crate) Entity<GraphView>);

impl GraphPanel {
    /// Of the vault that `notes` shows.
    pub fn new(notes: &NotesPanel, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let (notes, workspace) = (notes.0.clone(), cx.weak_entity());
        Self(cx.new(|cx| GraphView::new(notes, workspace, window, cx)))
    }
}

impl Panel for GraphPanel {
    fn about(&self) -> &'static About {
        &GRAPH
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    /// What is typed looks for a note.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).filter.focus_handle(cx)
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.file.clone_from(&front.file);
            it.lay_out(cx);
        });
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            let selection = theme.accent.opacity(0.4);
            let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
            it.filter.update(cx, |it, _| it.colors = colors);
            cx.notify();
        });
    }
}

/// Which notes are in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wants {
    /// The whole vault, not the note in front.
    pub is_whole: bool,
    /// Links away from the note in front.
    pub depth: usize,
    /// Of the whole vault, also the notes without a link.
    pub unlinked: bool,
    pub unwritten: bool,
}

/// What a graph was made of.
struct From {
    index: Arc<Index>,
    wants: Wants,
    center: Option<String>,
}

/// How it is looked at: 1 has all of it in sight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sight {
    pub zoom: f32,
    pub moved: Point<Pixels>,
}

impl Default for Sight {
    fn default() -> Self {
        Self { zoom: 1.0, moved: Point::default() }
    }
}

/// The graph's own measure onto the view's.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Laid {
    middle: (f32, f32),
    scale: f32,
    /// Where the graph's middle is.
    at: Point<Pixels>,
}

impl Laid {
    pub fn place(&self, x: f64, y: f64) -> Point<Pixels> {
        let away = point(x as f32 - self.middle.0, y as f32 - self.middle.1);
        self.at + point(px(away.x * self.scale), px(away.y * self.scale))
    }
}

pub(crate) fn radius(node: &Node) -> Pixels {
    px(3.5 + node.links.min(20) as f32 * 0.6)
}

pub(crate) struct GraphView {
    notes: Entity<Shown>,
    workspace: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub filter: Entity<Field>,
    is_shown: bool,
    /// The file in front.
    file: Option<PathBuf>,
    book: Option<(Entity<Book>, Subscription)>,
    pub wants: Wants,
    pub graph: Arc<Graph>,
    from: Option<From>,
    laying: Option<(Task<()>, Cancel)>,
    /// The note in front, when it is one of the vault's.
    pub current: Option<String>,
    /// What the filter finds, the best first, and which of them is stood on.
    pub found: Vec<usize>,
    pub picked: usize,
    pub sight: Sight,
    /// Where the pointer took it, and where it was then.
    pub drag: Option<(Point<Pixels>, Point<Pixels>)>,
    pub hovered: Option<usize>,
    /// Where it was drawn last.
    pub bounds: Bounds<Pixels>,
    _hears: Vec<Subscription>,
}

impl GraphView {
    fn new(
        notes: Entity<Shown>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Find a note", cx));
        lets_go(cx, |this| this.book.as_ref().map(|it| it.0.clone()));
        let hears = vec![
            cx.observe(&notes, |this, _, cx| this.choose_book(cx)),
            here::subscribe(&filter, window, cx, Self::filter_said),
        ];
        Self {
            notes,
            workspace,
            theme: ChromeTheme::default(),
            filter,
            is_shown: false,
            file: None,
            book: None,
            wants: Wants { is_whole: false, depth: 1, unlinked: true, unwritten: false },
            graph: Arc::default(),
            from: None,
            laying: None,
            current: None,
            found: Vec::new(),
            picked: 0,
            sight: Sight::default(),
            drag: None,
            hovered: None,
            bounds: Bounds::default(),
            _hears: hears,
        }
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        self.choose_book(cx);
        if !shown {
            self.stop();
        }
    }

    pub fn close(&self, window: &Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(GRAPH.id, window, cx));
        });
    }

    /// The vault that the panel shows, read while the graph is on screen.
    fn choose_book(&mut self, cx: &mut Context<Self>) {
        let wanted = self.notes.read(cx).book().filter(|_| self.is_shown);
        if self.book.as_ref().map(|it| &it.0) == wanted.as_ref() {
            return;
        }
        let id = cx.entity_id();
        if let Some((before, _)) = self.book.take() {
            before.update(cx, |it, cx| it.show(id, false, cx));
        }
        if let Some(book) = wanted {
            let hears = cx.observe(&book, |this, _, cx| this.lay_out(cx));
            book.update(cx, |it, cx| it.show(id, true, cx));
            self.book = Some((book, hears));
        }
        self.lay_out(cx);
    }

    /// The vault's name, for its head.
    pub fn title(&self, cx: &App) -> Option<String> {
        self.book.as_ref().map(|it| it.0.read(cx).title())
    }

    pub fn is_laying(&self) -> bool {
        self.laying.is_some()
    }

    fn stop(&mut self) {
        if let Some((_, cancel)) = self.laying.take() {
            cancel.cancel();
        }
        self.from = None;
    }

    pub fn want(&mut self, change: impl FnOnce(&mut Wants), cx: &mut Context<Self>) {
        change(&mut self.wants);
        self.sight = Sight::default();
        self.lay_out(cx);
    }

    /// Anew where the vault, what is wanted of it or the note in front is another. The one
    /// that is being laid out for before is given up: a whole vault's is a lot of work.
    fn lay_out(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let book = self.book.as_ref().map(|it| it.0.read(cx));
        let Some(book) = book.filter(|it| it.tree.is_some()) else {
            self.stop();
            self.current = None;
            return self.take(Graph::default(), cx);
        };
        let index = book.index.clone();
        let current = self.file.as_ref().and_then(|it| book.path_of(it));
        self.current = current.filter(|it| index.note(it).is_some());
        let center = self.current.clone().filter(|_| !self.wants.is_whole);
        let is_same = self.from.as_ref().is_some_and(|it| {
            Arc::ptr_eq(&it.index, &index) && it.wants == self.wants && it.center == center
        });
        if is_same {
            return;
        }
        self.stop();
        let wants = self.wants;
        self.from = Some(From { index: index.clone(), wants, center: center.clone() });
        if center.is_none() && !wants.is_whole {
            return self.take(Graph::default(), cx);
        }
        let cancel = Cancel::default();
        let (stops, before) = (cancel.clone(), self.graph.clone());
        let made = cx.background_executor().spawn(async move {
            let around = center.as_deref().map(|it| (it, wants.depth));
            let of = Of { around, unlinked: wants.unlinked, unwritten: wants.unwritten };
            let mut graph = Graph::new(&index, &of);
            // Saved words change no link: it stays as it stands.
            if is_alike(&graph, &before) {
                return None;
            }
            graph.lay_out(&stops).then_some(graph)
        });
        let task = cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.laying = None;
                match made {
                    Some(graph) => this.take(graph, cx),
                    None => cx.notify(),
                }
            });
        });
        self.laying = Some((task, cancel));
    }

    fn take(&mut self, graph: Graph, cx: &mut Context<Self>) {
        self.graph = Arc::new(graph);
        (self.hovered, self.drag) = (None, None);
        self.find(cx);
    }

    // Looking.

    /// The graph where it is drawn, as it is looked at.
    pub fn laid(&self, bounds: Bounds<Pixels>) -> Laid {
        let mut nodes = self.graph.nodes.iter().map(|it| (it.x as f32, it.y as f32));
        let first = nodes.next().unwrap_or_default();
        let ends = nodes.fold([first.0, first.1, first.0, first.1], |all, (x, y)| {
            [all[0].min(x), all[1].min(y), all[2].max(x), all[3].max(y)]
        });
        let wide = ends[2] - ends[0] + AROUND * 2.0;
        let high = ends[3] - ends[1] + AROUND * 2.0;
        let Size { width, height } = bounds.size.map(f32::from);
        let whole = (width / wide).min(height / high).clamp(0.0, LARGEST);
        Laid {
            middle: ((ends[0] + ends[2]) / 2.0, (ends[1] + ends[3]) / 2.0),
            scale: whole * self.sight.zoom,
            at: bounds.center() + self.sight.moved,
        }
    }

    /// The one that the pointer is on, or next to.
    pub fn node_at(&self, at: Point<Pixels>) -> Option<usize> {
        let laid = self.laid(self.bounds);
        let near = self.graph.nodes.iter().enumerate().filter_map(|(number, node)| {
            let away = laid.place(node.x, node.y) - at;
            let away = f32::from(away.x).hypot(away.y.into());
            (away <= f32::from(radius(node)) + 6.0).then_some((away, number))
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|it| it.1)
    }

    /// Closer, or farther, with what is under `at` staying there.
    pub fn zoom(&mut self, by: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let before = self.sight.zoom;
        self.sight.zoom = (before * by).clamp(ZOOMS.0, ZOOMS.1);
        let by = self.sight.zoom / before;
        let from = at - self.bounds.center();
        self.sight.moved = from - (from - self.sight.moved) * by;
        self.hovered = self.node_at(at);
        cx.notify();
    }

    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.sight = Sight::default();
        cx.notify();
    }

    /// Has the middle of these in the view's.
    fn center_on(&mut self, nodes: &[usize]) {
        let Some((x, y)) = self.graph.middle(nodes) else { return };
        self.sight.moved = Point::default();
        self.sight.moved = self.bounds.center() - self.laid(self.bounds).place(x, y);
    }

    // The filter.

    fn filter_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                self.find(cx);
                self.center_on(&self.found.clone());
            }
            FieldEvent::Entered(_) => {
                if let Some(at) = self.stood_on() {
                    self.open(at, window, cx);
                }
            }
            FieldEvent::Escaped if field.read(cx).text().is_empty() => self.close(window, cx),
            FieldEvent::Escaped => {
                field.update(cx, |it, cx| it.set_text("", cx));
                self.find(cx);
            }
            event => {
                let _ = self.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
            }
        }
    }

    pub fn query<'a>(&self, cx: &'a App) -> &'a str {
        self.filter.read(cx).text().trim()
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        self.found = self.graph.find(self.query(cx));
        self.picked = 0;
        cx.notify();
    }

    pub fn stood_on(&self) -> Option<usize> {
        self.found.get(self.picked).copied()
    }

    /// To the next that the filter found, or the one before, round and round.
    pub fn step(&mut self, is_down: bool, cx: &mut Context<Self>) {
        let count = self.found.len();
        if count == 0 {
            return;
        }
        self.picked = (self.picked + if is_down { 1 } else { count - 1 }) % count;
        self.center_on(&[self.found[self.picked]]);
        cx.notify();
    }

    /// The note, in the window. One that isn't written yet has no file.
    pub fn open(&self, node: usize, window: &Window, cx: &mut Context<Self>) {
        if let Some(node) = self.graph.nodes.get(node).filter(|it| it.is_written) {
            let path = node.path.clone();
            self.notes.update(cx, |it, cx| it.open(&path, window, cx));
        }
    }

    pub fn beside(&self, node: usize) -> HashSet<usize> {
        let other = |&(a, b): &(usize, usize)| match node {
            _ if a == node => Some(b),
            _ if b == node => Some(a),
            _ => None,
        };
        self.graph.edges.iter().filter_map(other).collect()
    }
}

/// The same notes with the same links, wherever they stand.
fn is_alike(a: &Graph, b: &Graph) -> bool {
    let is_same = |(a, b): (&Node, &Node)| {
        (&a.path, a.is_written, a.links) == (&b.path, b.is_written, b.links)
    };
    a.nodes.len() == b.nodes.len()
        && a.edges == b.edges
        && a.nodes.iter().zip(&b.nodes).all(is_same)
}
