//! What a tab is called: the name it was given, else what its shell says.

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
