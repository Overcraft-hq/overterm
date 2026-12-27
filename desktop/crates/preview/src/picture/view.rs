//! A picture in its pane: the tools over it, the picture, and what is known
//! of it.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use gpui::{
    Bounds, Context, CursorStyle, Entity, FocusHandle, Pixels as Px, Point, Rgba, Role,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};
use overterm_pictures::{Moves, Playing, Reader};

use super::Picture;
use super::draw::{Drawer, Shown};
use super::pixels::Pixels;
use super::place::Place;
use crate::keys::{self, *};
use crate::look::{Look, control, line, rule, toolbar};
use crate::pointer::{Gesture, Moved, Pointer, area};
use crate::surface::{Laid, Surface};

/// How long is waited for a frame that isn't made yet.
const SOON: Duration = Duration::from_millis(4);

pub(crate) struct PictureView {
    name: SharedString,
    pixels: Arc<Pixels>,
    /// None under a page, whose pane says what it is.
    line: Option<SharedString>,
    is_page: bool,
    place: Place,
    surface: Entity<Surface<Drawer>>,
    pointer: Pointer,
    look: Look,
    focus: FocusHandle,
    /// Plays it.
    reader: Reader,
    moves: Option<Moves>,
    /// What is left of it, while it is held or plays: a picture and how long
    /// it stands.
    frames: Option<Rc<Playing<(Pixels, Duration)>>>,
    playing: Option<Task<()>>,
    /// When it was hidden.
    was_playing: bool,
    _laid: Subscription,
}

impl PictureView {
    pub fn new(
        name: SharedString,
        picture: Picture,
        reader: Reader,
        look: Look,
        focus: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface = cx.new(|cx| Surface::new(Drawer, cx));
        let laid = cx.subscribe(&surface, |view: &mut Self, surface, Laid::Out, cx| {
            let size = surface.read(cx).bounds().size;
            view.place.set_view([f64::from(size.width), f64::from(size.height)]);
            cx.notify();
        });
        let mut view = Self {
            name,
            place: Place::new(picture.size),
            line: said(&picture),
            is_page: picture.is_page,
            pixels: picture.pixels,
            surface,
            pointer: Pointer::default(),
            look,
            focus,
            reader,
            moves: picture.moves,
            frames: None,
            playing: None,
            was_playing: false,
            _laid: laid,
        };
        view.play(cx);
        view
    }

