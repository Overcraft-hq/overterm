//! Drawings as Obsidian's Excalidraw plugin keeps them, diagrams, and what a
//! canvas says.

use std::fs;

use jiff::ZonedDateTime;
use overterm_notes::canvas::{self, Canvas, Card, Color, Side, Style};
use overterm_notes::drawing::{self, Arrow, Box, Diagram, Drawing, Encoding, Settings, Text};
use overterm_notes::parser;
use overterm_notes::vault::{Kind, Vault, title};
use tempfile::TempDir;

/// As the plugin writes one: a note of the person's, two text elements, an
/// element's link, and the scene packed.
const PLUGIN: &str = "---

excalidraw-plugin: parsed
tags: [excalidraw]

---
==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠== You can decompress Drawing data with the command palette: 'Decompress current Excalidraw file'. For more info check in plugin settings under 'Saving'

My own note above the data.

# Excalidraw Data

## Text Elements
Login service ^a1B2c3D4

two
lines ^x9Y8z7W6

## Element Links
a1B2c3D4: [[Plan]]

%%
## Drawing
```compressed-json
N4KAkARALgngDgUwgLgAQQQDwMYEMA2AlgCYBOuA7hADTgQBuCpAzoQPYB2KqATLZMzYBXUtiRoIACyhQ4zZAHoFAc0JRJQgEYA6bGwC2CgF7N6hbEcK4OCtptbErHALRY8RMpWdx8Q1TdIEfARcZgRmBShcZQUebTiARho6IIR9BA4kLm4yYDwsSGcSWAgRiDEEaV0BDKnVgQAUfaABRyMkEhYQH

AwMbAAA=
```
%%";

fn text(id: &str, text: &str) -> Text {
    Text { id: id.to_owned(), text: text.to_owned() }
}

fn vault(files: &[(&str, &str)]) -> (TempDir, Vault) {
    let dir = tempfile::Builder::new().prefix("overterm-drawing-").tempdir().unwrap();
    for (path, text) in files {
        let place = dir.path().join(path);
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::write(place, text).unwrap();
    }
    let vault = Vault::new(dir.path());
    (dir, vault)
}

fn afternoon() -> ZonedDateTime {
    "2026-10-31T14:20:05+00:00[UTC]".parse().unwrap()
}

// Drawings

#[test]
fn the_plugins_file_is_read() {
    let drawing = Drawing::parse(PLUGIN, true).unwrap();
    assert_eq!(drawing.encoding(), Encoding::Compressed);
    assert!(drawing.scene().starts_with("N4KAkARALgngDgUwgLgAQQQ"));
    assert!(drawing.scene().ends_with("\n\nAwMbAAA="));
    let texts = [text("a1B2c3D4", "Login service"), text("x9Y8z7W6", "two\nlines")];
    assert_eq!(drawing.texts(), texts);
}

#[test]
fn a_drawing_goes_through_byte_for_byte() {
    let windows = PLUGIN.replace('\n', "\r\n");
    for file in [PLUGIN, &windows] {
        let drawing = Drawing::parse(file, true).unwrap();
        assert_eq!(drawing.texts().len(), 2);
        // The person's own line endings are kept outside of what is written.
        let again = drawing.updated(drawing.scene(), drawing.encoding(), &drawing.texts());
        assert_eq!(again.replace("\r\n", "\n"), PLUGIN);
    }
    let drawing = Drawing::parse(PLUGIN, true).unwrap();
    assert_eq!(drawing.updated(drawing.scene(), drawing.encoding(), &drawing.texts()), PLUGIN);
}

#[test]
fn a_change_keeps_everything_else() {
    let drawing = Drawing::parse(PLUGIN, true).unwrap();
    let changed = drawing.updated("{\"elements\":[]}", Encoding::Json, &[text("new1", "Hello")]);
    let (head, _) = PLUGIN.split_once("Login service").unwrap();
    let rest = "Hello ^new1\n\n## Element Links\na1B2c3D4: [[Plan]]\n\n%%\n## Drawing\n```json\n\
                {\"elements\":[]}\n```\n%%";
    assert_eq!(changed, format!("{head}{rest}"));
}

