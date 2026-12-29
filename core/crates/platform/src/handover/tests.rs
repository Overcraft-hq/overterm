use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Barrier};

use super::*;

const LONG: Duration = Duration::from_secs(20);

/// A place of the test's own, and its folder.
fn place() -> (Place, tempfile::TempDir) {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let folder = tempfile::tempdir().unwrap();
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let place = Place::under(folder.path(), &format!("ot-{}-{count}", std::process::id()));
    (place, folder)
}

/// Takes what begins with "a", and says what it took.
fn start(place: &Place, patience: Duration, word: Option<&str>) -> (Start, Receiver<String>) {
    let (sender, came) = channel();
    let read = |it: &str| it.starts_with('a').then(|| it.to_owned());
    let took = place.start_within(patience, word, read, move |it| drop(sender.send(it)));
    (took, came)
}

fn app(start: Start) -> Door {
    match start {
        Start::App(door) => door,
        Start::Handed => panic!("handed to somebody"),
        Start::Alone(error) => panic!("{error}"),
    }
}

fn is_handed(place: &Place, word: &str) -> bool {
    matches!(start(place, LONG, Some(word)).0, Start::Handed)
}

#[test]
fn what_a_second_start_is_given_lands_in_the_first_once() {
    let (place, _folder) = place();
    let (first, came) = start(&place, LONG, Some("a word of its own"));
    let door = app(first);
    // Its own word is its own to do.
    assert!(came.try_recv().is_err());
    let longest = format!("a{}", "é".repeat(MOST / 2 - 1));
    for word in ["a link", "a\nb \u{202e}ş", &longest] {
        assert!(is_handed(&place, word));
        assert_eq!(came.recv_timeout(LONG).unwrap(), word);
    }
    assert!(came.try_recv().is_err());
    drop(door);
}

#[test]
fn what_isnt_taken_is_done_by_the_one_that_was_given_it() {
    let (place, _folder) = place();
    let (first, came) = start(&place, LONG, None);
    let _door = app(first);
    let too_long = "a".repeat(MOST + 1);
    for word in [Some("refused"), Some(too_long.as_str()), Some(""), None] {
        let begun = Instant::now();
        drop(app(start(&place, LONG, word).0));
        assert!(begun.elapsed() < LONG, "it waits for nothing");
    }
    assert!(came.try_recv().is_err());
    assert!(is_handed(&place, "a word"), "and it still listens");
}