    /// The file was written again.
    pub fn replace(&mut self, picture: Picture, cx: &mut Context<Self>) {
        let was_held = self.moves.is_some() && self.playing.is_none() && self.frames.is_some();
        self.line = said(&picture);
        self.place.set_size(picture.size);
        self.pixels = picture.pixels;
        self.moves = picture.moves;
        (self.frames, self.playing) = (None, None);
        if !was_held {
            self.play(cx);
        }
        cx.notify();
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    // Of the tests only the pictures of whole panes ask, which Windows has not.
    #[cfg(any(all(test, unix), feature = "diagnose"))]
    pub fn surface(&self) -> &Entity<Surface<Drawer>> {
        &self.surface
    }

    #[cfg(test)]
    pub fn place(&mut self) -> &mut Place {
        &mut self.place
    }

    #[cfg(test)]
    pub fn pixels(&self) -> &Arc<Pixels> {
        &self.pixels
    }

    fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    /// From where it was held, or from the first frame.
    fn play(&mut self, cx: &mut Context<Self>) {
        let Some(moves) = &self.moves else { return };
        let start = || self.reader.play(moves, |frame| (Pixels::of(frame.bitmap), frame.lasts));
        let frames = Rc::clone(self.frames.get_or_insert_with(|| Rc::new(start())));
        self.playing = Some(cx.spawn(async move |view, cx| {
            loop {
                match frames.next() {
                    Ok((pixels, lasts)) => {
                        let shown = view.update(cx, |view, cx| {
                            view.pixels = Arc::new(pixels);
                            cx.notify();
                        });
                        if shown.is_err() {
                            return;
                        }
                        cx.background_executor().timer(lasts).await;
                    }
                    Err(TryRecvError::Empty) => cx.background_executor().timer(SOON).await,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            // As often as the file wanted; pressed again it begins again.
            let _ = view.update(cx, |view, cx| {
                (view.frames, view.playing) = (None, None);
                cx.notify();
            });
        }));
    }

    /// Nobody sees it: nothing moves, and it goes on from there.
    pub fn set_hidden(&mut self, is_hidden: bool, cx: &mut Context<Self>) {
        if is_hidden {
            self.was_playing = self.playing.take().is_some();
        } else if std::mem::take(&mut self.was_playing) {
            self.play(cx);
        }
    }

    fn toggle_playing(&mut self, cx: &mut Context<Self>) {
        if self.playing.take().is_none() {
            self.play(cx);
        }
        cx.notify();
    }

    fn change(&mut self, change: impl FnOnce(&mut Place), cx: &mut Context<Self>) {
        change(&mut self.place);
        cx.notify();
    }

    fn zoom(&mut self, factor: f64, cx: &mut Context<Self>) {
        let size = self.surface.read(cx).bounds().size;
        let middle = [f64::from(size.width) / 2.0, f64::from(size.height) / 2.0];
        self.change(|place| place.zoom(factor, middle), cx);
    }

    /// By a key: an eighth of the view, the picture the other way.
    fn go(&mut self, x: f64, y: f64, cx: &mut Context<Self>) {
        let size = self.surface.read(cx).bounds().size;
        let by = [x * f64::from(size.width) / 8.0, y * f64::from(size.height) / 8.0];
        self.change(|place| place.pan(by), cx);
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let is_actual = !self.place.is_fitted() && self.place.scale() == 1.0;
        toolbar(look, if self.is_page { "Page" } else { "Picture" })
            .child(
                control("Fit", "Fit")
                    .help("All of it, and never larger than it is (F)")
                    .on(self.place.is_fitted())
                    .press(look, cx.listener(|this, _, _, cx| this.change(Place::fit, cx))),
            )
            .child(
                control("Actual Size", "Actual Size")
                    .help("Each of its pixels as one of the window's (1)")
                    .on(is_actual)
                    .press(look, cx.listener(|this, _, _, cx| this.change(Place::actual_size, cx))),
            )
            .child(rule(look))
            .child(
                control("Zoom Out", "−")
                    .help("Zoom Out (-)")
                    .press(look, cx.listener(|this, _, _, cx| this.zoom(0.8, cx))),
            )
            .child(
                div()
                    .id("zoom")
                    .role(Role::Status)
                    .aria_label(self.place.words())
                    .min_w(px(40.))
                    .text_center()
                    .text_color(look.dim)
                    .child(self.place.words()),
            )
            .child(
                control("Zoom In", "+")
                    .help("Zoom In (+)")
                    .press(look, cx.listener(|this, _, _, cx| this.zoom(1.25, cx))),
            )
            .when(self.moves.is_some(), |tools| {
                let title = if self.is_playing() { "Pause" } else { "Play" };
                tools.child(rule(look)).child(
                    control("play", title)
                        .help(format!("{title} (Space)"))
                        .press(look, cx.listener(|this, _, _, cx| this.toggle_playing(cx))),
                )
            })
    }
}

/// "640 × 480 px — 12 KB", and what else there is to know.
fn said(picture: &Picture) -> Option<SharedString> {
    if picture.is_page {
        return None;
    }
    let (width, height) = picture.size;
    let mut line = format!("{width} × {height} px — {}", overterm_reader::size(picture.bytes));
    if let Some(note) = &picture.note {
        line = format!("{line} — {note}");
    }
    Some(line.into())
}

impl Moved for PictureView {
    fn pointer(&mut self) -> &mut Pointer {
        &mut self.pointer
    }

    fn gesture(
        &mut self,
        gesture: Gesture,
        bounds: Bounds<Px>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match gesture {
            Gesture::Press => window.focus(&self.focus, cx),
            Gesture::Click(_) => cx.notify(),
            Gesture::DoubleClick => self.change(Place::fit, cx),
            Gesture::Drag(by) | Gesture::Move(by) => {
                self.change(|place| place.pan([f64::from(by.x), f64::from(by.y)]), cx);
            }
            Gesture::Zoom(factor, at) => {
                let at: Point<Px> = at - bounds.origin;
                self.change(|place| place.zoom(factor, [f64::from(at.x), f64::from(at.y)]), cx);
            }
        }
    }
}

/// As the screen has it.
fn bytes(color: gpui::Hsla) -> [u8; 3] {
    let color = Rgba::from(color);
    [color.r, color.g, color.b].map(|part| (part * 255.0).round() as u8)
}

impl Render for PictureView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look;
        let over = |share: f32| bytes(look.background.blend(look.text.opacity(share)));
        let shown = Shown {
            pixels: Arc::clone(&self.pixels),
            place: self.place,
            ground: bytes(look.background),
            board: [over(0.10), over(0.20)],
            factor: window.scale_factor(),
        };
        self.surface.update(cx, |surface, _| surface.show(shown));
        let cursor = if self.pointer.is_dragging() {
            CursorStyle::ClosedHand
        } else if self.place.is_fitted() {
            CursorStyle::Arrow
        } else {
            CursorStyle::OpenHand
        };
        let [width, height] = self.place.size();
        let name = if self.is_page {
            format!("{}, its first page", self.name)
        } else {
            format!("{}, a picture of {width} × {height} pixels", self.name)
        };
        div()
            .key_context(keys::PICTURE)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &Fit, _, cx| this.change(Place::fit, cx)))
            .on_action(
                cx.listener(|this, _: &ActualSize, _, cx| this.change(Place::actual_size, cx)),
            )
            .on_action(cx.listener(|this, _: &TogglePlaying, _, cx| {
                if this.moves.is_some() {
                    this.toggle_playing(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(1.25, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(0.8, cx)))
            .on_action(cx.listener(|this, _: &MoveLeft, _, cx| this.go(1.0, 0.0, cx)))
            .on_action(cx.listener(|this, _: &MoveRight, _, cx| this.go(-1.0, 0.0, cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.go(0.0, 1.0, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.go(0.0, -1.0, cx)))
            .child(self.tools(cx))
            .child(
                div()
                    .id("picture")
                    .role(Role::Image)
                    .aria_label(name)
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.surface.clone())
                    .child(area(cx.entity(), cursor)),
            )
            .children(self.line.clone().map(|words| line(&look, words)))
    }
}
