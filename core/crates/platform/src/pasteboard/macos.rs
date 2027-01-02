#![allow(unsafe_code, reason = "AppKit's type names are statics of its own")]

use std::collections::BTreeSet;

use objc2::rc::Retained;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardType, NSPasteboardTypePNG,
    NSPasteboardTypeString, NSPasteboardTypeTIFF, NSWorkspace,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};

use super::FrontApp;

pub(super) struct Board {
    board: Retained<NSPasteboard>,
    /// A test's, given back when it goes.
    unique: bool,
}

fn string_type() -> &'static NSPasteboardType {
    // SAFETY: AppKit's constant, there for as long as the process.
    unsafe { NSPasteboardTypeString }
}

fn png_type() -> &'static NSPasteboardType {
    // SAFETY: as above.
    unsafe { NSPasteboardTypePNG }
}

fn tiff_type() -> &'static NSPasteboardType {
    // SAFETY: as above.
    unsafe { NSPasteboardTypeTIFF }
}

impl Board {
    pub(super) fn general() -> Board {
        Board { board: NSPasteboard::generalPasteboard(), unique: false }
    }

    #[cfg(test)]
    pub(super) fn unique() -> Board {
        Board { board: NSPasteboard::pasteboardWithUniqueName(), unique: true }
    }

    pub(super) fn change_count(&self) -> i64 {
        self.board.changeCount() as i64
    }

    pub(super) fn types(&self) -> BTreeSet<String> {
        let Some(types) = self.board.types() else { return BTreeSet::new() };
        types.to_vec().iter().map(|it| it.to_string()).collect()
    }

    pub(super) fn text(&self) -> Option<String> {
        self.board.stringForType(string_type()).map(|it| it.to_string())
    }

    pub(super) fn png(&self) -> Option<Vec<u8>> {
        if let Some(png) = self.board.dataForType(png_type()) {
            return Some(png.to_vec());
        }
        let tiff = self.board.dataForType(tiff_type())?;
        let picture = NSBitmapImageRep::imageRepWithData(&tiff)?;
        // SAFETY: no properties, which the call takes as none asked.
        let png = unsafe {
            picture.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }?;
        Some(png.to_vec())
    }

    fn declare(&self, types: &[&NSPasteboardType]) {
        self.board.clearContents();
        let types = NSArray::from_slice(types);
        // SAFETY: no owner: every kind's data is given now.
        unsafe { self.board.declareTypes_owner(&types, None) };
    }

    pub(super) fn write_text(&self, text: &str, marks: &[&str]) -> i64 {
        let marks: Vec<Retained<NSString>> =
            marks.iter().map(|it| NSString::from_str(it)).collect();
        let mut types: Vec<&NSPasteboardType> = vec![string_type()];
        types.extend(marks.iter().map(|it| &**it));
        self.declare(&types);
        self.board.setString_forType(&NSString::from_str(text), string_type());
        for mark in &marks {
            self.board.setString_forType(&NSString::new(), mark);
        }
        self.change_count()
    }

    pub(super) fn write_png(&self, png: &[u8]) -> i64 {
        let data = NSData::with_bytes(png);
        let tiff = NSBitmapImageRep::imageRepWithData(&data).and_then(|it| it.TIFFRepresentation());
        match &tiff {
            Some(tiff) => {
                self.declare(&[png_type(), tiff_type()]);
                self.board.setData_forType(Some(tiff), tiff_type());
            }
            None => self.declare(&[png_type()]),
        }
        self.board.setData_forType(Some(&data), png_type());
        self.change_count()
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        if self.unique {
            // SAFETY: a message every pasteboard answers, taking nothing.
            let () = unsafe { objc2::msg_send![&*self.board, releaseGlobally] };
        }
    }
}

pub(super) fn front_app() -> Option<FrontApp> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(FrontApp {
        id: app.bundleIdentifier().map(|it| it.to_string()).unwrap_or_default(),
        name: app.localizedName().map(|it| it.to_string()).unwrap_or_default(),
    })
}
