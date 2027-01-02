//! A picture as large as its view, drawn apart from the interface: while it
//! moves, one frame after another, always of the newest there is to see; once
//! it rests, better and better.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::channel::mpsc;
use futures::{FutureExt as _, StreamExt as _, select_biased};
use gpui::{
    App, AsyncApp, Bounds, Context, Corners, EventEmitter, Pixels, RenderImage, Task, WeakEntity,
    Window, canvas, prelude::*,
};

use crate::bitmap::Bitmap;

/// Draws one kind of thing. It is handed from thread to thread, and keeps
/// what it needs for the next frame.
pub(crate) trait Draws: Send + 'static {
    /// All there is to know to draw one picture.
    type View: Clone + PartialEq + Send + Sync + 'static;

    /// At once, for something that moves. `share` is how much of each of the
    /// view's sides the picture has: a line is thinner by as much.
    fn frame(&mut self, view: &Self::View, size: (usize, usize), share: f32) -> Bitmap;

    /// A step towards the best there is, from 0. `is_whole` says that the last
    /// frame had all the view's pixels already.
    fn refine(
        &mut self,
        view: &Self::View,
        size: (usize, usize),
        step: usize,
        is_whole: bool,
    ) -> Step;
}

pub(crate) enum Step {
    More(Option<Bitmap>),
    Last(Option<Bitmap>),
}

/// The most a side may have, in pixels.
const MOST: f32 = 8192.0;

/// So long after the last movement it is taken to rest.
const REST: Duration = Duration::from_millis(90);

/// A frame that takes longer than this is drawn with fewer pixels next time.
const SLOW: Duration = Duration::from_millis(24);
/// With this to spare, with more.
const FAST: Duration = Duration::from_millis(13);
/// The fewest of a side's pixels.
const COARSEST: f32 = 0.4;

/// How much of each side's pixels the next frame has, after one that took so
/// long.
fn next_share(share: f32, took: Duration) -> f32 {
    if took > SLOW {
        // Half the pixels take half the time, or more: a large model's corners
        // are the same however small the picture.
        let by = (SLOW.as_secs_f32() / took.as_secs_f32()).sqrt().clamp(0.7, 0.95);
        (share * by).max(COARSEST)
    } else if took < FAST {
        (share * 1.1).min(1.0)
    } else {
        share
    }
}

pub(crate) struct Surface<D: Draws> {
    view: Option<D::View>,
    size: (usize, usize),
    bounds: Bounds<Pixels>,
    share: f32,
    shown: Option<Arc<RenderImage>>,
    /// Not shown any more: the window lets go of them when it draws the next.
    gone: Vec<Arc<RenderImage>>,
    wake: mpsc::UnboundedSender<()>,
    _work: Task<()>,
    #[cfg(any(test, feature = "diagnose"))]
    pub(crate) seen: Seen,
}

/// What a check asks.
#[cfg(any(test, feature = "diagnose"))]
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub frames: usize,
    /// How long each frame took to draw, newest last.
    pub took: Vec<Duration>,
    pub is_at_rest: bool,
    pub share: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Laid {
    /// It has another size now, in the interface's pixels.
    Out,
}

impl<D: Draws> EventEmitter<Laid> for Surface<D> {}

impl<D: Draws> Surface<D> {
    pub fn new(draws: D, cx: &mut Context<Self>) -> Self {
        let (wake, woken) = mpsc::unbounded();
        cx.on_release(|surface, cx| {
            for image in surface.gone.drain(..).chain(surface.shown.take()) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self {
            view: None,
            size: (0, 0),
            bounds: Bounds::default(),
            share: 1.0,
            shown: None,
            gone: Vec::new(),
            wake,
            _work: cx.spawn(async move |surface, cx| work(draws, woken, surface, cx).await),
            #[cfg(any(test, feature = "diagnose"))]
            seen: Seen::default(),
        }
    }

    /// The window has it no more; what is shown is another's to show.
    pub fn leave_window(&mut self, window: &mut Window) {
        for image in self.gone.drain(..).chain(self.shown.clone()) {
            let _ = window.drop_image(image);
        }
    }

    pub fn show(&mut self, view: D::View) {
        if self.view.as_ref() != Some(&view) {
            self.view = Some(view);
            self.wake();
        }
    }

    fn wake(&mut self) {
        #[cfg(any(test, feature = "diagnose"))]
        {
            self.seen.is_at_rest = false;
        }
        let _ = self.wake.unbounded_send(());
    }

    /// Where it was drawn last.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    fn laid_out(&mut self, bounds: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        if bounds.size != self.bounds.size {
            cx.emit(Laid::Out);
        }
        self.bounds = bounds;
        let size = [bounds.size.width, bounds.size.height]
            .map(|side| (f32::from(side) * scale).round().clamp(0.0, MOST) as usize);
        if self.size != size.into() {
            self.size = size.into();
            self.wake();
        }
    }

