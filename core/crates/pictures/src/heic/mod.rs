//! HEIC, by macOS' own decoder: no other has a licence we can ship. The file
//! is taken apart here, by ImageIO; what it holds is video, which goes to the
//! system's decoder, a service in a process of its own. That one way out stays
//! open (`Way::VideoDecoder`). For the libraries behind it to work in a closed
//! process they have to be loaded before: [`prepare`].

#![allow(unsafe_code, reason = "ImageIO's calls are the system's")]

use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect,
    CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_image_io::{
    CGImageSource, kCGImagePropertyOrientation, kCGImagePropertyPixelHeight,
    kCGImagePropertyPixelWidth, kCGImageSourceCreateThumbnailFromImageAlways,
    kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceShouldCache,
    kCGImageSourceThumbnailMaxPixelSize,
};

use crate::bitmap::Bitmap;
use crate::decode::{DAMAGED, Picture, Result, SIDE, check_size};

/// Loads all that reading one needs, by reading one: ours, of 64 × 64 pixels.
/// Should that fail, so will the file, and says so.
pub(crate) fn prepare() {
    let _ = read(include_bytes!("small.heic"));
}

pub(crate) fn read(bytes: &[u8]) -> Result<Picture> {
    let damaged = || DAMAGED.to_owned();
    let data = CFData::from_bytes(bytes);
    // SAFETY: no options are given, whose types could be wrong.
    let source = unsafe { CGImageSource::with_data(&data, None) }.ok_or_else(damaged)?;
    // It knows many kinds; this is to read one.
    // SAFETY: a question to a source that lives.
    let kind = unsafe { source.r#type() }.ok_or_else(damaged)?.to_string();
    if !kind.starts_with("public.hei") {
        return Err(damaged());
    }
    // SAFETY: as above, and a picture's properties are a dictionary with
    // texts as its keys.
    let (index, about) = unsafe {
        let index = source.primary_image_index();
        let about = source.properties_at_index(index, None).ok_or_else(damaged)?;
        (index, CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(about))
    };
    let number = |key: &CFString| {
        let number = about.get(key)?.downcast::<CFNumber>().ok()?.as_i64()?;
        u32::try_from(number).ok()
    };
    // SAFETY: names the library keeps for as long as the program runs.
    let (width, height, orientation) = unsafe {
        let [width, height] = [kCGImagePropertyPixelWidth, kCGImagePropertyPixelHeight].map(number);
        (width, height, number(kCGImagePropertyOrientation))
    };
    let (width, height) = (width.ok_or_else(damaged)?, height.ok_or_else(damaged)?);
    check_size(width, height)?;
    // As EXIF counts: from the fifth on it lies on its side.
    let size = match orientation {
        Some(5..=8) => (height, width),
        _ => (width, height),
    };
    let image = shown(&source, index, width.max(height).min(SIDE)).ok_or_else(damaged)?;
    let bitmap = in_screen_colors(&image).ok_or_else(damaged)?;
    // Where the decoder can't be reached, the image is there and empty.
    if bitmap.rgba.iter().all(|pixel| pixel[3] == 0) {
        return Err(damaged());
    }
    Ok(Picture { bitmap, size, does_move: false, note: None })
}

/// Turned the way it is meant, and no larger than `side`: a "thumbnail", made
/// of the picture itself and not of the small one that may lie beside it.
fn shown(source: &CGImageSource, index: usize, side: u32) -> Option<CFRetained<CGImage>> {
    let yes: &CFType = CFBoolean::new(true).as_ref();
    let no: &CFType = CFBoolean::new(false).as_ref();
    let side = CFNumber::new_i64(side.into());
    // SAFETY: names the library keeps for as long as the program runs.
    let names = unsafe {
        [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceShouldCache,
            kCGImageSourceThumbnailMaxPixelSize,
        ]
    };
    let options = CFDictionary::from_slices(&names, &[yes, yes, no, (*side).as_ref()]);
    // SAFETY: each of the options has the type its name asks for.
    unsafe { source.thumbnail_at_index(index, Some(options.as_ref())) }
}

fn in_screen_colors(image: &CGImage) -> Option<Bitmap> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    if width == 0 || height == 0 || width.max(height) > SIDE as usize {
        return None;
    }
    let mut rgba = vec![[0; 4]; width * height];
    // SAFETY: a name the library keeps for as long as the program runs.
    let colors = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let form = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
    // SAFETY: the pixels are as many as it says, of four bytes each, and
    // outlive the context, which is dropped with this function's end.
    let context = unsafe {
        let pixels = rgba.as_mut_ptr().cast();
        CGBitmapContextCreate(pixels, width, height, 8, width * 4, Some(&colors), form)
    }?;
    let whole = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
    CGContext::draw_image(Some(&context), whole, Some(image));
    drop(context);
    Some(Bitmap::new(width, height, rgba))
}
