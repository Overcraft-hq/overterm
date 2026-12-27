//! A model in its pane: the tools over it, the drawing, the list of its
//! parts, and what is known of it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Bounds, Context, CursorStyle, Entity, FocusHandle, MouseButton, PathBuilder, Pixels, Point,
    Rgba, Role, ScrollStrategy, SharedString, Stateful, Subscription, Toggled,
    UniformListScrollHandle, Window, anchored, canvas, deferred, div, point, prelude::*, px,
    uniform_list,
};
use overterm_model3d::{Up, grouped};

use super::draw::FRAMES;
use super::{Camera, Renderer, Scene, Style, View, Viewing};
use crate::bitmap::Bitmap;
use crate::keys::{self, *};
use crate::look::{HEADING, Look, control, line, menu, menu_item, note, rule, tick, toolbar};
use crate::pointer::{Gesture, Moved, Pointer, area};
use crate::surface::{Draws, Laid, Step, Surface};

/// Narrower than this, a view has no room for the list of its parts.
const ROOM: Pixels = px(420.);
const ROW: Pixels = px(26.);

pub(crate) struct ModelView {
    name: SharedString,
    viewing: Viewing,
    surface: Entity<Surface<Drawer>>,
    pointer: Pointer,
    look: Look,
    focus: FocusHandle,
    list: UniformListScrollHandle,
    /// The part that was pressed last, in the drawing or in the list.
    chosen: Option<usize>,
    /// The part a menu is open for, and where.
    menu: Option<(usize, Point<Pixels>)>,
    /// How wide all of it was laid out.
    width: Rc<RefCell<Pixels>>,
    _laid: Subscription,
}

impl ModelView {
    pub fn new(
        name: SharedString,
        scene: Arc<Scene>,
        bytes: u64,
        look: Look,
        focus: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface = cx.new(|cx| Surface::new(Drawer::default(), cx));
        let laid = cx.subscribe(&surface, |view: &mut Self, surface, Laid::Out, cx| {
            let size = surface.read(cx).bounds().size;
            if view.viewing.set_aspect(f64::from(size.width / size.height)) {
                cx.notify();
            }
        });
        Self {
            name,
            viewing: Viewing::new(scene, bytes),
            surface,
            pointer: Pointer::default(),
            look,
            focus,
            list: UniformListScrollHandle::new(),
            chosen: None,
            menu: None,
            width: Rc::default(),
            _laid: laid,
        }
    }

