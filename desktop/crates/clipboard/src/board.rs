//! What the history watches: the system's clipboard, or an isolated run's own.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use overterm_platform::pasteboard::Pasteboard;
use serde_json::{Value, json};

/// A clipboard the history reads and writes.
pub trait Board: 'static {
    /// A number that moves with every copy.
    fn change_count(&self) -> i64;
    /// What kinds of thing the copy holds; a mark is one.
    fn types(&self) -> BTreeSet<String>;
    fn text(&self) -> Option<String>;
    /// A picture, as PNG.
    fn png(&self) -> Option<Vec<u8>>;
    /// The app in front: its identifier and its name, empty when unknown.
    fn front_app(&self) -> (String, String);
    /// `text` copied with `marks` beside it; the change count after.
    fn write_text(&mut self, text: &str, marks: &[&str]) -> i64;
    fn write_png(&mut self, png: &[u8]) -> i64;
    /// A pick for another app, where it would be pasted: an isolated run's
    /// says it ([`StandIn`]); the system's has it copied, for the person's ⌘V.
    fn record_paste(&mut self, _app: &str) {}
    /// Who it is, to a scenario: `system` or `own`.
    fn kind(&self) -> &'static str;
}

/// The system's.
pub struct SystemBoard(pub Pasteboard);

impl Board for SystemBoard {
    fn change_count(&self) -> i64 {
        self.0.change_count()
    }

    fn types(&self) -> BTreeSet<String> {
        self.0.types()
    }

    fn text(&self) -> Option<String> {
        self.0.text()
    }

    fn png(&self) -> Option<Vec<u8>> {
        self.0.png()
    }

    fn front_app(&self) -> (String, String) {
        self.0.front_app().map(|it| (it.id, it.name)).unwrap_or_default()
    }

    fn write_text(&mut self, text: &str, marks: &[&str]) -> i64 {
        self.0.write_text(text, marks)
    }

    fn write_png(&mut self, png: &[u8]) -> i64 {
        self.0.write_png(png)
    }

    fn kind(&self) -> &'static str {
        "system"
    }
}

/// One in memory: a test's.
#[derive(Clone, Default)]
pub struct MemoryBoard(pub Rc<RefCell<Memory>>);

/// What a [`MemoryBoard`] holds.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    pub count: i64,
    pub types: BTreeSet<String>,
    pub text: Option<String>,
    pub png: Option<Vec<u8>>,
    pub app: (String, String),
    pub pastes: Vec<String>,
}

impl MemoryBoard {
    /// A copy made in `app`, of `text`, with these kinds beside it.
    pub fn copy(&self, text: &str, types: &[&str], app: &str) {
        let mut memory = self.0.borrow_mut();
        memory.count += 1;
        memory.types = types.iter().map(|it| (*it).to_owned()).collect();
        memory.types.insert("public.utf8-plain-text".into());
        memory.text = Some(text.to_owned());
        memory.png = None;
        memory.app = (app.to_owned(), app.to_owned());
    }
}

impl Board for MemoryBoard {
    fn change_count(&self) -> i64 {
        self.0.borrow().count
    }

    fn types(&self) -> BTreeSet<String> {
        self.0.borrow().types.clone()
    }

    fn text(&self) -> Option<String> {
        self.0.borrow().text.clone()
    }

    fn png(&self) -> Option<Vec<u8>> {
        self.0.borrow().png.clone()
    }

    fn front_app(&self) -> (String, String) {
        self.0.borrow().app.clone()
    }

    fn write_text(&mut self, text: &str, marks: &[&str]) -> i64 {
        let mut memory = self.0.borrow_mut();
        memory.count += 1;
        memory.types = marks.iter().map(|it| (*it).to_owned()).collect();
        memory.text = Some(text.to_owned());
        memory.png = None;
        memory.count
    }

    fn write_png(&mut self, png: &[u8]) -> i64 {
        let mut memory = self.0.borrow_mut();
        memory.count += 1;
        memory.types = BTreeSet::from(["public.png".to_owned()]);
        memory.text = None;
        memory.png = Some(png.to_vec());
        memory.count
    }

    fn record_paste(&mut self, app: &str) {
        self.0.borrow_mut().pastes.push(app.to_owned());
    }

    fn kind(&self) -> &'static str {
        "own"
    }
}

