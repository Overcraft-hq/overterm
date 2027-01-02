//! Screens to look at, as a program would have written them.

use super::Shown;
use ghostty_vt::{Key, Modifiers, Rgb};
use gpui::AsyncApp;
use overterm_terminal::TerminalSettings;
use std::fmt::Write as _;

pub struct Scene {
    pub name: &'static str,
    pub light: bool,
    pub bytes: String,
    /// What the person does then.
    pub then: fn(&Shown, &mut AsyncApp),
}

macro_rules! recorded {
    ($($name:literal)*) => {
        &[$(($name, include_bytes!(concat!(
            "../../../../../core/crates/ghostty-vt/tests/recordings/", $name, ".rec"
        )))),*]
    };
}

pub const RECORDED: &[(&str, &[u8])] = recorded!["vim" "less" "top" "git" "wide" "agent"];

/// Chinese, Japanese and Korean with their punctuation, and what is beside it.
const EAST: &str = "|日本語、「漢字」。カタカナ！？（全角）：；～￥ＡＢＣ１２３|\r\n\
    |简体中文，“引号”。【标题】《书名》……——|\r\n|繁體中文，臺灣、香港；「引號」|\r\n\
    |한국어 문장입니다. 「따옴표」・漢字|\r\n|ﾊﾝｶｸ ｶﾀｶﾅ､｡｢｣ ﾡﾢﾣ|\r\n\
    |\x1b[1m太字の日本語 굵게\x1b[0m \x1b[3m斜体の日本語\x1b[0m \x1b[4m下線の日本語\x1b[0m \x1b[7m反転\x1b[0m|\r\n\
    |日a本b語c 1日2本3語|\r\n|😀👍🏽👩\u{200d}💻🇯🇵🇹🇷❤\u{fe0f}⌚㊙㊗🈁|日😀本👍語|\r\n|①②③ ㈱ ㎏ ℃ ※ → ★ ○ ●|\r\n";

/// Emoji by default and by what follows them, and what stays text.
const EMOJI: &str = "|\u{1f600}|\u{1f44d}|\u{2764}\u{fe0f}|\u{231a}|\u{26a1}|\u{2705}|\u{2b50}|\u{1f680}| default or FE0F\r\n\
|\u{2764}|\u{2714}|\u{2600}|\u{2708}|\u{a9}|\u{2122}|\u{2194}| text by default\r\n\
|\u{231a}\u{fe0e}|\u{26a1}\u{fe0e}|\u{2705}\u{fe0e}|\u{1f44d}\u{fe0e}| FE0E\r\n\
|\u{2714}\u{fe0f}|\u{2600}\u{fe0f}|\u{2708}\u{fe0f}|\u{26a0}\u{fe0f}|1\u{fe0f}\u{20e3}|#\u{fe0f}\u{20e3}| FE0F\r\n\
|\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}|\u{1f469}\u{200d}\u{1f4bb}|\u{2764}\u{fe0f}\u{200d}\u{1f525}|\u{1f62e}\u{200d}\u{1f4a8}|\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}| joined\r\n\
|\u{1f44d}\u{1f3fd}|\u{1f44b}\u{1f3ff}|\u{1f9d1}\u{1f3fb}\u{200d}\u{1f680}| skin   |\u{1f1ef}\u{1f1f5}|\u{1f1f9}\u{1f1f7}|\u{1f1ea}\u{1f1fa}|\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}| flags\r\n\
a\u{1f600}b\u{1f44d}c \x1b[1mbold \u{1f600} \u{1f680}bold\x1b[0m \x1b[3mital \u{1f600}ic\x1b[0m \x1b[4mline \u{1f600}\x1b[0m \x1b[7m \u{1f600} \x1b[0m\r\n\
|\u{1f600}\u{1f601}\u{1f602}\u{1f603}\u{1f604}\u{1f605}|\r\n|xxxxxxxxxxxx|\r\n";

/// A light theme of Ghostty's over the defaults.
pub fn light() -> TerminalSettings {
    let theme = ghostty_config::bundled_theme("Catppuccin Latte").expect("one of Ghostty's");
    let mut colors = theme.colors().into_iter().map(|color| Rgb::new(color.r, color.g, color.b));
    let mut settings = TerminalSettings::default();
    let mut next = || colors.next().unwrap_or_default();
    settings.colors.background = next();
    settings.colors.foreground = next();
    settings.colors.cursor = Some(next());
    let _ = next();
    settings.selection = Some(next());
    settings.selection_text = Some(next());
    for color in settings.colors.palette.iter_mut().take(16) {
        *color = next();
    }
    settings
}