/// The plugin can hide all of the data: the `%%` above it stays there.
#[test]
fn data_hidden_whole_stays_so() {
    let file = "---\nexcalidraw-plugin: parsed\n---\n%%\n# Excalidraw Data\n\n\
                ## Text Elements\n## Drawing\n```json\n{}\n```\n%%";
    let drawing = Drawing::parse(file, true).unwrap();
    assert_eq!((drawing.scene(), drawing.texts()), ("{}", vec![]));
    assert_eq!(drawing.updated("{}", Encoding::Json, &[]), file);
    let written = drawing.updated("{}", Encoding::Json, &[text("a", "b")]);
    assert!(written.contains("## Text Elements\nb ^a\n\n## Drawing\n"));
}

#[test]
fn what_the_plugin_would_not_write_is_no_drawing() {
    for file in [
        "# Notes\n\nJust a note.\n",
        "# Excalidraw Data\n\n## Text Elements\n## Drawing\n```yaml\nx\n```\n",
        "# Excalidraw Data\n\n## Text Elements\n## Drawing\n```json\n{}",
        "# Excalidraw Data\n\n## Text Elements\n## Drawing\nx\n```json\n{}\n```",
        "## Drawing\n```json\n{}\n```\n## Text Elements\n# Excalidraw Data\n",
        "",
    ] {
        assert_eq!(Drawing::parse(file, true), None, "{file}");
    }
}

#[test]
fn a_texts_own_words_are_not_the_plugins() {
    let drawing = Drawing::parse(PLUGIN, true).unwrap();
    let texts = [text("a", "Steps:\n## Drawing\n## Painting"), text("b", "x")];
    let changed = drawing.updated("{}", Encoding::Json, &texts);
    let again = Drawing::parse(&changed, true).unwrap();
    assert_eq!((again.scene(), &again.texts()[..]), ("{}", &texts[..]));

    let file = "# Excalidraw Data\n\n## Text Elements\nx ^2 and ^y\nmore ^real\n\n\n\nodd\n\n\
                ends ^here\n%%\n## Drawing\n```json\n{}\n```\n";
    let drawing = Drawing::parse(file, true).unwrap();
    assert_eq!(drawing.texts(), [text("real", "x ^2 and ^y\nmore"), text("here", "odd\n\nends")]);
}

#[test]
fn a_plain_drawing_is_its_scene_alone() {
    let drawing = Drawing::parse(drawing::EMPTY, false).unwrap();
    assert_eq!((drawing.encoding(), drawing.scene()), (Encoding::Json, drawing::EMPTY));
    assert_eq!(drawing.updated("{}", Encoding::Compressed, &[text("a", "b")]), "{}");
}

#[test]
fn a_new_drawing_is_empty_or_the_template() {
    let new = drawing::new(true, None);
    let start = &PLUGIN[..PLUGIN.find("My own note").unwrap()];
    let data = "# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n";
    assert!(new.starts_with(&format!("{start}{data}")));
    assert_eq!(Drawing::parse(&new, true).unwrap().scene(), drawing::EMPTY);
    assert!(serde_json::from_str::<serde_json::Value>(drawing::EMPTY).is_ok());
    assert_eq!(drawing::new(true, Some(PLUGIN)), PLUGIN);
    assert_eq!(drawing::new(true, Some("not a drawing")), new);
    assert_eq!(drawing::new(false, None), drawing::EMPTY);
}

