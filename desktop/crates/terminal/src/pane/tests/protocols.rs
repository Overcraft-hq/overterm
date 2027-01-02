//! Kitty's keyboard and images and the shells' own marks, from the bytes a
//! program writes to what the pane draws and writes back.

use super::*;
use ghostty_vt::{CommandStep, Layer, PromptKind};
use gpui::Keystroke;

/// What is written as a key is pressed, held for one more, and let go of.
fn strike(
    pane: &Pane,
    key: &'static str,
    typed: Option<&str>,
    cx: &mut VisualTestContext,
) -> [String; 3] {
    let mut keystroke = Keystroke::parse(key).expect("a key");
    keystroke.key_char = typed.map(str::to_owned);
    let [pressed, held] = [false, true].map(|is_held| {
        let keystroke = keystroke.clone();
        cx.simulate_event(KeyDownEvent { keystroke, is_held, prefer_character_input: false });
        written(pane, cx)
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    [pressed, held, written(pane, cx)]
}

/// Against the protocol's own page. `1u` and the like are after `CSI`.
#[gpui::test]
fn every_flag_of_the_kitty_keyboard(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let expected: &[(u8, &'static str, Option<&str>, [&str; 3])] = &[
        (0, "a", Some("a"), ["a", "a", ""]),
        (0, "escape", None, ["\x1b", "\x1b", ""]),
        // What would be taken for something else is told apart.
        (1, "a", Some("a"), ["a", "a", ""]),
        (1, "ctrl-a", None, ["\x1b[97;5u", "\x1b[97;5u", ""]),
        (1, "escape", None, ["\x1b[27u", "\x1b[27u", ""]),
        (1, "enter", None, ["\r", "\r", ""]),
        (1, "shift-enter", None, ["\x1b[13;2u", "\x1b[13;2u", ""]),
        (1, "up", None, ["\x1b[A", "\x1b[A", ""]),
        // What happens to a key, but for the three that leave a shell usable.
        (3, "a", Some("a"), ["a", "a", "\x1b[97;1:3u"]),
        (3, "ctrl-a", None, ["\x1b[97;5u", "\x1b[97;5:2u", "\x1b[97;5:3u"]),
        (3, "enter", None, ["\r", "\r", ""]),
        (3, "tab", None, ["\t", "\t", ""]),
        (3, "backspace", None, ["\x7f", "\x7f", ""]),
        (3, "up", None, ["\x1b[1;1:1A", "\x1b[1;1:2A", "\x1b[1;1:3A"]),
        (3, "f5", None, ["\x1b[15~", "\x1b[15;1:2~", "\x1b[15;1:3~"]),
        // The key's other names.
        (13, "shift-a", Some("A"), ["\x1b[97:65;2u", "\x1b[97:65;2u", ""]),
        // Every key as an escape.
        (8, "a", Some("a"), ["\x1b[97u", "\x1b[97u", ""]),
        (8, "enter", None, ["\x1b[13u", "\x1b[13u", ""]),
        (8, "tab", None, ["\x1b[9u", "\x1b[9u", ""]),
        (8, "backspace", None, ["\x1b[127u", "\x1b[127u", ""]),
        (11, "enter", None, ["\x1b[13u", "\x1b[13;1:2u", "\x1b[13;1:3u"]),
        // And the text that comes of it.
        (24, "ş", Some("ş"), ["\x1b[351;;351u", "\x1b[351;;351u", ""]),
        (31, "shift-a", Some("A"), ["\x1b[97:65;2;65u", "\x1b[97:65;2:2;65u", "\x1b[97:65;2:3u"]),
        (31, "ctrl-a", None, ["\x1b[97;5u", "\x1b[97;5:2u", "\x1b[97;5:3u"]),
    ];
    for (flags, key, typed, bytes) in expected {
        feed(&pane, &format!("\x1b[={flags}u"), cx);
        assert_eq!(strike(&pane, key, *typed, cx), *bytes, "{key} with {flags}");
        feed(&pane, "\x1b[?u", cx);
        assert_eq!(written(&pane, cx), format!("\x1b[?{flags}u"));
    }
}

#[gpui::test]
fn modifiers_alone_are_told_where_every_key_is(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let none = gpui::Modifiers::none();
    feed(&pane, "\x1b[=3u", cx);
    written(&pane, cx);
    cx.simulate_modifiers_change(gpui::Modifiers::shift());
    cx.simulate_modifiers_change(none);
    assert_eq!(written(&pane, cx), "");
    feed(&pane, "\x1b[=11u", cx);
    cx.simulate_modifiers_change(gpui::Modifiers::shift());
    assert_eq!(written(&pane, cx), "\x1b[57441;2u");
    cx.simulate_modifiers_change(none);
    assert_eq!(written(&pane, cx), "\x1b[57441;1:3u");
    // Caps Lock, on and off, and as the others are pressed.
    cx.simulate_capslock_change(true);
    assert_eq!(written(&pane, cx), "\x1b[57358;65u");
    let held = ModifiersChangedEvent {
        modifiers: gpui::Modifiers::control(),
        capslock: gpui::Capslock { on: true },
    };
    cx.simulate_event(held);
    assert_eq!(written(&pane, cx), "\x1b[57442;69u");
    cx.simulate_event(ModifiersChangedEvent::default());
    assert_eq!(written(&pane, cx), "\x1b[57358;1:3u\x1b[57442;1:3u");
}

/// A Mac says nothing of a key let go of while Command is held.
#[cfg(target_os = "macos")]
#[gpui::test]
fn a_key_with_command_is_let_go_of_with_it(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "\x1b[=11u", cx);
    written(&pane, cx);
    cx.simulate_modifiers_change(gpui::Modifiers::command());
    cx.simulate_keystrokes("cmd-u");
    assert_eq!(written(&pane, cx), "\x1b[57444;9u\x1b[117;9u");
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    assert_eq!(written(&pane, cx), "\x1b[117;9:3u\x1b[57444;1:3u");
    // It was down still: not told twice, and the next time as ever.
    release("u", cx);
    assert_eq!(written(&pane, cx), "");
    assert_eq!(strike(&pane, "u", Some("u"), cx)[2], "\x1b[117;1:3u");
}

#[gpui::test]
fn each_screen_has_flags_of_its_own(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let escape = |cx: &mut VisualTestContext| strike(&pane, "escape", None, cx)[0].clone();
    feed(&pane, "\x1b[>1u\x1b[?1049h", cx);
    written(&pane, cx);
    assert_eq!(escape(cx), "\x1b");
    feed(&pane, "\x1b[>5u\x1b[>15u\x1b[<u\x1b[?u", cx);
    assert_eq!(written(&pane, cx), "\x1b[?5u");
    // It leaves without a word: the other screen's are as they were.
    feed(&pane, "\x1b[?1049l\x1b[?u", cx);
    assert_eq!(written(&pane, cx), "\x1b[?1u");
    assert_eq!(escape(cx), "\x1b[27u");
    // More are taken back than were given.
    feed(&pane, "\x1b[<9u", cx);
    assert_eq!(escape(cx), "\x1b");
    // And without end: the oldest are forgotten.
    feed(&pane, &"\x1b[>1u".repeat(10_000), cx);
    feed(&pane, "\x1b[<100u\x1b[?u", cx);
    assert_eq!(written(&pane, cx), "\x1b[?0u");
}

/// A program that dies with every key an escape leaves the shell unusable but
/// for what the app can do: Reset.
/// As Ghostty tells it: at once, and then as it changes.
#[gpui::test]
fn a_program_that_begins_to_listen_hears_who_has_the_keyboard(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    written(&pane, cx);
    feed(&pane, "\x1b[?1004h", cx);
    assert_eq!(written(&pane, cx), "\x1b[I");
    cx.update(|window, cx| window.blur(cx));
    assert_eq!(written(&pane, cx), "\x1b[O");
    feed(&pane, "\x1b[?1004l", cx);
    feed(&pane, "\x1b[?1004h", cx);
    assert_eq!(written(&pane, cx), "\x1b[O");
}

#[gpui::test]
fn flags_left_behind_go_with_a_reset(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    bind(&pane, &["ctrl+shift+f9=reset"], cx);
    feed(&pane, "\x1b[=31u", cx);
    cx.simulate_keystrokes("ctrl-shift-f9");
    written(&pane, cx);
    assert_eq!(strike(&pane, "a", Some("a"), cx), ["a", "a", ""]);
}

/// An image of one colour, sent with `control`.
fn image(control: &str, (width, height): (usize, usize), pixel: [u8; 4]) -> String {
    use std::fmt::Write as _;
    // Three pixels are twelve bytes, sixteen letters with nothing left over.
    let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    let bytes = pixel.repeat(width * height);
    for three in bytes.chunks(3) {
        let bits = three.iter().fold(0_u32, |bits, byte| bits << 8 | u32::from(*byte));
        let bits = bits << (8 * (3 - three.len()));
        for place in 0..4 {
            let letter = letters[(bits >> (18 - 6 * place) & 63) as usize];
            text.push(if place <= three.len() { char::from(letter) } else { '=' });
        }
    }
    let mut sent = String::new();
    let mut control = format!("{control},f=32,s={width},v={height},");
    let pieces = text.as_bytes().chunks(4096);
    let last = pieces.len() - 1;
    for (at, piece) in pieces.enumerate() {
        let more = u8::from(at != last);
        let piece = std::str::from_utf8(piece).expect("letters");
        write!(sent, "\x1b_G{control}m={more};{piece}\x1b\\").expect("written");
        control.clear();
    }
    sent
}

/// Of each image drawn: its layer, the cell its corner is in, the cells it
/// covers, and its first pixel, red first.
type Shown = (Layer, (f32, f32), (f32, f32), [u8; 4]);

fn shown(pane: &Pane, cx: &mut VisualTestContext) -> Vec<Shown> {
    cx.run_until_parked();
    pane.update(cx, |pane, _| {
        let metrics = pane.inks.as_ref().expect("drawn").metrics;
        let cells = |x: f32, y: f32| (x / metrics.width, y / metrics.height);
        let pictures = pane.placed(&pane.frame, &metrics).into_iter();
        pictures
            .map(|one| {
                let (x, y, width, height) = one.seen;
                let bytes = one.image.as_bytes(0).expect("pixels");
                let pixel = [bytes[2], bytes[1], bytes[0], bytes[3]];
                (one.layer, cells(x, y), cells(width, height), pixel)
            })
            .collect()
    })
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

#[gpui::test]
fn an_image_stays_with_its_text(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    written(&pane, cx);
    // Large enough to come in pieces.
    feed(&pane, "one\r\n  ", cx);
    feed(&pane, &image("a=T,i=1,c=4,r=2", (60, 40), RED), cx);
    assert_eq!(written(&pane, cx), "\x1b_Gi=1;OK\x1b\\");
    let at = |row: f32| vec![(Layer::AboveText, (2.0, row), (4.0, 2.0), RED)];
    assert_eq!(shown(&pane, cx), at(1.0));
    // Scrolled off by the program, and back by the person.
    let rows = pane.update(cx, |pane, _| pane.grid().rows);
    feed(&pane, &"\r\n".repeat(usize::from(rows)), cx);
    let above = shown(&pane, cx);
    assert!(above.is_empty() || above[0].1.1 < 0.0, "{above:?}");
    feed(&pane, &"\r\n".repeat(usize::from(rows)), cx);
    assert_eq!(shown(&pane, cx), []);
    wheel(&pane, ScrollDelta::Lines(point(0.0, 1000.0)), cx);
    assert_eq!(shown(&pane, cx), at(1.0));
    // Another width, and larger cells: the same cells of the text.
    cx.simulate_resize(gpui::size(px(500.), px(400.)));
    assert_eq!(shown(&pane, cx), at(1.0));
    pane.update(cx, |pane, cx| pane.zoom(Some(20.0), cx));
    cx.run_until_parked();
    wheel(&pane, ScrollDelta::Lines(point(0.0, 1000.0)), cx);
    assert_eq!(shown(&pane, cx), at(1.0));
    // The alternate screen has none of it, and it is there after.
    feed(&pane, "\x1b[?1049h", cx);
    assert_eq!(shown(&pane, cx), []);
    feed(&pane, "\x1b[?1049l", cx);
    wheel(&pane, ScrollDelta::Lines(point(0.0, 1000.0)), cx);
    assert_eq!(shown(&pane, cx), at(1.0));
}

#[gpui::test]
fn images_lie_over_each_other_and_are_deleted_one_by_one(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &image("a=t,i=1,q=2", (4, 4), RED), cx);
    feed(&pane, &image("a=t,i=2,q=2", (4, 4), BLUE), cx);
    assert_eq!(shown(&pane, cx), []);
    let place = |id: u32, name: u32, z: i32| {
        format!("\x1b[H\x1b_Ga=p,i={id},p={name},z={z},c=2,r=1,C=1,q=2\x1b\\")
    };
    feed(&pane, &(place(1, 1, 5) + &place(2, 1, 1) + &place(1, 2, -1)), cx);
    feed(&pane, &place(2, 2, -1_073_741_825), cx);
    let layers = |cx: &mut VisualTestContext| -> Vec<(Layer, [u8; 4])> {
        shown(&pane, cx).into_iter().map(|(layer, _, _, pixel)| (layer, pixel)).collect()
    };
    let (under, below, above) = (Layer::BelowBackgrounds, Layer::BelowText, Layer::AboveText);
    assert_eq!(layers(cx), [(under, BLUE), (below, RED), (above, BLUE), (above, RED)]);
    // One placement, then an image's every one with its pixels.
    feed(&pane, "\x1b_Ga=d,d=i,i=1,p=1,q=2\x1b\\", cx);
    assert_eq!(layers(cx), [(under, BLUE), (below, RED), (above, BLUE)]);
    feed(&pane, "\x1b_Ga=d,d=I,i=2,q=2\x1b\\", cx);
    assert_eq!(layers(cx), [(below, RED)]);
    written(&pane, cx);
    feed(&pane, "\x1b_Ga=p,i=2\x1b\\", cx);
    assert!(written(&pane, cx).contains("ENOENT"));
    assert_eq!(pane.update(cx, |pane, _| pane.pictures.len()), 1);
}

/// The next step of an animation takes a moment to be made ready, and the one
/// before is there until then.
#[gpui::test]
fn an_animation_is_never_blank(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &image("a=T,i=1,q=2,c=2,r=1", (4, 4), RED), cx);
    assert_eq!(shown(&pane, cx)[0].3, RED);
    let next = "\x1b[H".to_owned() + &image("a=T,i=1,q=2,c=2,r=1", (4, 4), BLUE);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.feed(next.as_bytes(), window, cx);
            pane.take_frame(cx);
            pane.show_pictures(window, cx);
            let metrics = pane.inks.as_ref().expect("drawn").metrics;
            let pictures = pane.placed(&pane.frame, &metrics);
            assert_eq!(pictures[0].image.as_bytes(0).expect("pixels")[..3], [0, 0, 255]);
        });
    });
    assert_eq!(shown(&pane, cx)[0].3, BLUE);
    assert_eq!(pane.update(cx, |pane, _| pane.pictures.len()), 1);
}

