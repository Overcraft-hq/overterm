//! What a tab is called: the name it was given, else what its shell says. And
//! what is said over a pane.

use std::path::Path;

/// The last component of a title that is nothing but a path; anything else is
/// left alone, since the title is all a tab says. A shell sets the title to
/// where it is, and in a strip every tab would begin with the same folders.
pub fn shortened(title: &str) -> &str {
    let trimmed = title.trim();
    if !trimmed.contains(['/', '\\']) || trimmed.contains(' ') || !is_path(trimmed) {
        return title;
    }
    let last = trimmed.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next();
    last.filter(|it| !it.is_empty()).unwrap_or(title)
}

/// A backslash is a separator only in what looks like a path of Windows': a
/// drive or a share. Elsewhere it is a character like any other.
fn is_path(title: &str) -> bool {
    !title.contains('\\') || title.starts_with("\\\\") || title.as_bytes().get(1) == Some(&b':')
}

/// What a rename asks for: None for nothing, or for the very title the shell
/// gives, so that the name goes on following the shell.
pub fn custom_title(draft: &str, shell_title: &str) -> Option<String> {
    let name = draft.trim();
    (!name.is_empty() && name != shell_title && name != shortened(shell_title)).then(|| name.into())
}

/// What a pane's bar says: the program, then its folder. A shell at its prompt
/// calls itself by its folder, so the program would be said nowhere; a program
/// with a title of its own says itself, and its folder would be missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneTitle {
    pub name: String,
    /// None when it isn't known, or is the name already.
    pub folder: Option<String>,
}

/// Where a pane is, and what runs in it when nothing else does.
#[derive(Clone, Copy, Debug)]
pub struct PanePlace<'a> {
    pub directory: Option<&'a Path>,
    pub home: Option<&'a Path>,
    pub shell: &'a str,
}

impl PaneTitle {
    /// `given`: a name given by hand, kept as it is. `is_here`: whether a
    /// host's name is this machine's.
    pub fn new(
        given: Option<&str>,
        title: &str,
        place: PanePlace<'_>,
        is_here: impl Fn(&str) -> bool,
    ) -> Self {
        // `me@host:~/src`, as many shells call themselves. Here that is the
        // folder; on another machine, which one it is matters most.
        let prompt = prompt(title);
        let elsewhere = prompt.is_some_and(|(host, _)| !is_here(host));
        let title = prompt.filter(|_| !elsewhere).map_or(title, |(_, path)| path);
        let folder = place.folder().filter(|_| !elsewhere);
        let name = match given {
            Some(given) => given,
            None if elsewhere => title,
            None if place.is_called(title) => place.shell,
            None => shortened(title),
        };
        Self { name: name.into(), folder: folder.filter(|it| it != name) }
    }
}

impl PanePlace<'_> {
    fn folder(&self) -> Option<String> {
        let directory = self.directory?;
        if Some(directory) == self.home {
            return Some("~".into());
        }
        // A disk's top has no other name.
        let name = directory.file_name().unwrap_or(directory.as_os_str());
        Some(name.to_string_lossy().into_owned())
    }

    /// The title is where the shell is and not what runs: a path and nothing
    /// else, or the folder itself, spaces and all.
    fn is_called(&self, title: &str) -> bool {
        let title = title.trim();
        let below_home = title.strip_prefix("~/").or_else(|| title.strip_prefix("~\\"));
        let is_whole = title.starts_with('/')
            || below_home.is_some()
            || (title.contains('\\') && is_path(title));
        if title.is_empty() || title == "~" || (is_whole && !title.contains(' ')) {
            return true;
        }
        let Some(directory) = self.directory else { return false };
        let whole = below_home.and_then(|rest| Some(self.home?.join(rest)));
        whole.as_deref().unwrap_or(Path::new(title)) == directory
            || directory.file_name().is_some_and(|name| name == title)
    }
}

/// `user@host:path` and nothing else, but for the path's own spaces.
fn prompt(title: &str) -> Option<(&str, &str)> {
    let (who, path) = title.split_once(':')?;
    let (user, host) = who.split_once('@')?;
    let path = path.trim();
    let is_one = !user.is_empty()
        && !host.is_empty()
        && !who.contains(|it: char| it.is_whitespace() || it == '/')
        && (path.starts_with('~') || path.starts_with('/'));
    is_one.then_some((host, path))
}
