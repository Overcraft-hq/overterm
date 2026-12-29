//! The files in a container: a folder listed, a file or a folder copied out of it, and a file
//! copied into it. `kubectl exec` does each, with a script of ours that a plain `sh` runs.
//!
//! - **Whatever a container answers is somebody else's text.** A name with a character that
//!   can't be seen is shown with that character written out, and isn't asked for; how much is
//!   read has a bound, of bytes and of entries.
//! - **What is written here stays in its place** ([`writes`]): under the one name that a person
//!   chose, beside which it is made first; no link is made, and none is followed.
//! - **What a Secret or a ConfigMap put there isn't copied**, nor a folder that holds such a
//!   place: their values are read nowhere else either. The container says itself where a path
//!   leads, so a link to it doesn't help.
//! - **Into a container** is a change of it: its context has to be writable, and a person says
//!   yes to each.

mod packs;
mod writes;

use std::time::Duration;

use serde_json::Value;

pub use packs::Packed;
pub use writes::{Copied, To, fits_here};
pub(crate) use writes::{Folder, OneFile};

/// The longest file or folder that is copied out, and the longest file into one.
pub const MOST_OUT: u64 = 512 << 20;
pub const MOST_IN: u64 = 64 << 20;
/// So many entries of a folder are listed, and copied.
pub const MOST_LISTED: usize = 5_000;
pub const MOST_COPIED: usize = 20_000;
/// The longest listing.
pub(crate) const LISTING: usize = 2 << 20;
pub(crate) const LISTS_WITHIN: Duration = Duration::from_secs(30);
pub(crate) const COPIES_WITHIN: Duration = Duration::from_secs(15 * 60);

/// No folder of files: what stands there is the system's, and some of it has no end.
const SYSTEM: [&str; 3] = ["/proc", "/sys", "/dev"];

const NO_FOLDER: i32 = 41;
const NO_FILE: i32 = 42;
const HELD: i32 = 43;
const IS_THERE: i32 = 44;
const CUT_SHORT: i32 = 45;
const IS_FOLDER: i32 = 46;
const NO_TAR: i32 = 47;

/// Its kind, its size and its name, each entry with a NUL behind it: a name may have any
/// other character. `more` where there are others.
const LIST: &str = r#"cd -- "$1" 2>/dev/null || exit 41
n=0
for f in .* *; do
  case "$f" in .|..) continue;; esac
  [ -e "$f" ] || [ -L "$f" ] || continue
  n=$((n+1)); [ "$n" -gt "$2" ] && { printf 'more\0'; break; }
  if [ -L "$f" ]; then t=l; elif [ -d "$f" ]; then t=d; elif [ -f "$f" ]; then t=f; else t=o; fi
  s=-
  [ "$t" = f ] && s=$(stat -c %s -- "./$f" 2>/dev/null || stat -f %z -- "./$f" 2>/dev/null || echo -)
  printf '%s\t%s\t%s\0' "$t" "$s" "$f"
done"#;

