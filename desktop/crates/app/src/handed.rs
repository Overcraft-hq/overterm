//! A link or a file that a second start of the app was given, done by the app that runs
//! ([`overterm_platform::handover`]). Only on Linux and Windows: macOS brings a link to the app
//! that runs by itself.
//!
//! What comes over is a link, read and asked about as every other, or the whole path of a
//! file, which opens as it does when the app is started with it. A page can't have the
//! second: what the system hands on for one begins with the scheme.

use std::path::Path;

use futures::channel::mpsc::UnboundedSender;
use gpui::App;
use overterm_platform::Platform;
use overterm_platform::handover::{Door, Place, Start};

use crate::editing::{Asked, Editing};
use crate::links;

/// None once the app that runs has it. Else this is the app, with the door where others find
/// it, if it could have one.
pub fn or_door(
    platform: &Platform,
    asked: Option<&Asked>,
    came: UnboundedSender<Asked>,
) -> Option<Option<Door>> {
    match Place::of(platform) {
        Ok(Some(place)) => or_door_at(&place, asked, came),
        Ok(None) => Some(None),
        Err(error) => Some(without(&error)),
    }
}

fn or_door_at(
    place: &Place,
    asked: Option<&Asked>,
    came: UnboundedSender<Asked>,
) -> Option<Option<Door>> {
    let start = place.start(asked.and_then(word), read, move |it| {
        let _ = came.unbounded_send(it);
    });
    match start {
        Start::Handed => None,
        Start::App(door) => Some(Some(door)),
        Start::Alone(error) => Some(without(&error)),
    }
}

fn without(error: &std::io::Error) -> Option<Door> {
    eprintln!("overterm: a link opened from now on starts another Overterm: {error}");
    None
}

/// As it goes over: a name that is no text stays here.
fn word(asked: &Asked) -> Option<&str> {
    match asked {
        Asked::Link(link) => Some(link),
        Asked::File(file) => file.to_str(),
    }
}

/// Anything else is refused, whoever wrote it.
fn read(text: &str) -> Option<Asked> {
    if overterm_incoming::is_one(text) {
        return Some(Asked::Link(text.to_owned()));
    }
    let file = Path::new(text);
    (file.is_absolute() && !text.contains('\0')).then(|| Asked::File(file.to_owned()))
}

pub fn does(asked: &Asked, editing: &Editing, cx: &mut App) {
    // First, so that a refusal is seen, too. macOS has done that.
    if !cfg!(target_os = "macos") {
        links::comes_to_the_front(cx);
    }
    match asked {
        Asked::Link(link) => links::open(link, editing, cx),
        Asked::File(file) => links::opens_file(file, cx),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use futures::channel::mpsc::{UnboundedReceiver, unbounded};

    use super::*;

    #[test]
    fn a_link_or_a_whole_path_and_nothing_else() {
        let whole = std::env::current_dir().unwrap().join("a file\u{202e}.rs");
        assert_eq!(read(whole.to_str().unwrap()), Some(Asked::File(whole)));
        for link in ["overterm://attention", "Overterm-Preview://run?x=1"] {
            assert_eq!(read(link), Some(Asked::Link(link.into())));
        }
        for other in [
            "",
            "a.rs",
            "./a.rs",
            "--version",
            "-e",
            "file:///etc/hosts",
            "https://a.test",
            "/a\0b",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    fn next(came: &mut UnboundedReceiver<Asked>) -> Asked {
        let begun = Instant::now();
        loop {
            if let Ok(it) = came.try_recv() {
                return it;
            }
            assert!(begun.elapsed() < Duration::from_secs(20), "nothing came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_second_start_leaves_it_to_the_first() {
        let folder = tempfile::tempdir().unwrap();
        let place = Place::under(folder.path(), &format!("ot-app-{}", std::process::id()));
        let start = |asked: Option<Asked>| {
            let (sender, came) = unbounded();
            (or_door_at(&place, asked.as_ref(), sender), came)
        };
        let link = || Asked::Link("overterm-preview://attention".into());
        let (door, mut came) = start(Some(link()));
        assert!(door.as_ref().is_some_and(Option::is_some), "it is the app");
        let file = || Asked::File(PathBuf::from(folder.path()).join("ş b.rs"));
        for asked in [link as fn() -> Asked, || Asked::Link("overterm://nonsense?".into())] {
            assert!(start(Some(asked())).0.is_none());
            assert_eq!(next(&mut came), asked());
        }
        assert!(start(Some(file())).0.is_none());
        assert_eq!(next(&mut came), file());
        assert!(came.try_recv().is_err());
        // With nothing to hand it is another app, as ever.
        assert!(start(None).0.is_some());
    }
}
