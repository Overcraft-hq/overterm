//! The camera's pictures (Swift's `PaneScreenshot`): a PNG kept as a file the
//! person can drag out, named as macOS names its own screenshots with the
//! pane's name in front, in a folder of the run's own.

use std::path::{Path, PathBuf};

/// "iPhone 17 Pro 2026-12-06 at 14.03.22.png": `source` with the characters
/// a file name can't hold made spaces, then the local time as given.
pub fn file_name(source: &str, at: &jiff::civil::DateTime) -> String {
    let name: String = source
        .chars()
        .map(|it| if matches!(it, '/' | ':' | '\\' | '\n' | '\r' | '\t') { ' ' } else { it })
        .collect();
    let name = name.trim();
    let name = if name.is_empty() { "Screenshot" } else { name };
    format!("{name} {}.png", at.strftime("%Y-%m-%d at %H.%M.%S"))
}

/// Where `png` goes in `folder`: `base`, else numbered when two land in the
/// same second ("… 2.png"), up to 999.
pub fn free_path(folder: &Path, base: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let mut file = folder.join(base);
    let stem = base.strip_suffix(".png").unwrap_or(base);
    let mut number = 2;
    while exists(&file) && number < 1000 {
        file = folder.join(format!("{stem} {number}.png"));
        number += 1;
    }
    file
}

/// Writes `png` into `folder`, made first, under [`file_name`] at the local
/// time now; the file.
pub fn save(png: &[u8], source: &str, folder: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system()).datetime();
    let file = free_path(folder, &file_name(source, &now), Path::exists);
    std::fs::write(&file, png)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_panes_then_the_time_as_macos_writes_it() {
        let at = jiff::civil::date(2026, 12, 6).at(14, 3, 22, 0);
        assert_eq!(file_name("iPhone 17 Pro", &at), "iPhone 17 Pro 2026-12-06 at 14.03.22.png");
        assert_eq!(file_name("a/b:c", &at), "a b c 2026-12-06 at 14.03.22.png");
        assert_eq!(file_name(" \n", &at), "Screenshot 2026-12-06 at 14.03.22.png");
    }

    #[test]
    fn two_in_one_second_are_numbered() {
        let folder = Path::new("/f");
        let taken = [PathBuf::from("/f/a.png"), PathBuf::from("/f/a 2.png")];
        let path = free_path(folder, "a.png", |it| taken.iter().any(|taken| taken == it));
        assert_eq!(path, PathBuf::from("/f/a 3.png"));
        assert_eq!(free_path(folder, "b.png", |_| false), PathBuf::from("/f/b.png"));
    }

    #[test]
    fn a_picture_is_saved_and_a_second_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        let first = save(b"png", "iPhone", &folder.path().join("shots")).unwrap();
        let second = save(b"png", "iPhone", &folder.path().join("shots")).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&second).unwrap(), b"png");
    }
}