pub fn all() -> Vec<Scene> {
    let plain = |name, bytes| Scene { name, light: false, bytes, then: |_, _| {} };
    vec![
        plain("text", text()),
        Scene { light: true, ..plain("text-light", text()) },
        plain("boxes", boxes()),
        plain("monitor", monitor()),
        Scene { light: true, ..plain("monitor-light", monitor()) },
        plain("prompt", prompt()),
        Scene { light: true, ..plain("prompt-light", prompt()) },
        plain("east", EAST.to_owned()),
        plain("emoji", EMOJI.to_owned()),
        plain("fonts", fonts()),
        plain("images", images()),
        plain("cursor-bar", "letters\x1b[3D\x1b[6 q".into()),
        plain("cursor-underline", "letters\x1b[3D\x1b[4 q".into()),
        Scene {
            then: |shown, cx| {
                shown.update(cx, |pane, _, cx| pane.select_all(cx));
            },
            ..plain("selected", text())
        },
        Scene {
            then: |shown, cx| {
                shown.find("line 8", cx);
                shown.keys("enter enter enter", cx);
            },
            ..plain("found", found())
        },
        Scene {
            light: true,
            then: |shown, cx| shown.find("şoför", cx),
            ..plain("found-light", text())
        },
        Scene {
            then: |shown, cx| {
                shown.update(cx, |pane, _, cx| pane.point_at(3, 1, cx));
            },
            ..plain(
                "address",
                format!("See (https://example.com/a/{}?ş=1), more.\r\n", "path/".repeat(40)),
            )
        },
        Scene {
            then: |shown, cx| shown.compose("にほんご", cx),
            ..plain("composing", "$ echo 日本\x1b[2 q".into())
        },
        Scene {
            then: |shown, cx| {
                shown.update(cx, |pane, _, cx| pane.press(Key::ArrowUp, Modifiers::NONE, cx));
                shown.scroll(-22.0, cx);
            },
            ..plain("half-scrolled", (0..90).map(|n| format!("line {n}\r\n")).collect())
        },
    ]
}

/// Matches in every place one can be: over a row's end, on colours, in a line
/// that is ruled.
fn found() -> String {
    let mut out: String = (0..90).map(|n| format!("line {n}\r\n")).collect();
    let _ = write!(out, "{}line 8 goes over the end of the row\r\n", ".".repeat(122));
    out.push_str("\x1b[41;97mline 8 on red\x1b[0m \x1b[4mline 8 underlined\x1b[0m │line 8│\r\n");
    out + "Line 80 and LINE 81 日本 line 82\r\n$ "
}

/// A light theme, another font, and a line that has no effect.
pub const CONFIGURED: &str = "\
theme = Catppuccin Latte
font-family = Courier New
font-size = 17
adjust-cell-height = 20%
window-padding-x = 40,10
window-padding-y = 24
cursor-style = bar
cursor-color = #ff0000
minimum-contrast = 3
window-decoration = none
";

pub const CONFIGURED_AFTER: &str = "\
theme = Dracula
font-family = Menlo
font-size = 12
cursor-style = block
cursor-color = cell-foreground
cursor-text = cell-background
";

pub fn configured() -> String {
    text() + "\x1b[38;5;11myellow, which a light background hides\x1b[0m \x1b[32mc\x1b[D"
}