#[test]
fn drawings_are_known_by_name_or_property() {
    for (path, kind) in [
        ("Excalidraw/Drawing 1.excalidraw.md", Kind::Drawing),
        ("board.excalidraw", Kind::Drawing),
        ("a.canvas", Kind::Canvas),
        ("a/clip.mp4", Kind::Video),
        ("a/song.MP3", Kind::Audio),
        ("a/doc.pdf", Kind::Pdf),
        ("Plan.md", Kind::Note),
    ] {
        assert_eq!(Kind::of(path), kind, "{path}");
        assert_eq!(drawing::is_drawing(path, None), kind == Kind::Drawing, "{path}");
    }
    assert!(drawing::is_drawing("Board.md", Some(&parser::parse(PLUGIN))));
    let body = parser::parse("---\ntags: [x]\n---\nexcalidraw-plugin: in the body\n");
    assert!(!drawing::is_drawing("Plan.md", Some(&body)));
    assert_eq!(title("Art/Drawing 1.excalidraw.md"), "Drawing 1");
}

#[test]
fn a_file_is_shown_as_a_drawing_where_it_is_laid_out_as_one() {
    assert!(drawing::is_drawn("Board.md", PLUGIN) && drawing::is_drawn("a.excalidraw", ""));
    // Said to be one, with nothing in it to draw; and one that only speaks of it.
    let said = "---\nexcalidraw-plugin: parsed\n---\nwords\n";
    assert!(!drawing::is_drawn("Board.md", said));
    assert!(!drawing::is_drawn("Board.md", &PLUGIN.replacen("---\n", "", 1)));
    assert!(!drawing::is_drawn("Board.canvas", PLUGIN));
}

/// Drawn on, a file is one that says what was drawn, or it isn't written.
#[test]
fn what_would_not_be_read_again_is_not_written() {
    let drawing = Drawing::parse(PLUGIN, true).unwrap();
    let texts = [text("a", "Hello")];
    let drawn = drawing.redrawn("{}", Encoding::Json, &texts).unwrap();
    assert_eq!(drawn, drawing.updated("{}", Encoding::Json, &texts));
    for scene in ["", "\n", "{\n```\n}"] {
        assert_eq!(drawing.redrawn(scene, Encoding::Json, &texts), None, "{scene}");
    }
    // Words that would be taken for the scene.
    let words = [text("a", "x\n## Drawing\n```json\n{\"mine\": 1}\n```")];
    assert_eq!(drawing.redrawn("{}", Encoding::Json, &words), None);
    let plain = Drawing::parse(drawing::EMPTY, false).unwrap();
    assert_eq!(plain.redrawn("{}", Encoding::Json, &texts).as_deref(), Some("{}"));
    assert_eq!(Encoding::named("compressed-json"), Some(Encoding::Compressed));
    assert_eq!(Encoding::named("yaml"), None);
}

const DATA: &str = ".obsidian/plugins/obsidian-excalidraw-plugin/data.json";

#[test]
fn the_plugins_settings_are_read_and_its_defaults_without_it() {
    let (_dir, empty) = vault(&[]);
    let settings = Settings::read(&empty);
    assert_eq!(settings, Settings::default());
    let name = settings.file_name(&afternoon());
    assert_eq!(name, ("Drawing 2026-10-31 14.20.05".to_owned(), "excalidraw.md"));
    assert_eq!((settings.encoding(), settings.template(&empty)), (Encoding::Compressed, None));

    let json = r#"{"folder": "Art", "drawingFilenamePrefix": "Sketch-", "compress": false,
        "drawingFilenameDateTime": "YYYY", "useExcalidrawExtension": false,
        "templateFilePath": "Art/T.excalidraw"}"#;
    let (dir, art) = vault(&[(DATA, json)]);
    let settings = Settings::read(&art);
    assert_eq!((&*settings.folder, settings.encoding()), ("Art", Encoding::Json));
    assert_eq!(settings.file_name(&afternoon()), ("Sketch-2026".to_owned(), "md"));
    assert_eq!(settings.template(&art), None);
    fs::create_dir(dir.path().join("Art")).unwrap();
    fs::write(dir.path().join("Art/T.excalidraw.md"), "x").unwrap();
    assert_eq!(settings.template(&art).as_deref(), Some("Art/T.excalidraw.md"));
    let nameless = Settings { prefix: String::new(), date_format: String::new(), ..settings };
    assert_eq!(nameless.file_name(&afternoon()).0, "Drawing");
}