/// What a program leaves for the terminal in the folder for that is taken and
/// removed; any other file is let be, and neither is one read for a program
/// that only names it.
#[cfg(unix)]
#[gpui::test]
fn a_program_can_leave_an_image_in_the_temporary_folder(cx: &mut TestAppContext) {
    let (pane, cx) = open_shell(cx);
    // Red, green and blue, one byte short of nothing: `abc` as a pixel.
    let send = |medium: &str, file: &str| {
        format!(
            "printf abc > {file}; printf '\\033_Ga=T,q=1,f=24,s=1,v=1,t={medium};%s\\033\\\\' \
             \"$(printf %s {file} | base64 | tr -d '\\n')\""
        )
    };
    let good = "\"$TMPDIR/tty-graphics-protocol-1\"";
    run(&pane, &send("t", good), cx);
    until(&pane, cx, |pane| pane.frame.images.len() == 1);
    assert_eq!(shown(&pane, cx)[0].3, [b'a', b'b', b'c', 255]);
    run(&pane, &format!("test -e {good} || echo it is g''one"), cx);
    until(&pane, cx, |pane| pane.text().contains("it is gone"));
    let other = "\"$TMPDIR/another\"";
    for (medium, file) in [("t", other), ("f", good), ("f", other)] {
        // The refusal is typed into the shell, as anything a terminal says.
        run(
            &pane,
            &format!(
                "clear; {}; read -r -t 1 no; echo; test -e {file} && echo st''ill",
                send(medium, file)
            ),
            cx,
        );
        until(&pane, cx, |pane| pane.text().contains("still"));
        assert!(pane.update(cx, |pane, _| pane.terminal.frame().images.is_empty()), "{medium}");
    }
}

