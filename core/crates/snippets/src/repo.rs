//! A repository's snippets (Swift's `RepoSnippetFile`): `.overterm/snippets.json`
//! at the checkout's root, committed and shared by the team. Strict JSON, one
//! object, `{"snippets": [{"name", "command", "description", "group"}]}`:
//! `name` and `command` required, any other key ignored, the file's order
//! kept. A snippet is added at the end of its list with every other byte of
//! the file kept, so the commit's diff is the new entry alone.

use std::fs::{self, File};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read as _, Write as _};
use std::path::Path;

use serde_json::Value;

use crate::WriteConfirmation;
use crate::files::{is_link_refusal, open_no_follow, said};

/// Where the file is, relative to the checkout's root.
pub const FOLDER_NAME: &str = ".overterm";
pub const FILE_NAME: &str = "snippets.json";
pub const RELATIVE_PATH: &str = ".overterm/snippets.json";
/// Larger than this is not read: a list of commands is never this big.
pub const MAX_BYTES: u64 = 256 * 1024;

/// One snippet of a repository's file, as the file says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoSnippet {
    pub name: String,
    pub command: String,
    pub description: Option<String>,
    /// What it is listed under; none, under none.
    pub group: Option<String>,
}

fn non_blank(text: Option<String>) -> Option<String> {
    text.filter(|it| !it.trim().is_empty())
}

impl RepoSnippet {
    /// A blank description or group is none.
    pub fn new(
        name: impl Into<String>,
        command: impl Into<String>,
        description: Option<String>,
        group: Option<String>,
    ) -> Self {
        RepoSnippet {
            name: name.into(),
            command: command.into(),
            description: non_blank(description),
            group: non_blank(group),
        }
    }
}

/// What reading the file gave: its snippets, and the entries left out, each
/// said in a sentence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub snippets: Vec<RepoSnippet>,
    pub skipped: Vec<String>,
}

/// Why the file can't be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
    /// The JSON parser's own words, not ours: they differ from Foundation's.
    pub from_parser: bool,
}

impl Problem {
    fn ours(message: &str) -> Problem {
        Problem { message: message.into(), line: None, column: None, from_parser: false }
    }

    /// "Line 3, column 19: Badly formed object."
    pub fn text(&self) -> String {
        match (self.line, self.column) {
            (Some(line), Some(column)) => format!("Line {line}, column {column}: {}", self.message),
            (Some(line), None) => format!("Line {line}: {}", self.message),
            _ => self.message.clone(),
        }
    }
}

/// The file's snippets, or why it can't be listed. A blank file is an empty
/// list; an entry that isn't a snippet is left out and said.
pub fn parse(bytes: &[u8]) -> Result<Contents, Problem> {
    let text = String::from_utf8_lossy(bytes);
    if text.trim().is_empty() {
        return Ok(Contents::default());
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|error| {
        let mut message = error.to_string();
        if let Some(at) = message.find(" at line ") {
            message.truncate(at);
        }
        if !message.ends_with('.') {
            message.push('.');
        }
        let mut first = message.chars();
        let message = first
            .next()
            .map(|c| c.to_uppercase().collect::<String>() + first.as_str())
            .unwrap_or_default();
        Problem {
            message,
            line: Some(error.line()),
            column: Some(error.column()),
            from_parser: true,
        }
    })?;
    let Some(object) = value.as_object() else {
        return Err(Problem::ours("The file must hold one object: { \"snippets\": [ … ] }."));
    };
    let Some(list) = object.get("snippets") else { return Ok(Contents::default()) };
    let Some(entries) = list.as_array() else {
        return Err(Problem::ours("\"snippets\" must be a list: [ … ]."));
    };
    let mut contents = Contents::default();
    for (index, entry) in entries.iter().enumerate() {
        let number = index + 1;
        let Some(fields) = entry.as_object() else {
            contents.skipped.push(format!("Snippet {number} isn't an object: left out."));
            continue;
        };
        let text = |key: &str| fields.get(key).and_then(Value::as_str).map(str::to_string);
        let Some(name) = non_blank(text("name")) else {
            contents.skipped.push(format!("Snippet {number} has no name: left out."));
            continue;
        };
        let Some(command) = non_blank(text("command")) else {
            contents.skipped.push(format!("Snippet {number} (“{name}”) has no command: left out."));
            continue;
        };
        contents.snippets.push(RepoSnippet::new(name, command, text("description"), text("group")));
    }
    Ok(contents)
}

