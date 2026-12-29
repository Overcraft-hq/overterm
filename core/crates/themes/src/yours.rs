//! The person's own themes, as files in their folder, the one Ghostty reads
//! too (Swift's `ThemeImport.theme(from:)`, `ThemeImport.save` and the theme
//! editor's save): a theme imported or made from another written under a
//! free name, one of theirs rewritten in place. A theme is a file, never a
//! palette in code.

use std::fs;
use std::io;
use std::path::Path;

use crate::catalog::{Entry, read_bounded};
use crate::import::{self, Failure};

/// The largest file read to import: a VS Code theme is a few tens of KB.
const MOST_IMPORTED: u64 = 4 << 20;

/// Writes `text` into `folder` as a new theme called `name` — or "name 2",
/// "name 3"… beside one of that name there. The name it got comes back.
pub fn save_new(folder: &Path, name: &str, text: &str) -> io::Result<String> {
    fs::create_dir_all(folder)?;
    let chosen = import::free_name(name, |it| folder.join(it).exists());
    write_whole(&folder.join(&chosen), text)?;
    Ok(chosen)
}

/// One of the person's themes rewritten in place: only a file of their folder.
pub fn rewrite(folder: &Path, path: &Path, text: &str) -> io::Result<()> {
    let inside = path
        .parent()
        .zip(folder.canonicalize().ok())
        .is_some_and(|(parent, folder)| parent.canonicalize().is_ok_and(|parent| parent == folder));
    if !inside {
        return Err(io::Error::other("it isn't one of your themes"));
    }
    write_whole(path, text)
}

/// The text of a theme file of the person's, edited as it stands; none when
/// it can't be read as one.
pub fn text_of(path: &Path) -> Option<String> {
    read_bounded(path)
}

/// What a theme's file says, for the editor to write its changes into: the
/// person's file as it stands, or Ghostty's own as its file would be, so a
/// copy keeps every key it had.
pub fn original(entry: &Entry) -> String {
    if let Some(path) = &entry.path {
        return text_of(path).unwrap_or_default();
    }
    let bundled = ghostty_config::bundled_themes().find(|it| it.name == entry.theme.name);
    let lines = bundled.into_iter().flat_map(|it| it.lines());
    lines.map(|(key, value)| format!("{key} = {value}\n")).collect()
}

/// Written beside and moved over it: never half a file.
fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    let folder = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    io::Write::write_all(&mut new, text.as_bytes())?;
    new.persist(path).map_err(|it| it.error)?;
    Ok(())
}

/// A file of either kind — an iTerm2 `.itermcolors`, else a VS Code theme —
/// as its theme's name and text, or what is wrong with it in words.
pub fn imported(path: &Path) -> Result<(String, String), String> {
    let file_name =
        path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = path.file_stem().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    let said = |failure: Failure| match failure {
        Failure::Unreadable(why) => format!("{file_name} {why}."),
        Failure::NoColours => format!("{file_name} names no background or text colour."),
    };
    let data = match fs::metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() <= MOST_IMPORTED => fs::read(path).ok(),
        _ => None,
    };
    let Some(data) = data else { return Err(said(Failure::Unreadable("can't be read"))) };
    let is_iterm = path.extension().is_some_and(|it| it.eq_ignore_ascii_case("itermcolors"));
    if is_iterm {
        let colours = import::iterm(&data).map_err(said)?;
        return Ok((stem, colours.file(&file_name).map_err(said)?));
    }
    let text = String::from_utf8(data).map_err(|_| said(Failure::Unreadable("isn't text")))?;
    let (name, colours) = import::vscode(&text).map_err(said)?;
    Ok((name.unwrap_or(stem), colours.file(&file_name).map_err(said)?))
}

/// Several files imported into `folder`: the names saved, and what went wrong
/// last, said.
pub fn import_all(folder: &Path, paths: &[impl AsRef<Path>]) -> (Vec<String>, Option<String>) {
    let (mut saved, mut problem) = (Vec::new(), None);
    for path in paths {
        let path = path.as_ref();
        match imported(path) {
            Ok((name, text)) => match save_new(folder, &name, &text) {
                Ok(name) => saved.push(name),
                Err(error) => {
                    let file = path.file_name().map(|it| it.to_string_lossy().into_owned());
                    problem = Some(format!("{}: {error}", file.unwrap_or_default()));
                }
            },
            Err(why) => problem = Some(why),
        }
    }
    (saved, problem)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VSCODE: &str = r##"{
        // A comment, as VS Code allows.
        "name": "Quiet/Night",
        "colors": { "editor.background": "#101010", "editor.foreground": "#e0e0e0ff",
                    "terminal.ansiRed": "#ff0000" },
    }"##;

    #[test]
    fn a_vs_code_theme_is_imported_under_a_free_name() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("quiet.json");
        fs::write(&file, VSCODE).unwrap();
        let themes = folder.path().join("themes");
        let (saved, problem) = import_all(&themes, &[&file, &file]);
        assert_eq!(problem, None);
        assert_eq!(saved, ["Quiet-Night", "Quiet-Night 2"]);
        let text = fs::read_to_string(themes.join("Quiet-Night")).unwrap();
        assert!(text.starts_with("# Imported by Overterm from quiet.json\n"), "{text}");
        assert!(text.contains("palette = 1=#ff0000") && text.contains("foreground = #e0e0e0"));
    }

    #[test]
    fn what_gives_no_theme_is_said() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("nothing.json");
        fs::write(&file, r#"{ "colors": {} }"#).unwrap();
        let (saved, problem) = import_all(folder.path(), &[file]);
        assert!(saved.is_empty());
        assert_eq!(problem.as_deref(), Some("nothing.json names no background or text colour."));
        let gone = folder.path().join("gone.itermcolors");
        assert_eq!(imported(&gone).unwrap_err(), "gone.itermcolors can't be read.");
    }

    #[test]
    fn a_copy_of_ghosttys_starts_from_all_its_file_says() {
        let entries = crate::catalog::scan(None);
        let ghosttys = entries.iter().find(|it| it.path.is_none()).unwrap();
        let text = original(ghosttys);
        assert!(text.contains("background = ") && text.contains("palette = 15="), "{text}");
        let again = crate::TerminalTheme::parse(&text, &ghosttys.theme.name).unwrap();
        assert_eq!(again, ghosttys.theme);
    }

    #[test]
    fn only_a_theme_of_the_folder_is_rewritten() {
        let folder = tempfile::tempdir().unwrap();
        let name = save_new(folder.path(), "Mine", "background = #000000\n").unwrap();
        let path = folder.path().join(&name);
        rewrite(folder.path(), &path, "background = #111111\n").unwrap();
        assert_eq!(text_of(&path).as_deref(), Some("background = #111111\n"));
        let elsewhere = tempfile::tempdir().unwrap();
        let other = elsewhere.path().join("Theirs");
        fs::write(&other, "x").unwrap();
        assert!(rewrite(folder.path(), &other, "y").is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "x");
    }
}