    /// The file was written again.
    pub fn replace(&mut self, scene: Arc<Scene>, bytes: u64, cx: &mut Context<Self>) {
        self.viewing.replace(scene, bytes);
        (self.menu, self.chosen) = (None, None);
        cx.notify();
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    /// What a check asks.
    #[cfg(test)]
    pub fn viewing(&mut self) -> &mut Viewing {
        &mut self.viewing
    }

    #[cfg(any(test, feature = "diagnose"))]
    pub fn surface(&self) -> &Entity<Surface<Drawer>> {
        &self.surface
    }

    fn change(&mut self, change: impl FnOnce(&mut Viewing), cx: &mut Context<Self>) {
        change(&mut self.viewing);
        self.menu = None;
        cx.notify();
    }

    /// The drawing's height, by which a drag is measured.
    fn height(&self, cx: &Context<Self>) -> f64 {
        f64::from(self.surface.read(cx).bounds().size.height)
    }

    /// By a key: a twelfth of the height, which is a turn of 15°.
    fn turn(&mut self, x: f64, y: f64, cx: &mut Context<Self>) {
        let height = self.height(cx);
        let by = height / 12.0;
        self.change(|viewing| viewing.orbit(x * by, y * by, height), cx);
    }

    /// The view goes, so the model comes the other way.
    fn go(&mut self, x: f64, y: f64, cx: &mut Context<Self>) {
        let height = self.height(cx);
        let by = height / 12.0;
        self.change(|viewing| viewing.pan(x * by, y * by, height), cx);
    }

    fn press_part(&mut self, part: usize, alone: bool, cx: &mut Context<Self>) {
        self.chosen = Some(part);
        let act = if alone { Viewing::show_only } else { Viewing::toggle_part };
        self.change(|viewing| act(viewing, part), cx);
    }

    fn view_button(&self, view: View, now: Option<View>, cx: &Context<Self>) -> impl IntoElement {
        let key = View::ALL.iter().position(|one| *one == view).unwrap_or_default();
        control(view.title(), view.title())
            .help(format!("Look at it {} ({key})", view.words()))
            .on(now == Some(view))
            .press(
                &self.look,
                cx.listener(move |this, _, _, cx| {
                    this.change(|viewing| viewing.look(view), cx);
                }),
            )
    }

    /// One that is on or off.
    fn toggle(
        &self,
        title: &'static str,
        is_on: bool,
        help: &'static str,
        act: fn(&mut Viewing),
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let press = cx.listener(move |this: &mut Self, _, _, cx| this.change(act, cx));
        control(title, title).help(help).on(is_on).press(&self.look, press)
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (viewing, look) = (&self.viewing, &self.look);
        let now = viewing.camera.view();
        let is_flat = viewing.camera.is_orthographic;
        let parts = viewing.scene.parts.len();
        toolbar(look, "Model")
            .child(
                control("Fit", "Fit")
                    .help("Fit it to the view (F)")
                    .press(look, cx.listener(|this, _, _, cx| this.change(Viewing::fit, cx))),
            )
            .children(View::ALL.map(|view| self.view_button(view, now, cx)))
            .child(rule(look))
            .child(self.toggle(
                "Edges",
                viewing.is_edged(),
                "Its outline over its faces (E)",
                Viewing::toggle_edges,
                cx,
            ))
            .child(self.toggle(
                "Wireframe",
                viewing.wireframe,
                "Its triangles' lines alone (W)",
                |viewing| viewing.wireframe = !viewing.wireframe,
                cx,
            ))
            .child(self.toggle(
                "Grid",
                viewing.grid,
                "The ground's grid (G)",
                |viewing| viewing.grid = !viewing.grid,
                cx,
            ))
            .child(
                control("projection", if is_flat { "Orthographic" } else { "Perspective" })
                    .help(if is_flat {
                        "Orthographic: parallel edges stay parallel. Press for perspective (O)"
                    } else {
                        "Perspective: nearer is larger. Press for orthographic (O)"
                    })
                    .press(
                        look,
                        cx.listener(|this, _, _, cx| this.change(Viewing::toggle_projection, cx)),
                    ),
            )
            .child(div().flex_1())
            .when(parts > 1, |tools| {
                tools.child(
                    control("parts", format!("{} Parts", grouped(parts)))
                        .help("Its parts, to hide and show (L)")
                        .on(viewing.shows_parts)
                        .press(
                            look,
                            cx.listener(|this, _, _, cx| {
                                this.change(
                                    |viewing| viewing.shows_parts = !viewing.shows_parts,
                                    cx,
                                );
                            }),
                        ),
                )
            })
    }

    fn drawing(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cursor = if self.pointer.is_dragging() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        };
        div()
            .id("model")
            .role(Role::Image)
            .aria_label(self.viewing.spoken(&self.name))
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .child(self.surface.clone())
            .child(self.axes())
            .child(area(cx.entity(), cursor))
    }

