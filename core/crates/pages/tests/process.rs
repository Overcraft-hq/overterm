//! Documents read by the process as the app has them read, and what it is kept
//! from.

#[cfg(unix)]
use std::path::Path;
use std::time::{Duration, Instant};

use overterm_pages::process::BOUNDS;
use overterm_pages::test_support::{file, pages, stream, words};
use overterm_pages::{Area, Document, FILE, Letters, Password, Picture, Reader, Refused, Undone};
use overterm_reader::test_support::{can_be_closed_off, has_no_way_out, processes};
use overterm_reader::{Bounds, Cancel};

const PROGRAM: &str = env!("CARGO_BIN_EXE_overterm-page");
const DAMAGED: &str = "This PDF can't be read.";

/// Written by macOS: 200 × 100 points, the left half red. The first opens with
/// "open sesame", the second without any, but isn't to be copied from.
const LOCKED: &[u8] = include_bytes!("locked.pdf");
const OWNED: &[u8] = include_bytes!("owned.pdf");

fn reader() -> Reader {
    Reader::new(processes(), PROGRAM)
}

/// In a folder that is gone with it.
struct Paper {
    document: Document,
    _folder: tempfile::TempDir,
}

fn try_open(reader: &Reader, bytes: &[u8], password: &str) -> Result<Paper, Refused> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.pdf");
    std::fs::write(&path, bytes).unwrap();
    let document = reader.open(&path, &password.into(), &Cancel::new())?;
    Ok(Paper { document, _folder: folder })
}

fn open(bytes: &[u8]) -> Paper {
    try_open(&reader(), bytes, "").unwrap()
}

impl Paper {
    fn draw(&mut self, area: Area) -> Result<Picture, Undone> {
        self.document.draw(&area, &Cancel::new())
    }

    fn read(&mut self, page: usize) -> Letters {
        self.document.read(page, &Cancel::new()).unwrap()
    }
}

fn whole(page: u32, scale: f32, width: u32, height: u32) -> Area {
    Area { page, scale, left: 0, top: 0, width, height }
}

/// Red, green and blue.
fn at(picture: &Picture, x: usize, y: usize) -> [u8; 3] {
    let [blue, green, red, _] = picture.bgra.as_chunks::<4>().0[y * picture.width + x];
    [red, green, blue]
}

const WHITE: [u8; 3] = [255; 3];
const RED: [u8; 3] = [255, 0, 0];

#[test]
fn a_part_of_a_page_is_drawn_at_any_size() {
    let Some(_closing) = can_be_closed_off() else { return };
    // Below on the left, as PDF counts from there.
    let mut paper = open(&pages((200, 100), &["1 0 0 rg 0 0 50 25 re f", ""], "", &[]));
    assert_eq!(paper.document.pages().len(), 2);
    assert_eq!((paper.document.pages()[1].width, paper.document.pages()[1].height), (200.0, 100.0));
    let picture = paper.draw(whole(0, 1.0, 200, 100)).unwrap();
    assert_eq!((picture.width, picture.height), (200, 100));
    assert_eq!(
        [at(&picture, 25, 90), at(&picture, 60, 90), at(&picture, 25, 60)],
        [RED, WHITE, WHITE]
    );
    let part = Area { page: 0, scale: 4.0, left: 190, top: 290, width: 20, height: 20 };
    let part = paper.draw(part).unwrap();
    assert_eq!([at(&part, 5, 15), at(&part, 15, 15), at(&part, 5, 5)], [RED, WHITE, WHITE]);
    // The other one is empty, and beside a page there is nothing.
    let empty = paper.draw(whole(1, 1.0, 250, 120)).unwrap();
    assert!(empty.bgra.iter().all(|byte| *byte == 255));
    for area in [whole(2, 1.0, 10, 10), whole(0, 1.0, 0, 10), whole(0, 1.0, 8192, 8192)] {
        assert_eq!(
            paper.draw(area).unwrap_err(),
            Undone::Sentence("This page can't be drawn.".into())
        );
    }
}

#[test]
fn a_page_stands_as_it_is_turned() {
    let Some(_closing) = can_be_closed_off() else { return };
    let turned = file(&[
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Count 1/Kids[3 0 R]>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Rotate 90/Contents 4 0 R>>".to_vec(),
        stream("", b"1 0 0 rg 0 0 50 25 re f"),
    ]);
    let mut paper = open(&turned);
    let page = paper.document.pages()[0];
    assert_eq!((page.width, page.height), (100.0, 200.0));
    let picture = paper.draw(whole(0, 1.0, 100, 200)).unwrap();
    assert_eq!([at(&picture, 10, 10), at(&picture, 90, 190)], [RED, WHITE]);
}

