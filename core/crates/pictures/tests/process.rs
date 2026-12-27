//! Pictures read by the process as the app has them read, and what it is kept
//! from.

use std::path::Path;
use std::time::{Duration, Instant};

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, DynamicImage, ImageFormat, Rgba, RgbaImage};
use overterm_pictures::process::BOUNDS;
use overterm_pictures::{Coding, Decoded, FILE, Reader};
use overterm_reader::test_support::{can_be_closed_off, has_no_way_out, processes};
use overterm_reader::{Bounds, Cancel};

const PROGRAM: &str = env!("CARGO_BIN_EXE_overterm-picture");
const DAMAGED: &str = "This image can't be shown.";

fn reader() -> Reader {
    Reader::new(processes(), PROGRAM)
}

fn read(bytes: impl Into<Vec<u8>>, coding: Coding) -> Result<Decoded, String> {
    reader().read(bytes.into(), coding, &Cancel::new())
}

fn written(image: &RgbaImage, format: ImageFormat) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let image = DynamicImage::ImageRgba8(image.clone());
    let image = if format == ImageFormat::Jpeg { image.to_rgb8().into() } else { image };
    image.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

fn half_red() -> RgbaImage {
    RgbaImage::from_fn(
        40,
        30,
        |x, _| {
            if x < 20 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) }
        },
    )
}

fn is_near(pixel: [u8; 4], wanted: [u8; 4]) -> bool {
    pixel.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 12)
}

#[test]
fn every_kind_that_is_written_is_read() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    for (name, format) in [
        ("a.png", ImageFormat::Png),
        ("a.jpg", ImageFormat::Jpeg),
        ("a.gif", ImageFormat::Gif),
        ("a.webp", ImageFormat::WebP),
        ("a.tiff", ImageFormat::Tiff),
        ("a.bmp", ImageFormat::Bmp),
        ("a.ico", ImageFormat::Ico),
    ] {
        let path = folder.path().join(name);
        let bytes = written(&half_red(), format);
        std::fs::write(&path, &bytes).unwrap();
        let extension = name.split_once('.').unwrap().1;
        let read = reader()
            .file(&path, extension, Coding::Png, &Cancel::new())
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        assert_eq!((read.size, read.bytes), ((40, 30), bytes.len() as u64), "{name}");
        assert!(read.moves.is_none() && read.note.is_none(), "{name}");
        let pixels = &read.bitmap.rgba;
        for (at, wanted) in [(40 * 15 + 5, [255, 0, 0, 255]), (40 * 15 + 35, [0, 0, 255, 255])] {
            assert!(is_near(pixels[at], wanted), "{name}: {:?} for {wanted:?}", pixels[at]);
        }
    }
}

#[test]
fn what_cannot_be_shown_says_why() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    let read = |name: &str| {
        let path = folder.path().join(name);
        reader().file(&path, "png", Coding::Png, &Cancel::new()).unwrap_err()
    };
    assert_eq!(read("missing.png"), "The file can't be read.");
    assert_eq!(read("."), "Not a regular file.");
    let whole = written(&half_red(), ImageFormat::Png);
    std::fs::write(folder.path().join("cut.png"), &whole[..60]).unwrap();
    assert_eq!(read("cut.png"), DAMAGED);
    // Its size is only said, not there: nothing is made of it.
    let large = std::fs::File::create(folder.path().join("large.png")).unwrap();
    large.set_len(FILE + 1).unwrap();
    assert_eq!(read("large.png"), "Too large to preview here (100 MB).");
    let none = Reader::new(processes(), folder.path().join("nothing"));
    let error = none.read(whole, Coding::Png, &Cancel::new()).unwrap_err();
    assert_eq!(error, "This build of Overterm has no picture reader.");
}

/// Turned by a quarter, and written by macOS itself: 400 × 300, its left half
/// red.
const TURNED: &[u8] = include_bytes!("turned.heic");

/// 100 × 75 with all of its colours (4:4:4), which macOS draws another way.
#[cfg(target_os = "macos")]
const WHOLE: &[u8] = include_bytes!("whole.heic");

