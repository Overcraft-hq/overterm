//! A download's name and place (Swift's `BrowserDownloadNaming`), and the
//! downloads of this run as the bar under the page shows them
//! (`BrowserDownloads`' items). Pure: memory only, nothing kept on disk.

use std::path::{Path, PathBuf};

use unicode_segmentation::UnicodeSegmentation as _;

use crate::url::Url;

/// The longest name a download is given, in characters.
pub const NAME_LIMIT: usize = 200;

/// How many downloads the bar keeps to show: the newest.
pub const KEPT: usize = 5;

/// Foundation's `controlCharacters`: Unicode's Cc and Cf.
pub(crate) fn is_control(it: char) -> bool {
    let code = it as u32;
    it.is_control()
        || matches!(
            code,
            0xAD | 0x600..=0x605
                | 0x61C
                | 0x6DD
                | 0x70F
                | 0x890..=0x891
                | 0x8E2
                | 0x180E
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x2064
                | 0x2066..=0x206F
                | 0xFEFF
                | 0xFFF9..=0xFFFB
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A
                | 0xE0001
                | 0xE0020..=0xE007F
        )
}

/// `NSString.pathExtension` of a name with no folder: what follows its last
/// dot, none when it has none.
fn extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(at) if at > 0 => &name[at + 1..],
        _ => "",
    }
}

fn clean(raw: &str) -> String {
    let last = raw.split(['/', '\\', ':']).rfind(|it| !it.is_empty()).unwrap_or("");
    let name: String = last.chars().filter(|it| !is_control(*it)).collect();
    let name = name.trim_start_matches(['.', ' ', '-']);
    // What is left of the whitespace: the controls among it are gone already.
    let name = name.trim();
    let count = name.graphemes(true).count();
    if count <= NAME_LIMIT {
        return name.to_owned();
    }
    let ext = extension(name);
    let keep = if ext.is_empty() || ext.graphemes(true).count() > 16 {
        String::new()
    } else {
        format!(".{ext}")
    };
    let room = NAME_LIMIT - keep.graphemes(true).count();
    format!("{}{keep}", name.graphemes(true).take(room).collect::<String>())
}

/// The name a server suggested, made safe to write: its last path part only,
/// no control characters, no leading dot (a hidden file), space or dash, at
/// most [`NAME_LIMIT`] characters with its extension kept; the address's
/// last part, else "download", when nothing is left.
pub fn safe_name(suggested: &str, fallback: Option<&Url>) -> String {
    let name = clean(suggested);
    if !name.is_empty() {
        return name;
    }
    if let Some(url) = fallback {
        let from_url = clean(&url.last_path_component());
        if !from_url.is_empty() && from_url != "/" {
            return from_url;
        }
    }
    "download".to_owned()
}

/// `name` in `folder`, or Finder's way past a file already there:
/// "report 2.pdf", "report 3.pdf"…
pub fn unique(name: &str, folder: &Path, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = folder.join(name);
    if !exists(&first) {
        return first;
    }
    let ext = extension(name);
    let base = if ext.is_empty() { name } else { &name[..name.len() - ext.len() - 1] };
    let named = |tail: &str| {
        folder.join(if ext.is_empty() {
            format!("{base} {tail}")
        } else {
            format!("{base} {tail}.{ext}")
        })
    };
    for n in 2..10_000 {
        let candidate = named(&n.to_string());
        if !exists(&candidate) {
            return candidate;
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |it| it.as_nanos());
    named(&format!("{:08x}", stamp as u32))
}

/// A response the server says is a file to keep: `Content-Disposition: attachment`.
pub fn is_attachment<'a>(headers: impl IntoIterator<Item = (&'a str, &'a str)>) -> bool {
    headers
        .into_iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("content-disposition"))
        .is_some_and(|(_, value)| value.trim().to_lowercase().starts_with("attachment"))
}

/// Where a download is.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Its place not yet decided: an agent's waits on the person.
    Starting,
    Going,
    Done,
    Failed(String),
    Cancelled,
}

/// One download of this run.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub name: String,
    pub destination: Option<PathBuf>,
    pub source: Option<String>,
    /// 0 to 1.
    pub fraction: f64,
    pub state: State,
    /// An agent's step started it: the person is asked first.
    pub from_agent: bool,
}