/// What the app is told of a pane's commands.
pub(super) type Steps = Arc<Mutex<Vec<CommandStep>>>;

/// What the pane tells of commands from now on. A shell's own pane is listened
/// to already: [`Shell::steps`].
pub(super) fn steps(pane: &Pane, cx: &mut VisualTestContext) -> (Steps, gpui::Subscription) {
    let all = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&all);
    let watching = cx.update(|_, cx| {
        cx.subscribe(pane, move |_, event, _| {
            if let PaneEvent::Said(Event::Command(mark)) = event {
                told.lock().unwrap().push(mark.step.clone());
            }
        })
    });
    (all, watching)
}

#[gpui::test]
fn commands_are_told_of_and_gone_between(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let (told, _watching) = steps(&pane, cx);
    let rows = usize::from(pane.update(cx, |pane, _| pane.grid().rows));
    for (name, code) in [("one", 0), ("two", 3), ("three", 130)] {
        feed(&pane, &format!("\x1b]133;A\x07$ \x1b]133;B\x07{name}\r\n"), cx);
        feed(&pane, &format!("\x1b]133;C;cmdline_url={name}%20it\x07"), cx);
        std::thread::sleep(Duration::from_millis(5));
        feed(&pane, &"out\r\n".repeat(rows), cx);
        feed(&pane, &format!("\x1b]133;D;{code}\x07"), cx);
    }
    feed(&pane, "\x1b]133;A\x07$ \x1b]133;B\x07", cx);
    let told = std::mem::take(&mut *told.lock().unwrap());
    let one = &told[4..8];
    let command = Some("two it".to_owned());
    assert_eq!(one[..2], [CommandStep::Prompt(PromptKind::Primary), CommandStep::Input]);
    assert_eq!(one[2], CommandStep::Output { command });
    let CommandStep::End { exit_code: Some(3), ran: Some(ran) } = one[3] else { panic!("{one:?}") };
    assert!((Duration::from_millis(5)..Duration::from_secs(5)).contains(&ran));

    bind(&pane, &["ctrl+shift+f8=jump_to_prompt:-1", "ctrl+shift+f9=jump_to_prompt:2"], cx);
    let top = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let text = pane.update(cx, |pane, _| pane.frame.text());
        text.lines().next().unwrap_or_default().to_owned()
    };
    for line in ["$ three", "$ two", "$ one"] {
        cx.simulate_keystrokes("ctrl-shift-f8");
        assert_eq!(top(cx), line);
    }
    cx.simulate_keystrokes("ctrl-shift-f9");
    assert_eq!(top(cx), "$ three");
}