#[test]
fn a_drawing_is_made_as_the_plugin_would() {
    let (_dir, empty) = vault(&[]);
    let first = empty.make_drawing(None, &afternoon()).unwrap();
    assert_eq!(first, "Excalidraw/Drawing 2026-10-31 14.20.05.excalidraw.md");
    assert_eq!(empty.read(&first).unwrap(), drawing::new(true, None));
    let second = empty.make_drawing(None, &afternoon()).unwrap();
    assert_eq!(second, "Excalidraw/Drawing 2026-10-31 14.20.05 1.excalidraw.md");
    let there = empty.make_drawing(Some("Work"), &afternoon()).unwrap();
    assert!(there.starts_with("Work/Drawing"));

    let template = "Excalidraw/Template.excalidraw.md";
    let (_dir, vault) = vault(&[(template, PLUGIN)]);
    let made = vault.make_drawing(None, &afternoon()).unwrap();
    assert_eq!(vault.read(&made).unwrap(), PLUGIN);
}

/// Nothing but the texts and the scene is another byte after a change, and
/// what was written is read again, whatever the file.
#[test]
fn any_drawing_keeps_its_bytes() {
    const PIECES: [&str; 24] = [
        "# Excalidraw Data\n",
        "## Text Elements\n",
        "## Drawing\n",
        "```json\n",
        "\n```",
        "```compressed-json\n",
        "%%\n",
        "\n",
        "\r\n",
        "## Element Links\n",
        " ^id1",
        " ^",
        "## Embedded Files\n",
        "ş",
        "👩‍💻",
        "e\u{301}",
        "```",
        "{}",
        " ",
        "text",
        "---\n",
        "## Text Elements\r\n",
        "## Drawing\r\n",
        "%%\r\n",
    ];
    let mut seed = 7_u64;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % below
    };
    let mut read = 0;
    for _ in 0..20_000 {
        let mut file = String::new();
        for part in
            ["", "# Excalidraw Data\n", "## Text Elements\n", "## Drawing\n```json\n", "\n```"]
        {
            // Mostly laid out right, with anything in between.
            if next(12) > 0 {
                file += part;
            }
            if part.ends_with("json\n") || next(3) > 0 {
                (0..next(4)).for_each(|_| file += PIECES[next(PIECES.len())]);
            }
        }
        let Some(drawing) = Drawing::parse(&file, true) else { continue };
        read += 1;
        let same = drawing.updated(drawing.scene(), drawing.encoding(), &[]);
        let texts = [text("a1", "ş\nb"), text("b2", "👩‍💻")];
        let changed = drawing.updated("{\"a\": 1}", Encoding::Compressed, &texts);
        let again = Drawing::parse(&changed, true).expect(&file);
        assert_eq!((again.scene(), again.encoding()), ("{\"a\": 1}", Encoding::Compressed));
        assert_eq!(again.texts(), texts, "{file:?}");
        // Back to what it was, all but the texts.
        assert_eq!(again.updated(drawing.scene(), drawing.encoding(), &[]), same, "{file:?}");
        let end = file.len() - (drawing.scene().as_ptr() as usize - file.as_ptr() as usize);
        assert!(same.ends_with(&file[file.len() - end..]), "{file:?}");
    }
    assert!(read > 2_000, "{read} drawings");
}

// Diagrams

fn node(id: &str, more: &[&str]) -> Box {
    let lines = [id].iter().chain(more).map(|line| (*line).to_owned()).collect();
    Box { id: id.to_owned(), lines, link: None }
}