/// Whatever comes instead of a message costs the one that sent it its turn.
#[test]
fn nonsense_is_heard_as_nothing_and_the_next_is_heard() {
    let (place, _folder) = place();
    let (first, came) = start(&place, LONG, None);
    let _door = app(first);
    let soon = || Instant::now() + LONG;
    let size = |size: usize| (size as u32).to_le_bytes().to_vec();
    let cut = [size(9), b"a".to_vec()].concat();
    let broken = [size(2), vec![b'a', 0xff]].concat();
    let none = Vec::new();
    for message in [none, vec![1], size(0), size(MOST + 1), size(usize::MAX), cut, broken] {
        let mut line = loop {
            // On Windows the one before may still be at the door.
            match system::connect(&place.address) {
                Ok(line) => break line,
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        line.write(&message, soon()).unwrap();
        let mut answer = [TAKEN];
        // Refused, or not answered at all.
        let answered = line.read(&mut answer, soon());
        assert!(answered.is_err() || answer == [REFUSED], "{message:?}");
    }
    assert!(is_handed(&place, "a word"));
    assert_eq!(came.recv_timeout(LONG).unwrap(), "a word");
    assert!(came.try_recv().is_err());
}

/// One that goes before it has said that it leaves it to the first does it itself.
#[test]
fn what_the_other_didnt_leave_isnt_done() {
    let (place, _folder) = place();
    let (first, came) = start(&place, LONG, None);
    let _door = app(first);
    let mut line = system::connect(&place.address).unwrap();
    let deadline = Instant::now() + LONG;
    line.write(&[&3_u32.to_le_bytes()[..], b"abc"].concat(), deadline).unwrap();
    let mut answer = [REFUSED];
    line.read(&mut answer, deadline).unwrap();
    assert_eq!(answer, [TAKEN]);
    drop(line);
    assert!(is_handed(&place, "a word"));
    assert_eq!(came.recv_timeout(LONG).unwrap(), "a word");
}

/// The second has gone by then and won't do it: its word counts, though it comes late.
#[test]
fn what_is_left_to_the_first_late_is_done() {
    let (place, _folder) = place();
    let (first, came) = start(&place, LONG, None);
    let _door = app(first);
    let mut line = system::connect(&place.address).unwrap();
    let deadline = Instant::now() + LONG;
    line.write(&[&3_u32.to_le_bytes()[..], b"abc"].concat(), deadline).unwrap();
    let mut answer = [REFUSED];
    line.read(&mut answer, deadline).unwrap();
    assert_eq!(answer, [TAKEN]);
    std::thread::sleep(TURN + Duration::from_millis(200));
    line.write(&[YOURS], deadline).unwrap();
    assert_eq!(came.recv_timeout(LONG).unwrap(), "abc");
}

/// The first is there and says nothing: it hangs, or is suspended.
#[test]
fn where_nobody_answers_a_start_is_an_app() {
    let (place, _folder) = place();
    let held = File::options().create(true).write(true).truncate(false).open(&place.lock).unwrap();
    held.lock().unwrap();
    let short = Duration::from_millis(200);
    drop(app(start(&place, short, Some("a word")).0));
    let _deaf = Listener::open(&place.address).unwrap();
    drop(app(start(&place, short, Some("a word")).0));
}

/// It becomes the one that others find.
#[test]
fn the_next_takes_over_when_the_first_is_gone() {
    let (place, _folder) = place();
    let first = app(start(&place, LONG, None).0);
    let (second, came) = start(&place, LONG, None);
    let _second = app(second);
    drop(first);
    // One that starts before the second has the lock is the app itself, with its own word.
    let begun = Instant::now();
    loop {
        match start(&place, LONG, Some("a word")).0 {
            Start::Handed => break,
            other => drop(app(other)),
        }
        assert!(begun.elapsed() < LONG, "it never took over");
    }
    assert_eq!(came.recv_timeout(LONG).unwrap(), "a word");
    assert!(came.try_recv().is_err());
}

/// Two, by ten: one is the app and has the other's word.
#[test]
fn of_two_that_start_at_once_one_is_the_app() {
    for _ in 0..10 {
        let (place, _folder) = place();
        let together = Arc::new(Barrier::new(2));
        let [one, other] = ["a one", "a two"].map(|word| {
            let (place, together) = (place.clone(), together.clone());
            std::thread::spawn(move || {
                together.wait();
                (start(&place, LONG, Some(word)), word)
            })
        });
        let (one, other) = (one.join().unwrap(), other.join().unwrap());
        let (first, second) = match one.0.0 {
            Start::App(_) => (one, other),
            _ => (other, one),
        };
        let ((first, came), second) = (first.0, (second.0.0, second.1));
        assert!(matches!(second.0, Start::Handed));
        assert_eq!(came.recv_timeout(LONG).unwrap(), second.1);
        assert!(came.try_recv().is_err());
        drop(app(first));
    }
}

#[test]
fn an_isolated_run_has_none() {
    let platform = Platform::isolated(crate::App::PREVIEW).unwrap();
    assert!(Place::of(&platform).unwrap().is_none());
}

#[test]
fn a_preview_and_the_app_never_meet() {
    // On Unix the folder is the app's own; on Windows the name is.
    let names = [crate::App::OVERTERM, crate::App::PREVIEW].map(|it| system::name(it).unwrap());
    assert_eq!(names[0] == names[1], cfg!(unix), "{names:?}");
}

/// What a crash left: nobody has its lock, and nobody listens.
#[cfg(unix)]
#[test]
fn a_stale_socket_is_nobody() {
    let (place, folder) = place();
    drop(std::os::unix::net::UnixListener::bind(&place.address).unwrap());
    std::fs::write(&place.lock, "").unwrap();
    assert!(place.address.starts_with(folder.path()) && place.address.exists());
    let (first, came) = start(&place, LONG, Some("a word"));
    let _door = app(first);
    assert!(is_handed(&place, "a word"));
    assert_eq!(came.recv_timeout(LONG).unwrap(), "a word");
}

/// So no other user gets there first, nor to it once it is there.
#[cfg(windows)]
#[test]
fn the_name_is_had_once_and_the_pipe_is_ours_alone() {
    let (place, _folder) = place();
    let _door = app(start(&place, LONG, None).0);
    assert!(Listener::open(&place.address).is_err());
    // It looks at whose the pipe is.
    assert!(system::connect(&place.address).is_ok());
}