    /// Which way the file's own axes point now.
    fn axes(&self) -> impl IntoElement {
        let (up, camera, look) = (self.viewing.scene.up, self.viewing.camera, self.look);
        let ends = axes(up, &camera);
        const REACH: f32 = 22.0;
        let lines = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                for (axis, [x, y]) in ends {
                    let way = point(px(x * REACH * 0.8), px(-y * REACH * 0.8));
                    let mut path = PathBuilder::stroke(px(1.5));
                    path.move_to(bounds.center());
                    path.line_to(bounds.center() + way);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, look.axes[axis]);
                    }
                }
            },
        );
        div()
            .absolute()
            .left(px(12.))
            .bottom(px(12.))
            .size(px(60.))
            .text_size(px(10.))
            .line_height(px(12.))
            .font_weight(HEADING)
            .text_color(look.text.blend(look.dim.opacity(0.4)))
            .child(lines.absolute().size_full())
            .children(ends.map(|(axis, [x, y])| {
                div()
                    .absolute()
                    .left(px(30.0 + x * (REACH + 2.0) - 6.0))
                    .top(px(30.0 - y * (REACH + 2.0) - 6.0))
                    .size(px(12.))
                    .text_center()
                    .child(["X", "Y", "Z"][axis])
            }))
    }

    fn parts(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let show_all = control("Show All", "Show All")
            .press(look, cx.listener(|this, _, _, cx| this.change(Viewing::show_all, cx)));
        let rows = uniform_list(
            "rows",
            self.viewing.scene.parts.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.map(|part| this.row(part, cx)).collect::<Vec<_>>()
            }),
        );
        div()
            .id("parts-list")
            .role(Role::List)
            .aria_label("Parts")
            .flex_none()
            .w(width)
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(look.border)
            .text_size(px(12.))
            .line_height(px(18.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(28.))
                    .pl(px(12.))
                    .pr(px(6.))
                    .child(div().flex_1().font_weight(HEADING).text_color(look.dim).child("Parts"))
                    .when(self.viewing.has_hidden(), |head| head.child(show_all)),
            )
            .child(rows.track_scroll(&self.list).flex_1())
    }

    fn row(&self, part: usize, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let look = self.look;
        let of = &self.viewing.scene.parts[part];
        let is_shown = !self.viewing.hidden[part];
        let is_chosen = self.chosen == Some(part);
        let help = format!(
            "{}: {} triangles. Click to {}, {}-click for it alone",
            of.name,
            grouped(of.triangles),
            if is_shown { "hide" } else { "show" },
            if cfg!(target_os = "macos") { "⌥" } else { "Alt" },
        );
        div()
            .id(("part", part))
            .role(Role::ListItem)
            .aria_label(of.name.clone())
            .aria_toggled(if is_shown { Toggled::True } else { Toggled::False })
            .aria_description(help.clone())
            .tooltip(crate::look::hint(help.into(), look))
            .flex()
            .items_center()
            .gap(px(8.))
            .h(ROW)
            .px(px(12.))
            .cursor_pointer()
            .when(is_chosen, |row| row.bg(look.selection))
            .when(!is_chosen, |row| row.hover(move |style| style.bg(look.text.opacity(0.07))))
            .text_color(if is_shown { look.text } else { look.dim })
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.press_part(part, event.modifiers().alt, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    (this.menu, this.chosen) = (Some((part, event.position)), Some(part));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(tick(&look, is_shown))
            .child(div().min_w_0().flex_1().truncate().child(of.name.clone()))
    }

    fn part_menu(
        &self,
        part: usize,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_shown = !self.viewing.hidden[part];
        let item = |title, act: fn(&mut Viewing, usize)| {
            menu_item(&self.look, title).on_click(cx.listener(move |this, _, _, cx| {
                this.change(|viewing| act(viewing, part), cx);
            }))
        };
        let menu = menu(&self.look)
            .aria_label("Part")
            .child(item(if is_shown { "Hide" } else { "Show" }, Viewing::toggle_part))
            .child(item("Show Only This", |viewing, part| {
                viewing.show_all();
                viewing.show_only(part);
            }))
            .child(item("Show All", |viewing, _| viewing.show_all()))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }));
        deferred(anchored().position(at).snap_to_window().child(menu))
    }

    fn act<A: gpui::Action>(
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |this, _: &A, _, cx| act(this, cx))
    }
}

