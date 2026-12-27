//! Settings ▸ Themes against what Swift answered (`Tests/Answers/themes`,
//! `ThemesAnswerTests`).

use std::collections::BTreeMap;

use overterm_answers::text;
use overterm_themes::catalog::{self, Entry, Showing, Source};
use overterm_themes::gallery::{self, Move, ThemeHistory, ThemeSlot};
use overterm_themes::{ThemeColor, file, import, theme::TerminalTheme};
use serde_json::{Value, json};

fn hex(colour: Option<ThemeColor>) -> Value {
    colour.map_or(Value::Null, |it| json!(it.hex()))
}

fn theme(theme: Option<TerminalTheme>) -> Value {
    let Some(theme) = theme else { return Value::Null };
    json!({
        "name": theme.name,
        "background": theme.background.hex(),
        "foreground": theme.foreground.hex(),
        "cursor": hex(theme.cursor),
        "selection": hex(theme.selection),
        "palette": theme.palette.iter().map(ThemeColor::hex).collect::<Vec<_>>(),
        "dark": theme.is_dark(),
        "ansi": (0..16).map(|it| theme.ansi(it).hex()).collect::<Vec<_>>(),
    })
}

#[test]
fn a_colour_is_read_in_every_form_the_files_have() {
    overterm_answers::load("themes", "color").check(|input| {
        let colour = ThemeColor::parse(input.as_str().expect("text"));
        json!({
            "hex": hex(colour),
            "brightness": colour.map_or(Value::Null, |it| json!((it.brightness() * 255.0).round() as i64)),
        })
    });
}

#[test]
fn a_theme_file_is_read_for_its_colours() {
    overterm_answers::load("themes", "parse")
        .check(|input| theme(TerminalTheme::parse(text(input, "text"), text(input, "name"))));
}

#[test]
fn every_bundled_theme_reads() {
    for bundled in ghostty_config::bundled_themes() {
        let read = catalog::bundled_theme(bundled).expect(bundled.name);
        assert_eq!(read.palette.len(), 16, "{}", bundled.name);
    }
}

#[test]
fn the_gallery_shows_what_is_asked_for() {
    overterm_answers::load("themes", "filter").check(|input| {
        let showing = Showing::ALL
            .into_iter()
            .find(|it| it.id() == text(input, "showing"))
            .expect("a showing");
        let entries: Vec<Entry> = overterm_answers::texts(input, "names")
            .into_iter()
            .map(|name| {
                let ground = GROUNDS.iter().find(|it| it.0 == name).expect("a ground").1;
                let file = format!("background = {ground}\nforeground = #888888");
                let theme = TerminalTheme::parse(&file, &name).expect("a theme");
                Entry { theme, source: Source::BuiltIn, path: None }
            })
            .collect();
        let shown = catalog::filter(&entries, text(input, "search"), showing);
        json!(shown.iter().map(|it| it.theme.name.as_str()).collect::<Vec<_>>())
    });
    overterm_answers::load("themes", "showing").check(|input| {
        let showing = Showing::ALL
            .into_iter()
            .find(|it| it.id() == input.as_str().expect("an id"))
            .expect("one");
        json!({"title": showing.title(), "popular": catalog::POPULAR})
    });
}

const GROUNDS: [(&str, &str); 10] = [
    ("Dracula", "#282a36"),
    ("Alabaster", "#f7f7f7"),
    ("My Dark", "#101010"),
    ("Nord", "#2e3440"),
    ("Catppuccin Latte", "#eff1f5"),
    ("Catppuccin Mocha", "#1e1e2e"),
    ("dracula soft", "#303030"),
    ("Something Else", "#ffffff"),
    ("One Half Light", "#fafafa"),
    ("Claude Dark", "#1f1e1d"),
];

#[test]
fn a_file_is_edited_on_its_own_lines() {
    overterm_answers::load("themes", "file-set").check(|input| {
        let changes: BTreeMap<String, ThemeColor> = input["changes"]
            .as_object()
            .expect("changes")
            .iter()
            .map(|(key, value)| {
                (key.clone(), ThemeColor::parse(value.as_str().expect("a colour")).expect("one"))
            })
            .collect();
        json!(file::set(&changes, text(input, "text")))
    });
}

#[test]
fn a_vscode_theme_is_imported() {
    overterm_answers::load("themes", "vscode").check(|input| {
        match import::vscode(input.as_str().expect("text")) {
            Ok((name, colours)) => json!({
                "name": name,
                "file": colours.file("theme.json").map_or_else(|it| json!({"error": it.swift()}), |it| json!(it)),
            }),
            Err(failure) => json!({"error": failure.swift()}),
        }
    });
}

#[test]
fn a_name_is_chosen_beside_the_files_there() {
    overterm_answers::load("themes", "save-name").check(|input| {
        let existing = overterm_answers::texts(input, "existing");
        json!(import::free_name(text(input, "name"), |name| existing.iter().any(|it| it == name)))
    });
}