#[test]
fn a_page_has_its_words_and_where_they_are() {
    let Some(_closing) = can_be_closed_off() else { return };
    let mut paper = open(&words((300, 200), &[&["Hello world", "again"], &[]]));
    let letters = paper.read(0);
    assert_eq!(letters.text, "Hello world\nagain");
    assert_eq!(letters.places.len(), letters.text.chars().count());
    let [left, top, right, bottom] = letters.places[0];
    // The line stands on 170 from below, and is 12 high.
    assert!((left - 20.0).abs() < 0.1 && (28.0..30.0).contains(&right), "{left} {right}");
    assert!((19.0..22.0).contains(&top) && (31.0..34.0).contains(&bottom), "{top} {bottom}");
    let second = letters.places[12];
    assert!((second[0] - 20.0).abs() < 0.1 && (second[1] - top - 20.0).abs() < 0.1);
    assert_eq!(paper.read(1), Letters::default());
    let beside = paper.document.read(2, &Cancel::new());
    assert!(beside.is_err());
}

/// As programs write them: every word at a place of its own, letters moved
/// nearer to one another, bold made by drawing twice, a layer that isn't seen.
#[test]
fn words_are_whole_however_they_are_drawn() {
    let Some(_closing) = can_be_closed_off() else { return };
    let read = |drawn: &str| open(&pages((400, 100), &[drawn], "", &[])).read(0).text;
    for (drawn, text) in [
        ("BT /F 10 Tf 10 50 Td [(W) 80 (or) -20 (d) -278 (two)] TJ ET", "Word two"),
        ("BT /F 10 Tf 10 50 Td (One) Tj 22 0 Td (two) Tj ET", "One two"),
        ("BT /F 10 Tf 10 50 Td (H) Tj /F 6 Tf 7.5 -2 Td (2) Tj /F 10 Tf 4 2 Td (O) Tj ET", "H2O"),
        ("BT /F 10 Tf 10 50 Td (Bold) Tj 0.3 0 Td (Bold) Tj ET", "Bold"),
        ("BT /F 10 Tf 2 Tr 10 50 Td (Both) Tj ET", "Both"),
        ("BT /F 10 Tf 3 Tr 10 50 Td (scanned) Tj ET", "scanned"),
        ("BT /F 10 Tf 10 50 Td (illi) Tj 200 0 Td (far) Tj ET", "illi far"),
        ("BT /F 10 Tf 10 50 Td (one) Tj -5 -11 Td (two) Tj ET", "one\ntwo"),
        ("BT /F 10 Tf 1 0 0 1 10 50 Tm (a) Tj 0 1 -1 0 60 40 Tm (up) Tj ET", "a\nup"),
        ("BT /F 10 Tf 500 50 Td (beside the paper) Tj ET", ""),
    ] {
        assert_eq!(read(drawn), text, "{drawn}");
    }
}

#[test]
fn a_locked_file_wants_its_password() {
    let Some(_closing) = can_be_closed_off() else { return };
    let open = |bytes, password| try_open(&reader(), bytes, password);
    assert_eq!(open(LOCKED, "").err(), Some(Refused::Locked));
    assert_eq!(open(LOCKED, "sesame").err(), Some(Refused::Locked));
    for (bytes, password) in [(LOCKED, "open sesame"), (LOCKED, "owner"), (OWNED, "")] {
        let mut paper = open(bytes, password).unwrap();
        let picture = paper.draw(whole(0, 1.0, 200, 100)).unwrap();
        assert!(at(&picture, 50, 50)[1] < 60 && at(&picture, 150, 50) == WHITE);
        // It is there again without anybody asking for it.
        paper.document.rest();
        assert!(paper.draw(whole(0, 1.0, 200, 100)).is_ok());
    }
}

#[test]
fn a_password_is_never_written_out() {
    let password = Password::from("open sesame");
    assert_eq!(format!("{password:?}"), "Password(..)");
    // Nor is it to be seen whether there is one.
    assert_eq!(format!("{:?}", Password::default()), "Password(..)");
    let Some(_closing) = can_be_closed_off() else { return };
    let mut paper = try_open(&reader(), LOCKED, "open sesame").unwrap();
    for _ in ["while its program runs", "and at rest"] {
        let written = format!("{:?} {:#?}", paper.document, paper.document);
        assert!(written.contains("Password(..)") && !written.contains("sesame"), "{written}");
        paper.document.rest();
    }
}

