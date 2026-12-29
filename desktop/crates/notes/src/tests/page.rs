//! What the reading view's page is handed, and what it may load.

use jiff::ZonedDateTime;
use overterm_notes::index::{Index, Update};
use overterm_notes::vault::Vault;
use overterm_webview::{Asked, Going};
use serde_json::{Value, json};

use super::stage::put;
use crate::render::{Drawing, Look, SCHEME, absolute};
use crate::serve::{BASE, PAGE, goes, serve};

fn drawn(files: &[(&str, &str)], path: &str) -> Value {
    let script = script(files, path).unwrap();
    let json = script.split_once('(').unwrap().1.strip_suffix(')').unwrap();
    serde_json::from_str(json).unwrap()
}

fn script(files: &[(&str, &str)], path: &str) -> Option<String> {
    let folder = tempfile::tempdir().unwrap();
    for (path, text) in files {
        put(folder.path(), path, text);
    }
    let vault = Vault::new(folder.path());
    let mut index = Index::default();
    let known = index.known();
    index.take(Update::all(&vault, &known));
    let look = Look { is_dark: true, shown: [("bg", gpui::rgb(0x01_02ff).into())].into() };
    let drawing = Drawing {
        path,
        text: &vault.read(path).unwrap(),
        index: &index,
        now: ZonedDateTime::now(),
        breaks: true,
        look: &look,
        reads: &|path| vault.read_if_here(path),
    };
    drawing.script()
}

#[test]
fn a_note_is_handed_with_what_its_links_mean() {
    let note = "---\ntags: [a, b]\nstatus: open\n---\nbody [[Other]] [x](Other.md) ![[Part#Two]] [[None]]\n";
    let part = "# One\nno\n# Two\n[[Other|o]] ![[deep/Other]]\n";
    let it = drawn(
        &[("in/a b.md", note), ("Part.md", part), ("Other.md", "top"), ("deep/Other.md", "deep")],
        "in/a b.md",
    );
    assert_eq!(it["path"], "in/a b.md");
    assert_eq!(it["lineOffset"], 4);
    assert!(it["text"].as_str().unwrap().starts_with("body "));
    assert_eq!(it["properties"], json!([["tags", "a, b", ["a", "b"]], ["status", "open", null]]));
    assert_eq!(it["links"]["Other"]["path"], "Other.md");
    assert_eq!(it["links"]["md:Other.md"]["kind"], "note");
    assert!(it["links"].get("None").is_none());
    assert_eq!(it["base"], "overterm-note://vault/in/");
    assert_eq!(it["colors"], json!({"bg": "rgba(1,2,255,1.000)"}));
    // The part alone, its links by what they mean where it stands.
    assert_eq!(it["embeds"]["Part#Two"], "# Two\n[[Other|o]] ![[deep/Other]]");
    assert_eq!(it["embeds"]["deep/Other"], "deep");
}