/// The 1-based line and column (in characters) of a byte offset.
pub fn place(offset: usize, bytes: &[u8]) -> (usize, usize) {
    let before = &bytes[..offset.min(bytes.len())];
    let line = 1 + before.iter().filter(|it| **it == b'\n').count();
    let start = before.iter().rposition(|it| *it == b'\n').map_or(0, |at| at + 1);
    let column = unicode_segmentation::UnicodeSegmentation::graphemes(
        String::from_utf8_lossy(&before[start..]).as_ref(),
        true,
    )
    .count()
        + 1;
    (line, column)
}

/// Items in the file's order under their groups: those with none first, then
/// each group where it first appears.
pub fn grouped<T: Clone>(
    items: &[T],
    group: impl Fn(&T) -> Option<String>,
) -> Vec<(Option<String>, Vec<T>)> {
    let mut groups: Vec<(Option<String>, Vec<T>)> = Vec::new();
    for item in items {
        let key = group(item);
        match groups.iter_mut().find(|(it, _)| *it == key) {
            Some((_, members)) => members.push(item.clone()),
            None => groups.push((key, vec![item.clone()])),
        }
    }
    if let Some(none) = groups.iter().position(|(key, _)| key.is_none())
        && none > 0
    {
        let moved = groups.remove(none);
        groups.insert(0, moved);
    }
    groups
}

/// A new file holding `snippets`, keys in a fixed order.
pub fn new_file(snippets: &[RepoSnippet]) -> String {
    let entries: Vec<String> = snippets.iter().map(|it| entry(it, "    ", "\n")).collect();
    format!("{{\n  \"snippets\": [\n{}\n  ]\n}}\n", entries.join(",\n"))
}

fn entry(snippet: &RepoSnippet, indent: &str, newline: &str) -> String {
    let inner = format!("{indent}{}", unit(indent));
    let mut fields = vec![("name", snippet.name.as_str()), ("command", snippet.command.as_str())];
    if let Some(description) = &snippet.description {
        fields.push(("description", description));
    }
    if let Some(group) = &snippet.group {
        fields.push(("group", group));
    }
    let lines: Vec<String> = fields
        .iter()
        .map(|(key, value)| format!("{inner}{}: {}", quoted(key), quoted(value)))
        .collect();
    format!("{indent}{{{newline}{}{newline}{indent}}}", lines.join(&format!(",{newline}")))
}

/// A JSON string as `JSONSerialization` writes a fragment, `/` as it is.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// One more level after `indent`: a tab where the file indents with tabs.
fn unit(indent: &str) -> &'static str {
    if indent.contains('\t') { "\t" } else { "  " }
}

fn indent_of_line(index: usize, bytes: &[u8]) -> String {
    let mut start = index;
    while start > 0 && bytes[start - 1] != b'\n' {
        start -= 1;
    }
    let mut end = start;
    while end < bytes.len() && (bytes[end] == b' ' || bytes[end] == b'\t') {
        end += 1;
    }
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\n' | b'\r' | b'\t')
}

fn last_content(before: usize, bytes: &[u8]) -> usize {
    let mut at = before.saturating_sub(1);
    while at > 0 && is_space(bytes[at]) {
        at -= 1;
    }
    at
}

/// Just enough of a JSON scanner to find a value's end in text [`parse`] has
/// read: strings skipped with their escapes, brackets matched.
struct Scan<'a> {
    bytes: &'a [u8],
}

