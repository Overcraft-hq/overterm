//! An image's name taken apart: `registry.acme.example:5000/acme/web:4.12.0`.

use crate::git::Commit;

/// Without its tag and digest, and the tag where one is written.
pub(crate) fn parts(image: &str) -> (&str, Option<&str>) {
    let name = image.split_once('@').map_or(image, |(name, _)| name);
    // What comes after a colon and has a slash is a port and a path.
    match name.rsplit_once(':') {
        Some((before, tag)) if !tag.contains('/') => (before, Some(tag)),
        _ => (name, None),
    }
}

/// `…/web:4.12.0`: as much as says which it is.
pub(crate) fn short(image: &str) -> String {
    image.rsplit_once('/').map_or_else(|| image.into(), |(_, name)| format!("…/{name}"))
}

/// The commit that its tag is or ends with: `1a2b3c4`, `main-1a2b3c4`. One of
/// digits alone is likelier the number of a build, and only a checkout that has
/// such a commit could tell.
pub(crate) fn commit(image: &str) -> Option<Commit> {
    named(image).filter(|it| !it.to_string().bytes().all(|byte| byte.is_ascii_digit()))
}

/// The same with those of digits alone, for whom a checkout can tell.
pub(crate) fn named(image: &str) -> Option<Commit> {
    Commit::of(parts(image).1?.rsplit(['-', '_', '.']).next()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_without_its_tag() {
        for (image, name, tag) in [
            ("registry.acme.example/acme/web:4.12.0", "registry.acme.example/acme/web", "4.12.0"),
            ("registry.acme.example:5000/acme/web", "registry.acme.example:5000/acme/web", ""),
            (
                "registry.acme.example:5000/acme/web:1@sha256:ab",
                "registry.acme.example:5000/acme/web",
                "1",
            ),
            ("web@sha256:ab", "web", ""),
            ("web", "web", ""),
            (":", "", ""),
        ] {
            let (is, of) = parts(image);
            assert_eq!((is, of.unwrap_or_default()), (name, tag), "{image}");
        }
        assert_eq!(short("registry.acme.example/acme/web:4.12.0"), "…/web:4.12.0");
        assert_eq!(short("web:1"), "web:1");
    }

    #[test]
    fn a_tag_may_be_a_commit() {
        let whole = "0123456789abcdef0123456789abcdef01234567";
        for (tag, commit) in [
            ("1a2b3c4", Some("1a2b3c4")),
            ("main-1a2b3c4", Some("1a2b3c4")),
            ("v1.2.0-SHA_1A2B3C4", Some("1a2b3c4")),
            ("4.12.0-rc.1a2b3c4", Some("1a2b3c4")),
            (whole, Some(whole)),
            ("4.12.0", None),
            ("latest", None),
            ("1a2b3c", None),
            ("20241105", None),
            ("main-20241105", None),
            ("1a2b3c4-dirty", None),
            ("deadbeefs", None),
        ] {
            let is = super::commit(&format!("registry.acme.example/acme/web:{tag}"));
            assert_eq!(is.map(|commit| commit.to_string()).as_deref(), commit, "{tag}");
        }
        assert_eq!(super::commit("web@sha256:0123456789abcdef"), None, "a digest is none");
        assert_eq!(super::commit("1a2b3c4:5000/web"), None);
    }
}