#[test]
fn what_cannot_be_shown_says_why() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    let open = |name: &str| {
        let opened = reader().open(&folder.path().join(name), &Password::default(), &Cancel::new());
        opened.map(|_| ()).unwrap_err()
    };
    let sentence = |text: &str| Refused::Sentence(text.to_owned());
    assert_eq!(open("missing.pdf"), sentence("The file can't be read."));
    assert_eq!(open("."), sentence("Not a regular file."));
    let paper = words((100, 100), &[&["a"]]);
    std::fs::write(folder.path().join("words.pdf"), "%PDF-1.7\nnothing at all").unwrap();
    std::fs::write(folder.path().join("empty.pdf"), "").unwrap();
    assert_eq!([open("words.pdf"), open("empty.pdf")], [DAMAGED, DAMAGED].map(sentence));
    // Its size is only said, not there: nothing is made of it.
    let large = std::fs::File::create(folder.path().join("large.pdf")).unwrap();
    large.set_len(FILE + 1).unwrap();
    assert_eq!(open("large.pdf"), sentence("Too large to preview here (100 MB)."));
    let none = Reader::new(processes(), folder.path().join("nothing"));
    let why = try_open(&none, &paper, "").err();
    assert_eq!(why, Some(sentence("This build of Overterm has no PDF reader.")));
    let cancel = Cancel::new();
    cancel.cancel();
    std::fs::write(folder.path().join("a.pdf"), paper).unwrap();
    let stopped = reader().open(&folder.path().join("a.pdf"), &Password::default(), &cancel);
    assert_eq!(stopped.err(), Some(sentence("Reading this file was stopped.")));
}

/// The table of where its objects are is wrong or gone: they are looked for.
#[test]
fn a_file_with_its_end_cut_off_is_still_read() {
    let Some(_closing) = can_be_closed_off() else { return };
    let whole = words((100, 100), &[&["still here"]]);
    let end = whole.windows(4).rposition(|four| four == b"xref").unwrap() - 5;
    assert_eq!(open(&whole[..end]).read(0).text, "still here");
}

#[test]
fn a_file_that_is_another_by_now_is_not_drawn_as_the_old_one() {
    let Some(_closing) = can_be_closed_off() else { return };
    let mut paper = open(&words((100, 100), &[&["old"]]));
    std::fs::write(paper._folder.path().join("a.pdf"), words((100, 100), &[&["new one"]])).unwrap();
    assert_eq!(paper.read(0).text, "old");
    paper.document.rest();
    let why = paper.document.read(0, &Cancel::new()).unwrap_err();
    assert_eq!(why, Undone::Sentence("The file has changed.".to_owned()));
}

/// A form drawn ten times by one that is drawn ten times, and so on: a few KB
/// that would take days.
fn endless() -> Vec<u8> {
    let forms: Vec<Vec<u8>> = (0..12)
        .map(|level| {
            let about = format!(
                "/Type/XObject/Subtype/Form/BBox[0 0 100 100]/Resources<</XObject<</A {} 0 R>>>>",
                4 + level
            );
            stream(
                &about,
                if level < 11 { "/A Do ".repeat(10) } else { "0 0 9 9 re f".into() }.as_bytes(),
            )
        })
        .collect();
    pages(
        (100, 100),
        &["/A Do", "BT /F 12 Tf 10 50 Td (well) Tj ET"],
        "/XObject<</A 3 0 R>>",
        &forms,
    )
}

#[test]
fn a_page_that_takes_too_long_is_a_sentence_and_the_others_are_drawn() {
    let Some(_closing) = can_be_closed_off() else { return };
    let time = Duration::from_secs(1);
    let mut paper = try_open(&reader().bounds(Bounds { time, ..BOUNDS }), &endless(), "").unwrap();
    let started = Instant::now();
    let why = paper.draw(whole(0, 1.0, 100, 100)).unwrap_err();
    assert_eq!(why, Undone::Sentence("This page takes too long to draw.".to_owned()));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(paper.draw(whole(1, 1.0, 100, 100)).is_ok());
    assert_eq!(paper.read(1).text, "well");
}

#[test]
fn a_stop_ends_what_nobody_waits_for() {
    let Some(_closing) = can_be_closed_off() else { return };
    let mut paper = open(&endless());
    let cancel = Cancel::new();
    std::thread::scope(|scope| {
        let drawing = scope.spawn(|| paper.document.draw(&whole(0, 1.0, 100, 100), &cancel));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!drawing.is_finished());
        cancel.cancel();
        assert_eq!(drawing.join().unwrap().unwrap_err(), Undone::Stopped);
    });
    assert_eq!(paper.read(1).text, "well");
}

