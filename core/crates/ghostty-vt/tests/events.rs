//! Everything a program can say beyond the text, and every reply.

mod common;

use common::{at, events, fed, options, replies, screen, terminal};
use ghostty_vt::{
    Clipboard, Colors, CommandStep, Directory, Event, MouseTracking, Need, Options, PointerShape,
    Progress, PromptKind, Rgb, Size, Status, StatusState, Terminal,
};
use std::path::PathBuf;
use std::time::Duration;

#[test]
fn titles_folders_and_bells() {
    let mut terminal = terminal(20, 3);
    let title = |text: &str| Event::Title(text.to_owned());
    assert_eq!(events(&mut terminal, "\x1b]2;a \u{15f}\x07"), [title("a \u{15f}")]);
    assert_eq!(events(&mut terminal, "\x1b]0;b\x1b\\"), [title("b")]);
    assert_eq!(events(&mut terminal, "\x1b]2;\x07"), [title("")]);
    let folder = Directory { host: Some("box".into()), path: PathBuf::from("/a b") };
    let said = events(&mut terminal, "\x1b]7;file://box/a%20b\x07");
    assert_eq!(said, [Event::Directory(folder)]);
    // Three bells in one go are one; it is the caller that rings.
    assert_eq!(events(&mut terminal, "\x07\x07\x07"), [Event::Bell]);
    assert_eq!(events(&mut terminal, "\x07"), [Event::Bell]);
}

#[test]
fn notifications_and_progress() {
    let mut terminal = terminal(20, 3);
    let note =
        |title: &str, body: &str| Event::Notification { title: title.into(), body: body.into() };
    assert_eq!(events(&mut terminal, "\x1b]9;done\x07"), [note("", "done")]);
    assert_eq!(events(&mut terminal, "\x1b]777;notify;T;B;C\x07"), [note("T", "B;C")]);
    let progress = |state| [Event::Progress(state)];
    assert_eq!(events(&mut terminal, "\x1b]9;4;1;40\x07"), progress(Progress::At(40)));
    assert_eq!(events(&mut terminal, "\x1b]9;4;1;900\x07"), progress(Progress::At(100)));
    assert_eq!(events(&mut terminal, "\x1b]9;4;2\x07"), progress(Progress::Failed(None)));
    assert_eq!(events(&mut terminal, "\x1b]9;4;3\x07"), progress(Progress::Unknown));
    assert_eq!(events(&mut terminal, "\x1b]9;4;4;7\x07"), progress(Progress::Paused(Some(7))));
    assert_eq!(events(&mut terminal, "\x1b]9;4;0\x07"), progress(Progress::None));
}

#[test]
fn a_command_from_its_prompt_to_its_exit_code() {
    let mut terminal = terminal(20, 5);
    let said = events(
        &mut terminal,
        "\x1b]133;A\x07$ \x1b]133;B\x07ls -l\r\n\x1b]133;C;cmdline_url=ls%20-l\x07out\r\n\x1b]133;D;3\x07",
    );
    let mut steps = Vec::new();
    let mut places = Vec::new();
    for event in &said {
        let Event::Command(mark) = event else { panic!("{event:?}") };
        let mut step = mark.step.clone();
        if let CommandStep::End { ran, .. } = &mut step {
            assert!(ran.take().expect("a time") < Duration::from_secs(5));
        }
        steps.push(step);
        places.push(terminal.position(mark.at.as_ref().expect("a place")).expect("held"));
    }
    let expected = [
        CommandStep::Prompt(PromptKind::Primary),
        CommandStep::Input,
        CommandStep::Output { command: Some("ls -l".into()) },
        CommandStep::End { exit_code: Some(3), ran: None },
    ];
    assert_eq!(steps, expected);
    assert_eq!(places, [at(0, 0), at(2, 0), at(0, 1), at(0, 2)]);
    // They stay with their lines while others come.
    terminal.feed("more\r\n".repeat(20).as_bytes());
    terminal.resize(Size { cols: 10, ..Size::default() }).expect("resized");
    let Event::Command(mark) = &said[2] else { panic!() };
    assert_eq!(terminal.position(mark.at.as_ref().expect("a place")), Some(at(0, 1)));
    // Without an exit code there is none, and none is made up.
    let said = events(&mut terminal, "\x1b]133;D\x07");
    let Event::Command(mark) = &said[0] else { panic!("{said:?}") };
    assert_eq!(mark.step, CommandStep::End { exit_code: None, ran: None });
    // The alternate screen's are not kept places.
    let said = events(&mut terminal, "\x1b[?1049h\x1b]133;A\x07");
    let command = said.iter().find_map(|event| match event {
        Event::Command(mark) => Some(mark),
        _ => None,
    });
    assert!(command.expect("a mark").at.is_none());
}