/// Where `$1` is once every link is followed; none of the others may hold it. What isn't
/// there leads nowhere.
const REAL: &str = r#"real() {
  if [ -d "$1" ]; then (cd -P -- "$1" 2>/dev/null && pwd -P) || printf '%s\n' "$1"
  else d=$(cd -P -- "${1%/*}/" 2>/dev/null && pwd -P) && printf '%s/%s\n' "${d%/}" "${1##*/}" || printf '%s\n' "$1"; fi
}
p=$1; shift
[ -L "$p" ] && [ ! -d "$p" ] && exit 42
p=$(real "$p")
for m in "$@"; do
  m=$(real "$m")
  case "$p/" in "$m"/*) exit 43;; esac
"#;
/// Its size, and the file.
const READ: &str = r#"done
[ -d "$p" ] && exit 46
[ -f "$p" ] || exit 42
s=$(wc -c < "$p") || exit 42
echo $((s))
exec cat < "$p""#;
/// The folder, unless it holds one of the others.
const PACK: &str = r#"  case "$m/" in "${p%/}"/*) exit 43;; esac
done
cd -- "$p" 2>/dev/null || exit 41
export COPYFILE_DISABLE=1
exec tar -cf - ."#;

/// Into a file of its own, and in place of the other only once all of it came.
const PUT: &str = r#"cd -- "$1" 2>/dev/null || exit 41
[ -d "./$2" ] && exit 46
if [ -e "./$2" ] || [ -L "./$2" ]; then [ "$4" = replaces ] || exit 44; fi
t="./.overterm-$$"
set -C
exec 3> "$t" || exit 1
set +C
cat >&3 || { rm -f -- "$t"; exit 1; }
exec 3>&-
s=$(wc -c < "$t")
[ "$((s))" -eq "$3" ] || { rm -f -- "$t"; exit 45; }
if [ "$4" != replaces ] && { [ -e "./$2" ] || [ -L "./$2" ]; }; then rm -f -- "$t"; exit 44; fi
mv -f -- "$t" "./$2" || { rm -f -- "$t"; exit 1; }"#;
/// The same of a folder that comes as a tar: whole, counted, and unpacked beside its place.
/// Never into one that is there.
const PUT_FOLDER: &str = r#"cd -- "$1" 2>/dev/null || exit 41
if [ -e "./$2" ] || [ -L "./$2" ]; then exit 44; fi
command -v tar >/dev/null 2>&1 || exit 47
t="./.overterm-$$"
set -C
exec 3> "$t" || exit 1
set +C
cat >&3 || { rm -f -- "$t"; exit 1; }
exec 3>&-
s=$(wc -c < "$t")
[ "$((s))" -eq "$3" ] || { rm -f -- "$t"; exit 45; }
mkdir "$t.d" || { rm -f -- "$t"; exit 1; }
tar -xf "$t" -C "$t.d" || { rm -rf -- "$t" "$t.d"; exit 1; }
rm -f -- "$t"
if [ -e "./$2" ] || [ -L "./$2" ]; then rm -rf -- "$t.d"; exit 44; fi
mv -- "$t.d" "./$2" || { rm -rf -- "$t.d"; exit 1; }"#;

/// A container, as its pod says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Home {
    pub container: String,
    /// Where it begins.
    pub folder: String,
    /// Where something of a Secret or a ConfigMap is.
    pub held: Vec<String>,
}

/// Those of `pod`, in the order of `names`.
pub(crate) fn homes(pod: &Value, names: &[String]) -> Vec<Home> {
    let list = |of: &Value| of.as_array().cloned().unwrap_or_default();
    let volumes = list(&pod["spec"]["volumes"]);
    let holds = |name: &str| {
        // One that isn't told could be of any kind.
        let volume = volumes.iter().find(|it| it["name"].as_str() == Some(name));
        volume.is_none_or(|it| {
            ["secret", "configMap", "projected", "csi"].iter().any(|kind| !it[*kind].is_null())
        })
    };
    let all = list(&pod["spec"]["containers"]);
    let home = |name: &String| {
        let own = all.iter().find(|it| it["name"].as_str() == Some(name)).unwrap_or(&Value::Null);
        let folder = own["workingDir"].as_str().and_then(|it| path(it, "/"));
        let mounts = list(&own["volumeMounts"]);
        let held = mounts.iter().filter(|it| it["name"].as_str().is_none_or(holds));
        let held = held.filter_map(|it| path(it["mountPath"].as_str()?, "/"));
        Home {
            container: name.clone(),
            folder: folder.unwrap_or_else(|| "/".into()),
            held: held.collect(),
        }
    };
    names.iter().map(home).collect()
}

/// What `kubectl` is told, and given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exec {
    pub words: Vec<String>,
    pub input: Vec<u8>,
    pub within: Duration,
}

/// Given each piece as it comes; `false`: enough of it.
pub type Hears<'a> = Box<dyn FnMut(&[u8]) -> bool + Send + 'a>;

/// How one ended: with what the container's script says, or `kubectl` itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ended {
    pub code: i32,
    /// The last line of what it had to complain of.
    pub said: String,
}

pub(crate) fn exec(
    (namespace, pod, container): (Option<&str>, &str, &str),
    script: &str,
    arguments: &[&str],
    input: Option<Vec<u8>>,
    within: Duration,
) -> Exec {
    let mut words = vec!["exec".to_owned()];
    words.extend(input.is_some().then(|| "--stdin".into()));
    words.extend(namespace.map(|it| format!("--namespace={it}")));
    words.extend((!container.is_empty()).then(|| format!("--container={container}")));
    words.extend([&format!("pod/{pod}"), "--", "sh", "-c", script, "overterm"].map(Into::into));
    words.extend(arguments.iter().map(|it| (*it).to_owned()));
    Exec { words, input: input.unwrap_or_default(), within }
}

pub(crate) fn lists() -> &'static str {
    LIST
}

/// What goes into a container under a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Puts {
    New,
    /// The person was told that a file has the name.
    Replaces,
    /// A folder, as a tar of what is in it. None of its name may be there.
    Folder,
}

pub(crate) fn puts(what: Puts) -> (&'static str, &'static str) {
    match what {
        Puts::New => (PUT, "new"),
        Puts::Replaces => (PUT, "replaces"),
        Puts::Folder => (PUT_FOLDER, "folder"),
    }
}

pub(crate) fn takes(is_folder: bool) -> String {
    [REAL, if is_folder { PACK } else { READ }].concat()
}

/// Where nothing is copied from.
pub(crate) fn held(home: &Home) -> impl Iterator<Item = &str> {
    home.held.iter().map(String::as_str).chain(SYSTEM)
}

/// Why it came to nothing. `what`: the path that it was about, as it is shown.
pub(crate) fn why(ended: &Ended, what: &str) -> Option<String> {
    let lower = ended.said.to_lowercase();
    let no_shell =
        ["executable file not found", "\"sh\": stat", "exec: \"sh\"", "sh: no such file"];
    Some(match ended.code {
        0 => return None,
        NO_FOLDER => format!("There is no folder {what} that can be opened."),
        NO_FILE => format!("{what} is no file that can be read. Of a link, copy what it leads to."),
        HELD => format!(
            "{what} isn't copied: something of a Secret, a ConfigMap or the system is there, or \
             in it. Copy what lies beside that."
        ),
        IS_THERE => format!("There is a {what} by now, and it wasn't replaced."),
        CUT_SHORT => format!("Not all of {what} arrived, so nothing was changed."),
        NO_TAR => "This image has no tar, so only single files can be copied into it.".into(),
        IS_FOLDER => format!("{what} is a folder."),
        _ if no_shell.iter().any(|it| lower.contains(it)) => {
            "This image has no shell (sh), so nobody can look into its folders from here.".into()
        }
        _ if lower.contains("tar: not found") || lower.contains("tar: no such file") => {
            "This image has no tar, so only single files can be copied out of it.".into()
        }
        code if ended.said.is_empty() => format!("kubectl exec ended ({code})."),
        _ => shown(&ended.said),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    Folder,
    File,
    /// Whatever it leads to.
    Link,
    /// A device, a pipe, a socket.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Each character that can't be seen written out.
    pub shown: String,
    pub is: Is,
    pub size: Option<u64>,
    /// It can be asked for by its name.
    pub can_be_told: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Folders first, then by name.
    pub entries: Vec<Entry>,
    /// There are more.
    pub is_cut: bool,
}

impl Listing {
    pub(crate) fn read(answer: &[u8], is_whole: bool) -> Self {
        // What comes after the last NUL is half a name.
        let whole = answer.iter().rposition(|it| *it == 0).unwrap_or(0);
        let mut all = Self { entries: Vec::new(), is_cut: !is_whole };
        for line in answer[..whole].split(|it| *it == 0) {
            if line == b"more" || all.entries.len() >= MOST_LISTED {
                all.is_cut = true;
                break;
            }
            all.entries.extend(Entry::read(line));
        }
        let key = |it: &Entry| (it.is != Is::Folder, it.name.to_lowercase(), it.name.clone());
        all.entries.sort_by_cached_key(key);
        all
    }
}

impl Entry {
    fn read(line: &[u8]) -> Option<Self> {
        let mut parts = line.splitn(3, |it| *it == b'\t');
        let (is, size, name) = (parts.next()?, parts.next()?, parts.next()?);
        let is = match is {
            b"d" => Is::Folder,
            b"f" => Is::File,
            b"l" => Is::Link,
            b"o" => Is::Other,
            _ => return None,
        };
        let told = std::str::from_utf8(name).ok();
        let name = String::from_utf8_lossy(name).into_owned();
        let is_name = !matches!(&*name, "" | "." | "..") && !name.contains('/');
        is_name.then(|| Self {
            shown: shown(&name),
            is,
            size: std::str::from_utf8(size).ok().and_then(|it| it.trim().parse().ok()),
            can_be_told: told.is_some_and(|it| !it.chars().any(is_unseen)),
            name,
        })
    }
}

/// A control character, or one that only says how others are to stand: with those a name
/// looks like another one.
pub(crate) fn is_unseen(letter: char) -> bool {
    letter.is_control()
        || matches!(letter,
            '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E0FFF}')
}

/// With those written out: `a\u{202E}b`.
pub fn shown(text: &str) -> String {
    let mut all = String::new();
    for letter in text.chars() {
        match is_unseen(letter) {
            true => all.extend(letter.escape_unicode()),
            false => all.push(letter),
        }
    }
    all
}

/// A path that somebody typed, from `folder` on: whole, and without a way back in it.
pub fn path(typed: &str, folder: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.len() > 4_096 || typed.chars().any(is_unseen) {
        return None;
    }
    let from = if typed.starts_with('/') { "" } else { folder };
    let mut parts = Vec::new();
    for part in from.split('/').chain(typed.split('/')) {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    Some(format!("/{}", parts.join("/")))
}

pub fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

/// The folder that holds it.
pub fn above(path: &str) -> String {
    let above = path.rsplit_once('/').map_or("", |it| it.0);
    if above.is_empty() { "/".into() } else { above.into() }
}

/// Its own name.
pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

#[cfg(test)]
mod tests;