#[test]
fn a_page_that_needs_too_much_memory_is_a_sentence() {
    let Some(_closing) = can_be_closed_off() else { return };
    let small = reader().bounds(Bounds { memory: 24 << 20, ..BOUNDS });
    let mut paper = try_open(&small, &words((100, 100), &[&["a"]]), "").unwrap();
    let why = paper.draw(whole(0, 30.0, 3000, 3000)).unwrap_err();
    let sentence = "This page needs more than 24 MB of memory to be drawn.";
    assert_eq!(why, Undone::Sentence(sentence.to_owned()));
    assert!(paper.draw(whole(0, 1.0, 100, 100)).is_ok());
    let smaller = reader().bounds(Bounds { memory: 1 << 20, ..BOUNDS });
    let large = pages((100, 100), &[&"0 0 9 9 re f ".repeat(200_000)], "", &[]);
    let why = try_open(&smaller, &large, "").err();
    let sentence = "This file needs more than 1 MB of memory to show, so it wasn't read.";
    assert_eq!(why, Some(Refused::Sentence(sentence.to_owned())));
}

/// The time the system gives one program is over in the middle of a page:
/// another goes on, and nobody hears of it.
#[test]
fn a_program_that_is_worn_out_is_followed_by_another() {
    let Some(_closing) = can_be_closed_off() else { return };
    let short = reader().bounds(Bounds { processor: Duration::from_secs(1), ..BOUNDS });
    let many = "0.5 g 10 10 m 90 90 l 90 10 l f ".repeat(100);
    let mut paper = try_open(&short, &pages((100, 100), &[&many], "", &[]), "").unwrap();
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(4) {
        paper.draw(whole(0, 5.0, 500, 500)).unwrap();
    }
}

/// Files with a few bytes changed, or cut short: each is a document or a
/// sentence, and so is each of its pages.
#[test]
fn a_damaged_file_is_a_page_or_a_sentence() {
    let Some(_closing) = can_be_closed_off() else { return };
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut any = move |below: usize| {
        // xorshift: the same bytes each time.
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let reader = reader().bounds(Bounds { time: Duration::from_secs(10), ..BOUNDS });
    let files = [words((100, 100), &[&["some words"], &["more"]]), OWNED.to_vec(), endless()];
    for (number, file) in files.iter().enumerate() {
        let (mut shown, mut drawn) = (0, 0);
        for _ in 0..if number == 2 { 10 } else { 40 } {
            let mut bytes = file.clone();
            for _ in 0..=any(6) {
                let at = any(bytes.len());
                bytes[at] = any(256) as u8;
            }
            if any(4) == 0 {
                bytes.truncate(any(bytes.len()));
            }
            let Ok(mut paper) = try_open(&reader, &bytes, "") else { continue };
            shown += 1;
            // The last: the first of the third one has no end.
            let last = paper.document.pages().len() - 1;
            drawn += usize::from(paper.draw(whole(last as u32, 1.0, 100, 100)).is_ok());
            let _ = paper.document.read(last, &Cancel::new());
        }
        eprintln!("file {number}: {shown} shown, {drawn} drawn");
        assert!(shown > 0 && drawn > 0);
    }
}

/// Pages that are their own parents, forms that draw themselves, a tree of
/// pages that never ends.
#[test]
fn what_names_itself_has_an_end() {
    let Some(_closing) = can_be_closed_off() else { return };
    let reader = reader().bounds(Bounds { time: Duration::from_secs(5), ..BOUNDS });
    let itself = stream(
        "/Type/XObject/Subtype/Form/BBox[0 0 100 100]/Resources<</XObject<</A 3 0 R>>>>",
        b"/A Do",
    );
    let mut paper =
        try_open(&reader, &pages((100, 100), &["/A Do"], "/XObject<</A 3 0 R>>", &[itself]), "")
            .unwrap();
    assert!(paper.draw(whole(0, 1.0, 100, 100)).is_ok());
    for kids in ["2 0 R", "2 0 R 2 0 R 3 0 R", "3 0 R 3 0 R"] {
        let tree = file(&[
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            format!("<</Type/Pages/Count 3/Kids[{kids}]/Parent 2 0 R>>").into_bytes(),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 100]>>".to_vec(),
        ]);
        let started = Instant::now();
        let opened = try_open(&reader, &tree, "");
        assert!(started.elapsed() < Duration::from_secs(8), "{kids}");
        eprintln!("{kids}: {:?}", opened.map(|paper| paper.document.pages().len()));
    }
}

