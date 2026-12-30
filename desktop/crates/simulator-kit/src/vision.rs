//! Vision's text recognition (Swift's `ScreenshotOCR.recognize`): every line
//! of text in a picture, each its readings, best first — on this Mac, never
//! the network. Accurate, no language correction: tokens aren't words.
#![allow(unsafe_code, reason = "Vision is Objective-C")]

use std::ptr;

use objc2::msg_send;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSRange, NSRect, NSString};
use overterm_simulator::ocr::{CANDIDATES, Candidate, Failure};

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

/// `VNRequestTextRecognitionLevelAccurate`.
const ACCURATE: isize = 0;

fn rect(it: NSRect) -> [f64; 4] {
    [it.origin.x, it.origin.y, it.size.width, it.size.height]
}

/// What `error` says, or `fallback` where it is nil.
fn said(error: *mut AnyObject, fallback: &str) -> String {
    if error.is_null() {
        return fallback.to_owned();
    }
    // SAFETY: an `NSError` Vision gave back through its out pointer, alive
    // in the autorelease pool around the call; `localizedDescription` is
    // `@16@0:8`, an `NSString`.
    let words: Option<Retained<NSString>> = unsafe { msg_send![error, localizedDescription] };
    words.map_or_else(|| fallback.to_owned(), |it| it.to_string())
}

pub fn recognize(png: &[u8]) -> Result<Vec<Vec<Candidate<'static>>>, Failure> {
    autoreleasepool(|_| {
        let request_class = AnyClass::get(c"VNRecognizeTextRequest")
            .ok_or_else(|| Failure::Recognition("Vision has no text recognition here".into()))?;
        let handler_class = AnyClass::get(c"VNImageRequestHandler")
            .ok_or_else(|| Failure::Recognition("Vision can't read pictures here".into()))?;
        // SAFETY: `+new`, a request with its defaults.
        let request: Retained<AnyObject> = unsafe { msg_send![request_class, new] };
        // SAFETY: `v24@0:8q16` and `v20@0:8B16`, setters of the request.
        unsafe {
            let _: () = msg_send![&*request, setRecognitionLevel: ACCURATE];
            let _: () = msg_send![&*request, setUsesLanguageCorrection: Bool::NO];
        }
        let data = NSData::with_bytes(png);
        let options = NSDictionary::<NSString, AnyObject>::new();
        // SAFETY: `+alloc` then `initWithData:options:` (`@32@0:8@16@24`):
        // the picture's bytes, no options; a handler back.
        let handler: Option<Retained<AnyObject>> = unsafe {
            let allocated: Allocated<AnyObject> = msg_send![handler_class, alloc];
            msg_send![allocated, initWithData: &*data, options: &*options]
        };
        let handler = handler.ok_or(Failure::Unreadable)?;
        let requests = NSArray::from_retained_slice(std::slice::from_ref(&request));
        let mut error: *mut AnyObject = ptr::null_mut();
        // SAFETY: `B32@0:8@16^@24`: the requests and an error out pointer.
        let done: Bool =
            unsafe { msg_send![&*handler, performRequests: &*requests, error: &mut error] };
        if !done.as_bool() {
            return Err(Failure::Recognition(said(error, "Vision failed")));
        }
        // SAFETY: `@16@0:8`, an array of `VNRecognizedTextObservation`, or nil.
        let results: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![&*request, results] };
        let mut lines = Vec::new();
        for observation in results.iter().flat_map(|it| items(it)) {
            // SAFETY: `{CGRect=…}16@0:8`, the line's normalized box.
            let line: NSRect = unsafe { msg_send![&*observation, boundingBox] };
            // SAFETY: `@24@0:8Q16`, an array of `VNRecognizedText`.
            let top: Option<Retained<NSArray<AnyObject>>> =
                unsafe { msg_send![&*observation, topCandidates: CANDIDATES] };
            let mut readings = Vec::new();
            for text in top.iter().flat_map(|it| items(it)) {
                // SAFETY: `@16@0:8`, the reading's string.
                let string: Option<Retained<NSString>> = unsafe { msg_send![&*text, string] };
                let Some(string) = string else { continue };
                readings.push(Candidate {
                    text: string.to_string(),
                    line: rect(line),
                    boxed: Box::new(move |start, end| range_box(&text, start, end)),
                });
            }
            lines.push(readings);
        }
        Ok(lines)
    })
}

fn items(array: &NSArray<AnyObject>) -> Vec<Retained<AnyObject>> {
    (0..array.count()).map(|index| array.objectAtIndex(index)).collect()
}

/// Where `start..end` (UTF-16 units) of a reading is: Vision's
/// `boundingBoxForRange:error:`, normalized; none where it can't say.
fn range_box(text: &AnyObject, start: usize, end: usize) -> Option<[f64; 4]> {
    let range = NSRange::new(start, end.checked_sub(start)?);
    autoreleasepool(|_| {
        let mut error: *mut AnyObject = ptr::null_mut();
        // SAFETY: `@40@0:8{_NSRange=QQ}16^@32` on a `VNRecognizedText`: a
        // range inside its string, an error out pointer; a
        // `VNRectangleObservation` back, or nil.
        let observed: Option<Retained<AnyObject>> =
            unsafe { msg_send![text, boundingBoxForRange: range, error: &mut error] };
        // SAFETY: `{CGRect=…}16@0:8` on the observation.
        let it: NSRect = unsafe { msg_send![&*observed?, boundingBox] };
        Some(rect(it))
    })
}
