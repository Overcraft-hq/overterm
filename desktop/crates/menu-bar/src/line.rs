//! A line of the menu that only says something: its picture, its words, how full
//! that is as a bar, and the smaller line under it. Nothing can be done with it and
//! it isn't lit under the pointer. To who can't see it, it is one line of text.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility as _, NSAccessibilityStaticTextRole, NSAutoresizingMaskOptions, NSBezierPath,
    NSColor, NSFont, NSImageView, NSLineBreakMode, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use overterm_layout::{Meter, Row, Worry};

use crate::menu::symbol;

/// A menu is as wide as its widest line, and this one grows with it.
const WIDE: f64 = 300.0;
/// As far from the sides as the system's own lines are.
const INSET: f64 = 14.0;
const PICTURE: f64 = 16.0;
const WORDS: f64 = INSET + PICTURE + 8.0;
const ABOVE: f64 = 4.0;
const TITLE: f64 = 17.0;
const BAR: f64 = 4.0;
const DETAIL: f64 = 14.0;

pub struct Parts {
    picture: Retained<NSImageView>,
    title: Retained<NSTextField>,
    detail: Retained<NSTextField>,
    meter: Cell<Option<Meter>>,
}

define_class!(
    // SAFETY: NSView asks nothing that isn't kept here: it is made by its own
    // initialiser on the first thread, and has no `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "OvertermMenuBarLine"]
    #[ivars = Parts]
    pub struct Line;

    // SAFETY: it asks nothing.
    unsafe impl NSObjectProtocol for Line {}

    impl Line {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let Some(meter) = self.ivars().meter.get() else { return };
            let wide = self.bounds().size.width - WORDS - INSET;
            let fill = |wide: f64, color: &NSColor| {
                let size = NSSize::new(wide, BAR);
                let bar = NSRect::new(NSPoint::new(WORDS, ABOVE + TITLE + 4.0), size);
                color.setFill();
                let round = BAR / 2.0;
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bar, round, round).fill();
            };
            fill(wide, &NSColor::quaternaryLabelColor());
            if meter.percent > 0 {
                // Never thinner than it is round: 1 % is seen too.
                let share = f64::from(meter.percent.min(100)) / 100.0;
                let color = worried(meter.worry).unwrap_or_else(NSColor::controlAccentColor);
                fill((wide * share).max(BAR), &color);
            }
        }
    }
);

/// None where it is no worry. These follow the menu, light or dark.
fn worried(worry: Worry) -> Option<Retained<NSColor>> {
    match worry {
        Worry::None => None,
        Worry::Warning => Some(NSColor::systemOrangeColor()),
        Worry::Critical => Some(NSColor::systemRedColor()),
    }
}

impl Line {
    pub fn new(main: MainThreadMarker) -> Retained<Self> {
        let words = |font: &NSFont| {
            let words = NSTextField::labelWithString(&NSString::new(), main);
            words.setFont(Some(font));
            words.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            words.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            words
        };
        let title = words(&NSFont::menuFontOfSize(0.0));
        title.setTextColor(Some(&NSColor::labelColor()));
        let detail = words(&NSFont::systemFontOfSize(NSFont::smallSystemFontSize()));
        let picture = NSImageView::new(main);
        let parts = Parts { picture, title, detail, meter: Cell::new(None) };
        let this = Self::alloc(main).set_ivars(parts);
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(WIDE, ABOVE + TITLE + 5.0));
        // SAFETY: `initWithFrame:` of NSView has this form.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);

        let Parts { picture, title, detail, .. } = this.ivars();
        let parts: [&NSView; 3] = [picture, title, detail];
        for part in parts {
            part.setAccessibilityElement(false);
            this.addSubview(part);
        }
        let at = |x, wide| NSRect::new(NSPoint::new(x, ABOVE), NSSize::new(wide, TITLE));
        picture.setFrame(at(INSET, PICTURE));
        title.setFrame(at(WORDS, WIDE - WORDS - INSET));
        this.setAccessibilityElement(true);
        // SAFETY: a name of AppKit's that is there from its start.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
        this
    }

    /// Also while the menu is open.
    pub fn show(&self, row: &Row) {
        let Parts { picture, title, detail, meter } = self.ivars();
        let color = row.meter.and_then(|it| worried(it.worry));
        let quiet = NSColor::secondaryLabelColor;
        picture.setImage(row.symbol.and_then(symbol).as_deref());
        picture.setContentTintColor(Some(&color.clone().unwrap_or_else(quiet)));
        title.setStringValue(&NSString::from_str(&row.title));
        let said = row.detail.as_deref().map(NSString::from_str);
        detail.setHidden(said.is_none());
        detail.setStringValue(said.as_deref().unwrap_or(&NSString::new()));
        detail.setTextColor(Some(&color.filter(|_| row.warns).unwrap_or_else(quiet)));
        meter.set(row.meter);

        let under = ABOVE + TITLE + row.meter.map_or(0.0, |_| 4.0 + BAR);
        let high = under + row.detail.as_ref().map_or(0.0, |_| 2.0 + DETAIL) + 5.0;
        let wide = self.frame().size.width;
        self.setFrameSize(NSSize::new(wide, high));
        let size = NSSize::new(wide - WORDS - INSET, DETAIL);
        detail.setFrame(NSRect::new(NSPoint::new(WORDS, under + 2.0), size));
        // A long one is cut off.
        let whole = row.detail.as_ref().map(|it| format!("{}\n{it}", row.title));
        self.setToolTip(whole.as_deref().map(NSString::from_str).as_deref());
        self.setAccessibilityLabel(Some(&NSString::from_str(&row.spoken())));
        self.setNeedsDisplay(true);
    }
}