fn text() -> String {
    let mut out = String::new();
    let mut line = |text: &str| {
        let _ = write!(out, "{text}\r\n");
    };
    line(
        "\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m \x1b[1;3mboth\x1b[0m \x1b[2mfaint\x1b[0m \x1b[7minverse\x1b[0m \x1b[9mstruck\x1b[0m \x1b[53moverline\x1b[0m \x1b[8mhidden\x1b[0m|",
    );
    line(
        "\x1b[4msingle\x1b[0m \x1b[4:2mdouble\x1b[0m \x1b[4:3mcurly\x1b[0m \x1b[4:4mdotted\x1b[0m \x1b[4:5mdashed\x1b[0m \x1b[4:3;58;2;255;80;80mcoloured curly\x1b[0m",
    );
    let mut colors = String::new();
    for color in 0..16 {
        let _ = write!(colors, "\x1b[48;5;{color}m  \x1b[0m\x1b[38;5;{color}m Aa \x1b[0m");
    }
    line(&colors);
    let mut blend = String::new();
    for step in 0..80 {
        let (r, g, b) = (step * 3, 128, 255 - step * 3);
        let _ = write!(blend, "\x1b[48;2;{r};{g};{b}m \x1b[0m");
    }
    line(&blend);
    line("");
    line("Türkçe    Pijamalı hasta yağız şoföre çabucak güvendi. İIıi ĞÜŞÖÇ");
    line("日本語    いろはにほへと ちりぬるを 漢字カタカナ |");
    line("中文      天地玄黃 宇宙洪荒 |");
    line("한국어    키스의 고유조건은 |");
    line("العربية   السلام عليكم |");
    line("עברית     שלום עולם |");
    line("हिन्दी     नमस्ते दुनिया |");
    line("emoji     😀 👩‍💻 🇹🇷 👍🏽 ❤️ ☀️ ✔ ★ |");
    line("accents   e\u{301} a\u{308} n\u{303} o\u{302}\u{323} |");
    line("ligatures -> => != >= === |> <- :: www ff fi");
    line("symbols   ⏺ ✻ ✶ ❯ λ → ← ↑ ↓ ⎿ ∞ ≠ ≤ ≥ • … “ ” |");
    line("wide  |あ|い|う|\u{ff21}|\u{ff22}|");
    line("one   |12|34|56|78|90|");
    out + "$ \x1b]8;;https://example.com\x1b\\a link\x1b]8;;\x1b\\ and the cursor: "
}

/// Each style, ligatures, and the icons of prompts and file lists.
fn fonts() -> String {
    let words = "The quick brown fox, 0123456789 {}[]() Il1| @&";
    let mut out = String::new();
    for style in ["", "1", "3", "1;3"] {
        let _ = write!(out, "\x1b[{style}m{words} -> => != >= === |> <- ::\x1b[0m\r\n");
    }
    out.push_str(
        "\r\n\x1b[30;44m \u{f179} \u{f07b} ~/code \x1b[34;42m\u{e0b0}\x1b[30m \u{e0a0} main \u{f00c} \x1b[32;49m\u{e0b0}\x1b[0m \
         \x1b[1m\u{e0a0} bold \u{f0e7}\x1b[0m \x1b[3m\u{e0a0} italic\x1b[0m\r\n\r\n",
    );
    for (icon, name) in [
        ('\u{f07b}', "src"),
        ('\u{e7a8}', "main.rs"),
        ('\u{e615}', "Cargo.toml"),
        ('\u{f048a}', "README.md"),
        ('\u{f1c5}', "icon.png"),
        ('\u{f0a1e}', "a.py"),
        ('\u{f408}', "github"),
        ('\u{f023}', "Cargo.lock"),
    ] {
        let _ = write!(out, "{icon} {name}   {icon}{name}   {icon}{icon}{icon} |\r\n");
    }
    out + "\r\n\u{23fb} \u{2630} \u{2665} \u{276f} \u{2b58} ⚡ ⚡\u{fe0f} ❤\u{fe0f} ✔ ★ ⏺ | |xxxxxxxxxx|\r\n$ "
}

