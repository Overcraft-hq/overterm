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
    serde_json::from_str(&drawing.json()).unwrap()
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

/// One that embeds itself ends.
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
        "app/draw.html",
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