/// The axes of a file as they stand in the picture, the furthest first: which
/// one, and where its end is, to the right and up.
fn axes(up: Up, camera: &Camera) -> [(usize, [f32; 2]); 3] {
    let stands = match up {
        Up::Z => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        Up::Y => [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
    };
    let of = camera.axes();
    let seen = |way: [f64; 3]| {
        let along = |axis: [f64; 3]| (0..3).map(|at| axis[at] * way[at]).sum::<f64>() as f32;
        [along(of.right), along(of.up), along(of.back)]
    };
    let mut ends = [0, 1, 2].map(|axis| (axis, seen(stands[axis])));
    ends.sort_by(|a, b| a.1[2].total_cmp(&b.1[2]));
    ends.map(|(axis, [x, y, _])| (axis, [x, y]))
}

impl Moved for ModelView {
    fn pointer(&mut self) -> &mut Pointer {
        &mut self.pointer
    }

    fn gesture(
        &mut self,
        gesture: Gesture,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let height = f64::from(bounds.size.height);
        // From the middle, in halves of the height.
        let place = |at: Point<Pixels>| {
            let off = at - bounds.center();
            [f64::from(off.x) / height * 2.0, -f64::from(off.y) / height * 2.0]
        };
        let by = |by: Point<Pixels>| (f64::from(by.x), f64::from(by.y));
        match gesture {
            Gesture::Press => {
                window.focus(&self.focus, cx);
                self.change(|_| {}, cx);
            }
            Gesture::Click(at) => {
                let part = self.viewing.part_at(place(at));
                self.chosen = part.filter(|_| self.viewing.scene.parts.len() > 1);
                if let Some(part) = self.chosen {
                    self.list.scroll_to_item(part, ScrollStrategy::Center);
                }
                cx.notify();
            }
            Gesture::DoubleClick => self.change(Viewing::fit, cx),
            Gesture::Drag(drag) => {
                let (x, y) = by(drag);
                self.change(|viewing| viewing.orbit(x, y, height), cx);
            }
            Gesture::Move(drag) => {
                let (x, y) = by(drag);
                self.change(|viewing| viewing.pan(x, y, height), cx);
            }
            Gesture::Zoom(factor, at) => {
                self.change(|viewing| viewing.zoom(factor, place(at)), cx);
            }
        }
    }
}

impl Render for ModelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ground = Rgba::from(self.look.background);
        let ground = [ground.r, ground.g, ground.b].map(|part| (part * 255.0).round() as u8);
        let scenery = Scenery {
            scene: Arc::clone(&self.viewing.scene),
            camera: self.viewing.camera,
            style: self.viewing.style(ground, self.look.is_dark(), window.scale_factor()),
        };
        self.surface.update(cx, |surface, _| surface.show(scenery));

        let width = *self.width.borrow();
        let has_list =
            self.viewing.scene.parts.len() > 1 && self.viewing.shows_parts && width >= ROOM;
        let laid = Rc::clone(&self.width);
        let view = cx.entity_id();
        let measure = canvas(
            move |bounds, window, cx| {
                // Drawn again where the list comes or goes by it.
                let before = laid.replace(bounds.size.width);
                if before != bounds.size.width {
                    window.on_next_frame(move |_, cx| cx.notify(view));
                    let _ = cx;
                }
            },
            |_, (), _, _| {},
        );
        let notes: Vec<_> = self.viewing.scene.notes.iter().enumerate().collect();
        div()
            .key_context(keys::MODEL)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(Self::act::<Fit>(|this, cx| this.change(Viewing::fit, cx), cx))
            .on_action(Self::act::<Isometric>(
                |this, cx| this.change(|viewing| viewing.look(View::Isometric), cx),
                cx,
            ))
            .on_action(Self::act::<Front>(
                |this, cx| this.change(|viewing| viewing.look(View::Front), cx),
                cx,
            ))
            .on_action(Self::act::<Top>(
                |this, cx| this.change(|viewing| viewing.look(View::Top), cx),
                cx,
            ))
            .on_action(Self::act::<Right>(
                |this, cx| this.change(|viewing| viewing.look(View::Right), cx),
                cx,
            ))
            .on_action(Self::act::<ToggleEdges>(
                |this, cx| this.change(Viewing::toggle_edges, cx),
                cx,
            ))
            .on_action(Self::act::<ToggleWireframe>(
                |this, cx| this.change(|viewing| viewing.wireframe = !viewing.wireframe, cx),
                cx,
            ))
            .on_action(Self::act::<ToggleGrid>(
                |this, cx| this.change(|viewing| viewing.grid = !viewing.grid, cx),
                cx,
            ))
            .on_action(Self::act::<ToggleProjection>(
                |this, cx| this.change(Viewing::toggle_projection, cx),
                cx,
            ))
            .on_action(Self::act::<ToggleParts>(
                |this, cx| this.change(|viewing| viewing.shows_parts = !viewing.shows_parts, cx),
                cx,
            ))
            .on_action(Self::act::<ZoomIn>(
                |this, cx| this.change(|viewing| viewing.zoom(1.25, [0.0; 2]), cx),
                cx,
            ))
            .on_action(Self::act::<ZoomOut>(
                |this, cx| this.change(|viewing| viewing.zoom(0.8, [0.0; 2]), cx),
                cx,
            ))
            .on_action(Self::act::<TurnLeft>(|this, cx| this.turn(-1.0, 0.0, cx), cx))
            .on_action(Self::act::<TurnRight>(|this, cx| this.turn(1.0, 0.0, cx), cx))
            .on_action(Self::act::<TurnUp>(|this, cx| this.turn(0.0, -1.0, cx), cx))
            .on_action(Self::act::<TurnDown>(|this, cx| this.turn(0.0, 1.0, cx), cx))
            .on_action(Self::act::<MoveLeft>(|this, cx| this.go(1.0, 0.0, cx), cx))
            .on_action(Self::act::<MoveRight>(|this, cx| this.go(-1.0, 0.0, cx), cx))
            .on_action(Self::act::<MoveUp>(|this, cx| this.go(0.0, 1.0, cx), cx))
            .on_action(Self::act::<MoveDown>(|this, cx| this.go(0.0, -1.0, cx), cx))
            .child(self.tools(cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(measure.absolute().size_full())
                    .child(self.drawing(cx))
                    .when(has_list, |row| row.child(self.parts((width * 0.36).min(px(240.)), cx))),
            )
            .children(
                notes.into_iter().map(|(at, words)| note(&self.look, ("note", at), words, false)),
            )
            .child(line(&self.look, self.viewing.line()))
            .children(self.menu.map(|(part, at)| self.part_menu(part, at, cx)))
    }
}