fn boxes() -> String {
    let mut out = String::from(
        "┌──┬──┐ ┏━━┳━━┓ ╔══╦══╗ ╭──┬──╮ ┍━━┯━━┑ ╒══╤══╕ ╓──╥──╖ ┎──┰──┒\r\n\
         │  │  │ ┃  ┃  ┃ ║  ║  ║ │  │  │ │  │  │ │  │  │ ║  ║  ║ ┃  ┃  ┃\r\n\
         ├──┼──┤ ┣━━╋━━┫ ╠══╬══╣ ├──┼──┤ ┝━━┿━━┥ ╞══╪══╡ ╟──╫──╢ ┠──╂──┨\r\n\
         │  │  │ ┃  ┃  ┃ ║  ║  ║ │  │  │ │  │  │ │  │  │ ║  ║  ║ ┃  ┃  ┃\r\n\
         └──┴──┘ ┗━━┻━━┛ ╚══╩══╝ ╰──┴──╯ ┕━━┷━━┙ ╘══╧══╛ ╙──╨──╜ ┖──┸──┚\r\n\
         ┄┄┄┄ ┅┅┅┅ ┈┈┈┈ ┉┉┉┉ ╌╌╌╌ ╍╍╍╍ ┆┇┊┋╎╏ ╱╲╳ ╱╲╱╲ ╴╵╶╷╸╹╺╻╼╽╾╿\r\n\r\n",
    );
    for code in 0x2580..=0x259f_u32 {
        out.extend(char::from_u32(code));
        out.push(' ');
    }
    out.push_str("\r\n\r\n░░░░▒▒▒▒▓▓▓▓████▓▓▓▓▒▒▒▒░░░░  ▁▂▃▄▅▆▇█▇▆▅▄▃▂▁  ▉▊▋▌▍▎▏\r\n\r\n");
    for code in 0x2800..0x2850_u32 {
        out.extend(char::from_u32(code));
    }
    out.push_str("\r\n⣀⣤⣶⣿⣿⣶⣤⣀⣀⣤⣶⣿⣿⣶⣤⣀\r\n\r\n");
    for code in 0x1fb00..=0x1fb3b_u32 {
        out.extend(char::from_u32(code));
    }
    out.push_str("\r\n\r\n");
    out.push_str(
        "\x1b[30;44m main \x1b[34;42m\u{e0b0}\x1b[30m ~/code \x1b[32;49m\u{e0b0}\x1b[0m  \
         \x1b[35m\u{e0b6}\x1b[30;45m round \x1b[35;49m\u{e0b4}\x1b[0m  \
         \x1b[36m\u{e0b2}\x1b[30;46m left \x1b[0m  \u{e0b1} \u{e0b3} \u{e0b5} \u{e0b7}  \
         \x1b[33m\u{e0b8}\u{e0ba}\u{e0bc}\u{e0be}\x1b[0m \u{e0b9}\u{e0bb}\r\n\r\n",
    );
    for shade in ["\x1b[31m", "\x1b[32m", "\x1b[34m"] {
        let _ = write!(out, "{shade}████▀▀▀▀▄▄▄▄▌▌▐▐\x1b[0m\r\n");
    }
    out
}

/// A process monitor's kind of screen.
fn monitor() -> String {
    let mut out = String::from("\x1b[?1049h\x1b[?25l\x1b[H");
    for core in 0..8 {
        let full = 6 + core * 5;
        let _ = write!(
            out,
            "\x1b[36m{core:>3}\x1b[0m[\x1b[32m{}\x1b[31m{}\x1b[0m{}\x1b[90m{:>5}%\x1b[0m]\r\n",
            "|".repeat(full),
            "|".repeat(4),
            " ".repeat(44 - full),
            full * 2,
        );
    }
    out.push_str(
        "Mem[\x1b[32m||||||||||||||||\x1b[34m||||\x1b[33m||||||||\x1b[0m      18.2G/36.0G]\r\n\r\n",
    );
    out.push_str("\x1b[30;42m  PID USER      PRI  NI  VIRT   RES S  CPU%  MEM%   TIME+  Command                      \x1b[0m\r\n");
    for row in 0..16 {
        let selected = if row == 3 { "\x1b[30;46m" } else { "" };
        let _ = write!(
            out,
            "{selected}{:>5} someone    20   0 {:>4}M {:>4}M \x1b[32m{}\x1b[39m {:>5.1} {:>5.1} {:>2}:{:02}.10 \x1b[1m/usr/bin/program-{row}\x1b[22m --flag{:10}\x1b[0m\r\n",
            4000 + row * 37,
            400 + row * 13,
            20 + row * 7,
            if row % 5 == 0 { 'R' } else { 'S' },
            f64::from(90 - row * 5) / 2.0,
            f64::from(row) / 3.0,
            row,
            row * 3,
            "",
        );
    }
    out.push_str("\x1b[30;46mF1\x1b[37;44mHelp  \x1b[30;46mF2\x1b[37;44mSetup \x1b[30;46mF10\x1b[37;44mQuit  \x1b[0m");
    out
}

