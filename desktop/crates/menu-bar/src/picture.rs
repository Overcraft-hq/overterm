//! What is in the menu bar itself: the app's symbol and each figure beside its
//! own, as one picture. As one the system gives it the bar's colour, whether
//! that is light, dark or pressed.

use block2::RcBlock;
use objc2::AnyThread as _;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing as _, NSFont, NSFontAttributeName, NSFontWeightRegular,
    NSImage, NSImageSymbolConfiguration,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSPoint, NSRect, NSSize, NSString};
use overterm_layout::Figure;

use crate::menu::symbol;

const HIGH: f64 = 18.0;

enum Part {
    Symbol(Retained<NSImage>),
    Text(Retained<NSAttributedString>),
}

impl Part {
    fn symbol(name: &str, size: f64) -> Option<Self> {
        // SAFETY: a number that the system has.
        let weight = unsafe { NSFontWeightRegular };
        let looks = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight);
        symbol(name)?.imageWithSymbolConfiguration(&looks).map(Self::Symbol)
    }

    fn text(text: &str, font: &NSFont) -> Self {
        // SAFETY: a font is what this name is for.
        let text = unsafe {
            let looks = NSDictionary::<NSString, AnyObject>::from_slices(
                &[NSFontAttributeName],
                &[font.as_ref()],
            );
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &NSString::from_str(text),
                Some(&looks),
            )
        };
        Self::Text(text)
    }

    fn size(&self) -> NSSize {
        match self {
            Self::Symbol(it) => it.size(),
            Self::Text(it) => it.size(),
        }
    }
}

pub fn picture(name: &str, figures: &[Figure]) -> Retained<NSImage> {
    // SAFETY: a number that the system has.
    let weight = unsafe { NSFontWeightRegular };
    // Its digits are all as wide, so nothing jumps as a figure changes.
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(13.0, weight);
    let mut parts: Vec<(f64, Part)> = Vec::new();
    parts.extend(Part::symbol(name, 14.0).map(|it| (0.0, it)));
    for figure in figures {
        let own = figure.symbol.and_then(|it| Part::symbol(it, 11.0));
        let gap = match (&own, figure.symbol) {
            (Some(_), _) => 2.0,
            (None, Some(_)) => 8.0,
            // It belongs to the app's own symbol.
            (None, None) => 3.0,
        };
        parts.extend(own.map(|it| (8.0, it)));
        parts.push((gap, Part::text(&figure.text, &font)));
    }
    let width: f64 = parts.iter().map(|(gap, part)| gap + part.size().width).sum();
    let draw = move |_: NSRect| {
        let mut x = 0.0;
        for (gap, part) in &parts {
            x += gap;
            let size = part.size();
            let at = NSPoint::new(x, (HIGH - size.height) / 2.0);
            match part {
                Part::Symbol(it) => it.drawInRect(NSRect::new(at, size)),
                Part::Text(it) => it.drawAtPoint(at),
            }
            x += size.width;
        }
        Bool::YES
    };
    let size = NSSize::new(width.ceil().max(HIGH), HIGH);
    let image = NSImage::imageWithSize_flipped_drawingHandler(size, false, &RcBlock::new(draw));
    image.setTemplate(true);
    image
}