    fn put(&mut self, picture: Bitmap, cx: &mut Context<Self>) {
        self.gone.extend(self.shown.take());
        self.shown = image(picture);
        cx.notify();
    }
}

/// As GPUI takes it.
pub(crate) fn image(picture: Bitmap) -> Option<Arc<RenderImage>> {
    let (width, height) = (picture.width as u32, picture.height as u32);
    let buffer = image::RgbaImage::from_raw(width, height, picture.bgra)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

async fn work<D: Draws>(
    mut draws: D,
    mut woken: mpsc::UnboundedReceiver<()>,
    surface: WeakEntity<Surface<D>>,
    cx: &mut AsyncApp,
) {
    let mut is_asked = false;
    loop {
        if !is_asked && woken.next().await.is_none() {
            return;
        }
        while woken.try_recv().is_ok() {}
        is_asked = false;
        let Ok(asked) = surface.read_with(cx, |surface, _| {
            let is_empty = surface.size.0 == 0 || surface.size.1 == 0;
            surface
                .view
                .clone()
                .filter(|_| !is_empty)
                .map(|view| (view, surface.size, surface.share))
        }) else {
            return;
        };
        let Some((view, size, share)) = asked else { continue };
        let coarse = [size.0, size.1].map(|side| ((side as f32 * share).round() as usize).max(1));
        let (picture, took);
        let view = Arc::new(view);
        (draws, picture, took) = {
            let view = Arc::clone(&view);
            let started = cx.background_executor().spawn(async move {
                let started = Instant::now();
                let picture = draws.frame(&view, coarse.into(), share);
                (draws, picture, started.elapsed())
            });
            started.await
        };
        let is_there = surface.update(cx, |surface, cx| {
            surface.share = next_share(share, took);
            #[cfg(any(test, feature = "diagnose"))]
            {
                surface.seen.frames += 1;
                surface.seen.took.push(took);
                surface.seen.share = share;
            }
            surface.put(picture, cx);
        });
        if is_there.is_err() {
            return;
        }
        // A finger that rests for a moment goes on in the next.
        select_biased! {
            next = woken.next() => match next {
                Some(()) => { is_asked = true; continue },
                None => return,
            },
            () = cx.background_executor().timer(REST).fuse() => {}
        }
        for step in 0.. {
            if woken.try_recv().is_ok() {
                is_asked = true;
                break;
            }
            let answer;
            (draws, answer) = {
                let view = Arc::clone(&view);
                let refined = cx.background_executor().spawn(async move {
                    let answer = draws.refine(&view, size, step, share == 1.0);
                    (draws, answer)
                });
                refined.await
            };
            let (picture, is_last) = match answer {
                Step::More(picture) => (picture, false),
                Step::Last(picture) => (picture, true),
            };
            let is_there = surface.update(cx, |surface, cx| {
                if let Some(picture) = picture {
                    surface.put(picture, cx);
                }
                #[cfg(any(test, feature = "diagnose"))]
                {
                    surface.seen.is_at_rest = is_last;
                }
            });
            if is_there.is_err() {
                return;
            }
            if is_last {
                break;
            }
        }
    }
}

impl<D: Draws> Render for Surface<D> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.gone.drain(..) {
            let _ = window.drop_image(image);
        }
        let surface = cx.entity();
        canvas(
            move |bounds, window: &mut Window, cx: &mut App| {
                let scale = window.scale_factor();
                surface.update(cx, |surface, cx| {
                    surface.laid_out(bounds, scale, cx);
                    surface.shown.clone()
                })
            },
            |bounds, shown, window, _| {
                if let Some(image) = shown {
                    let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
                }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_picture_loses_pixels_and_a_fast_one_has_them_back() {
        let ms = Duration::from_millis;
        assert_eq!(next_share(1.0, ms(16)), 1.0);
        assert_eq!(next_share(1.0, ms(5)), 1.0);
        let coarser = next_share(1.0, ms(48));
        assert!((0.70..0.72).contains(&coarser), "{coarser}");
        let mut share = 1.0;
        for _ in 0..20 {
            share = next_share(share, ms(200));
        }
        assert_eq!(share, COARSEST);
        for _ in 0..20 {
            share = next_share(share, ms(4));
        }
        assert_eq!(share, 1.0);
    }
}
