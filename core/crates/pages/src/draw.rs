//! A part of a page as pixels.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt as _;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};

/// The most a side of one picture has, and of all its pixels: 64 MB.
pub const SIDE: u32 = 8192;
pub const MOST: u32 = 16 << 20;

/// What is to be drawn: `scale` pixels for each point of the page, and of that
/// the part from `left` and `top` on, `width` × `height` pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub page: u32,
    pub scale: f32,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    /// Neither nothing nor more than there is memory for.
    pub(crate) fn is_sound(&self) -> bool {
        let is_side = |side: u32| (1..=SIDE).contains(&side);
        is_side(self.width)
            && is_side(self.height)
            && self.width * self.height <= MOST
            && self.scale.is_finite()
            && (0.0..=1000.0).contains(&self.scale)
    }
}

/// Blue, green, red and alpha a pixel, the first row on top; on white paper,
/// so nothing shows through.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
}

/// Without the pixels.
impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} × {})", self.width, self.height)
    }
}

pub(crate) fn draw<'a>(
    page: &'a Page<'a>,
    area: &Area,
    cache: &RenderCache<'a>,
    settings: &InterpreterSettings,
) -> Picture {
    let side = |side: u32| u16::try_from(side).unwrap_or(1);
    let mut context = RenderContext::new(side(area.width), side(area.height));
    let place = Affine::translate((-f64::from(area.left), -f64::from(area.top)))
        * Affine::scale(area.scale.into())
        * page.initial_transform(true).to_kurbo();
    render_into(page, cache, settings, &RenderSettings::default(), &mut context, place);
    context.flush();
    let mut pixels = Pixmap::new(context.width(), context.height());
    let paper = RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() };
    context.render_with(&mut pixels, &mut Resources::default(), paper);
    let mut bgra = pixels.data_as_u8_slice().to_vec();
    for [red, _, blue, _] in bgra.as_chunks_mut::<4>().0 {
        std::mem::swap(red, blue);
    }
    Picture { width: area.width as usize, height: area.height as usize, bgra }
}