fn arrow(from: &str, to: &str) -> Arrow {
    Arrow { from: from.to_owned(), to: to.to_owned(), label: None }
}

#[test]
fn what_depends_on_something_is_drawn_above_it() {
    let boxes = ["web", "api", "db", "cache"].map(|id| node(id, &[]));
    let arrows = [("web", "api"), ("api", "db"), ("api", "cache"), ("web", "web"), ("web", "x")];
    let arrows = arrows.map(|(from, to)| arrow(from, to));
    let diagram = Diagram::new("t", boxes.to_vec(), arrows.to_vec());
    assert_eq!(diagram.layers(), [2, 1, 0, 0]);
    assert_eq!(diagram.arrows().len(), 3);
    let frames = diagram.frames();
    assert!(frames[0].y < frames[1].y && frames[1].y < frames[2].y);
    assert_eq!(frames[2].y, frames[3].y);
    assert_eq!((frames[0].x, frames[2].x, frames[3].x), (150.0, 0.0, 300.0));
}

#[test]
fn a_circle_is_cut_and_a_long_chain_is_not_too_deep() {
    let boxes = vec![node("a", &[]), node("b", &[])];
    let diagram = Diagram::new("t", boxes, vec![arrow("a", "b"), arrow("b", "a")]);
    assert_eq!((diagram.layers(), diagram.frames().len()), (vec![2, 1], 2));

    let ids: Vec<String> = (0..20_000).map(|id| id.to_string()).collect();
    let boxes = ids.iter().map(|id| node(id, &[])).collect();
    let arrows = ids.windows(2).map(|pair| arrow(&pair[0], &pair[1])).collect();
    let chain = Diagram::new("t", boxes, arrows);
    assert_eq!(chain.layers()[0], 19_999);
    assert_eq!(chain.frames().len(), Diagram::MOST);
    assert_eq!(chain.skeletons().len(), 1 + 60 + 59);
    assert_eq!(Diagram::new("t", vec![], vec![]).skeletons().len(), 1);
}

