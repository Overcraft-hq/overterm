//! The catalogue over a folder of the test's own.

use std::collections::BTreeMap;
use std::fs;

use overterm_themes::catalog::{self, Source};
use overterm_themes::gallery;
use overterm_themes::{TerminalTheme, ThemeColor};

const MINE: &str = "background = #010203\nforeground = #fefefe\n";

#[test]
fn the_persons_themes_come_before_ghosttys_of_the_same_name() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::write(folder.path().join("Dracula"), MINE).expect("written");
    fs::write(folder.path().join("aaa mine"), MINE).expect("written");
    fs::write(folder.path().join("LICENSE"), MINE).expect("written");
    fs::write(folder.path().join(".hidden"), MINE).expect("written");
    fs::write(folder.path().join("no colours"), "palette = 1=#ff0000").expect("written");
    fs::write(folder.path().join("too large"), "#".repeat(70 * 1024) + "\n" + MINE)
        .expect("written");
    fs::create_dir(folder.path().join("a folder")).expect("made");
    let all = catalog::scan(Some(folder.path()));
    let dracula: Vec<_> = all.iter().filter(|it| it.theme.name == "Dracula").collect();
    assert_eq!(dracula.len(), 1);
    assert_eq!(dracula[0].source, Source::User);
    assert_eq!(dracula[0].theme.background.hex(), "#010203");
    let mine: Vec<&str> = all
        .iter()
        .filter(|it| it.source == Source::User)
        .map(|it| it.theme.name.as_str())
        .collect();
    assert_eq!(mine, ["aaa mine", "Dracula"]);
    assert!(all.iter().any(|it| it.theme.name == "Nord" && it.source == Source::BuiltIn));
    let names: Vec<String> = all.iter().map(|it| it.theme.name.to_lowercase()).collect();
    assert!(names.windows(2).all(|it| it[0] <= it[1]), "by name in any case");
    assert_eq!(catalog::scan(None).len(), ghostty_config::bundled_themes().count());
}

#[test]
fn one_theme_is_read_by_its_name_and_never_from_outside_the_folder() {
    let folder = tempfile::tempdir().expect("a folder");
    let inside = folder.path().join("themes");
    fs::create_dir(&inside).expect("made");
    fs::write(inside.join("Nord"), MINE).expect("written");
    fs::write(folder.path().join("outside"), MINE).expect("written");
    let nord = catalog::read("Nord", Some(&inside)).expect("Nord");
    assert_eq!(nord.background.hex(), "#010203");
    assert_ne!(catalog::read("Nord", None).expect("Ghostty's").background.hex(), "#010203");
    assert!(catalog::read("../outside", Some(&inside)).is_none());
    assert!(catalog::read("Nothing Such", Some(&inside)).is_none());
}

#[test]
fn the_editor_starts_from_the_theme_and_shows_what_its_wells_hold() {
    let theme = TerminalTheme::parse(
        "background = #000000\nforeground = #ffffff\npalette = 8=#888888",
        "Mine",
    )
    .expect("a theme");
    let (name, colours) = gallery::editor_start(&theme, true);
    assert_eq!(name, "Mine (mine)");
    assert_eq!(colours["cursor-color"].hex(), "#ffffff", "the foreground, with no cursor");
    assert_eq!(colours["selection-background"].hex(), "#ffffff", "ANSI 8, which falls back too");
    assert_eq!(colours.len(), 20);
    assert_eq!(gallery::editor_start(&theme, false).0, "Mine");
    let changed = BTreeMap::from([("palette 2".to_owned(), ThemeColor::new(1.0, 0.0, 0.0))]);
    let shown = gallery::edited(&theme, &changed);
    assert_eq!(shown.ansi(2).hex(), "#ff0000");
    assert_eq!(shown.palette.len(), 16);
    assert_eq!(shown.background, theme.background);
}