#[gpui::test]
fn a_command_is_scrolled_to_from_outside(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let rows = usize::from(pane.update(cx, |pane, _| pane.grid().rows));
    for (name, code) in [("one", 0), ("", 0), ("two", 3), ("three", 0)] {
        feed(&pane, &format!("\x1b]133;A\x07$ \x1b]133;B\x07{name}\r\n"), cx);
        feed(&pane, &format!("\x1b]133;C;cmdline_url={name}\x07"), cx);
        feed(&pane, &"out\r\n".repeat(rows), cx);
        feed(&pane, &format!("\x1b]133;D;{code}\x07"), cx);
    }
    feed(&pane, "\x1b]133;A\x07$ \x1b]133;B\x07", cx);
    let placed = pane.update(cx, |pane, _| pane.placed_commands());
    let said: Vec<_> =
        placed.iter().map(|it| (it.number, it.ran.line.as_str(), it.ran.exit)).collect();
    assert_eq!(said, [(1, "one", Some(0)), (2, "two", Some(3)), (3, "three", Some(0))]);
    for (it, line) in placed.iter().zip(["$ one", "$ two", "$ three"]).rev() {
        pane.update(cx, |pane, cx| pane.show_row(it.row, cx));
        cx.run_until_parked();
        let (text, now) =
            pane.update(cx, |pane, _| (pane.frame.text(), pane.scroll_position().first));
        assert_eq!((text.lines().next(), now), (Some(line), it.row));
    }
    // Past the end is the end.
    pane.update(cx, |pane, cx| pane.show_row(u64::MAX, cx));
    assert!(pane.update(cx, |pane, _| pane.scroll_position().is_at_bottom()));
    feed(&pane, "\x1b[?1049h", cx);
    assert_eq!(pane.update(cx, |pane, _| pane.placed_commands()), []);
    pane.update(cx, |pane, cx| pane.show_row(0, cx));
    feed(&pane, "\x1b[?1049l", cx);
    assert!(pane.update(cx, |pane, _| pane.scroll_position().is_at_bottom()));
    assert_eq!(pane.update(cx, |pane, _| pane.placed_commands()), placed);
}