/// The process has no fonts and no way to them: what the file only names came
/// through the app.
#[test]
fn a_font_that_is_not_in_the_file_is_this_computers() {
    let Some(_closing) = can_be_closed_off() else { return };
    let font = |order: &str, letters: &str| {
        format!(
            "/{order} <</Type/Font/Subtype/Type0/BaseFont/None/Encoding/{letters}/DescendantFonts[\
             <</Type/Font/Subtype/CIDFontType0/BaseFont/None/CIDSystemInfo<</Registry(Adobe)\
             /Ordering({order})/Supplement 2>>/FontDescriptor<</Type/FontDescriptor/FontName/None\
             /Flags 4>>>>]>>"
        )
    };
    let fonts = [
        font("Japan1", "UniJIS-UTF16-H"),
        font("GB1", "UniGB-UTF16-H"),
        font("CNS1", "UniCNS-UTF16-H"),
        font("Korea1", "UniKS-UTF16-H"),
    ];
    // あい, 们国, 們國 and 한국.
    for (name, letters, text) in [
        ("Japan1", "30423044", "あい"),
        ("GB1", "4EEC56FD", "们国"),
        ("CNS1", "5011570B", "們國"),
        ("Korea1", "D55CAD6D", "한국"),
    ] {
        let drawn = format!("BT /{name} 40 Tf 10 30 Td <{letters}> Tj ET");
        let bytes = pages((100, 100), &[&drawn], &format!("/Font<<{}>>", fonts.concat()), &[]);
        let mut paper = open(&bytes);
        let picture = paper.draw(whole(0, 1.0, 100, 100)).unwrap();
        let dark = picture.bgra.iter().filter(|byte| **byte < 128).count();
        eprintln!("{text}: {dark}");
        assert!(dark > 500 || cfg!(not(target_os = "macos")), "{text}: {dark}");
        assert_eq!(paper.read(0).text, text);
    }
}

/// Another program in the reader's place.
#[cfg(unix)]
fn stand_in(folder: &Path, script: &str) -> Reader {
    use std::os::unix::fs::PermissionsExt;
    let program = folder.join("stand-in");
    std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Reader::new(processes(), program)
}

/// Whatever the program says, or doesn't: it read a file from anywhere.
#[cfg(unix)]
#[test]
fn a_reader_that_fails_is_a_sentence() {
    let folder = tempfile::tempdir().unwrap();
    let paper = words((100, 100), &[&["a"]]);
    for script in [
        "exit 3",
        "head -c 10 > /dev/null",
        "kill -SEGV $$",
        "echo",
        // No pages, and more than there are bytes for.
        "printf '\\2\\0\\0\\0\\0\\0\\0\\0'",
        "printf '\\2\\0\\0\\0\\377\\377\\377\\377'",
        "printf '\\2\\0\\0\\0\\2\\0\\0\\0\\0\\0'",
        // A question that is none.
        "printf '\\1\\0\\0\\0\\7\\0\\0\\0'",
    ] {
        let why = try_open(&stand_in(folder.path(), script), &paper, "").err();
        assert_eq!(why, Some(Refused::Sentence(DAMAGED.to_owned())), "{script}");
    }
    // A page of 1 × 1 with nothing behind it, however often it is started.
    let open = "printf '\\2\\0\\0\\0\\1\\0\\0\\0\\0\\0\\200\\77\\0\\0\\200\\77'";
    for then in
        ["exit 0", "printf '\\6\\0\\0\\0abc'", "printf '\\7\\0\\0\\0\\1\\0\\0\\0a\\2\\0\\0\\0'"]
    {
        let reader = stand_in(folder.path(), &format!("{open}; {then}"));
        let mut paper = try_open(&reader, &paper, "").unwrap();
        let why = Undone::Sentence("This page can't be drawn.".to_owned());
        assert_eq!(paper.draw(whole(0, 1.0, 1, 1)).unwrap_err(), why, "{then}");
        assert_eq!(paper.document.read(0, &Cancel::new()).unwrap_err(), why, "{then}");
    }
}

#[test]
fn the_process_has_no_way_out() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    has_no_way_out(PROGRAM.as_ref(), folder.path(), &[]);
}

#[cfg(windows)]
#[test]
fn a_reader_that_was_started_open_says_so() {
    overterm_reader::test_support::says_that_it_is_open(PROGRAM.as_ref());
}