/// Each card with what it shows, its links by what they mean where they are written.
#[test]
fn a_canvas_is_handed_its_cards() {
    let board = include_str!("../../../../../Tests/OvertermTests/Fixtures/canvas/release.canvas");
    let plan = "# Plan\n\nIntro.\n\n## Risks\n\nSee [[Welcome]].\n";
    let files = [
        ("Boards/release.canvas", board),
        ("Projects/Plan.md", plan),
        ("Welcome.md", "Hello. ^intro\n"),
        ("assets/board.png", ""),
        ("docs/spec.pdf", ""),
    ];
    let it = drawn(&files, "Boards/release.canvas");
    let node = |id: &str| {
        let nodes = it["nodes"].as_array().unwrap();
        nodes.iter().find(|it| it["id"] == id).unwrap().clone()
    };
    assert_eq!((&it["path"], &it["truncated"]), (&json!("Boards/release.canvas"), &json!(0)));
    assert_eq!(it["base"], "overterm-note://vault/Boards/");
    let group = node("g1");
    assert_eq!(group["background"], "overterm-note://vault/assets/board.png");
    assert_eq!((&group["backgroundStyle"], &group["color"]), (&json!("ratio"), &json!("6")));
    let text = node("t1");
    assert_eq!(
        text["card"]["links"],
        json!({"Plan": {"path": "Projects/Plan.md", "kind": "note"}})
    );
    assert_eq!((&text["card"]["colors"], &text["width"]), (&json!({}), &json!(250.0)));
    let whole = node("f1");
    assert_eq!((&whole["kind"], &whole["path"]), (&json!("note"), &json!("Projects/Plan.md")));
    assert_eq!((&whole["name"], &whole["color"]), (&json!("Plan.md"), &json!("#4a90e2")));
    assert_eq!(node("f2")["anchor"], "Risks");
    assert_eq!(node("f2")["card"]["text"], "## Risks\n\nSee [[Welcome|Welcome]].");
    assert_eq!(node("f3")["card"]["text"], "Hello.");
    assert_eq!(node("i1")["kind"], "image");
    assert_eq!((&node("p1")["kind"], &node("p1")["page"]), (&json!("pdf"), &json!(2)));
    // Its address, and nothing that is there.
    let link = node("l1");
    assert_eq!(link["url"], "https://example.test/release");
    assert!(link.get("card").is_none());
    let edges = it["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 3);
    let (from, to) = (&edges[1]["fromSide"], &edges[1]["toEnd"]);
    assert_eq!((from, to, &edges[1]["label"]), (&json!("bottom"), &json!("none"), &json!("risks")));
    assert_eq!(edges[2]["fromSide"], Value::Null);

    // One of a thousand cards, and one that is none.
    let card = |at: usize| {
        let file =
            if at < 300 { r#""type":"file","file":"a.md""# } else { r#""type":"link","url":"u""# };
        format!(r#"{{"id":"{at}",{file},"x":0,"y":0,"width":1,"height":1}}"#)
    };
    let nodes: Vec<_> = (0..5_003).map(card).collect();
    let edge =
        r#"{"id":"e","fromNode":"0","toNode":"5001"},{"id":"f","fromNode":"0","toNode":"1"}"#;
    let many = format!(r#"{{"nodes":[{}],"edges":[{edge}]}}"#, nodes.join(","));
    let long = "é".repeat(60_000);
    let it = drawn(&[("many.canvas", &many), ("a.md", &long)], "many.canvas");
    let nodes = it["nodes"].as_array().unwrap();
    assert_eq!((nodes.len(), &it["truncated"]), (5_000, &json!(3)));
    assert_eq!(nodes.iter().filter(|it| it.get("card").is_some()).count(), 200);
    assert_eq!(nodes[0]["card"]["text"].as_str().unwrap().chars().count(), 50_003);
    assert_eq!(it["edges"].as_array().unwrap().len(), 1);
    assert_eq!(script(&[("no.canvas", "[]")], "no.canvas"), None);
}

/// One that embeds itself ends.
/// By its name, or by what the plugin says in a note's properties; what isn't one in the
/// end is the note it is.
#[test]
fn a_drawing_in_a_note_is_handed_as_its_scene() {
    let packed = overterm_notes::drawing::new(true, None);
    let said = "---\nexcalidraw-plugin: parsed\n---\nonly words\n";
    let files = [
        ("a.md", "![[Art]] ![[Plan.excalidraw]] ![[Said]] [[Art]]"),
        ("Art.md", &packed),
        ("Plan.excalidraw", "{\"mine\": 1}"),
        ("Said.md", said),
        (
            "b.canvas",
            r#"{"nodes":[{"id":"1","type":"file","file":"Art.md","x":0,"y":0,"width":9,"height":9}],"edges":[]}"#,
        ),
    ];
    let it = drawn(&files, "a.md");
    assert_eq!(
        it["drawings"]["Plan.excalidraw"],
        json!({"scene": "{\"mine\": 1}", "encoding": "json"})
    );
    assert!(it["drawings"]["Art"]["scene"].as_str().unwrap().contains("elements"), "{it}");
    assert_eq!(it["drawings"].as_object().unwrap().len(), 2);
    assert!(it["embeds"]["Said"].as_str().unwrap().contains("only words"));
    let it = drawn(&files, "b.canvas");
    let card = &it["nodes"][0]["card"];
    assert!(card["drawings"]["Art.md"]["scene"].is_string(), "{it}");
}

#[test]
fn notes_in_notes_end() {
    let it = drawn(&[("a.md", "![[b]]"), ("b.md", "x ![[a]] ![[b]]")], "a.md");
    assert_eq!(it["embeds"], json!({"b": "x ![[a]] ![[b]]", "a": ""}));
}

#[test]
fn a_query_and_a_base_are_tables() {
    let note = "```dataview\nTABLE status FROM \"\" WHERE status\n```\n\n```base\nviews:\n  - type: table\n    name: All\n    order: [file.name]\n```\n";
    let it = drawn(&[("a.md", note), ("b.md", "---\nstatus: open\n---\n")], "a.md");
    assert_eq!(it["queries"]["0"]["rows"][0][1]["t"], "open", "{it}");
    let base = &it["bases"]["line:4"];
    assert_eq!(
        (&base["problem"], &base["views"][0]["name"]),
        (&Value::Null, &json!("All")),
        "{it}"
    );
}

#[test]
fn links_are_said_by_their_paths() {
    let vault = tempfile::tempdir().unwrap();
    put(vault.path(), "x/N.md", "");
    let (known, mut index) = (Vault::new(vault.path()), Index::default());
    let had = index.known();
    index.take(Update::all(&known, &had));
    let said = |text| absolute(text, "a.md", index.resolver());
    assert_eq!(
        said("[[N]] [[N|n]] ![[N]] [[N#H]] [[?]]"),
        "[[x/N|N]] [[x/N|n]] ![[x/N]] [[x/N#H|N > H]] [[?]]"
    );
    assert_eq!(said("| [[N\\|n]] |\n|---|\n"), "| [[x/N\\|n]] |\n|---|\n");
}

fn asked(address: &str, range: Option<&str>) -> Asked {
    Asked { address: address.to_owned(), range: range.map(str::to_owned) }
}

#[test]
fn only_the_apps_files_and_the_vaults_are_served() {
    let folder = tempfile::tempdir().unwrap();
    let vault = folder.path().join("vault");
    put(&vault, "a b/ç.txt", "0123456789");
    put(folder.path(), "secret.txt", "secret");
    let get = |address: &str, range: Option<&str>| {
        let it = serve(&asked(&format!("{SCHEME}://{address}"), range), Some(&vault))?;
        let of = |name: &str| it.headers.iter().find(|it| it.0 == name).map(|it| it.1.clone());
        let body = String::from_utf8_lossy(&it.body).into_owned();
        Some((it.status, body, of("Content-Range").unwrap_or_default()))
    };
    let file = "vault/a%20b/%C3%A7.txt";
    let whole = || Some((200, "0123456789".to_owned(), String::new()));
    let part = |body: &str, range: &str| Some((206, body.to_owned(), format!("bytes {range}/10")));
    assert_eq!(get(file, None), whole());
    assert_eq!(get(&format!("{file}?x#y"), Some("bytes=2-3")), part("23", "2-3"));
    assert_eq!(get(file, Some("bytes=8-")), part("89", "8-9"));
    assert_eq!(get(file, Some("bytes=-3")), part("789", "7-9"));
    assert_eq!(get(file, Some("bytes=5-99")), part("56789", "5-9"));
    for odd in ["bytes=10-", "bytes=3-2", "bytes=0-1,3-4", "lines=1-2"] {
        assert_eq!(get(file, Some(odd)), whole(), "{odd}");
    }
    let outside = [
        "vault/../secret.txt",
        "vault/%2e%2e/secret.txt",
        "vault//etc/hosts",
        "vault/a%20b",
        "vault/none",
        "vault/a%zz",
        "app/../../Cargo.toml",
        "app/excalidraw/licenses/react.txt",
        "other/a",
    ];
    for address in outside {
        assert_eq!(get(address, None), None, "{address}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(folder.path().join("secret.txt"), vault.join("link.txt"))
            .unwrap();
        assert_eq!(get("vault/link.txt", None), None);
    }
    assert!(serve(&asked(&format!("{SCHEME}://{file}"), None), None).is_none());
    assert!(serve(&asked("file:///etc/hosts", None), Some(&vault)).is_none());
    assert_eq!(serve(&asked(PAGE, None), None).is_some(), cfg!(target_os = "macos"));
}

/// Each file its page names is there.
#[cfg(target_os = "macos")]
#[test]
fn the_page_has_all_it_names() {
    let has = |path: &str| {
        let asked = asked(&format!("{SCHEME}://app/{path}"), None);
        let served = serve(&asked, None).unwrap_or_else(|| panic!("{path}"));
        String::from_utf8_lossy(&served.body).into_owned()
    };
    let page = has("reader.html");
    let named = page.split(['"', '\'']).filter(|it| it.ends_with(".js") || it.ends_with(".css"));
    let named: Vec<_> = named.collect();
    assert!(named.len() > 5, "{named:?}");
    for name in named {
        has(name.trim_start_matches("overterm-note://app/"));
    }
    let styles = has("vendor/katex.min.css");
    let fonts: Vec<_> = styles.split(['(', ')']).filter(|it| it.ends_with(".woff2")).collect();
    assert!(fonts.len() > 10);
    for font in fonts {
        has(&format!("vendor/{font}"));
    }
}

/// Excalidraw and its fonts, each that its styles and its script name.
#[cfg(target_os = "macos")]
#[test]
fn a_drawings_page_has_all_it_names() {
    let has = |path: &str| {
        let asked = asked(&format!("{SCHEME}://app/{path}"), None);
        serve(&asked, None).unwrap_or_else(|| panic!("{path}")).body
    };
    let page = String::from_utf8(has("draw.html").into_owned()).unwrap();
    let named = page.split('"').filter(|it| it.ends_with(".js") || it.ends_with(".css"));
    let named: Vec<_> = named.collect();
    assert_eq!(named.len(), 5, "{named:?}");
    for name in named {
        has(name.trim_start_matches("overterm-note://app/"));
    }
    let top = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../Resources/notes/excalidraw/fonts");
    let mut fonts = 0;
    for family in std::fs::read_dir(top).unwrap() {
        let family = family.unwrap();
        for font in std::fs::read_dir(family.path()).unwrap() {
            let font = font.unwrap();
            let whole = std::fs::read(font.path()).unwrap();
            let path = format!("excalidraw/fonts/{}/{}", name_of(&family), name_of(&font));
            assert!(*has(&path) == *whole, "{path}");
            fonts += 1;
        }
    }
    assert!(fonts > 20);
}

#[cfg(target_os = "macos")]
fn name_of(it: &std::fs::DirEntry) -> String {
    it.file_name().into_string().unwrap()
}

#[test]
fn the_page_goes_nowhere() {
    let going = |address: &str, is_page, is_link| {
        goes(PAGE, &Going { address: address.to_owned(), is_page, is_link })
    };
    assert!(going(PAGE, true, false) && !going(BASE, true, false));
    assert!(goes(BASE, &Going { address: BASE.to_owned(), is_page: true, is_link: false }));
    assert!(going("overterm-note://vault/a.PDF#page=2", false, false));
    assert!(!going(PAGE, true, true) && !going(PAGE, false, false));
    assert!(!going("overterm-note://vault/a.html", false, false));
    assert!(!going("overterm-note://vault/a.pdf", true, false));
    assert!(!going("https://a.test/a.pdf", false, false));
    assert!(!going("about:blank", true, false));
}