#[test]
fn a_shell_at_its_prompt() {
    let mut terminal = fed(20, 5, "\x1b]133;A\x07$ \x1b]133;B\x07");
    assert!(terminal.is_at_prompt());
    terminal.feed(b"ls\r\n\x1b]133;C\x07out");
    assert!(!terminal.is_at_prompt());
}

#[test]
fn the_clipboard_is_the_persons() {
    let mut terminal = terminal(20, 3);
    let write = |clipboard, text: &str| Event::ClipboardWrite { clipboard, text: text.into() };
    let said = events(&mut terminal, "\x1b]52;c;xZ9l\x07");
    assert_eq!(said, [write(Clipboard::Standard, "\u{15f}e")]);
    let said = events(&mut terminal, "\x1b]52;p;aGk=\x07");
    assert_eq!(said, [write(Clipboard::Primary, "hi")]);
    assert_eq!(events(&mut terminal, "\x1b]52;c;!!\x07"), []);
    // Asked what is on it: the program hears nothing until it is answered.
    terminal.feed(b"\x1b]52;c;?\x07");
    let output = terminal.take_output();
    assert_eq!(output.events, [Event::ClipboardRead { clipboard: Clipboard::Standard }]);
    assert_eq!(output.replies, b"");
    terminal.answer_clipboard(Clipboard::Standard, "\u{15f}e");
    assert_eq!(terminal.take_output().replies, b"\x1b]52;c;xZ9l\x1b\\");
}

#[test]
fn the_kitty_clipboard_is_refused_as_it_asks_to_be() {
    let mut terminal = terminal(20, 3);
    terminal.feed(b"\x1b]5522;type=read;dGV4dC9wbGFpbg==\x1b\\");
    let output = terminal.take_output();
    assert_eq!(output.replies, b"\x1b]5522;type=read:status=EPERM\x1b\\");
    assert_eq!(output.events, []);
    terminal.feed(
        b"\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;aGk=\x1b\\\
          \x1b]5522;type=wdata\x1b\\",
    );
    let output = terminal.take_output();
    assert_eq!(output.replies, b"\x1b]5522;type=write:status=EPERM\x1b\\");
    assert_eq!(output.events, [], "told no, so the person is not asked");
}

#[test]
fn a_paste_event_gives_what_was_pasted_and_no_more() {
    let mut terminal = terminal(20, 3);
    terminal.feed(b"\x1b[?5522h");
    terminal.take_output();
    let told = terminal.paste("hello", false).expect("safe");
    let told = String::from_utf8(told).expect("text");
    assert!(told.starts_with("\x1b]5522;type=read:status=OK:pw="), "{told:?}");
    assert!(!told.contains("aGVsbG8="), "the text itself waits to be asked for");
    let password = &told["\x1b]5522;type=read:status=OK:pw=".len()..];
    let password = &password[..password.find('\x1b').expect("an end")];
    let read = format!("\x1b]5522;type=read:pw={password}:name=YXBw;dGV4dC9wbGFpbg==\x1b\\");
    let answer = replies(&mut terminal, &read);
    assert!(answer.contains("aGVsbG8="), "{answer:?}");
    let answer =
        replies(&mut terminal, "\x1b]5522;type=read:pw=bm8=:name=YXBw;dGV4dC9wbGFpbg==\x1b\\");
    assert!(answer.contains("EPERM") && !answer.contains("aGVsbG8="), "{answer:?}");
}

#[test]
fn modes_the_pane_acts_by() {
    let mut terminal = terminal(20, 3);
    let modes = |terminal: &mut Terminal, text: &str| {
        let said = events(terminal, text);
        let [Event::Modes(modes)] = said[..] else { panic!("{text:?}: {said:?}") };
        assert_eq!(modes, terminal.modes());
        modes
    };
    assert!(modes(&mut terminal, "\x1b[?2004h").bracketed_paste);
    assert!(modes(&mut terminal, "\x1b[?1004h").focus_reports);
    assert!(modes(&mut terminal, "\x1b[?1h").application_cursor);
    assert!(modes(&mut terminal, "\x1b[?2031h").color_scheme_reports);
    assert!(modes(&mut terminal, "\x1b[?2026h").synchronized_output);
    assert_eq!(modes(&mut terminal, "\x1b[>1u").kitty_keyboard, 1);
    assert_eq!(modes(&mut terminal, "\x1b[?9h").mouse, MouseTracking::Presses);
    assert_eq!(modes(&mut terminal, "\x1b[?1000h").mouse, MouseTracking::Clicks);
    assert_eq!(modes(&mut terminal, "\x1b[?1002h").mouse, MouseTracking::Drags);
    assert_eq!(modes(&mut terminal, "\x1b[?1003h").mouse, MouseTracking::Motion);
    // The one set last counts, and any one turned off is all of them off.
    assert_eq!(modes(&mut terminal, "\x1b[?1000h").mouse, MouseTracking::Clicks);
    assert_eq!(modes(&mut terminal, "\x1b[?9l").mouse, MouseTracking::Off);
    assert!(!modes(&mut terminal, "\x1b[?1007l").alternate_scroll);
    // On and off again in one go is nothing to tell.
    assert_eq!(events(&mut terminal, "\x1b[?2004l\x1b[?2004h"), []);
    let said = events(&mut terminal, "\x1bc");
    assert!(said.contains(&Event::Reset), "{said:?}");
}

