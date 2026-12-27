//! Versions compared (Swift's `UpdateChecker.isNewer`).

use std::cmp::Ordering;

/// Whether `candidate` is after `current`: MAJOR.MINOR.PATCH as numbers
/// (1.10.0 after 1.9.0), each part's leading digits, a missing or unreadable
/// part 0 — as the Swift app reads them. Where those are equal, a SemVer
/// pre-release comes before its release and pre-releases compare by their
/// identifiers (`3.0.0-preview.2` after `-preview.1`, `3.0.0` after both):
/// the Swift app calls them equal, and the Rust preview is numbered so
/// (docs/rust.md, Updates).
pub fn is_newer(candidate: &str, current: &str) -> bool {
    compare(candidate, current) == Ordering::Greater
}

/// `a` against `b`, as [`is_newer`] orders them.
pub fn compare(a: &str, b: &str) -> Ordering {
    numbers(a).cmp(&numbers(b)).then_with(|| compare_pre_release(pre_release(a), pre_release(b)))
}

/// The first three dot-separated parts, empty ones passed over as Swift's
/// `split` does, each its leading digits as a 64-bit number (0 when none, or
/// past it).
fn numbers(version: &str) -> [i64; 3] {
    let mut out = [0; 3];
    for (slot, part) in out.iter_mut().zip(version.split('.').filter(|it| !it.is_empty())) {
        let digits: String = part.chars().take_while(|it| it.is_numeric()).collect();
        *slot = digits.parse().unwrap_or(0);
    }
    out
}

/// What follows the first `-` up to a `+`: none when there is no `-`.
fn pre_release(version: &str) -> Option<&str> {
    let without_build = version.split('+').next().unwrap_or(version);
    without_build.split_once('-').map(|(_, it)| it)
}

fn compare_pre_release(a: Option<&str>, b: Option<&str>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            let mut a = a.split('.');
            let mut b = b.split('.');
            loop {
                match (a.next(), b.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(x), Some(y)) => {
                        let order = compare_identifier(x, y);
                        if order != Ordering::Equal {
                            return order;
                        }
                    }
                }
            }
        }
    }
}

/// SemVer's rule: numbers as numbers, before any word; words as ASCII.
fn compare_identifier(a: &str, b: &str) -> Ordering {
    let numeric = |it: &str| !it.is_empty() && it.bytes().all(|byte| byte.is_ascii_digit());
    match (numeric(a), numeric(b)) {
        (true, true) => {
            let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
            a.len().cmp(&b.len()).then_with(|| a.cmp(b))
        }
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_then_pre_releases() {
        assert!(is_newer("1.10.0", "1.9.3"));
        assert!(!is_newer("1.14.0", "1.14.0"));
        assert!(is_newer("3.0.0-preview.2", "3.0.0-preview.1"));
        assert!(is_newer("3.0.0-preview.10", "3.0.0-preview.9"));
        assert!(is_newer("3.0.0", "3.0.0-preview.9"));
        assert!(is_newer("3.0.0-preview.1", "2.9.9"));
        assert!(!is_newer("3.0.0-preview.1", "3.0.0"));
        assert!(is_newer("3.0.0-rc.1", "3.0.0-preview.5"));
        assert!(is_newer("3.0.0-preview.1.1", "3.0.0-preview.1"));
        assert!(!is_newer("3.0.0-preview.1+abc", "3.0.0-preview.1"));
    }
}