/// A scene, from where it is seen, and how it is drawn.
#[derive(Clone)]
pub(crate) struct Scenery {
    scene: Arc<Scene>,
    camera: Camera,
    style: Style,
}

impl PartialEq for Scenery {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.scene, &other.scene)
            && self.camera == other.camera
            && self.style == other.style
    }
}

/// Draws models, apart from the interface.
#[derive(Default)]
pub(crate) struct Drawer(Renderer);

/// A picture of so few frames is worth being seen already.
const FIRST: usize = 4;

impl Draws for Drawer {
    type View = Scenery;

    fn frame(&mut self, view: &Scenery, size: (usize, usize), share: f32) -> Bitmap {
        let style = Style { scale: (view.style.scale * share).max(1.0), ..view.style.clone() };
        self.0.frame(&view.scene, &view.camera, &style, size)
    }

    fn refine(&mut self, view: &Scenery, size: (usize, usize), step: usize, _: bool) -> Step {
        self.0.refine(&view.scene, &view.camera, &view.style, size, step == 0);
        match step + 1 {
            FRAMES => {
                let picture = self.0.picture(size);
                self.0.rest();
                Step::Last(Some(picture))
            }
            FIRST => Step::More(Some(self.0.picture(size))),
            _ => Step::More(None),
        }
    }
}