#[test]
fn the_grid_and_its_words() {
    overterm_answers::load("themes", "columns")
        .check(|input| json!(gallery::columns(input.as_f64().expect("a width"))));
    overterm_answers::load("themes", "target").check(|input| {
        let move_ = match text(input, "move") {
            "left" => Move::Left,
            "right" => Move::Right,
            "up" => Move::Up,
            _ => Move::Down,
        };
        let number = |field: &str| input[field].as_i64();
        json!(gallery::target(
            number("from"),
            move_,
            number("columns").expect("columns"),
            number("count").expect("a count")
        ))
    });
    overterm_answers::load("themes", "spoken").check(|input| {
        let flag = |field: &str| input[field].as_bool().expect("a flag");
        json!(gallery::spoken_label(
            text(input, "name"),
            flag("dark"),
            flag("selected"),
            flag("yours")
        ))
    });
}

fn slot(id: &str) -> ThemeSlot {
    ThemeSlot::ALL.into_iter().find(|it| it.id() == id).expect("a slot")
}

#[test]
fn back_goes_to_the_theme_before() {
    overterm_answers::load("themes", "history").check(|input| {
        let mut history = ThemeHistory::default();
        for pick in input.as_array().expect("picks") {
            let pick: Vec<&str> = pick
                .as_array()
                .expect("a pick")
                .iter()
                .map(|it| it.as_str().expect("a word"))
                .collect();
            history.picked(pick[1], pick[2], slot(pick[0]));
        }
        let back = |slot| {
            history.previous(slot).map_or(Value::Null, |previous| {
                json!({"previous": previous, "title": ThemeHistory::back_title(previous)})
            })
        };
        json!({"dark": back(ThemeSlot::Dark), "light": back(ThemeSlot::Light)})
    });
    overterm_answers::load("themes", "slot").check(|input| {
        let slot = slot(input.as_str().expect("an id"));
        json!({"key": slot.key(), "title": slot.title()})
    });
}

#[test]
fn an_iterm_theme_is_imported() {
    let answers = overterm_answers::load("themes", "iterm");
    answers.check(|input| match import::iterm(input.as_str().expect("text").as_bytes()) {
        Ok(colours) => json!({
            "file": colours
                .file("theme.itermcolors")
                .map_or_else(|it| json!({"error": it.swift()}), |it| json!(it)),
        }),
        Err(failure) => json!({"error": failure.swift()}),
    });
}

#[test]
fn a_cut_property_list_is_no_theme_and_no_panic() {
    let full = std::fs::read_to_string(overterm_answers::folder().join("themes/iterm.jsonl"))
        .expect("the answers");
    let first: Value = serde_json::from_str(full.lines().next().expect("a line")).expect("json");
    let text = first["input"].as_str().expect("text").as_bytes();
    for end in 0..text.len() {
        let _ = import::iterm(&text[..end]);
    }
}

#[test]
fn an_iterm_colour_is_converted_from_its_space() {
    overterm_answers::load("themes", "iterm-colour").check(|input| {
        let number = |field: &str| input[field].as_f64().expect("a number");
        let entry = |key: &str, space: &str, [red, green, blue]: [f64; 3]| {
            format!(
                "<key>{key}</key><dict><key>Color Space</key><string>{space}</string>\
                 <key>Red Component</key><real>{red}</real><key>Green Component</key><real>{green}</real>\
                 <key>Blue Component</key><real>{blue}</real></dict>"
            )
        };
        let space = text(input, "space");
        let file = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>{}{}</dict></plist>",
            entry("Background Color", space, [number("red"), number("green"), number("blue")]),
            entry("Foreground Color", space, [0.0, 0.0, 0.0]),
        );
        hex(import::iterm(file.as_bytes()).expect("a theme").background)
    });
}

#[test]
fn a_binary_property_list_reads_as_its_xml_does() {
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
        <key>Background Color</key><dict><key>Color Space</key><string>P3</string>\
        <key>Red Component</key><real>0.2</real><key>Green Component</key><real>0.4</real>\
        <key>Blue Component</key><real>0.6</real></dict>\
        <key>Foreground Color</key><dict><key>Red Component</key><integer>1</integer>\
        <key>Green Component</key><real>0.5</real><key>Blue Component</key><true/></dict>\
        </dict></plist>";
    let value = plist::Value::from_reader_xml(xml.as_bytes()).expect("xml");
    let mut binary = Vec::new();
    value.to_writer_binary(&mut binary).expect("binary");
    assert!(binary.starts_with(b"bplist00"));
    assert_eq!(import::iterm(&binary), import::iterm(xml.as_bytes()));
    assert!(import::iterm(xml.as_bytes()).is_ok());
}