impl Scan<'_> {
    fn skip_space(&self, index: usize) -> usize {
        let mut at = index;
        while at < self.bytes.len() && is_space(self.bytes[at]) {
            at += 1;
        }
        at
    }

    /// Past a string's closing quote; `index` at its opening one.
    fn string_end(&self, index: usize) -> Option<usize> {
        let mut at = index + 1;
        while at < self.bytes.len() {
            match self.bytes[at] {
                b'\\' => at += 2,
                b'"' => return Some(at + 1),
                _ => at += 1,
            }
        }
        None
    }

    /// The bracket closing the one at `index`.
    fn matching(&self, index: usize) -> Option<usize> {
        let mut depth = 0_i64;
        let mut at = index;
        while at < self.bytes.len() {
            match self.bytes[at] {
                b'"' => {
                    at = self.string_end(at)?;
                    continue;
                }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
                _ => {}
            }
            at += 1;
        }
        None
    }

    /// Past the value starting at `index`.
    fn value_end(&self, index: usize) -> Option<usize> {
        match *self.bytes.get(index)? {
            b'"' => self.string_end(index),
            b'{' | b'[' => self.matching(index).map(|it| it + 1),
            _ => {
                let mut at = index;
                while at < self.bytes.len()
                    && !is_space(self.bytes[at])
                    && !matches!(self.bytes[at], b',' | b'}' | b']')
                {
                    at += 1;
                }
                Some(at)
            }
        }
    }
}

/// `snippet` added at the end of the file's list, every other byte of `text`
/// kept. A blank text is a new file. None when `text` isn't a file [`parse`]
/// reads, or the result wouldn't read back as the same list plus this one.
pub fn adding(snippet: &RepoSnippet, text: &str) -> Option<String> {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if text.trim().is_empty() {
        return Some(new_file(std::slice::from_ref(snippet)));
    }
    let before = parse(text.as_bytes()).ok()?;
    let bytes = text.as_bytes();
    let scan = Scan { bytes };
    let start = scan.skip_space(0);
    if start >= bytes.len() || bytes[start] != b'{' {
        return None;
    }
    let object_end = scan.matching(start)?;
    let mut list: Option<(usize, usize)> = None;
    let mut first_member: Option<usize> = None;
    let mut at = scan.skip_space(start + 1);
    while at < object_end && bytes[at] == b'"' {
        first_member = first_member.or(Some(at));
        let key_end = scan.string_end(at)?;
        let key: Option<String> = serde_json::from_slice(&bytes[at..key_end]).ok();
        let colon = scan.skip_space(key_end);
        if colon >= object_end || bytes[colon] != b':' {
            return None;
        }
        let value = scan.skip_space(colon + 1);
        let value_end = scan.value_end(value)?;
        if key.as_deref() == Some("snippets") {
            list = Some((at, value));
        }
        at = scan.skip_space(value_end);
        if at < object_end && bytes[at] == b',' {
            at = scan.skip_space(at + 1);
        }
    }
    let mut result: Vec<u8>;
    if let Some((key, open)) = list {
        if bytes[open] != b'[' {
            return None;
        }
        let close = scan.matching(open)?;
        let key_indent = indent_of_line(key, bytes);
        let last = last_content(close, bytes);
        if last == open {
            // An empty list: the entry on lines of its own.
            let item_indent = format!("{key_indent}{}", unit(&key_indent));
            let inserted =
                format!("{newline}{}{newline}{key_indent}", entry(snippet, &item_indent, newline));
            result = [&bytes[..=open], inserted.as_bytes(), &bytes[close..]].concat();
        } else {
            let first = scan.skip_space(open + 1);
            let item_indent = if bytes[open + 1..first].contains(&b'\n') {
                indent_of_line(first, bytes)
            } else {
                format!("{key_indent}{}", unit(&key_indent))
            };
            let inserted = format!(",{newline}{}", entry(snippet, &item_indent, newline));
            result = [&bytes[..=last], inserted.as_bytes(), &bytes[last + 1..]].concat();
        }
    } else {
        // No list yet: a "snippets" member, last in the object.
        let member_indent = first_member
            .map(|it| indent_of_line(it, bytes))
            .filter(|it| !it.is_empty())
            .unwrap_or_else(|| "  ".into());
        let member = format!(
            "{member_indent}\"snippets\": [{newline}{}{newline}{member_indent}]",
            entry(snippet, &format!("{member_indent}{}", unit(&member_indent)), newline)
        );
        let last = last_content(object_end, bytes);
        if last == start {
            result = [
                &bytes[..=start],
                format!("{newline}{member}{newline}").as_bytes(),
                &bytes[object_end..],
            ]
            .concat();
        } else {
            result =
                [&bytes[..=last], format!(",{newline}{member}").as_bytes(), &bytes[last + 1..]]
                    .concat();
        }
    }
    let written = String::from_utf8(std::mem::take(&mut result)).ok()?;
    // Read back: the same list, and this one last.
    let after = parse(written.as_bytes()).ok()?;
    let mut expected = before.snippets;
    expected.push(snippet.clone());
    (after.snippets == expected).then_some(written)
}

