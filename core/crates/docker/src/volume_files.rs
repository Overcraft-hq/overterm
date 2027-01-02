//! A volume's files, as its Files tab reaches them: through a helper
//! container that has the volume at `/volume`, its folders listed by
//! [`crate::files`]' script through `exec` (so the helper must run `sh`),
//! its files through `archive`. Swift's `DockerVolumeFiles`.

use std::collections::HashSet;

use crate::engine::DockerError;
use crate::image_reference::split;
use crate::models::{ContainerSummary, ImageSummary};

/// Where a helper has the volume.
pub const MOUNT: &str = "/volume";
/// How long a browsing helper lives, in seconds.
pub const LIFETIME: i64 = 1800;
/// What the tab offers to pull when no image here has a shell.
pub const FALLBACK_IMAGE: &str = "busybox:latest";
/// Small images that have a shell, the likeliest first.
pub const SHELLS: [&str; 4] = ["busybox", "alpine", "debian", "ubuntu"];

/// A volume's path as the helper has it: `/conf/app.conf` →
/// `/volume/conf/app.conf`. `.` and `..` are left out, so a typed
/// `/../../etc` stays in the volume.
pub fn helper_path(path: &str) -> String {
    let parts: Vec<&str> =
        path.split('/').filter(|it| !it.is_empty() && *it != "." && *it != "..").collect();
    if parts.is_empty() { MOUNT.to_owned() } else { format!("{MOUNT}/{}", parts.join("/")) }
}

/// What may stand before the mount's path in a message: the start, a space,
/// a quote, a parenthesis, `:` or `=`.
fn opens(before: Option<char>) -> bool {
    before.is_none_or(|it| it.is_whitespace() || matches!(it, '"' | '\'' | '(' | ':' | '='))
}

/// ICU's `\w`, near enough: letters, digits, marks and `_`.
fn is_word(it: char) -> bool {
    it.is_alphanumeric() || it == '_'
}

/// Each `/volume` at a word's start that `keep` takes, replaced by what
/// `with` says.
fn replace(message: &str, with: impl Fn(&str) -> Option<&'static str>) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    let mut before: Option<char> = None;
    while let Some(at) = rest.find(MOUNT) {
        let previous = rest[..at].chars().next_back().or(before);
        let after = &rest[at + MOUNT.len()..];
        out.push_str(&rest[..at]);
        match with(after).filter(|_| opens(previous)) {
            Some(replacement) => {
                out.push_str(replacement);
                before = Some('e');
            }
            None => {
                out.push_str(MOUNT);
                before = Some('e');
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The helper's paths in what the engine or the script says, as the
/// volume's: `No such folder: /volume/x` → `No such folder: /x`, the mount
/// itself `/`.
pub fn said(message: &str) -> String {
    let under = replace(message, |after| after.starts_with('/').then_some(""));
    replace(&under, |after| {
        let mut next = after.chars();
        let ends = match next.next() {
            None => true,
            Some(it) if is_word(it) || it == '/' || it == '-' => false,
            Some('.') => !next.next().is_some_and(is_word),
            Some(_) => true,
        };
        ends.then_some("/")
    })
}

/// `docker.io/library/busybox:1.36` → `busybox`; `nicolaka/netshoot` as it is.
pub fn repository(reference: &str) -> String {
    let mut name = split(reference).0;
    for prefix in ["docker.io/", "index.docker.io/", "library/"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            name = rest.to_owned();
        }
    }
    name
}

/// The images to try for a helper that runs `sh`, by id, at most `limit`:
/// the one that `worked` last; busybox, alpine, debian, ubuntu; the debug
/// shell's image; what mounts the volume; then the rest by size, smallest
/// first. Never an untagged image, nor a distroless one.
pub fn shell_images(
    images: &[ImageSummary],
    debug_image: &str,
    mounted_by: &[ContainerSummary],
    worked: Option<&str>,
    limit: usize,
) -> Vec<String> {
    let usable: Vec<&ImageSummary> = images
        .iter()
        .filter(|image| {
            !image.is_dangling() && !image.tags().iter().any(|it| it.contains("distroless"))
        })
        .collect();
    let named = |name: &str| -> Vec<String> {
        usable
            .iter()
            .filter(|image| image.tags().iter().any(|it| repository(it) == name))
            .map(|image| image.id.clone())
            .collect()
    };
    let mut ordered: Vec<String> = Vec::new();
    if let Some(worked) = worked.filter(|it| usable.iter().any(|image| image.id == *it)) {
        ordered.push(worked.to_owned());
    }
    for name in SHELLS {
        ordered.extend(named(name));
    }
    ordered.extend(named(&repository(debug_image)));
    let ids: HashSet<&str> = usable.iter().map(|it| it.id.as_str()).collect();
    ordered.extend(
        mounted_by
            .iter()
            .filter_map(|it| it.image_id.clone())
            .filter(|it| ids.contains(it.as_str())),
    );
    let mut by_size = usable.clone();
    by_size.sort_by_key(|it| it.size);
    ordered.extend(by_size.iter().map(|it| it.id.clone()));
    let mut seen = HashSet::new();
    ordered.into_iter().filter(|it| seen.insert(it.clone())).take(limit).collect()
}

/// A helper's start refused for want of `sh` in its image, as runc says it.
pub fn has_no_shell(message: &str) -> bool {
    message.contains("executable file not found")
}

/// What the tab says when no image here could list the volume.
pub fn no_shell() -> DockerError {
    DockerError::new(
        0,
        "No image here has a shell to list the volume with. Pull busybox (a few MB) and Overterm uses it.",
    )
}