/// An isolated run's: two files in its support folder, never the system's
/// clipboard. A scenario writes `clipboard-copied.json` as another app's copy
/// would be — `{"count", "types", "text", "app", "appName", "key"}`, `key` the
/// answer its recorded hot key gives (`taken`) — and reads what the app did in
/// `clipboard-written.json`: what it put on the clipboard, with its marks, the
/// apps a pick would have been pasted into, the keys it asked for. Clones are
/// the same one: the board and the recorded key share it.
#[derive(Clone)]
pub struct StandIn(Rc<Files>);

pub struct Files {
    copied: PathBuf,
    written: PathBuf,
    /// What the app wrote last: read back until the scenario copies again.
    own: RefCell<Option<Memory>>,
    out: RefCell<Value>,
}

impl StandIn {
    pub const COPIED: &str = "clipboard-copied.json";
    pub const WRITTEN: &str = "clipboard-written.json";

    pub fn new(folder: &std::path::Path) -> StandIn {
        StandIn(Rc::new(Files {
            copied: folder.join(Self::COPIED),
            written: folder.join(Self::WRITTEN),
            own: RefCell::new(None),
            out: RefCell::new(json!({ "count": 0, "pastes": [], "keys": [] })),
        }))
    }

    fn read(&self) -> Value {
        std::fs::read(&self.0.copied)
            .ok()
            .and_then(|it| serde_json::from_slice(&it).ok())
            .unwrap_or(Value::Null)
    }

    fn their_count(&self) -> i64 {
        self.read()["count"].as_i64().unwrap_or(0)
    }

    /// The app's own copy, when it is newer than the scenario's.
    fn own(&self) -> Option<Memory> {
        let their = self.their_count();
        self.0.own.borrow().clone().filter(|it| it.count > their)
    }

    /// What the scenario's recorded key says to the next registration.
    pub(crate) fn key_answer(&self) -> Option<String> {
        self.read()["key"].as_str().map(str::to_owned)
    }

    pub(crate) fn record(&self, field: &str, value: Value) {
        if let Some(list) = self.0.out.borrow_mut()[field].as_array_mut() {
            list.push(value);
        }
        self.save();
    }

    fn save(&self) {
        if let Some(folder) = self.0.written.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(&self.0.written, self.0.out.borrow().to_string());
    }

    fn write(&self, memory: Memory) -> i64 {
        let count = self.change_count() + 1;
        {
            let mut out = self.0.out.borrow_mut();
            out["count"] = count.into();
            out["text"] = memory.text.clone().into();
            out["types"] = memory.types.iter().cloned().collect::<Vec<_>>().into();
            out["image"] = memory.png.is_some().into();
        }
        *self.0.own.borrow_mut() = Some(Memory { count, ..memory });
        self.save();
        count
    }
}

impl Board for StandIn {
    fn change_count(&self) -> i64 {
        let own = self.0.own.borrow().as_ref().map_or(0, |it| it.count);
        self.their_count().max(own)
    }

    fn types(&self) -> BTreeSet<String> {
        if let Some(own) = self.own() {
            return own.types;
        }
        let read = self.read();
        let types = read["types"].as_array().cloned().unwrap_or_default();
        types.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect()
    }

    fn text(&self) -> Option<String> {
        if let Some(own) = self.own() {
            return own.text;
        }
        self.read()["text"].as_str().map(str::to_owned)
    }

    fn png(&self) -> Option<Vec<u8>> {
        self.own().and_then(|it| it.png)
    }

    fn front_app(&self) -> (String, String) {
        let read = self.read();
        let field = |name: &str| read[name].as_str().unwrap_or_default().to_owned();
        (field("app"), field("appName"))
    }

    fn write_text(&mut self, text: &str, marks: &[&str]) -> i64 {
        let types = marks.iter().map(|it| (*it).to_owned()).collect();
        self.write(Memory { text: Some(text.to_owned()), types, ..Memory::default() })
    }

    fn write_png(&mut self, png: &[u8]) -> i64 {
        let types = BTreeSet::from(["public.png".to_owned()]);
        self.write(Memory { png: Some(png.to_vec()), types, ..Memory::default() })
    }

    fn record_paste(&mut self, app: &str) {
        self.record("pastes", app.into());
    }

    fn kind(&self) -> &'static str {
        "own"
    }
}
