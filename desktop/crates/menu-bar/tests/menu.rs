//! The system's own menu and picture, on the first thread, as they ask for.
//! Nothing is put in the menu bar of whoever runs this.
#![allow(unsafe_code, reason = "a press is a message of Objective-C's")]

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::the_menu_says_and_does();
    mac::the_picture_grows_with_its_figures();
    println!("menu: 2 passed");
}

#[cfg(target_os = "macos")]
mod mac {
    use std::time::Instant;

    use futures::channel::mpsc::{UnboundedReceiver, unbounded};
    use objc2::rc::Retained;
    use objc2::{AnyThread as _, MainThreadMarker, msg_send, sel};
    use objc2_app_kit::{NSBitmapImageRep, NSImage, NSMenuItem};
    use overterm_layout::{Does, Known, Mark, Presence, Shows, TabId, Wanted, figures, item_menu};
    use overterm_menu_bar::{Heard, Menu, picture};

    fn known(tabs: usize) -> Known {
        let wanted = |at| Wanted {
            tab: TabId::new(),
            title: format!("tab {at}"),
            mark: Mark::Waiting,
            note: None,
            since: None,
            agent: Some("Claude"),
            window: None,
        };
        Known { wanted: (1..=tabs).map(wanted).collect(), ..Known::default() }
    }

    fn lines(menu: &Menu) -> Vec<Retained<NSMenuItem>> {
        let menu = menu.system();
        (0..menu.numberOfItems()).filter_map(|at| menu.itemAtIndex(at)).collect()
    }

    fn heard(hears: &mut UnboundedReceiver<Heard>) -> Vec<Heard> {
        std::iter::from_fn(|| hears.try_recv().ok()).collect()
    }

    pub fn the_menu_says_and_does() {
        let main = MainThreadMarker::new().expect("the first thread");
        let (tell, mut hears) = unbounded();
        let mut menu = Menu::new(tell, main);
        let first = known(2);
        let now = Instant::now();
        menu.set(item_menu(&first, now));
        let all = lines(&menu);
        let titles: Vec<String> = all.iter().map(|it| it.title().to_string()).collect();
        let wanted = [
            "Needs You — 2 waiting",
            "tab 1",
            "tab 2",
            "Open Inbox",
            "",
            "This Mac",
            "CPU —",
            "Memory —",
            "Disk —",
            "",
            "Agents",
            "0 working · 0 waiting",
            "",
            "New Window",
        ];
        assert_eq!(titles, wanted);
        let can: Vec<usize> = (0..all.len()).filter(|at| all[*at].action().is_some()).collect();
        assert_eq!(can, [1, 2, 3, 13]);
        assert!(all[1].isEnabled() && !all[6].isEnabled());
        assert!(all[1].image().is_some());

        // As the system presses one.
        let press = |line: &NSMenuItem| {
            let target = line.target().unwrap();
            assert_eq!(line.action(), Some(sel!(pick:)));
            // SAFETY: what the line has it do, with itself.
            let () = unsafe { msg_send![&*target, pick: line] };
        };
        press(&all[2]);
        press(&all[13]);
        let picked = [Does::GoTo(first.wanted[1].tab), Does::NewWindow].map(Heard::Picked);
        assert_eq!(heard(&mut hears), picked);

        // A figure comes: the same lines say it. Another tab is another menu.
        let then = Known { cpu: Some(0.5), ..first.clone() };
        menu.set(item_menu(&then, now));
        assert_eq!(all[6].title().to_string(), "CPU 50%");
        assert!(lines(&menu).iter().zip(&all).all(|(one, other)| one == other));
        menu.set(item_menu(&known(3), now));
        assert_eq!(lines(&menu).len(), all.len() + 1);
    }

    /// How many of its points are inked.
    fn ink(image: &NSImage) -> usize {
        let data = image.TIFFRepresentation().unwrap();
        let points = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &data).unwrap();
        let (wide, high) = (points.pixelsWide(), points.pixelsHigh());
        let all = (0..wide).flat_map(|x| (0..high).map(move |y| (x, y)));
        all.filter(|(x, y)| points.colorAtX_y(*x, *y).is_some_and(|it| it.alphaComponent() > 0.5))
            .count()
    }

    pub fn the_picture_grows_with_its_figures() {
        let shows =
            Shows { presence: Presence::Always, cpu: true, memory: true, ..Shows::default() };
        let alone = picture("tray", &[]);
        let one = picture("tray.full", &figures(&known(1), Shows::default()));
        let more = picture("tray.full", &figures(&known(1), shows));
        assert!(alone.isTemplate() && more.isTemplate());
        let wide = [&alone, &one, &more].map(|it| it.size().width);
        assert!(wide[0] >= 18.0 && wide[0] < wide[1] && wide[1] + 30.0 < wide[2], "{wide:?}");
        let inked = [&alone, &one, &more].map(|it| ink(it));
        assert!(inked[0] > 20 && inked[0] < inked[1] && inked[1] < inked[2], "{inked:?}");
    }
}
