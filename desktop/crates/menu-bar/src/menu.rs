//! The menu behind the item.

use std::cell::RefCell;
use std::collections::HashMap;

use futures::channel::mpsc::UnboundedSender;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread as _, ClassType as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, class,
    define_class, msg_send, sel,
};
use objc2_app_kit::{NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSMenuItemBadge};
use objc2_foundation::NSString;
use overterm_layout::{Does, Row, Rows, is_same_shape};

use crate::Heard;
use crate::line::Line;

struct Hearing {
    tell: UnboundedSender<Heard>,
    /// What each line does, by its id.
    does: RefCell<HashMap<String, Does>>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who is made of it, and this one has no
    // `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OvertermMenuBarHearing"]
    #[ivars = Hearing]
    struct Hears;

    // SAFETY: it asks nothing.
    unsafe impl NSObjectProtocol for Hears {}

    // SAFETY: the two have the arguments that the protocol gives them.
    unsafe impl NSMenuDelegate for Hears {
        #[unsafe(method(menuWillOpen:))]
        fn will_open(&self, _: &NSMenu) {
            self.tell(Heard::Opened);
        }

        #[unsafe(method(menuDidClose:))]
        fn did_close(&self, _: &NSMenu) {
            self.tell(Heard::Closed);
        }
    }

    impl Hears {
        #[unsafe(method(pick:))]
        fn pick(&self, line: &NSMenuItem) {
            let id = line.representedObject().and_then(|it| it.downcast::<NSString>().ok());
            let does = id.and_then(|it| self.ivars().does.borrow().get(&it.to_string()).copied());
            if let Some(does) = does {
                self.tell(Heard::Picked(does));
            }
        }
    }
);

impl Hears {
    fn new(tell: UnboundedSender<Heard>, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Hearing { tell, does: RefCell::default() });
        // SAFETY: `init` of NSObject has this form.
        unsafe { msg_send![super(this), init] }
    }

    fn tell(&self, heard: Heard) {
        // The app may be on its way out.
        let _ = self.ivars().tell.unbounded_send(heard);
    }
}

pub struct Menu {
    main: MainThreadMarker,
    menu: Retained<NSMenu>,
    hears: Retained<Hears>,
    shown: Vec<Rows>,
    /// The lines of all of `shown`, in order.
    lines: Vec<Retained<NSMenuItem>>,
}

impl Menu {
    pub fn new(tell: UnboundedSender<Heard>, main: MainThreadMarker) -> Self {
        let (menu, hears) = (NSMenu::new(main), Hears::new(tell, main));
        // Which can be pressed is said for each.
        menu.setAutoenablesItems(false);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*hears)));
        Self { main, menu, hears, shown: Vec::new(), lines: Vec::new() }
    }

    pub fn system(&self) -> &NSMenu {
        &self.menu
    }

    /// In place where it has the same lines: nothing moves under the pointer.
    pub fn set(&mut self, menu: Vec<Rows>) {
        if menu == self.shown {
            return;
        }
        if !is_same_shape(&menu, &self.shown) {
            self.lay(&menu);
        }
        let rows = || menu.iter().flat_map(|it| &it.rows);
        for (line, row) in self.lines.iter().zip(rows()) {
            fill(line, row, &self.hears, self.main);
        }
        let does = rows().filter_map(|it| Some((it.id.clone(), it.does?)));
        *self.hears.ivars().does.borrow_mut() = does.collect();
        self.shown = menu;
    }

    /// The lines that it needs, empty.
    fn lay(&mut self, menu: &[Rows]) {
        self.menu.removeAllItems();
        self.lines.clear();
        for (at, part) in menu.iter().enumerate() {
            if at > 0 {
                self.menu.addItem(&NSMenuItem::separatorItem(self.main));
            }
            if let Some(title) = &part.title {
                self.menu.addItem(&heading(title, self.main));
            }
            for _ in &part.rows {
                let line = NSMenuItem::new(self.main);
                self.menu.addItem(&line);
                self.lines.push(line);
            }
        }
    }
}

fn heading(title: &str, main: MainThreadMarker) -> Retained<NSMenuItem> {
    let title = NSString::from_str(title);
    // Since macOS 14.
    if class!(NSMenuItem).responds_to(sel!(sectionHeaderWithTitle:)) {
        return NSMenuItem::sectionHeaderWithTitle(&title, main);
    }
    let line = NSMenuItem::new(main);
    line.setTitle(&title);
    line.setEnabled(false);
    line
}

fn fill(line: &NSMenuItem, row: &Row, hears: &Hears, main: MainThreadMarker) {
    if row.does.is_none() {
        // Drawn here. One that can't be pressed would be in a grey that is hardly there
        // on a menu that the desktop shines through.
        line.setTitle(&NSString::from_str(&row.title));
        let before = line.view().and_then(|it| it.downcast::<Line>().ok());
        let view = before.unwrap_or_else(|| {
            let view = Line::new(main);
            line.setView(Some(&view));
            view
        });
        return view.show(row);
    }
    // Since macOS 14.4; before it the smaller line is in the same one.
    let has_subtitle = NSMenuItem::class().instance_method(sel!(setSubtitle:)).is_some();
    let title = match &row.detail {
        Some(detail) if !has_subtitle => format!("{} — {detail}", row.title),
        _ => row.title.clone(),
    };
    line.setTitle(&NSString::from_str(&title));
    if has_subtitle {
        line.setSubtitle(row.detail.as_deref().map(NSString::from_str).as_deref());
    }
    let image = row.symbol.and_then(symbol);
    line.setImage(image.as_deref());
    // Since macOS 14.
    if NSMenuItem::class().instance_method(sel!(setBadge:)).is_some() {
        let badge = row
            .count
            .map(|it| NSMenuItemBadge::initWithCount(NSMenuItemBadge::alloc(), it.cast_signed()));
        line.setBadge(badge.as_deref());
    }
    let id = NSString::from_str(&row.id);
    // SAFETY: `pick:` is this class's, takes the line, and `hears` lives as long
    // as the menu; it reads the id as the string that it is.
    unsafe {
        line.setTarget(Some(hears.as_ref()));
        line.setAction(Some(sel!(pick:)));
        line.setRepresentedObject(Some(id.as_ref()));
    }
}

/// None for a name that this version of the system has no symbol for.
pub(crate) fn symbol(name: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
}