#[gpui::test]
fn what_the_last_command_printed_is_known(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let last = |cx: &mut VisualTestContext| {
        let last = pane.update(cx, |pane, _| pane.last_output());
        last.map(|(ran, text)| (ran.line, ran.exit, text))
    };
    let runs = |name: &str, prints: &str, cx: &mut VisualTestContext| {
        feed(&pane, &format!("\x1b]133;A\x07$ \x1b]133;B\x07{name}\r\n"), cx);
        feed(&pane, &format!("\x1b]133;C;cmdline_url={name}\x07{prints}"), cx);
    };
    let ends = |code: i32, cx: &mut VisualTestContext| {
        feed(&pane, &format!("\x1b]133;D;{code}\x07\x1b]133;A\x07$ \x1b]133;B\x07"), cx);
    };
    assert_eq!(last(cx), None);
    runs("ls", "a.rs\r\nb.rs\r\n", cx);
    assert_eq!(last(cx), None);
    ends(0, cx);
    let listed = Some(("ls".to_owned(), Some(0), "a.rs\nb.rs".to_owned()));
    assert_eq!(last(cx), listed);
    // One that runs has none yet, and Return on an empty line is no command.
    feed(&pane, "\r\n", cx);
    ends(0, cx);
    assert_eq!(last(cx), listed);
    runs("make", "no end", cx);
    assert_eq!(last(cx), listed);
    ends(2, cx);
    assert_eq!(last(cx), Some(("make".to_owned(), Some(2), "no end".to_owned())));
    runs("true", "", cx);
    ends(0, cx);
    assert_eq!(last(cx), Some(("true".to_owned(), Some(0), String::new())));
    // A screen cleared at a prompt is scrolled away, and still held.
    runs("ls", "a.rs\r\n", cx);
    ends(0, cx);
    feed(&pane, "\x1b[2J\x1b[H\x1b]133;A\x07$ \x1b]133;B\x07", cx);
    assert_eq!(last(cx), Some(("ls".to_owned(), Some(0), "a.rs".to_owned())));
    // Erased where it stood, there is other text now.
    runs("ls", "b.rs\r\n", cx);
    ends(0, cx);
    feed(&pane, "\x1b[H\x1b[J\x1b]133;A\x07$ \x1b]133;B\x07", cx);
    assert_eq!(last(cx), None);
}

