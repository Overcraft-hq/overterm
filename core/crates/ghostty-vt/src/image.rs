//! Images shown by the Kitty graphics protocol, and the PNGs among them.

use crate::keys::{self, Key};
use crate::raw::{get, guard};
use ghostty_vt_sys as sys;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, Once, PoisonError};

/// An image a program sent.
pub struct Image {
    pub id: u32,
    /// Changes with the pixels: with `id`, what a texture may be kept by.
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
}

/// By its names: the pixels are too many to compare, and may be gone.
impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        let names = |image: &Self| (image.id, image.generation, image.width, image.height);
        names(self) == names(other)
    }
}

impl Eq for Image {}

/// An image's pixels, four bytes each: red, green, blue, alpha (straight).
/// The terminal has its own, so these are for one taker: who draws them makes
/// a texture of them, and a second copy would stay as long as the frame.
pub struct Pixels(Mutex<Vec<u8>>);

impl Pixels {
    /// None when they were taken before.
    pub fn take(&self) -> Option<Vec<u8>> {
        let pixels = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        (!pixels.is_empty()).then_some(pixels)
    }
}

impl From<Vec<u8>> for Pixels {
    fn from(pixels: Vec<u8>) -> Self {
        Self(Mutex::new(pixels))
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image {} ({}x{})", self.id, self.width, self.height)
    }
}

/// An image, or a part of one, where it is drawn. It may reach out of the
/// viewport on any side: clip it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub image: Arc<Image>,
    pub layer: Layer,
    pub z: i32,
    /// The cell of its top left corner, and how far into it, in pixels.
    pub col: i32,
    pub row: i32,
    pub offset: (u32, u32),
    /// The size to draw it at, in pixels.
    pub size: (u32, u32),
    /// The part of the image to draw: x, y, width, height.
    pub source: (u32, u32, u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    BelowBackgrounds,
    BelowText,
    AboveText,
}

/// Reads the images on screen. Those that `before` has are the same again.
///
/// # Safety
/// `iterator` was filled from a finished render state, and `graphics` is the
/// terminal's that state is of, which is the caller's.
pub(crate) unsafe fn images(
    iterator: sys::GhosttyRenderStateImageIterator,
    graphics: sys::GhosttyKittyGraphics,
    before: &[Placement],
) -> Arc<[Placement]> {
    let mut found: Vec<Placement> = Vec::new();
    // SAFETY: the caller's word.
    while unsafe { sys::ghostty_render_state_image_iterator_next(iterator) } {
        // SAFETY: the iterator is on a placement.
        let int = |key: Key<i32>| unsafe { field(iterator, key) };
        // SAFETY: as above.
        let number = |key: Key<u32>| unsafe { field(iterator, key) };
        if int(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_PROTOCOL) != sys::GHOSTTY_IMAGE_PROTOCOL_KITTY
        {
            continue;
        }
        let id = number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_ID);
        // SAFETY: as above.
        let generation: u64 =
            unsafe { field(iterator, keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_GENERATION) };
        let known = found.iter().chain(before).map(|placement| &placement.image);
        let known =
            known.into_iter().find(|image| image.id == id && image.generation == generation);
        // SAFETY: the caller's graphics.
        let image = match known.cloned().or_else(|| unsafe { copy(graphics, id, generation) }) {
            Some(image) => image,
            None => continue,
        };
        found.push(Placement {
            image,
            layer: match int(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_LAYER) {
                sys::GHOSTTY_RENDER_STATE_IMAGE_LAYER_BELOW_BACKGROUND => Layer::BelowBackgrounds,
                sys::GHOSTTY_RENDER_STATE_IMAGE_LAYER_BELOW_TEXT => Layer::BelowText,
                _ => Layer::AboveText,
            },
            z: int(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_Z),
            col: int(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_COL),
            row: int(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_ROW),
            offset: (
                number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_CELL_OFFSET_X),
                number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_CELL_OFFSET_Y),
            ),
            size: (
                number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_PIXEL_WIDTH),
                number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_PIXEL_HEIGHT),
            ),
            source: (
                number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_X),
                number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_Y),
                number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_WIDTH),
                number(keys::GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_HEIGHT),
            ),
        });
    }
    found.sort_by_key(|placement| (placement.layer, placement.z));
    found.into()
}

/// # Safety
/// `iterator` is on a placement.
unsafe fn field<T: Default>(iterator: sys::GhosttyRenderStateImageIterator, key: Key<T>) -> T {
    let mut value = T::default();
    // SAFETY: the caller's word.
    unsafe { get(sys::ghostty_render_state_image_get, iterator, key, &mut value) };
    value
}