#[test]
fn skeletons_are_boxes_with_links_and_bound_arrows() {
    let api = Box { link: Some("compose.yaml:4".to_owned()), ..node("api", &["node:20"]) };
    let edge = Arrow { label: Some("depends on".to_owned()), ..arrow("api", "db") };
    let diagram = Diagram::new("Compose: shop", vec![api, node("db", &[])], vec![edge]);
    let elements = diagram.skeletons();
    let kinds: Vec<_> = elements.iter().map(|it| it["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["text", "rectangle", "rectangle", "arrow"]);
    let (it, arrow) = (&elements[1], &elements[3]);
    assert_eq!((&it["id"], &it["link"]), (&"api".into(), &"compose.yaml:4".into()));
    assert_eq!(it["label"]["text"], "api\nnode:20");
    assert_eq!((&arrow["start"]["id"], &arrow["end"]["id"]), (&"api".into(), &"db".into()));
    let bottom = it["y"].as_f64().unwrap() + it["height"].as_f64().unwrap();
    assert_eq!(arrow["y"].as_f64(), Some(bottom));
    assert!(elements[2].get("link").is_none());
}

#[test]
fn every_word_of_a_diagram_is_masked() {
    let secret = Box { link: Some("https://u:pw@host/x".to_owned()), ..node("a", &["KEY=pw"]) };
    let edge = Arrow { label: Some("pw".to_owned()), ..arrow("a", "b") };
    let diagram = Diagram::new("pw", vec![secret, node("b", &[])], vec![edge]);
    let masked = diagram.masked(&|text| text.replace("pw", "***"));
    assert!(!format!("{:?}", masked.skeletons()).contains("pw"));
    assert_eq!(masked.boxes()[0].id, "a");
}

// Canvases

fn canvas(name: &str) -> Canvas {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../Tests/OvertermTests/Fixtures");
    let text = fs::read_to_string(format!("{folder}/canvas/{name}.canvas")).unwrap();
    Canvas::parse(&text).unwrap()
}

#[test]
fn every_kind_of_card_and_edge_is_read() {
    let canvas = canvas("release");
    let ids: Vec<_> = canvas.nodes.iter().map(|node| &*node.id).collect();
    assert_eq!(ids, ["g1", "t1", "f1", "f2", "f3", "i1", "p1", "l1"]);
    let file = |path: &str, part: Option<&str>| Card::File {
        path: path.to_owned(),
        part: part.map(str::to_owned),
    };
    let group = Card::Group {
        label: Some("Release".to_owned()),
        background: Some("assets/board.png".to_owned()),
        style: Some(Style::Ratio),
    };
    let node = |at: usize| &canvas.nodes[at];
    assert_eq!((&node(0).card, &node(0).color), (&group, &Some(Color::Preset(6))));
    let text = "# Ship it\n\nSee [[Plan]] and [[Nowhere]].\n\n- [ ] tag the build";
    assert_eq!(node(1).card, Card::Text(text.to_owned()));
    assert_eq!(node(2).card, file("Projects/Plan.md", None));
    assert_eq!(node(2).color, Some(Color::Hex("#4a90e2".to_owned())));
    assert_eq!(node(3).card, file("Projects/Plan.md", Some("#Risks")));
    assert_eq!(node(7).card, Card::Link("https://example.test/release".to_owned()));
    assert_eq!((node(1).x, node(0).y, node(2).width), (0.0, -80.0, 400.0));

    let [_, second, third] = &canvas.edges[..] else { panic!("{:?}", canvas.edges) };
    assert_eq!((second.from.side, second.to.side), (Some(Side::Bottom), Some(Side::Top)));
    assert_eq!((second.from.is_arrow, second.to.is_arrow), (true, false));
    assert_eq!((&second.color, second.label.as_deref()), (&Some(Color::Preset(1)), Some("risks")));
    // The specification's own: an arrow at the end alone, and no side.
    assert_eq!((third.from.side, third.to.side), (None, None));
    assert_eq!((third.from.is_arrow, third.to.is_arrow), (false, true));
}

#[test]
fn what_is_not_the_specifications_is_left_out() {
    // A card of no known type, one without its file, an id twice, a place
    // that is a text; an edge to no card, and a side and an end that aren't.
    let canvas = canvas("odd");
    let [node] = &canvas.nodes[..] else { panic!("{:?}", canvas.nodes) };
    assert_eq!((&*node.id, node.x, &node.color), ("a", 10.5, &None));
    let [edge] = &canvas.edges[..] else { panic!("{:?}", canvas.edges) };
    assert_eq!((&*edge.id, edge.from.side, edge.to.is_arrow), ("f", None, true));

    for empty in ["", "\n", "{}"] {
        assert_eq!(Canvas::parse(empty), Some(Canvas::default()));
    }
    for other in ["not json", "[1, 2]"] {
        assert_eq!(Canvas::parse(other), None);
    }
}

#[test]
fn a_colour_is_a_preset_or_hex() {
    for (text, color) in [
        ("1", Some(Color::Preset(1))),
        ("6", Some(Color::Preset(6))),
        ("7", None),
        ("#FF0000", Some(Color::Hex("#FF0000".to_owned()))),
        ("#abc", Some(Color::Hex("#abc".to_owned()))),
        ("#ff0000; background: url(x)", None),
        ("red", None),
    ] {
        assert_eq!(Color::parse(text), color, "{text}");
    }
}

#[test]
fn a_pdf_opens_at_its_page() {
    assert_eq!(canvas::page("page=3"), Some(3));
    for other in ["page=0", "Heading", "page=", "page=-1", "height=3", "page"] {
        assert_eq!(canvas::page(other), None, "{other}");
    }
}
