//! The folders that the logs name, as text: they may be gone, or another
//! system's inside this one, a distribution's. So it is the path that says which
//! kind it is and not the system that this runs on.

/// Whether it is one of Windows': `C:\src`, `c:/src`, `\\server\share`.
fn is_windows(path: &str) -> bool {
    let bytes = path.as_bytes();
    let has_drive = bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.get(1) == Some(&b':')
        && matches!(bytes.get(2), None | Some(b'\\' | b'/'));
    has_drive || path.starts_with(r"\\")
}

/// Whether an agent can have run there. A log that says something else says
/// nothing.
pub(crate) fn is_whole(path: &str) -> bool {
    path.starts_with('/') || is_windows(path)
}

pub(crate) fn separators(path: &str) -> &'static [char] {
    if is_windows(path) { &['/', '\\'] } else { &['/'] }
}

/// The names in a path. Windows' `\\?\` before one says nothing of where it is.
fn parts(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    path.split(separators(path)).filter(|part| !part.is_empty())
}

/// Equal for two names of one folder: Windows takes `c:/Src` for `C:\src`. What
/// a link leads to isn't looked up, for the folder may be gone.
pub fn key(path: &str) -> String {
    let key: String = parts(path).flat_map(|part| ["/", part]).collect();
    if is_windows(path) { key.to_lowercase() } else { key }
}

/// How many names `folder` has if `path` is it or in it: `/src/apiary` isn't in
/// `/src/api`.
fn within(path: &str, folder: &str) -> Option<usize> {
    let ignores_case = is_windows(folder);
    let is_same = |one: &str, other: &str| {
        one == other || ignores_case && one.to_lowercase() == other.to_lowercase()
    };
    let mut inner = parts(path);
    let is_in = parts(folder).all(|part| inner.next().is_some_and(|other| is_same(part, other)));
    (is_in && ignores_case == is_windows(path)).then(|| parts(folder).count())
}

/// Where `path` is in `folder`, with a `/` between the names on every system, as git
/// says it. `None`: not in it.
pub(crate) fn from(path: &str, folder: &str) -> Option<String> {
    let names: Vec<&str> = parts(path).skip(within(path, folder)?).collect();
    Some(names.join("/")).filter(|path| !path.is_empty())
}

