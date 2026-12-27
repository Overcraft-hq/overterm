//! What the panel is answered, on the first thread, as the system asks. No panel comes
//! up on the screen of whoever runs this.
#![allow(unsafe_code, reason = "the questions are messages of Objective-C's")]

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::it_is_asked_only_while_there_is_something_to_show();
    mac::the_lists_keys_go_back_to_the_list();
    println!("quick look: 2 passed");
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::Path;

    use futures::channel::mpsc::{UnboundedReceiver, unbounded};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, msg_send};
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSResponder};
    use objc2_foundation::{NSPoint, NSString, NSURL};
    use overterm_quick_look::{Arrow, close, give, is_shown, responder};

    /// Where most keyboards have the letter.
    const J: u16 = 38;
    const NOBODY: Option<&AnyObject> = None;

    fn main_thread() -> MainThreadMarker {
        MainThreadMarker::new().expect("the first thread")
    }

    fn accepts(asked: &NSResponder) -> bool {
        // SAFETY: it has the method, of this type.
        unsafe { msg_send![asked, acceptsPreviewPanelControl: NOBODY] }
    }

    fn number(asked: &NSResponder) -> isize {
        // SAFETY: as above.
        unsafe { msg_send![asked, numberOfPreviewItemsInPreviewPanel: NOBODY] }
    }

    fn item(asked: &NSResponder) -> Option<Retained<NSURL>> {
        // SAFETY: as above.
        unsafe { msg_send![asked, previewPanel: NOBODY, previewItemAtIndex: 0_isize] }
    }

    pub fn it_is_asked_only_while_there_is_something_to_show() {
        let (tell, hears) = unbounded();
        let asked = responder(main_thread());
        assert!(!accepts(&asked) && number(&asked) == 0 && item(&asked).is_none());
        give(main_thread(), Some(Path::new("/tmp/a file.txt")), tell);
        assert!(accepts(&asked) && number(&asked) == 1);
        let path = item(&asked).and_then(|it| it.path()).map(|it| it.to_string());
        assert_eq!(path.as_deref(), Some("/tmp/a file.txt"));
        // Another window came to the front, and this one again.
        // SAFETY: as above.
        let () = unsafe { msg_send![&asked, endPreviewPanelControl: NOBODY] };
        assert!(accepts(&asked) && item(&asked).is_some());
        // The list went with its window.
        drop(hears);
        assert!(!accepts(&asked));
        // Nothing is up, and nothing comes up to say so.
        assert!(!is_shown());
        close();
    }

    fn press(asked: &NSResponder, code: u16, held: NSEventModifierFlags) -> bool {
        let letter = NSString::from_str(if code == J { "j" } else { "" });
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::new(0.0, 0.0), held, 0.0, 0, None, &letter, &letter, false, code,
        );
        let event = event.expect("a key");
        // SAFETY: as above.
        unsafe { msg_send![asked, previewPanel: NOBODY, handleEvent: &*event] }
    }

    fn heard(hears: &mut UnboundedReceiver<Arrow>) -> Vec<Arrow> {
        std::iter::from_fn(|| hears.try_recv().ok()).collect()
    }

    pub fn the_lists_keys_go_back_to_the_list() {
        let (tell, mut hears) = unbounded();
        let asked = responder(main_thread());
        give(main_thread(), Some(Path::new("/tmp")), tell);
        let none = NSEventModifierFlags::empty();
        for code in [126, 125, 123, 124] {
            // An arrow has these two of its own.
            let own = NSEventModifierFlags::NumericPad.union(NSEventModifierFlags::Function);
            assert!(press(&asked, code, own));
        }
        assert_eq!(heard(&mut hears), [Arrow::Up, Arrow::Down, Arrow::Left, Arrow::Right]);
        assert!(press(&asked, J, none));
        assert_eq!(heard(&mut hears), [Arrow::Down]);
        // Space puts it away; the rest is the panel's own, and so is what has a key held.
        assert!(press(&asked, 49, none));
        assert!(!press(&asked, 36, none));
        assert!(!press(&asked, 125, NSEventModifierFlags::Command));
        assert_eq!(heard(&mut hears), []);
        // The list is gone.
        drop(hears);
        assert!(!press(&asked, 125, none));
    }
}
