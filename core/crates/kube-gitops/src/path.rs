//! A path the cluster says, looked up in a checkout: a Kustomization's
//! `spec.path`, an Application's, one of the paths that make it look at a commit.
//!
//! It may say anything, so it is followed part by part, and refused where it
//! leaves the checkout: by `..`, by a link, by being whole. What comes out is
//! where it really is, and only that is given to git.

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::message;

/// Where such a path is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    There(Inside),
    /// It is nowhere in this checkout: another branch may have it. From the top of
    /// the checkout, as it is written.
    Missing(String),
    Refused(Refusal),
}

/// Something in a checkout: its path from the top, with `/` between its parts
/// and no link in it. Empty for the top itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Inside(String);

impl Inside {
    pub fn path(&self) -> &str {
        &self.0
    }

    /// Whether it is in `other`, or is it.
    pub fn is_in(&self, other: &Self) -> bool {
        let after = self.0.strip_prefix(&other.0);
        other.0.is_empty() || after.is_some_and(|it| it.is_empty() || it.starts_with('/'))
    }
}

/// `apps/web`; its top is `the repository's root`.
impl fmt::Display for Inside {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "the repository's root" } else { &self.0 })
    }
}

/// Why a path isn't looked up, and which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    why: &'static str,
    path: String,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}: {}", self.why, message::line(&self.path.escape_debug().to_string()))
    }
}

/// `path apps/web is not on this branch`.
impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::There(inside) => inside.fmt(f),
            Self::Missing(path) => write!(f, "path {path} is not on this branch"),
            Self::Refused(refusal) => refusal.fmt(f),
        }
    }
}

impl Place {
    /// `path` in the checkout at `root`: `./apps/web/`, and nothing or `.` for
    /// its top.
    pub fn of(path: &str, root: &Path) -> Self {
        match path.trim_start().starts_with('/') {
            true => Self::refused("an absolute path", path),
            false => Self::from_top(path, root),
        }
    }

    /// One of the paths that make Argo CD look at a commit: from the top of the
    /// repository where it begins with a `/`, else from its Application's path.
    pub fn of_generate_path(path: &str, application: &str, root: &Path) -> Self {
        if path.starts_with('/') {
            return Self::from_top(path, root);
        }
        if application.trim_start().starts_with('/') {
            return Self::refused("an absolute path", application);
        }
        Self::from_top(&format!("{application}/{path}"), root)
    }

    fn refused(why: &'static str, path: &str) -> Self {
        Self::Refused(Refusal { why, path: path.into() })
    }

    fn from_top(path: &str, root: &Path) -> Self {
        const OUTSIDE: &str = "outside the checkout";
        if path.contains('\0') {
            return Self::refused("no path", path);
        }
        let Ok(root) = fs::canonicalize(root) else {
            return Self::refused("no checkout to look in", path);
        };
        // Where it is so far, from the top. Once something is missing, what comes
        // after can only be read as it is written.
        let mut at = PathBuf::new();
        let mut is_there = true;
        for part in path.trim().split('/').filter(|part| !matches!(*part, "" | ".")) {
            if part == ".." {
                if !at.pop() {
                    return Self::refused(OUTSIDE, path);
                }
                // Back among what is there, maybe.
                is_there = is_there || root.join(&at).exists();
                continue;
            }
            if !is_one_name(part) {
                return Self::refused("no path", path);
            }
            at.push(part);
            if !is_there {
                continue;
            }
            match fs::canonicalize(root.join(&at)) {
                Ok(real) => match real.strip_prefix(&root) {
                    Ok(inside) => at = inside.into(),
                    Err(_) => return Self::refused(OUTSIDE, path),
                },
                // A link to nothing says it is not found too, and may lead out.
                Err(error) => match fs::symlink_metadata(root.join(&at)) {
                    Err(none) if none.kind() == ErrorKind::NotFound => is_there = false,
                    _ if error.kind() == ErrorKind::NotADirectory => is_there = false,
                    _ => return Self::refused("a path that can't be followed", path),
                },
            }
        }
        let parts: Option<Vec<&str>> = at.iter().map(|part| part.to_str()).collect();
        let Some(parts) = parts else { return Self::refused("no path", path) };
        match is_there {
            true => Self::There(Inside(parts.join("/"))),
            false => Self::Missing(parts.join("/")),
        }
    }
}

/// Whether `part` is one name wherever it is looked up: no `C:`, `a\b` or
/// `file:stream` on Windows, all of which are names elsewhere.
fn is_one_name(part: &str) -> bool {
    let mut parts = Path::new(part).components();
    let is_name = matches!(parts.next(), Some(Component::Normal(name)) if name == part);
    is_name && parts.next().is_none() && !(cfg!(windows) && part.contains(':'))
}