/// Another limit is for the images that are there, as soon as it is set.
#[gpui::test]
fn no_room_for_images_takes_them_away(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &image("a=T,i=1,q=2,c=2,r=1", (4, 4), RED), cx);
    assert_eq!(shown(&pane, cx).len(), 1);
    apply(&pane, |settings| settings.image_bytes = 0, cx);
    assert_eq!(shown(&pane, cx), []);
    assert_eq!(pane.update(cx, |pane, _| (pane.pictures.len(), pane.memory().images)), (0, 0));
    feed(&pane, &image("a=T,i=2,q=2,c=2,r=1", (4, 4), RED), cx);
    assert_eq!(shown(&pane, cx), []);
}

#[gpui::test]
fn a_click_at_the_prompt_is_arrows_unless_it_is_for_something_else(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let link = "\x1b]8;;https://example.com\x07link\x1b]8;;\x07";
    feed(&pane, &format!("out\r\n\x1b]133;A;cl=line\x07$ \x1b]133;B\x07{link} words"), cx);
    written(&pane, cx);
    let none = gpui::Modifiers::none();
    let click = |col, row, count, modifiers, cx: &mut VisualTestContext| {
        let position = cell(&pane, col, row, cx);
        let button = gpui::MouseButton::Left;
        cx.simulate_event(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: count,
            first_mouse: false,
        });
        cx.simulate_mouse_up(position, button, modifiers);
        written(&pane, cx)
    };
    let left = |count: usize| "\x1b[D".repeat(count);
    assert_eq!(click(8, 1, 1, none, cx), left(4));
    assert_eq!(click(1, 0, 1, none, cx), "");
    // A link is a place as any other, and opened with the key held.
    assert_eq!(click(3, 1, 1, none, cx), left(9));
    let held = if cfg!(target_os = "macos") {
        gpui::Modifiers::command()
    } else {
        gpui::Modifiers::control()
    };
    assert_eq!(click(3, 1, 1, held, cx), "");
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com"));
    // The second of two selects a word, and so does a drag, even one that
    // comes back to where it began.
    assert_eq!(click(8, 1, 2, none, cx), "");
    assert_eq!(selected(&pane, cx).as_deref(), Some("words"));
    drag(&pane, (8, 1), (10, 1), cx);
    assert_eq!(written(&pane, cx), "");
    let (from, to) = (cell(&pane, 8, 1, cx), cell(&pane, 12, 1, cx));
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, none);
    cx.simulate_mouse_move(from, gpui::MouseButton::Left, none);
    cx.simulate_mouse_up(from, gpui::MouseButton::Left, none);
    assert_eq!(written(&pane, cx), "");
    // What was selected is let go of by the click that moves.
    click(8, 1, 2, none, cx);
    assert_eq!(click(8, 1, 1, none, cx), left(4));
    // On from what is selected, with Shift.
    assert_eq!(click(10, 1, 1, gpui::Modifiers::shift(), cx), "");
    feed(&pane, "\x1b[?1049h", cx);
    assert_eq!(click(8, 1, 1, none, cx), "");
    feed(&pane, "\x1b[?1049l", cx);
    apply(&pane, |settings| settings.click_to_move = false, cx);
    assert_eq!(click(8, 1, 1, none, cx), "");
}
