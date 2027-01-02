//! The first page of a document as macOS' Quick Look draws it. Neither the file
//! nor any code that could take it apart comes into this program: an extension
//! of the system's does it, in a process that may not reach a network or the
//! home folder, and what comes back is pixels. How that was measured is in
//! `docs/rust.md`.

#![allow(unsafe_code, reason = "Quick Look's calls are the system's")]

use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::AnyThread as _;
use objc2::rc::autoreleasepool;
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSError, NSString, NSURL};
use objc2_quick_look_thumbnailing::{
    QLThumbnailGenerationRequest, QLThumbnailGenerationRequestRepresentationTypes as Kinds,
    QLThumbnailGenerator, QLThumbnailRepresentation,
};
use overterm_pictures::{Bitmap, core_graphics};
use overterm_reader::{Cancel, size};

/// Larger ones aren't given to Quick Look.
const LARGEST: u64 = 100 << 20;

/// The longer side that is asked for, in pixels. What draws Office's files
/// stops at 1200 across, whatever is asked.
const SIDE: f64 = 2400.0;

/// The first page of a day takes a second, while the system's part starts.
const TIME: Duration = Duration::from_secs(20);

/// How soon somebody who doesn't wait any more is noticed.
const LOOK: Duration = Duration::from_millis(50);

pub(super) fn first_page(path: &Path, cancel: &Cancel) -> Result<Bitmap, String> {
    let about = std::fs::metadata(path).map_err(|_| "The file can't be read.")?;
    if about.is_file() && about.len() > LARGEST {
        return Err(format!("Too large to preview here ({}).", size(about.len())));
    }
    let path = path.to_str().ok_or("Its name can't be given to Quick Look.")?;
    autoreleasepool(|_| draw(path, cancel))
}

fn draw(path: &str, cancel: &Cancel) -> Result<Bitmap, String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    // SAFETY: the address is a file's. A thumbnail is made of what is in it;
    // its icon, which every file has, isn't asked for.
    let request = unsafe {
        QLThumbnailGenerationRequest::initWithFileAtURL_size_scale_representationTypes(
            QLThumbnailGenerationRequest::alloc(),
            &url,
            CGSize::new(SIDE, SIDE),
            1.0,
            Kinds::Thumbnail,
        )
    };
    let (tell, told) = mpsc::channel();
    let done = RcBlock::new(move |page: *mut QLThumbnailRepresentation, _: *mut NSError| {
        // SAFETY: it is null, or lives until this block returns.
        let page = unsafe { page.as_ref() };
        // SAFETY: a question to a page that is there.
        let picture = page.map(|page| unsafe { page.CGImage() });
        let _ = tell.send(picture.and_then(|picture| core_graphics::pixels(&picture)));
    });
    // SAFETY: the generator is for any thread. It answers once, on one of its
    // own, and the block has nothing but the sender, which may go there.
    let generator = unsafe {
        let generator = QLThumbnailGenerator::sharedGenerator();
        generator.generateBestRepresentationForRequest_completionHandler(&request, &done);
        generator
    };
    let begun = Instant::now();
    loop {
        match told.recv_timeout(LOOK) {
            Ok(Some(page)) => return Ok(page),
            Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                return Err("Quick Look has no preview of this file.".to_owned());
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cancel.is_cancelled() || begun.elapsed() > TIME {
            // SAFETY: it is the one that was asked for above.
            unsafe { generator.cancelRequest(&request) };
            return Err("Quick Look didn't answer in time.".to_owned());
        }
    }
}
