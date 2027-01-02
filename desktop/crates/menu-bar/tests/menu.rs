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
    use objc2_app_kit::{NSAccessibility as _, NSBitmapImageRep, NSImage, NSMenuItem, NSView};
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
        assert!(all[1].isEnabled() && all[1].image().is_some());
        // What only says something isn't a line that can't be pressed, in its grey.
        let drawn: Vec<usize> = (0..all.len()).filter(|at| all[*at].view().is_some()).collect();
        assert_eq!(drawn, [6, 7, 8, 11]);
        assert!(drawn.iter().all(|at| all[*at].isEnabled()));
        assert_eq!(all[3].badge().unwrap().itemCount(), 2);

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
        let view = all[6].view().unwrap();
        let (low, bare) = (view.frame().size.height, colors(&view));
        let then = Known { cpu: Some(0.95), ..first.clone() };
        menu.set(item_menu(&then, now));
        assert_eq!(all[6].title().to_string(), "CPU 95%");
        assert_eq!(view.accessibilityLabel().unwrap().to_string(), "CPU 95%, 95 percent");
        assert!(view.frame().size.height > low, "a bar came");
        let red = colors(&view);
        assert!(bare.0 > 20 && bare.1 == 0, "words and no bar: {bare:?}");
        assert!(red.1 > 500, "most of the bar: {red:?}");
        assert!(lines(&menu).iter().zip(&all).all(|(one, other)| one == other));
        menu.set(item_menu(&known(3), now));
        assert_eq!(lines(&menu).len(), all.len() + 1);
    }

    /// How many points of it are inked, and how many of those in red.
    fn colors(view: &NSView) -> (usize, usize) {
        let all = view.bounds();
        let drawn = view.bitmapImageRepForCachingDisplayInRect(all).unwrap();
        view.cacheDisplayInRect_toBitmapImageRep(all, &drawn);
        let points = (0..drawn.pixelsWide())
            .flat_map(|x| (0..drawn.pixelsHigh()).map(move |y| (x, y)))
            .filter_map(|(x, y)| drawn.colorAtX_y(x, y))
            .filter(|it| it.alphaComponent() > 0.5)
            .map(|it| it.redComponent() > it.greenComponent() + 0.4);
        points.fold((0, 0), |(all, red), is_red| (all + 1, red + usize::from(is_red)))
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