/// `path` as it is meant in `folder`, with no `.` and no `..` in it. Neither is asked of
/// the disk.
pub(crate) fn joined(folder: &str, path: &str) -> String {
    let whole = if is_whole(path) { path.to_owned() } else { format!("{folder}/{path}") };
    let mut names: Vec<&str> = Vec::new();
    for part in parts(&whole) {
        match part {
            "." => {}
            ".." => drop(names.pop()),
            _ => names.push(part),
        }
    }
    match whole.strip_prefix(r"\\?\").unwrap_or(&whole) {
        share if share.starts_with(r"\\") => format!(r"\\{}", names.join(r"\")),
        _ if is_windows(&whole) => names.join(r"\"),
        _ => format!("/{}", names.join("/")),
    }
}

/// Whether `path` is `folder` or in it.
pub fn is_in(path: &str, folder: &str) -> bool {
    within(path, folder).is_some()
}

/// The deepest of `roots` that `folder` is or is in, else itself: an agent that
/// was started in a checkout's `src` belongs to the checkout.
pub(crate) fn root<'a>(folder: &'a str, roots: &'a [String]) -> &'a str {
    let depths = roots.iter().filter_map(|root| Some((within(folder, root)?, root.as_str())));
    depths.max_by_key(|(depth, _)| *depth).map_or(folder, |(_, root)| root)
}

/// The last part of a path, or all of it when it has none.
pub(crate) fn name(path: &str) -> &str {
    parts(path).next_back().unwrap_or(path)
}

/// With the home folder as `~`.
pub(crate) fn short(path: &str, home: &str) -> String {
    let above = match within(path, home) {
        None | Some(0) => return path.to_owned(),
        Some(above) => above,
    };
    let separators = separators(path);
    let separator = path.chars().find(|it| separators.contains(it)).unwrap_or('/');
    parts(path).skip(above).fold("~".to_owned(), |mut short, part| {
        short.push(separator);
        short.push_str(part);
        short
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_in_a_checkout_is_the_checkouts() {
        let roots = [
            "/src/api".to_owned(),
            "/src/api/.worktrees/next".to_owned(),
            r"C:\Src\web".to_owned(),
            "/".to_owned(),
        ];
        for (folder, expected) in [
            ("/src/api", "/src/api"),
            ("/src/api/", "/src/api"),
            ("/src/api/core/tests", "/src/api"),
            ("/src/api/.worktrees/next/core", "/src/api/.worktrees/next"),
            // A name that only begins like it.
            ("/src/apiary", "/"),
            ("/src/API", "/"),
            (r"c:/src/WEB/app", r"C:\Src\web"),
            (r"\\?\C:\src\web", r"C:\Src\web"),
            (r"C:\src\website", r"C:\src\website"),
        ] {
            assert_eq!(root(folder, &roots), expected, "{folder}");
        }
        assert_eq!(root("/x/", &[]), "/x/");
        assert_eq!(key("/x//ı/"), "/x/ı");
        assert_eq!(key("c:/Src/"), key(r"\\?\C:\src"));
        assert_ne!(key("/Src"), key("/src"));
    }

    #[test]
    fn a_file_is_named_from_a_folder_and_found_from_it() {
        for (path, folder, expected) in [
            ("/src/api/core/main.rs", "/src/api", Some("core/main.rs")),
            ("/src/api//core/", "/src/api/", Some("core")),
            ("/src/apiary/main.rs", "/src/api", None),
            ("/src/api", "/src/api", None),
            (r"C:\Src\web\App\a.ts", r"c:\src\web", Some("App/a.ts")),
            (r"\\?\C:\src\web\a.ts", r"C:\src\web", Some("a.ts")),
            (r"/src/a\b.txt", "/src", Some(r"a\b.txt")),
        ] {
            assert_eq!(from(path, folder).as_deref(), expected, "{path} in {folder}");
        }
        for (folder, path, expected) in [
            ("/src/api", "core/main.rs", "/src/api/core/main.rs"),
            ("/src/api/", "./core/../main.rs", "/src/api/main.rs"),
            ("/src/api", "../../../../x", "/x"),
            ("/src/api", "/tmp/x", "/tmp/x"),
            (r"C:\src\web", "app/a.ts", r"C:\src\web\app\a.ts"),
            (r"C:\src\web", r"..\api\a.ts", r"C:\src\api\a.ts"),
            (r"C:\src", r"\\server\share\a.ts", r"\\server\share\a.ts"),
            (r"C:\src", "D:/a.ts", r"D:\a.ts"),
        ] {
            assert_eq!(joined(folder, path), expected, "{path} from {folder}");
        }
    }

    #[test]
    fn a_folder_is_called_by_its_last_part() {
        for (path, expected) in [
            ("/src/api", "api"),
            ("/src/api/", "api"),
            ("/", "/"),
            (r"C:\src\web", "web"),
            ("C:/src/web/", "web"),
            (r"C:\", "C:"),
            // A letter like any other on the other systems.
            (r"/src/a\b", r"a\b"),
            ("/src/ışık", "ışık"),
        ] {
            assert_eq!(name(path), expected, "{path}");
        }
    }

    #[test]
    fn the_home_folder_is_a_tilde() {
        for (path, home, expected) in [
            ("/home/ann/src", "/home/ann", "~/src"),
            ("/home/ann/src", "/home/ann/", "~/src"),
            ("/home/ann", "/home/ann", "~"),
            ("/home/anna", "/home/ann", "/home/anna"),
            ("/src", "/", "/src"),
            (r"C:\Users\Ann\Src", r"c:\users\ann", r"~\Src"),
            ("c:/Users/Ann/Src/", r"C:\Users\Ann", "~/Src"),
            (r"C:\Users\İnci\Src", r"C:\Users\İnci", r"~\Src"),
            ("/home/ann", "", "/home/ann"),
        ] {
            assert_eq!(short(path, home), expected, "{path} in {home}");
        }
    }
}