#[test]
fn pointers_sizes_and_status() {
    let mut terminal = terminal(20, 3);
    let said = events(&mut terminal, "\x1b]22;pointer\x07");
    assert_eq!(said, [Event::Pointer(PointerShape::Pointer)]);
    let said = events(&mut terminal, "\x1b[8;30;100t");
    assert_eq!(said, [Event::ResizeRequest { cols: 100, rows: 30 }]);
    assert_eq!(terminal.size().cols, 20, "only asked for");
    let said = events(
        &mut terminal,
        "\x1b]7501;state=blocked:kind=permission:id=a:app=tool:msg=UnVuIGl0Pw==\x07",
    );
    let status = Status {
        state: StatusState::Blocked(Need::Permission),
        progress: None,
        id: "a".into(),
        app: "tool".into(),
        title: String::new(),
        message: "Run it?".into(),
    };
    assert_eq!(said, [Event::Status(status)]);
}

#[test]
fn questions_are_answered() {
    let mut terminal =
        Terminal::new(&Options { terminfo: "xterm-ghostty".into(), ..options(20, 3) })
            .expect("made");
    let mut ask = |text: &str| replies(&mut terminal, text);
    assert_eq!(ask("ab\x1b[6n"), "\x1b[1;3R");
    assert_eq!(ask("\x1b[5n"), "\x1b[0n");
    assert_eq!(ask("\x1b[c"), "\x1b[?62;22;52c");
    assert_eq!(ask("\x1b[>c"), "\x1b[>1;10;0c");
    assert_eq!(ask("\x1b[>q"), "\x1bP>|ghostty 1.4.0\x1b\\");
    assert_eq!(ask("\x1b[18t"), "\x1b[8;3;20t");
    assert_eq!(ask("\x1b[14t"), "\x1b[4;60;200t");
    assert_eq!(ask("\x1b[16t"), "\x1b[6;20;10t");
    assert_eq!(ask("\x1b[?2027$p"), "\x1b[?2027;1$y");
    assert_eq!(ask("\x1b[?2004$p"), "\x1b[?2004;2$y");
    assert_eq!(ask("\x1b]4;1;?\x07"), "\x1b]4;1;rgb:cccc/6666/6666\x07");
    assert_eq!(ask("\x1b]11;?\x1b\\"), "\x1b]11;rgb:0000/0000/0000\x1b\\");
    assert_eq!(ask("\x1b[?996n"), "\x1b[?997;1n");
    assert_eq!(ask("\x1bP+q544e\x1b\\"), "\x1bP1+r544E=787465726D2D67686F73747479\x1b\\");
    assert_eq!(ask("\x1b[?u"), "\x1b[?0u");
    // Its title is not read back: a program could make it a command.
    assert_eq!(ask("\x1b]2;rm -rf\x07\x1b[21t"), "");
}

#[test]
fn a_program_hears_of_light_and_dark() {
    let mut terminal = fed(20, 3, "\x1b[?2031h");
    terminal.take_output();
    let light = Colors { background: Rgb::new(250, 250, 250), ..Colors::default() };
    terminal.set_colors(&light).expect("set");
    assert_eq!(terminal.take_output().replies, b"\x1b[?997;2n");
    terminal.set_colors(&light).expect("set");
    assert_eq!(terminal.take_output().replies, b"", "no different");
    terminal.set_colors(&Colors::default()).expect("set");
    assert_eq!(terminal.take_output().replies, b"\x1b[?997;1n");
    assert_eq!(screen(&mut terminal), "");
}

#[test]
fn a_program_that_asks_hears_of_a_new_size() {
    let mut terminal = fed(20, 3, "\x1b[?2048h");
    terminal.take_output();
    let size = Size { cols: 30, rows: 5, cell_width: 10, cell_height: 20 };
    terminal.resize(size).expect("resized");
    assert_eq!(terminal.take_output().replies, b"\x1b[48;5;30;100;300t");
}