/// An agent's screen: marks, a change, a box to type in.
fn prompt() -> String {
    let wide = 96;
    let rule = "─".repeat(wide);
    let mut out = String::new();
    out.push_str("\x1b[1m❯\x1b[0m make the header follow the theme\r\n\r\n");
    out.push_str("\x1b[38;5;114m⏺\x1b[0m I'll look at how the colours are chosen first.\r\n\r\n");
    out.push_str("\x1b[38;5;114m⏺\x1b[0m \x1b[1mRead\x1b[0m(src/header.rs)\r\n  \x1b[2m⎿  Read 84 lines\x1b[0m\r\n\r\n");
    out.push_str("\x1b[38;5;114m⏺\x1b[0m \x1b[1mUpdate\x1b[0m(src/header.rs)\r\n  \x1b[2m⎿  Added 2 lines, removed 1 line\x1b[0m\r\n");
    out.push_str("     \x1b[2m41\x1b[0m   let theme = window.theme();\r\n");
    out.push_str("     \x1b[2m42\x1b[0m \x1b[48;2;74;33;33m-     .bg(rgb(0x101010))                                        \x1b[0m\r\n");
    out.push_str("     \x1b[2m42\x1b[0m \x1b[48;2;30;66;40m+     .bg(theme.header)                                         \x1b[0m\r\n");
    out.push_str("     \x1b[2m43\x1b[0m \x1b[48;2;30;66;40m+     .text_color(theme.text)                                   \x1b[0m\r\n\r\n");
    out.push_str(
        "\x1b[38;5;173m✻ Thinking… \x1b[2m(12s · ↑ 1.2k tokens · esc to interrupt)\x1b[0m\r\n\r\n",
    );
    let _ = write!(out, "\x1b[2m╭{rule}╮\x1b[0m\r\n");
    let _ = write!(
        out,
        "\x1b[2m│\x1b[0m ❯ {:width$}\x1b[2m│\x1b[0m\r\n",
        "and the footer too",
        width = wide - 3
    );
    let _ = write!(out, "\x1b[2m╰{rule}╯\x1b[0m\r\n");
    out + "  \x1b[2m? for shortcuts\x1b[0m\x1b[2A\x1b[23G"
}

/// Pictures by the Kitty protocol: one over text, one under it, one cut.
fn images() -> String {
    let (wide, high) = (64_usize, 64_usize);
    let mut pixels = Vec::with_capacity(wide * high * 4);
    for y in 0..high {
        for x in 0..wide {
            let edge = x < 2 || y < 2 || x >= wide - 2 || y >= high - 2;
            let alpha = if (x / 8 + y / 8) % 2 == 0 { 255 } else { 120 };
            pixels.extend(if edge {
                [255, 255, 255, 255]
            } else {
                [x as u8 * 4, y as u8 * 4, 160, alpha]
            });
        }
    }
    let data = base64(&pixels);
    let mut out = String::from("an image on text, half of it see-through:\r\n");
    let mut chunks = data.as_bytes().chunks(4096).peekable();
    let mut keys = format!("a=t,f=32,i=1,s={wide},v={high},q=2,");
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.peek().is_some());
        let _ = write!(out, "\x1b_G{keys}m={more};{}\x1b\\", String::from_utf8_lossy(chunk));
        keys.clear();
    }
    for _ in 0..6 {
        out.push_str("text text text text text text text text text text\r\n");
    }
    out.push_str("\x1b[6A\x1b[4G\x1b_Ga=p,i=1,p=1,c=12,r=5,C=1,q=2\x1b\\");
    out.push_str("\x1b[20G\x1b_Ga=p,i=1,p=2,c=12,r=5,z=-1,C=1,q=2\x1b\\");
    out.push_str("\x1b[36G\x1b_Ga=p,i=1,p=3,x=0,y=0,w=32,h=32,c=8,r=4,C=1,q=2\x1b\\");
    out + "\x1b[6B\r\n$ "
}

pub fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().fold(0_u32, |word, byte| word << 8 | u32::from(*byte))
            << (8 * (3 - chunk.len()));
        for digit in 0..4 {
            let index = (word >> (18 - digit * 6)) & 63;
            out.push(if digit <= chunk.len() { DIGITS[index as usize] as char } else { '=' });
        }
    }
    out
}

/// Lines with a colour for every few characters, no two alike.
/// Lines a letter is in many times.
pub fn prose() -> String {
    let line = |n: usize| format!("{n} here we see the tree, and the sea between the three\n");
    (0..5_000).map(line).collect()
}

pub fn dense() -> String {
    let mut out = String::new();
    let mut seed = 1_u32;
    for _ in 0..4_000 {
        for _ in 0..28 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let _ = write!(out, "\x1b[38;5;{}m{:05x} ", 16 + (seed >> 8) % 216, seed >> 12);
        }
        out.push_str("\x1b[0m\n");
    }
    out
}
