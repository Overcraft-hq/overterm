//! Writes `src/themes.txt` again, after the pinned Ghostty has moved:
//!
//! ```sh
//! cargo run -p ghostty-config --example themes -- <Ghostty's version> <its themes folder>
//! ```
//!
//! The folder is the package `iterm2_themes` of Ghostty's `build.zig.zon`,
//! which its own build installs as `share/ghostty/themes`.

use ghostty_config::{KEYS, Rgb};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::{env, fs};

fn main() -> Result<(), String> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [version, folder] = arguments.as_slice() else {
        return Err("usage: themes <Ghostty's version> <its themes folder>".into());
    };
    let mut themes = BTreeMap::new();
    for entry in fs::read_dir(folder).map_err(|error| format!("{folder}: {error}"))? {
        let path = entry.map_err(|error| error.to_string())?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let text = fs::read_to_string(&path).map_err(|error| format!("{name}: {error}"))?;
        themes.insert(name.clone(), colors(&text).map_err(|why| format!("{name}: {why}"))?);
    }
    let mut table = format!("# iTerm2-Color-Schemes, as ghostty-{version} ships them (MIT)\n");
    for (name, colors) in &themes {
        let _ = writeln!(table, "{name}\t{}", colors.join(" "));
    }
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/themes.txt");
    fs::write(&file, table).map_err(|error| error.to_string())?;
    println!("{} themes in {}", themes.len(), file.display());
    Ok(())
}

/// All of a theme's, or why the table can't have it: a theme with other keys
/// needs another table.
fn colors(text: &str) -> Result<Vec<String>, String> {
    let mut found = vec![None; KEYS.len() + 16];
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (key, value) = line.split_once('=').ok_or("a line without =")?;
        let (key, value) = (key.trim(), value.trim());
        let (at, color) = if key == "palette" {
            let (at, color) = value.split_once('=').ok_or("a palette without =")?;
            (KEYS.len() + at.trim().parse::<usize>().map_err(|error| error.to_string())?, color)
        } else {
            (KEYS.iter().position(|known| *known == key).ok_or(format!("{key}?"))?, value)
        };
        let Rgb { r, g, b } = Rgb::parse(color).ok_or(format!("{color} is no colour"))?;
        *found.get_mut(at).ok_or("a palette past 15")? = Some(format!("{r:02x}{g:02x}{b:02x}"));
    }
    found.into_iter().collect::<Option<_>>().ok_or("not all its colours".into())
}