#[cfg(target_os = "macos")]
#[test]
fn heic_is_read_by_the_systems_own_decoder() {
    let folder = tempfile::tempdir().unwrap();
    let [file, png] = ["a.heic", "a.png"].map(|name| folder.path().join(name));
    std::fs::write(&file, TURNED).unwrap();
    let mut sips = std::process::Command::new("/usr/bin/sips");
    sips.args(["-s", "format", "png"]).arg(&file).arg("--out").arg(&png);
    let _ = sips.output().unwrap();
    if !png.is_file() {
        eprintln!("not run: this macOS doesn't read HEIC itself");
        return;
    }
    let read = read(TURNED, Coding::Heic).unwrap();
    assert_eq!((read.size, read.bitmap.width, read.bitmap.height), ((300, 400), 300, 400));
    let [top, bottom] = [50, 350].map(|row| read.bitmap.rgba[300 * row + 150]);
    assert!(is_near(top, [255, 0, 0, 255]) && is_near(bottom, [0, 0, 255, 255]), "{top:?}");
    let whole = self::read(WHOLE, Coding::Heic).unwrap();
    assert_eq!(whole.size, (100, 75));
    let [left, right] = [10, 90].map(|column| whole.bitmap.rgba[100 * 40 + column]);
    assert!(is_near(left, [255, 0, 0, 255]) && is_near(right, [0, 0, 255, 255]), "{left:?}");
    // Half of one, and another kind by its name.
    for bytes in [&TURNED[..TURNED.len() / 2], &written(&half_red(), ImageFormat::Png)] {
        assert_eq!(self::read(bytes, Coding::Heic).unwrap_err(), DAMAGED);
    }
    // What the system's libraries take counts too.
    let small = reader().bounds(Bounds { memory: 2 << 20, ..BOUNDS });
    let error = small.read(TURNED.to_vec(), Coding::Heic, &Cancel::new()).unwrap_err();
    assert_eq!(error, "This file needs more than 2 MB of memory to show, so it wasn't read.");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn heic_has_its_sentence_elsewhere() {
    let error = read(TURNED, Coding::Heic).unwrap_err();
    assert_eq!(error, "Overterm can't show HEIC pictures here yet.");
}

fn svg(inside: &str) -> Vec<u8> {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='300' height='100'>{inside}</svg>")
        .into_bytes()
}

/// How many of its pixels have something on them.
fn drawn(inside: &str) -> usize {
    let read = read(svg(inside), Coding::Svg).unwrap();
    read.bitmap.rgba.iter().filter(|pixel| pixel[3] > 0).count()
}

/// The process has no fonts and no way to them: these came through the app.
#[test]
fn a_drawing_has_its_words() {
    let Some(_closing) = can_be_closed_off() else { return };
    let words = |words: &str, more: &str| {
        drawn(&format!("<text x='10' y='70' font-size='60' {more}>{words}</text>"))
    };
    let some = words("Words", "font-family='sans-serif'");
    if some == 0 {
        // A bare computer, as some of CI's.
        eprintln!("not run: there are no fonts here");
        return;
    }
    assert!(some > 100_000, "{some}");
    assert!(words("WordsWords", "font-family='sans-serif'") > some * 3 / 2);
    // Nobody has it: another one is taken.
    assert!(words("Words", "font-family='No Such Font'") > 50_000);
    // Two at once, and each of them twice.
    let two = "<tspan font-weight='bold'>W</tspan>W<tspan font-weight='bold'>W</tspan>W";
    assert!(words(two, "font-family='monospace'") > 50_000);
}

/// Letters most fonts lack, and pictures of one: from fonts of their own.
#[cfg(target_os = "macos")]
#[test]
fn a_letter_the_font_lacks_comes_from_another() {
    let words = |words: &str| {
        drawn(&format!("<text x='10' y='70' font-size='60' font-family='Menlo'>{words}</text>"))
    };
    for letter in ["\u{6F22}\u{5B57}", "\u{5D0}\u{5D1}", "\u{1F600}"] {
        assert!(words(letter) > 10_000, "{letter}");
    }
    // One that no font has is drawn as a box, or not at all.
    words("\u{10FFFD}");
}

#[test]
fn what_takes_too_much_or_too_long_is_a_sentence() {
    let Some(_closing) = can_be_closed_off() else { return };
    let large = written(&RgbaImage::new(2000, 2000), ImageFormat::Png);
    let small = reader().bounds(Bounds { memory: 10 << 20, ..BOUNDS });
    let error = small.read(large.clone(), Coding::Png, &Cancel::new()).unwrap_err();
    assert_eq!(error, "This file needs more than 10 MB of memory to show, so it wasn't read.");
    let hurried = reader().bounds(Bounds { time: Duration::ZERO, ..BOUNDS });
    for (bytes, coding, why) in [
        (large.clone(), Coding::Png, "Reading this image took too long, so it was stopped."),
        (svg(""), Coding::Svg, "This SVG takes too long to draw."),
    ] {
        assert_eq!(hurried.read(bytes, coding, &Cancel::new()).unwrap_err(), why);
    }
    let cancel = Cancel::new();
    cancel.cancel();
    let error = reader().read(large, Coding::Png, &cancel).unwrap_err();
    assert_eq!(error, "Reading this file was stopped.");
}

/// Blurred over and over: a drawing that would take minutes, stopped by the
/// person after a moment.
#[test]
fn a_stop_ends_it() {
    let Some(_closing) = can_be_closed_off() else { return };
    let blur = "<feGaussianBlur stdDeviation='40'/>".repeat(5000);
    let slow = format!(
        "<filter id='a' x='0' y='0' width='1' height='1'>{blur}</filter>\
         <rect width='300' height='100' filter='url(#a)'/>"
    );
    let cancel = Cancel::new();
    let started = Instant::now();
    std::thread::scope(|scope| {
        let reading = scope.spawn(|| reader().read(svg(&slow), Coding::Svg, &cancel).unwrap_err());
        std::thread::sleep(Duration::from_millis(300));
        assert!(!reading.is_finished());
        cancel.cancel();
        assert_eq!(reading.join().unwrap(), "Reading this file was stopped.");
    });
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// Files of every kind with a few bytes changed, or cut short: each is a
/// picture or a sentence, whatever became of its process.
#[test]
fn a_damaged_file_is_a_picture_or_a_sentence() {
    let Some(_closing) = can_be_closed_off() else { return };
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut any = move |below: usize| {
        // xorshift: the same bytes each time.
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let mut files = vec![
        (Coding::Gif, blinking(3, Repeat::Infinite)),
        (Coding::Svg, svg("<g id='a'><rect width='9' height='9'/></g><use href='#a' x='20'/>")),
    ];
    for (coding, format) in [
        (Coding::Png, ImageFormat::Png),
        (Coding::Jpeg, ImageFormat::Jpeg),
        (Coding::Webp, ImageFormat::WebP),
        (Coding::Tiff, ImageFormat::Tiff),
        (Coding::Bmp, ImageFormat::Bmp),
        (Coding::Ico, ImageFormat::Ico),
    ] {
        files.push((coding, written(&half_red(), format)));
    }
    if cfg!(target_os = "macos") {
        files.push((Coding::Heic, TURNED.to_vec()));
    }
    for (coding, file) in files {
        let mut shown = 0;
        for _ in 0..if coding == Coding::Heic { 8 } else { 30 } {
            let mut bytes = file.clone();
            for _ in 0..=any(4) {
                let at = any(bytes.len());
                bytes[at] = any(256) as u8;
            }
            if any(4) == 0 {
                bytes.truncate(any(bytes.len()));
            }
            match read(bytes, coding) {
                Ok(_) => shown += 1,
                // Of the file, that is: the reader itself did its work.
                Err(why) => assert!(
                    !why.contains("picture reader") && !why.contains("took too long"),
                    "{coding:?}: {why}"
                ),
            }
        }
        eprintln!("{coding:?}: {shown} shown");
    }
}

/// Red and green in turn.
fn blinking(frames: usize, repeat: Repeat) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = GifEncoder::new(&mut bytes);
    encoder.set_repeat(repeat).unwrap();
    for number in 0..frames {
        let color = if number % 2 == 0 { [255, 0, 0, 255] } else { [0, 255, 0, 255] };
        let image = RgbaImage::from_pixel(16, 16, Rgba(color));
        let delay = Delay::from_numer_denom_ms(20, 1);
        encoder.encode_frame(image::Frame::from_parts(image, 0, 0, delay)).unwrap();
    }
    drop(encoder);
    bytes
}

#[test]
fn one_that_moves_plays_as_often_as_it_says() {
    let Some(_closing) = can_be_closed_off() else { return };
    let long = Duration::from_secs(20);
    let play = |file: Vec<u8>| {
        let moves = read(file, Coding::Gif).unwrap().moves.expect("it moves");
        reader().play(&moves, |frame| (frame.bitmap.rgba[0][0], frame.lasts.as_millis()))
    };
    let playing = play(blinking(3, Repeat::Infinite));
    let seen: Vec<_> = (0..7).map(|_| playing.wait(long).unwrap()).collect();
    assert_eq!(seen, [255, 0, 255, 255, 0, 255, 255].map(|red| (red, 20)));

    let playing = play(blinking(2, Repeat::Finite(2)));
    let mut count = 0;
    while playing.wait(long).is_ok() {
        count += 1;
    }
    assert_eq!(count, 4);
    assert!(read(blinking(1, Repeat::Infinite), Coding::Gif).unwrap().moves.is_none());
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
    let read = |script: &str, coding: Coding| {
        let reader = stand_in(folder.path(), script);
        reader.read(vec![1; 100], coding, &Cancel::new()).unwrap_err()
    };
    for script in [
        "exit 3",
        "head -c 10 > /dev/null",
        "kill -SEGV $$",
        "echo",
        // A picture of 65,535 × 65,535, one without a height, one of a size
        // of nothing, and half of one.
        "printf '\\2\\0\\0\\0\\1\\0\\0\\0\\1\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\377\\377\\0\\0\\377\\377\\0\\0'",
        "printf '\\2\\0\\0\\0\\1\\0\\0\\0\\1\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\1\\0\\0\\0\\0\\0\\0\\0'",
        "printf '\\2\\0\\0\\0\\0\\0\\0\\0\\1\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\1\\0\\0\\0\\1\\0\\0\\0abcd'",
        "printf '\\2\\0\\0\\0\\1\\0\\0\\0\\1\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\1\\0\\0\\0\\1\\0\\0\\0ab'",
        // A question that is none.
        "printf '\\1\\0\\0\\0\\7\\0\\0\\0'",
    ] {
        assert_eq!(read(script, Coding::Png), DAMAGED, "{script}");
        assert_eq!(read(script, Coding::Svg), "This SVG can't be drawn.", "{script}");
    }
    let whole = "printf '\\2\\0\\0\\0\\1\\0\\0\\0\\1\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\0\\1\\0\\0\\0\\1\\0\\0\\0abcd'";
    let reader = stand_in(folder.path(), whole);
    let read = reader.read(vec![1; 100], Coding::Png, &Cancel::new()).unwrap();
    assert_eq!(read.bitmap.rgba, [*b"abcd"]);
}

/// Nobody looks at it any more: nothing goes on behind their back.
#[cfg(unix)]
#[test]
fn what_plays_ends_with_who_looks() {
    let folder = tempfile::tempdir().unwrap();
    let moves = read(blinking(3, Repeat::Infinite), Coding::Gif).unwrap().moves.unwrap();
    let pid = folder.path().join("pid");
    let script = format!("echo $$ > '{}'; exec sleep 100", pid.display());
    let playing = stand_in(folder.path(), &script).play(&moves, |frame| frame);
    let until = |what: &str, is_so: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !is_so() {
            assert!(started.elapsed() < Duration::from_secs(20), "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let read = || std::fs::read_to_string(&pid).unwrap_or_default().trim().to_owned();
    until("it starts", &|| !read().is_empty());
    // A signal of 0 asks only whether it is there.
    let is_there = |pid: &str| {
        let asked = std::process::Command::new("/bin/kill").args(["-0", pid]).output();
        asked.unwrap().status.success()
    };
    let pid = read();
    assert!(is_there(&pid));
    drop(playing);
    until("it ends", &|| !is_there(&pid));
}

#[test]
fn the_process_has_no_way_out() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    // The second is how HEIC is read: the system's decoder can be reached,
    // and these can't.
    for rest in [&[][..], &["decoder"]] {
        has_no_way_out(PROGRAM.as_ref(), folder.path(), rest);
    }
}

#[cfg(windows)]
#[test]
fn a_reader_that_was_started_open_says_so() {
    overterm_reader::test_support::says_that_it_is_open(PROGRAM.as_ref());
}
