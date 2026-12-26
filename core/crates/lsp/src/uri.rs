//! A file's path as the protocol names it, and back.
//!
//! A server spells the names it sends in its own way (`c%3A` for `C:`), so
//! paths are compared, never these.

use std::path::{Component, Path, PathBuf};

/// `file:///Users/me/My%20Project/a%23b.go`. Without a `/` at the end, a
/// folder too. Nothing for a path that isn't full, or that isn't Unicode on
/// Windows.
pub(crate) fn of(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    #[cfg(unix)]
    let uri = {
        use std::os::unix::ffi::OsStrExt as _;
        format!("file://{}", escaped(path.as_os_str().as_bytes()))
    };
    #[cfg(windows)]
    let uri = of_windows(path.to_str()?);
    Some(if uri.len() > "file:///".len() { uri.trim_end_matches('/').to_owned() } else { uri })
}

/// The full path of a `file:` name, tidied: no `.` and no `..` in it.
pub(crate) fn path(uri: &str) -> Option<PathBuf> {
    let (scheme, rest) = uri.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStringExt as _;
        let rest = match rest.strip_prefix("//") {
            Some(named) => &named[named.find('/')?..],
            None => rest,
        };
        PathBuf::from(std::ffi::OsString::from_vec(unescaped(rest)))
    };
    #[cfg(windows)]
    let path = PathBuf::from(windows_path(rest)?);
    let is_full = path.is_absolute() && !path.as_os_str().as_encoded_bytes().contains(&0);
    is_full.then(|| tidied(&path))
}

/// Without `.` and `..`, by the names alone.
pub(crate) fn tidied(path: &Path) -> PathBuf {
    let mut tidy = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                tidy.pop();
            }
            _ => tidy.push(component),
        }
    }
    tidy
}

/// What may stand in a path as it is (RFC 3986), and `/`.
fn escaped(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&byte) {
            text.push(char::from(byte));
        } else {
            text.push_str(&format!("%{byte:02X}"));
        }
    }
    text
}

fn unescaped(text: &str) -> Vec<u8> {
    let (mut bytes, mut rest) = (Vec::with_capacity(text.len()), text.as_bytes());
    while let Some((&first, after)) = rest.split_first() {
        let digit = |at: usize| after.get(at).and_then(|&byte| char::from(byte).to_digit(16));
        if first == b'%'
            && let (Some(high), Some(low)) = (digit(0), digit(1))
        {
            bytes.push((high * 16 + low) as u8);
            rest = &after[2..];
        } else {
            bytes.push(first);
            rest = after;
        }
    }
    bytes
}

/// `C:\a b` is `file:///C:/a%20b`, `\\host\share\a` is `file://host/share/a`.
#[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "Windows' own"))]
fn of_windows(path: &str) -> String {
    let path = path.replace('\\', "/");
    if let Some(shared) = path.strip_prefix("//?/UNC/") {
        return format!("file://{}", escaped(shared.as_bytes()));
    }
    let path = path.strip_prefix("//?/").unwrap_or(&path);
    match path.strip_prefix("//") {
        Some(shared) => format!("file://{}", escaped(shared.as_bytes())),
        None => format!("file:///{}", escaped(path.as_bytes())),
    }
}

/// What comes after `file:`. A drive's letter is a capital, as the system
/// itself says it.
#[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "Windows' own"))]
fn windows_path(rest: &str) -> Option<String> {
    let text = String::from_utf8(unescaped(rest)).ok()?.replace('/', "\\");
    let local = text.strip_prefix("\\\\localhost").or(text.strip_prefix("\\\\"));
    let Some(local) = local.unwrap_or(&text).strip_prefix('\\') else {
        return text.starts_with("\\\\").then_some(text);
    };
    let mut letters = local.chars();
    let drive = letters.next().filter(char::is_ascii_alphabetic)?;
    let after = letters.as_str().strip_prefix(':')?;
    let after = if after.is_empty() { "\\" } else { after };
    Some(format!("{}:{after}", drive.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_path_comes_back_with_its_spaces_and_letters() {
        let path_of = Path::new("/Users/me/Çalışma Alanı/a#b?%20.go");
        let uri = of(path_of).unwrap();
        assert!(uri.starts_with("file:///Users/me/%C3%87al") && !uri.contains([' ', '#', '?']));
        assert_eq!(path(&uri).as_deref(), Some(path_of));
        assert_eq!(of(Path::new("/tmp/")).as_deref(), Some("file:///tmp"));
        assert_eq!(of(Path::new("/")).as_deref(), Some("file:///"));
        assert_eq!(of(Path::new("a/b")), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_servers_spelling_is_read() {
        let read = |uri: &str| path(uri).map(|path| path.to_str().unwrap().to_owned());
        assert_eq!(read("file:///a/b.rs").as_deref(), Some("/a/b.rs"));
        assert_eq!(read("FILE://localhost/a%2Fb%2f..//c%zz").as_deref(), Some("/a/c%zz"));
        assert_eq!(read("file:/a/./b").as_deref(), Some("/a/b"));
        assert_eq!(read("file:///a/../../etc/x").as_deref(), Some("/etc/x"));
        for other in ["untitled:one", "https://a/b", "git:/a", "file:a", "file://host", "", "a%00"]
        {
            assert_eq!(read(other), None, "{other}");
        }
        assert_eq!(read("file:///a%00b"), None);
    }

    #[test]
    fn windows_paths_have_their_drives_and_shares() {
        assert_eq!(of_windows(r"C:\My Code\a.rs"), "file:///C:/My%20Code/a.rs");
        assert_eq!(of_windows(r"\\?\C:\a.rs"), "file:///C:/a.rs");
        assert_eq!(of_windows(r"\\host\share\a.rs"), "file://host/share/a.rs");
        assert_eq!(of_windows(r"\\?\UNC\host\share\a.rs"), "file://host/share/a.rs");
        let read = |rest: &str| windows_path(rest);
        assert_eq!(read("///c%3A/My%20Code/a.rs").as_deref(), Some(r"C:\My Code\a.rs"));
        assert_eq!(read("//localhost/d:/a").as_deref(), Some(r"D:\a"));
        assert_eq!(read("///C:").as_deref(), Some(r"C:\"));
        assert_eq!(read("//host/share/a.rs").as_deref(), Some(r"\\host\share\a.rs"));
        assert_eq!(read("///etc/passwd"), None);
    }
}