/// The question before `snippet` is written into the checkout's file.
pub fn question(
    snippet: &RepoSnippet,
    repository: &str,
    file_exists: bool,
    moving: bool,
) -> WriteConfirmation {
    let mut detail = format!(
        "It is added at the end of {RELATIVE_PATH} in {repository} — a file in the repository: committed, it is shared with everyone who clones it. The rest of the file is kept as it is."
    );
    if !file_exists {
        detail += &format!(" The file isn't there yet: {RELATIVE_PATH} is made.");
    }
    if moving {
        detail += " Once it is written, it leaves your own snippets.";
    }
    detail += &format!("\n\n{}", snippet.command);
    WriteConfirmation {
        title: format!(
            "{} “{}” to {repository}’s snippets?",
            if moving { "Move" } else { "Save" },
            snippet.name
        ),
        detail,
        button: if moving { "Move to Repository" } else { "Save to Repository" }.into(),
        destroys: false,
    }
}

/// Why nothing was written into the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// The file doesn't read as JSON: fixed by hand first.
    Broken(Problem),
    /// The folder or the file isn't one Overterm writes.
    Refused(String),
    /// The same name and command are there already.
    AlreadyThere,
    Failed(String),
}

impl WriteError {
    pub fn sentence(&self) -> String {
        match self {
            WriteError::Broken(problem) => {
                format!(
                    "{RELATIVE_PATH} doesn't read as JSON — {} Fix it first; nothing was written.",
                    problem.text()
                )
            }
            WriteError::Refused(why) => format!("{why} Nothing was written."),
            WriteError::AlreadyThere => {
                format!("A snippet of that name and command is in {RELATIVE_PATH} already.")
            }
            WriteError::Failed(why) => format!("{RELATIVE_PATH} couldn't be written: {why}"),
        }
    }
}

/// What the file in a checkout holds, as [`read`] found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    Missing,
    Contents(Contents),
    Broken(Problem),
    /// There, but not read: a link, not a plain file, too large.
    Refused(String),
}

/// The checkout's file, read once.
pub fn read(root: &Path) -> Read {
    match bytes(root) {
        Ok(None) => Read::Missing,
        Ok(Some(bytes)) => match parse(&bytes) {
            Ok(contents) => Read::Contents(contents),
            Err(problem) => Read::Broken(problem),
        },
        Err(why) => Read::Refused(why),
    }
}

