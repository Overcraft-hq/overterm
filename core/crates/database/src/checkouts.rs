//! A checkout as the database's connections know it (`DatabaseCheckouts`).

use std::path::Path;

/// One spelling for a folder: absolute, its links resolved where it exists,
/// `.` and `..` taken out where it doesn't, macOS's `/private/tmp`,
/// `/private/var` and `/private/etc` as `/tmp`, `/var` and `/etc` — as
/// Foundation's `resolvingSymlinksInPath().standardizedFileURL` spells it.
/// A path written with `/` keeps its slashes where it isn't there, on every
/// system: a container's labels name the engine's folders, not this one's.
pub fn key(checkout: &str) -> String {
    let absolute = if checkout.starts_with('/') || Path::new(checkout).is_absolute() {
        checkout.to_owned()
    } else {
        let here = std::env::current_dir().unwrap_or_default();
        format!("{}/{checkout}", here.to_string_lossy())
    };
    let mut path = match overterm_platform::real_path(Path::new(&absolute)) {
        Ok(real) => real.to_string_lossy().into_owned(),
        Err(_) => standardized(&absolute),
    };
    for short in ["/tmp", "/var", "/etc"] {
        let long = format!("/private{short}");
        if path == long || path.starts_with(&format!("{long}/")) {
            path.replace_range(.."/private".len(), "");
        }
    }
    path
}

/// `.`, `..` and doubled slashes taken out by the words alone.
fn standardized(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if path.starts_with('/') { format!("/{joined}") } else { joined }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_not_there_is_spelled_by_its_words() {
        assert_eq!(key("/repo/shop/"), "/repo/shop");
        assert_eq!(key("/repo/./shop/../x"), "/repo/x");
        assert_eq!(key("/repo//double"), "/repo/double");
        assert_eq!(key("/private/tmp/surely-not-here-7d1"), "/tmp/surely-not-here-7d1");
        assert_eq!(key("/"), "/");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_followed_where_the_folder_is_there() {
        let top = tempfile::tempdir().unwrap();
        let real = top.path().join("real/inner");
        std::fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(top.path().join("real"), top.path().join("link")).unwrap();
        let through = top.path().join("link/inner");
        let expected = key(real.to_str().unwrap());
        assert_eq!(key(through.to_str().unwrap()), expected);
        assert!(expected.ends_with("/real/inner"));
    }
}
