//! The app's item in a Mac's menu bar: a picture with what is worth a glance
//! beside it, and a menu. What they say is `overterm-layout`'s (`item_menu`,
//! `figures`), and when they are there is the app's. No other system has such a
//! place that would be asked for, so there is nothing here for them.
#![cfg(target_os = "macos")]
#![allow(unsafe_code, reason = "a menu calls back, and that is Objective-C")]

mod line;
mod menu;
mod picture;

pub use menu::Menu;
pub use picture::picture;

use futures::channel::mpsc::UnboundedSender;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility as _, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
use objc2_foundation::NSString;
use overterm_layout::{Does, Figure, Rows};

/// What the person does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The menu is looked at.
    Opened,
    Closed,
    Picked(Does),
}

/// It is in the menu bar until it is dropped.
pub struct Item {
    main: MainThreadMarker,
    item: Retained<NSStatusItem>,
    menu: Menu,
}

impl Item {
    /// None on another thread than the interface's.
    pub fn new(tell: UnboundedSender<Heard>) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let bar = NSStatusBar::systemStatusBar();
        let item = bar.statusItemWithLength(NSVariableStatusItemLength);
        let menu = Menu::new(tell, main);
        item.setMenu(Some(menu.system()));
        Some(Self { main, item, menu })
    }

    /// `symbol` by the system's name for it, `tip` under the pointer, `label`
    /// for who can't see it.
    pub fn say(&self, symbol: &str, figures: &[Figure], tip: &str, label: &str) {
        let Some(button) = self.item.button(self.main) else { return };
        button.setImage(Some(&picture(symbol, figures)));
        button.setToolTip(Some(&NSString::from_str(tip)));
        button.setAccessibilityLabel(Some(&NSString::from_str(label)));
    }

    /// Also while it is open.
    pub fn set_menu(&mut self, menu: Vec<Rows>) {
        self.menu.set(menu);
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}