impl Item {
    /// What the bar says of it.
    pub fn status(&self) -> String {
        match &self.state {
            State::Starting if self.from_agent => "Waiting for you".into(),
            State::Starting => "Starting".into(),
            State::Going => format!("{}%", (self.fraction * 100.0) as i64),
            State::Done => "Downloaded".into(),
            State::Failed(why) => format!("Failed: {why}"),
            State::Cancelled => "Cancelled".into(),
        }
    }

    pub fn is_going(&self) -> bool {
        matches!(self.state, State::Starting | State::Going)
    }
}

/// This run's downloads, the newest last; [`KEPT`] at most.
#[derive(Clone, Debug, Default)]
pub struct Downloads {
    items: Vec<Item>,
}

impl Downloads {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The one the bar shows.
    pub fn newest(&self) -> Option<&Item> {
        self.items.last()
    }

    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|it| it.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|it| it.id == id)
    }

    /// One begins, named for now by its address.
    pub fn begin(&mut self, id: u64, source: Option<&str>, from_agent: bool) {
        let name = safe_name("", source.and_then(Url::parse).as_ref());
        self.items.push(Item {
            id,
            name,
            destination: None,
            source: source.map(str::to_owned),
            fraction: 0.0,
            state: State::Starting,
            from_agent,
        });
        if self.items.len() > KEPT {
            let over = self.items.len() - KEPT;
            self.items.drain(..over);
        }
    }

    /// Its place decided: it goes there.
    pub fn going(&mut self, id: u64, destination: PathBuf) {
        if let Some(item) = self.get_mut(id) {
            item.name = destination
                .file_name()
                .map_or_else(|| item.name.clone(), |it| it.to_string_lossy().into_owned());
            item.destination = Some(destination);
            item.state = State::Going;
        }
    }

    pub fn progressed(&mut self, id: u64, fraction: f64) {
        if let Some(item) = self.get_mut(id).filter(|it| it.is_going()) {
            item.fraction = fraction.clamp(0.0, 1.0);
        }
    }

    pub fn finished(&mut self, id: u64) {
        if let Some(item) = self.get_mut(id) {
            item.state = State::Done;
            item.fraction = 1.0;
        }
    }

    /// It failed, or was cancelled; one the person cancelled stays so.
    pub fn failed(&mut self, id: u64, why: Option<String>) {
        if let Some(item) = self.get_mut(id)
            && item.state != State::Cancelled
        {
            item.state = why.map_or(State::Cancelled, State::Failed);
        }
    }

    pub fn cancelled(&mut self, id: u64) {
        if let Some(item) = self.get_mut(id) {
            item.state = State::Cancelled;
        }
    }

    /// Closed in the bar: it and every one already over leave it.
    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|it| it.id != id && it.is_going());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_from_start_to_end() {
        let mut all = Downloads::default();
        all.begin(1, Some("https://a.test/files/report.pdf"), false);
        assert_eq!(all.newest().unwrap().name, "report.pdf");
        assert_eq!(all.newest().unwrap().status(), "Starting");
        all.going(1, PathBuf::from("/d/report 2.pdf"));
        all.progressed(1, 0.426);
        assert_eq!(
            (all.newest().unwrap().name.as_str(), all.newest().unwrap().status()),
            ("report 2.pdf", "42%".into())
        );
        all.finished(1);
        assert_eq!(all.newest().unwrap().status(), "Downloaded");
        all.progressed(1, 0.5);
        assert_eq!(all.newest().unwrap().fraction, 1.0);
        all.begin(2, None, true);
        assert_eq!(all.newest().unwrap().status(), "Waiting for you");
        all.cancelled(2);
        all.failed(2, Some("lost".into()));
        assert_eq!(all.newest().unwrap().status(), "Cancelled");
        all.begin(3, None, false);
        all.dismiss(2);
        assert_eq!(all.items().iter().map(|it| it.id).collect::<Vec<_>>(), [3]);
        for id in 10..20 {
            all.begin(id, None, false);
        }
        assert_eq!(all.items().len(), KEPT);
        assert_eq!(all.items()[0].id, 15);
    }
}
