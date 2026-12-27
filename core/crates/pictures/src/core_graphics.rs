//! Pictures as macOS has them, for whoever gets one from the system.

#![allow(unsafe_code, reason = "Core Graphics' calls are the system's")]

use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};

use crate::bitmap::Bitmap;
use crate::decode::SIDE;

/// The same in our own pixels and the screen's colours; none for one that is
/// empty or larger than [`SIDE`].
pub fn pixels(image: &CGImage) -> Option<Bitmap> {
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