/// The file's bytes: none when there is none. Opened without following a
/// link — neither `.overterm` nor the file may be one — and never past
/// [`MAX_BYTES`]. `Err`: a sentence, when it is there but won't be read.
pub fn bytes(root: &Path) -> Result<Option<Vec<u8>>, String> {
    let folder = root.join(FOLDER_NAME);
    let Ok(facts) = fs::symlink_metadata(&folder) else { return Ok(None) };
    if !facts.is_dir() {
        return Err(format!("{FOLDER_NAME} is a link or not a folder: it isn't read."));
    }
    let path = folder.join(FILE_NAME);
    let file = match open_no_follow(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) if is_link_refusal(&error, &path) => {
            return Err(format!("{RELATIVE_PATH} is a link: it isn't read."));
        }
        Err(error) => return Err(format!("{RELATIVE_PATH} can't be read ({}).", said(&error))),
    };
    let facts = file.metadata().ok().filter(fs::Metadata::is_file);
    let Some(facts) = facts else {
        return Err(format!("{RELATIVE_PATH} isn't a plain file: it isn't read."));
    };
    if facts.len() > MAX_BYTES {
        return Err(format!(
            "{RELATIVE_PATH} is larger than {} KB: it isn't read.",
            MAX_BYTES / 1024
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("{RELATIVE_PATH} can't be read."))?;
    Ok(Some(bytes))
}

/// Adds `snippet` to the checkout's file, which is made — and its folder —
/// when there is none. Only that one file is ever written: the folder and
/// the file must be a plain folder and a plain file inside `root` (never a
/// link), and the new text goes to a file beside it, renamed over it. Only
/// after the person was asked ([`question`]).
pub fn add(snippet: &RepoSnippet, root: &Path) -> Result<(), WriteError> {
    let folder = root.join(FOLDER_NAME);
    let target = folder.join(FILE_NAME);
    let existing = bytes(root).map_err(WriteError::Refused)?;
    if let Some(existing) = &existing {
        let contents = parse(existing).map_err(WriteError::Broken)?;
        if contents
            .snippets
            .iter()
            .any(|it| it.name == snippet.name && it.command == snippet.command)
        {
            return Err(WriteError::AlreadyThere);
        }
    }
    let text = existing.as_deref().map(String::from_utf8_lossy).unwrap_or_default();
    let Some(written) = adding(snippet, &text) else {
        return Err(WriteError::Refused(format!(
            "{RELATIVE_PATH} isn't laid out as one object with a \"snippets\" list."
        )));
    };
    match fs::symlink_metadata(&folder) {
        Err(_) => make_folder(&folder).map_err(|error| WriteError::Failed(said(&error)))?,
        Ok(facts) if !facts.is_dir() => {
            return Err(WriteError::Refused(format!("{FOLDER_NAME} is a link or not a folder.")));
        }
        Ok(_) => {}
    }
    // The folder is the checkout's own, not one a link elsewhere names.
    let inside = match (fs::canonicalize(root), fs::canonicalize(&folder)) {
        (Ok(root), Ok(folder)) => folder == root.join(FOLDER_NAME),
        _ => false,
    };
    if !inside {
        return Err(WriteError::Refused(format!("{FOLDER_NAME} isn't inside the checkout.")));
    }
    let mode = existing.as_ref().and_then(|_| mode_of(&target)).unwrap_or(0o644);
    let temporary = folder.join(format!(
        ".{FILE_NAME}.{}.{}.tmp",
        std::process::id(),
        std::collections::hash_map::RandomState::new().build_hasher().finish() as u32
    ));
    let mut file =
        create_new(&temporary, mode).map_err(|error| WriteError::Failed(said(&error)))?;
    let wrote = file.write_all(written.as_bytes()).is_ok()
        && set_mode(&file, mode).is_ok()
        && file.sync_all().is_ok();
    drop(file);
    if !wrote {
        let _ = fs::remove_file(&temporary);
        return Err(WriteError::Failed("the new text couldn't be written.".into()));
    }
    fs::rename(&temporary, &target).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        WriteError::Failed(said(&error))
    })
}

fn make_folder(folder: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o755)
        .create(folder);
    #[cfg(not(unix))]
    fs::create_dir(folder)
}

/// A file's permission bits, read without following a link.
#[cfg(unix)]
fn mode_of(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    fs::symlink_metadata(path).ok().map(|it| it.permissions().mode() & 0o777)
}

#[cfg(not(unix))]
fn mode_of(_: &Path) -> Option<u32> {
    None
}

/// A new file, never one that is there or a link, made with `mode`.
fn create_new(path: &Path, mode: u32) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode).custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    #[cfg(not(unix))]
    let _ = mode;
    options.open(path)
}

/// `mode` itself, whatever the umask took from it.
#[cfg(unix)]
fn set_mode(file: &File, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_: &File, _: u32) -> io::Result<()> {
    Ok(())
}