/// Copies an image out of the terminal, as RGBA.
///
/// # Safety
/// `graphics` is a live terminal's, which is the caller's.
unsafe fn copy(
    graphics: sys::GhosttyKittyGraphics,
    id: u32,
    generation: u64,
) -> Option<Arc<Image>> {
    let (mut width, mut height, mut format) = (0_u32, 0_u32, -1);
    let mut data: *const u8 = std::ptr::null();
    let mut length = 0_usize;
    // SAFETY: the caller's word; out types as the headers say; the bytes stay
    // until the terminal changes, which the caller keeps from happening.
    let data = unsafe {
        let image = sys::ghostty_kitty_graphics_image(graphics, id);
        if image.is_null() {
            return None;
        }
        let call = sys::ghostty_kitty_graphics_image_get;
        get(call, image, keys::GHOSTTY_KITTY_IMAGE_DATA_WIDTH, &mut width);
        get(call, image, keys::GHOSTTY_KITTY_IMAGE_DATA_HEIGHT, &mut height);
        get(call, image, keys::GHOSTTY_KITTY_IMAGE_DATA_FORMAT, &mut format);
        get(call, image, keys::GHOSTTY_KITTY_IMAGE_DATA_DATA_PTR, &mut data);
        get(call, image, keys::GHOSTTY_KITTY_IMAGE_DATA_DATA_LEN, &mut length);
        if data.is_null() {
            return None;
        }
        std::slice::from_raw_parts(data, length)
    };
    let channels = match format {
        sys::GHOSTTY_KITTY_IMAGE_FORMAT_RGB => Channels::Rgb,
        sys::GHOSTTY_KITTY_IMAGE_FORMAT_RGBA => Channels::Rgba,
        sys::GHOSTTY_KITTY_IMAGE_FORMAT_GRAY_ALPHA => Channels::GrayAlpha,
        sys::GHOSTTY_KITTY_IMAGE_FORMAT_GRAY => Channels::Gray,
        _ => return None,
    };
    let pixels = rgba(data, channels);
    let expected = u64::from(width) * u64::from(height) * 4;
    (pixels.len() as u64 == expected)
        .then(|| Arc::new(Image { id, generation, width, height, pixels: pixels.into() }))
}

enum Channels {
    Gray,
    GrayAlpha,
    Rgb,
    Rgba,
}

fn rgba(data: &[u8], channels: Channels) -> Vec<u8> {
    match channels {
        Channels::Rgba => data.to_vec(),
        Channels::Rgb => {
            data.as_chunks::<3>().0.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect()
        }
        Channels::Gray => data.iter().flat_map(|&gray| [gray, gray, gray, 255]).collect(),
        Channels::GrayAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|[gray, alpha]| [*gray, *gray, *gray, *alpha])
            .collect(),
    }
}

/// Teaches the library to read PNGs; it has no decoder of its own. Once for
/// the process, as that setting is.
pub(crate) fn decode_png() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let decode: sys::GhosttySysDecodePngFn = Some(on_png);
        let decode = decode.map_or(std::ptr::null(), |decode| decode as *const c_void);
        // SAFETY: a function of the type this option takes, passed as it is.
        unsafe { sys::ghostty_sys_set(sys::GHOSTTY_SYS_OPT_DECODE_PNG, decode) };
    });
}

/// The most pixels a PNG may unfold to: the protocol's own limit is 10,000 a
/// side, and a few hundred bytes can claim that.
const MOST_PIXELS: u64 = 50_000_000;

fn png(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let limits = png::Limits { bytes: MOST_PIXELS as usize * 4 };
    let mut decoder = png::Decoder::new_with_limits(std::io::Cursor::new(data), limits);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = reader.info().size();
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    let channels = match info.color_type {
        png::ColorType::Grayscale => Channels::Gray,
        png::ColorType::GrayscaleAlpha => Channels::GrayAlpha,
        png::ColorType::Rgb => Channels::Rgb,
        png::ColorType::Rgba => Channels::Rgba,
        png::ColorType::Indexed => return None,
    };
    Some((width, height, rgba(&pixels, channels)))
}

unsafe extern "C" fn on_png(
    _: *mut c_void,
    allocator: *const sys::GhosttyAllocator,
    data: *const u8,
    length: usize,
    out: *mut sys::GhosttySysImage,
) -> bool {
    guard(false, || {
        if data.is_null() {
            return false;
        }
        // SAFETY: the library lends the bytes for the callback.
        let data = unsafe { std::slice::from_raw_parts(data, length) };
        let Some((width, height, pixels)) = png(data) else { return false };
        // SAFETY: the library's allocator makes room for all the pixels, or
        // says it won't; the library frees what `out` names.
        unsafe {
            let room = sys::ghostty_alloc(allocator, pixels.len());
            if room.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), room, pixels.len());
            *out = sys::GhosttySysImage { width, height, data: room, data_len: pixels.len() };
        }
        true
    })
}
