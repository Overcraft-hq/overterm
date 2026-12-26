#![allow(unsafe_code, reason = "the font manager is a C interface")]

use objc2_core_foundation::{CFData, CFDictionary, CFError, CFNumber, CFRetained, CFString};
use objc2_core_graphics::{CGDataProvider, CGFont};
use std::ptr::NonNull;

/// A file's font for this process, from the program's own memory: no file is
/// written, and no other program sees it. It has the weight the file opens
/// with, and each of `weights` as a font of the same family beside it; the
/// system finds a file's other weights by itself only for one on disk.
pub fn register(file: &'static [u8], weights: &[i32]) -> Result<(), String> {
    let data = CFData::from_static_bytes(file);
    let font = CGDataProvider::with_cf_data(Some(&data))
        .and_then(|provider| CGFont::with_data_provider(&provider))
        .ok_or("the system can't read the font")?;
    add(&font)?;
    for &weight in weights {
        let axis = CFString::from_static_str("Weight");
        let weight = CFNumber::new_i32(weight);
        let place = CFDictionary::from_slices(&[&*axis], &[&*weight]);
        // SAFETY: an axis by its name, and a number for it.
        let font =
            unsafe { CGFont::new_copy_with_variations(Some(&font), Some(place.as_opaque())) };
        let font = font.ok_or("the font has no such weight")?;
        add(&font)?;
    }
    Ok(())
}

fn add(font: &CGFont) -> Result<(), String> {
    let mut error: *mut CFError = std::ptr::null_mut();
    // What Apple has in its place takes files, or refuses fonts from memory.
    #[allow(deprecated)]
    // SAFETY: `error` is a place for a pointer.
    let added = unsafe { objc2_core_text::CTFontManagerRegisterGraphicsFont(font, &raw mut error) };
    // SAFETY: an error is the caller's to release.
    let error = NonNull::new(error).map(|error| unsafe { CFRetained::from_raw(error) });
    match error {
        _ if added => Ok(()),
        Some(error) => Err(error.to_string()),
        None => Err("the system refused the font".to_owned()),
    }
}
