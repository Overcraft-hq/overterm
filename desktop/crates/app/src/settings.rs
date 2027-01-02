//! What the person set: `settings.json` in the app's own folder, as the Swift app
//! has it. One place for the whole app, and the only one that knows the file: who
//! needs a setting asks here, or is told as it changes, and each crate goes on
//! taking its options as it did. What each may be, and what is held back until the
//! person has seen it, is `overterm-settings`'s.
//!
//! - **What holds stays** while the file is half written or says nonsense; the
//!   window in front says where, once it has stayed so for a moment.
//! - **A security setting that somebody else changed isn't taken** until the
//!   person says so: the value before holds, and the window in front asks. An
//!   agent writes the file as easily as a person does.
//! - The disk is read and written beside the interface, but for the first time:
//!   the first window needs what is in it.

mod disk;
mod keys;
mod marks;
mod words;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::channel::oneshot;
use gpui::{
    App, AppContext as _, Context, Entity, EntityId, EventEmitter, SharedString, Task, Window,
};
use overterm_editor::{Options, Target, VimMemory, Wraps};
use overterm_field::here;
use overterm_platform::Platform;
use overterm_settings::held::banner_lines;
use overterm_settings::history::Writer;
use overterm_settings::schema::{SPECS, spec};
use overterm_settings::store::Store;
use overterm_settings::value::Value;
use overterm_window::{Bell, Corner, Question, Wishes, Workspace};

use disk::{Disk, OWN};
pub use disk::{FILE, KEYS as KEYS_FILE};
pub use keys::Keys;
use marks::About;
pub use marks::{KEYS as MARKS, Marked, Marks};
use words::{Fault, pages};

/// A file that is wrong is read again after so long: whoever writes it may be in
/// the middle of that.
const HALF_WRITTEN: Duration = Duration::from_millis(400);

/// What the settings say now.
#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    /// Each that has a value, the file's or else its default.
    values: BTreeMap<&'static str, Value>,
    /// Those the person set.
    set: BTreeSet<&'static str>,
    /// What the person has to be asked about.
    about: About,
    keys: Keys,
    /// keybindings.json as it was read: what the settings page records keys over.
    keys_text: Option<String>,
    /// settings.json as it was read, a fresh one where there is none: the JSON view's.
    text: String,
    /// What is wrong with the settings, and with the keys.
    faults: [Option<Fault>; 2],
    /// What holds is the person's word, and not what is so where nothing is known.
    is_known: bool,
    /// One of the marks can't be understood, or couldn't and the person hasn't said since
    /// what holds.
    is_unclear: bool,
    /// How many events the history was given: a list on screen reads it again.
    history_added: usize,
}

/// Another value holds for these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed(pub BTreeSet<&'static str>);

/// The keys the person chose are others.
pub struct KeysChanged;

/// The letters of the editor's texts.
#[derive(Clone, Debug, PartialEq)]
pub struct Letters {
    /// None: the app's own.
    pub family: Option<SharedString>,
    pub size: f32,
    /// Times the size.
    pub line_height: f32,
}

/// What comes back when the app is opened again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Restores {
    pub tabs: bool,
    /// What was printed in the shells: at most so many lines of each.
    pub lines: Option<usize>,
}

pub struct Settings {
    /// Another thread may have it for as long as a disk takes: the interface
    /// goes by what is below.
    store: Arc<Mutex<Store<Disk>>>,
    file: PathBuf,
    now: Now,
    reading: Option<Task<()>>,
    _watching: Task<()>,
    /// Those that were said already.
    said: [Option<Fault>; 2],
    asked: Asked,
}

/// The question about what is held.
#[derive(Default)]
struct Asked {
    /// About these. Others are another question.
    about: About,
    page: usize,
    /// The person put it aside: until something else is held, or the app is
    /// started again.
    is_aside: bool,
    /// There while it stands in a window, and which that is.
    stands: Weak<()>,
    stands_in: Option<EntityId>,
}

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Now {
    fn of(store: &Store<Disk>) -> Self {
        let value = |key: &'static str| Some((key, store.value(key)?));
        let keys = || SPECS.iter().map(|spec| spec.key);
        let (own, wrong) = store.files().own();
        // The list doesn't know them, and says so.
        let is_own = |it: &String| OWN.iter().any(|key| it.starts_with(&format!("\"{key}\" ")));
        let problems = store.problems().iter().filter(|it| !is_own(it)).cloned();
        let problems: Vec<String> = problems.chain(wrong).collect();
        marks::note(store);
        let odd = marks::odd(store).into_values().next().map(|(_, why)| Fault::odd_mark(&why));
        let fault = store.files().fault().or(odd).or_else(|| Fault::of(&problems));
        let fault = fault.or_else(|| theme_by_path(store));
        let mut values: BTreeMap<_, _> = keys().filter_map(value).collect();
        let set = keys().filter(|key| store.is_set(key)).collect();
        values.extend(own);
        let (keys, keys_fault, keys_text) = store.files().keys();
        Self {
            values,
            set,
            about: About::of(store),
            faults: [fault, keys_fault],
            keys,
            keys_text,
            text: store.file_text(),
            is_known: store.files().is_known(),
            is_unclear: !store.files().unclear().is_empty(),
            history_added: store.history_added(),
        }
    }
}

fn changed(
    store: &mut Store<Disk>,
    key: &str,
    becomes: impl FnOnce(Option<&Value>) -> Result<Value, String>,
) -> Result<(), String> {
    store.reload();
    let not = |why: &str| Err(format!("{why} Nothing was written."));
    if !store.files().is_whole() {
        return not("settings.json doesn't parse: mend it first.");
    }
    if store.held().contains_key(key) {
        return not("settings.json was changed outside the app: say first whether that holds.");
    }
    let odd = marks::odd(store).remove(key).map(|it| it.1);
    if odd.is_some() || store.files().unclear().contains_key(key) {
        let why = odd.unwrap_or_else(|| "a mark was there that nobody understood".into());
        return not(&format!("In settings.json {why}: settle that first."));
    }
    let value = becomes(store.file_value(key).as_ref())?;
    match store.set(key, Some(value)) {
        true => Ok(()),
        false => not("settings.json couldn't be written."),
    }
}

impl EventEmitter<Changed> for Settings {}
impl EventEmitter<KeysChanged> for Settings {}

impl Settings {
    /// Reads the file, which blocks: once, as the app starts.
    pub fn open(platform: &Platform, cx: &mut App) -> Entity<Self> {
        let disk = Disk::new(platform);
        let (folders, file) = (disk.folders(), disk.file());
        let store = Store::launch(disk);
        cx.new(|cx| Self {
            now: Now::of(&store),
            store: Arc::new(Mutex::new(store)),
            file,
            reading: None,
            _watching: crate::config::watching(folders, cx, Self::reload),
            said: Default::default(),
            asked: Asked::default(),
        })
    }

    /// Reads the file again.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.does(cx, Store::reload);
    }

    /// The person sets one in the app. None: back to its default.
    pub fn set(&mut self, key: &'static str, value: Option<Value>, cx: &mut Context<Self>) {
        self.set_by(key, value, Writer::OVERTERM, cx);
    }

    /// [`Settings::set`], `by` named in the security settings' history.
    pub fn set_by(
        &mut self,
        key: &'static str,
        value: Option<Value>,
        by: Writer,
        cx: &mut Context<Self>,
    ) {
        self.does(cx, move |store| {
            if store.set_by(key, value, by) {
                marks::is_said(store, key);
            }
        });
    }

    /// The security settings' history, read beside the interface.
    pub fn history(&self, cx: &App) -> Task<overterm_settings::history::Reading> {
        let folder = self.file.parent().map(Path::to_owned).unwrap_or_default();
        cx.background_spawn(async move { disk::history(&folder) })
    }

    /// Every one back to its default in one write (Reset Section…).
    pub fn reset(&mut self, keys: Vec<&'static str>, cx: &mut Context<Self>) {
        self.does(cx, move |store| {
            if store.reset(&keys) {
                keys.iter().for_each(|key| marks::is_said(store, key));
            }
        });
    }

    /// Whether somebody else's change of this security setting waits for the person.
    pub fn is_held(&self, key: &str) -> bool {
        self.now.about.held.contains_key(key)
    }

    /// Changes a setting that holds several things by what the file has, all else in it kept,
    /// and tells how that went. Where somebody else's change waits for the person, or a mark
    /// in it can't be understood, that is settled first: this would settle it unseen.
    pub fn change(
        &mut self,
        key: &'static str,
        becomes: impl FnOnce(Option<&Value>) -> Result<Value, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (tells, told) = oneshot::channel();
        self.does(cx, move |store| {
            let _ = tells.send(changed(store, key, becomes));
        });
        told
    }

    /// What a first start sets, in the file before anything goes by it, which blocks.
    /// False when it couldn't be written.
    pub fn set_at_start(
        &mut self,
        key: &'static str,
        value: Value,
        cx: &mut Context<Self>,
    ) -> bool {
        let (is_set, now) = {
            let mut store = lock(&self.store);
            (store.set(key, Some(value)), Now::of(&store))
        };
        self.take(now, cx);
        is_set
    }

    #[cfg(test)]
    pub fn asks_about(&self, key: &str) -> bool {
        self.now.about.held.contains_key(key)
    }

    /// Does something to the store beside the interface, and takes what holds
    /// after it.
    fn does(
        &mut self,
        cx: &mut Context<Self>,
        what: impl FnOnce(&mut Store<Disk>) + Send + 'static,
    ) {
        let (store, before) = (self.store.clone(), self.reading.take());
        self.reading = Some(cx.spawn(async move |this, cx| {
            // One after the other: each ends what it began.
            if let Some(before) = before {
                before.await;
            }
            let of = store.clone();
            let done = cx.background_executor().spawn(async move {
                let mut store = lock(&of);
                what(&mut store);
                Now::of(&store)
            });
            let mut now = done.await;
            if now.faults.iter().flatten().any(|it| it.may_pass) {
                cx.background_executor().timer(HALF_WRITTEN).await;
                let again = cx.background_executor().spawn(async move {
                    let mut store = lock(&store);
                    store.reload();
                    Now::of(&store)
                });
                now = again.await;
            }
            let _ = this.update(cx, |this, cx| this.take(now, cx));
        }));
    }

    fn take(&mut self, mut now: Now, cx: &mut Context<Self>) {
        // It is the first that is read of it, and the person hasn't said yet
        // whether that is theirs.
        if !self.now.is_known && marks::KEYS.iter().any(|key| now.about.held.contains_key(*key)) {
            now.is_known = false;
        }
        let before = std::mem::replace(&mut self.now, now);
        if before == self.now {
            return;
        }
        let differs = |key: &&'static str| before.values.get(key) != self.now.values.get(key);
        let keys = SPECS.iter().map(|spec| spec.key).chain(OWN);
        let changed: BTreeSet<_> = keys.filter(differs).collect();
        if !changed.is_empty() {
            cx.emit(Changed(changed));
        }
        if before.keys != self.now.keys {
            cx.emit(KeysChanged);
        }
        cx.notify();
    }

    // What is asked of them.

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn keys(&self) -> &Keys {
        &self.now.keys
    }

    /// keybindings.json's text as it was last read; None where there is none.
    pub fn keys_text(&self) -> Option<&str> {
        self.now.keys_text.as_deref()
    }

    /// keybindings.json written whole, as the settings page records a key or
    /// saves its JSON view, then read again as any change to it is. Whether it
    /// was written comes back.
    pub fn write_keys(&mut self, text: String, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let (tells, told) = oneshot::channel();
        self.does(cx, move |store| {
            let written = store.files().write_keys(&text);
            if let Err(error) = &written {
                eprintln!("overterm: {} couldn't be written: {error}", disk::KEYS);
            }
            let _ = tells.send(written.is_ok());
        });
        told
    }

    /// settings.json as it was read, a fresh one where there is none.
    pub fn text(&self) -> &str {
        &self.now.text
    }

    /// The JSON view's Save: the text as typed, written even with problems; a
    /// security setting the person's own only where the text changes it.
    pub fn save_text(&mut self, text: String, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let (tells, told) = oneshot::channel();
        self.does(cx, move |store| {
            let _ = tells.send(store.save(&text));
        });
        told
    }

    /// The file's, or else its default. None: there is none, as for a font, or
    /// no such setting.
    pub fn value(&self, key: &str) -> Option<Value> {
        self.now.values.get(key).cloned()
    }

    /// Whether the person set it, in the file.
    pub fn is_set(&self, key: &str) -> bool {
        self.now.set.contains(key)
    }

    pub fn is_on(&self, key: &str) -> bool {
        self.value(key).and_then(|it| it.as_bool()) == Some(true)
    }

    fn number(&self, key: &str) -> f64 {
        self.value(key).and_then(|it| it.as_number()).unwrap_or_default()
    }

    fn word(&self, key: &str) -> String {
        self.value(key).as_ref().and_then(Value::as_str).unwrap_or_default().trim().to_owned()
    }

    /// The four that say what is production.
    pub fn marks(&self) -> Marks {
        if !self.now.is_known || self.now.is_unclear {
            return Marks::NotRead;
        }
        Marks::Read(self.readable_marks())
    }

    /// What can be read of them, whatever else can't. Only for what holds somebody back: it
    /// doesn't say that nothing else is marked.
    pub fn readable_marks(&self) -> Marked {
        Marked::of(|key| self.value(key))
    }

    /// `base` as the person has it, whose servers and Vim's memory are the app's.
    pub fn editor(&self, base: &Options, memory: &VimMemory) -> Options {
        Options {
            vim: self.is_on("editor.vimMode").then(|| memory.clone()),
            relative_line_numbers: self.is_on("editor.relativeLineNumbers"),
            wraps: match &*self.word("editor.softWrap") {
                "none" => Wraps::Never,
                "always" => Wraps::Always,
                _ => Wraps::Prose,
            },
            tab_width: self.number("editor.tabSize") as usize,
            indent_guides: self.is_on("editor.indentGuides"),
            git_marks: self.is_on("editor.gitGutter"),
            servers: base.servers.clone().filter(|_| self.is_on("editor.languageServers")),
            completions: self.is_on("editor.completions"),
            format_on_save: self.is_on("editor.formatOnSave"),
            ..base.clone()
        }
    }

    pub fn letters(&self) -> Letters {
        Letters {
            family: Some(self.word("editor.fontFamily"))
                .filter(|it| !it.is_empty())
                .map(Into::into),
            size: self.number("editor.fontSize") as f32,
            line_height: match &*self.word("editor.lineHeight") {
                "compact" => 1.2,
                "standard" => 1.4,
                _ => 1.618,
            },
        }
    }

    pub fn restores(&self) -> Restores {
        let tabs = self.is_on("general.restoreTabs");
        let prints = tabs && self.is_on("general.restoreScrollback");
        Restores { tabs, lines: prints.then(|| self.lines()) }
    }

    /// How many of a pane's last lines come back with it.
    fn lines(&self) -> usize {
        self.number("general.scrollbackLines") as usize
    }

    pub fn wishes(&self) -> Wishes {
        Wishes {
            asks_always: self.word("general.confirmClose") != "whenRunning",
            grace: Duration::from_secs(self.number("general.closeGrace") as u64),
            lines: self.lines(),
            opens_at_home: self.word("general.newTabDirectory") == "home",
            bell: self.bell(),
            long_command: Duration::from_secs(
                self.number("notifications.longCommandSeconds") as u64
            ),
            dim: self.number("appearance.unfocusedPaneDim") as f32,
        }
    }

    /// Whether less is to move, where the system says `system` of it.
    pub fn reduces_motion(&self, system: Option<bool>) -> bool {
        match &*self.word("accessibility.motion") {
            "reduced" => true,
            "full" => false,
            _ => system == Some(true),
        }
    }

    /// The chrome's contrast and whether its status dots take shapes, where the system says
    /// what `platform` reads of it: as the person set each, else as the system has it.
    pub fn access(&self, platform: &overterm_platform::Platform) -> overterm_window::Access {
        self.access_of(platform.increases_contrast(), platform.differentiates_without_colour())
    }

    pub fn access_of(
        &self,
        contrast: Option<bool>,
        shapes: Option<bool>,
    ) -> overterm_window::Access {
        let high_contrast = match &*self.word("accessibility.contrast") {
            "high" => true,
            "standard" => false,
            _ => contrast == Some(true),
        };
        let always = self.word("accessibility.statusShapes") == "always";
        let shapes =
            overterm_settings::status_dot::differentiate(None, always, shapes == Some(true));
        overterm_window::Access { high_contrast, shapes }
    }

    fn bell(&self) -> Bell {
        let does = self.word("terminal.bell");
        let is = |it: &str| does == it || does == "both";
        Bell { marks: is("mark"), sounds: is("sound") }
    }

    /// Which engine the Docker page asks.
    pub fn docker(&self) -> overterm_docker_page::Wishes {
        overterm_docker_page::Wishes {
            is_on: self.is_on("docker.enabled"),
            endpoint: self.word("docker.endpoint"),
            context: self.word("docker.context"),
            show_all: self.is_on("docker.showAllContainers"),
            engines: self
                .value("docker.engines")
                .and_then(|it| serde_json::from_str::<serde_json::Value>(&it.json()).ok())
                .map(|it| overterm_docker::engines::EngineSettings::all(Some(&it)))
                .unwrap_or_default(),
        }
    }

    /// What the API client sends with.
    pub fn apis(&self) -> overterm_api_page::Wishes {
        let timeout = self.number("api.timeout");
        overterm_api_page::Wishes {
            is_on: self.is_on("api.enabled"),
            discover_servers: self.is_on("api.discoverServers"),
            timeout: if timeout > 0.0 { timeout } else { 30.0 },
            follow_redirects: self.is_on("api.followRedirects"),
            verify_tls: self.is_on("api.verifyTLS"),
        }
    }

    pub fn notes(&self) -> overterm_notes_view::Wishes {
        overterm_notes_view::Wishes {
            is_on: self.is_on("notes.enabled"),
            vault: self.word("notes.vaultPath"),
            keeps: self.is_on("notes.keepChanges"),
            loads: self.is_on("notes.remoteImages"),
            branch_template: self.word("notes.branchTemplate"),
            in_strip: self.is_on("appearance.stripBranchNote"),
        }
    }

    pub fn databases(&self) -> overterm_database_page::Wishes {
        let rows = self.number("database.rowLimit");
        overterm_database_page::Wishes {
            // A whole number of rows, as the schema bounds it.
            row_limit: if rows >= 1.0 { rows as usize } else { 500 },
            confirm: self.is_on("database.confirmDestructive"),
            count: self.is_on("database.countBeforeWrite"),
            discover: self.is_on("database.discover"),
        }
    }

    pub fn activity(&self) -> overterm_activity_page::Wishes {
        let every = self.word("activity.interval").parse().unwrap_or(2);
        overterm_activity_page::Wishes {
            is_on: self.is_on("activity.enabled"),
            everyone: self.is_on("activity.everyone"),
            others: self.is_on("activity.otherListeners"),
            unix: self.is_on("activity.unixSockets"),
            every: Duration::from_secs(every),
        }
    }

    /// What the browser goes by.
    pub fn browser(&self) -> overterm_browser_column::Wishes {
        let engine =
            overterm_browser_column::SearchEngine::from_name(&self.word("browser.searchEngine"));
        let new_page =
            overterm_browser_column::NewPage::from_name(&self.word("browser.newPageAccess"));
        overterm_browser_column::Wishes {
            engine: engine.unwrap_or_default(),
            new_page: new_page.unwrap_or_default(),
            history: self.is_on("browser.enabled") && self.is_on("browser.history"),
            history_days: self.number("browser.historyDays").max(1.0) as i64,
            downloads_ask: self.is_on("browser.downloadsAsk"),
            user_agent: overterm_browser_column::UserAgentChoice::from_name(
                &self.word("browser.userAgent"),
            )
            .unwrap_or_default(),
            // Its own text, untrimmed: the browser reads it as a header line.
            user_agent_custom: self
                .value("browser.userAgentCustom")
                .and_then(|it| it.as_str().map(str::to_owned))
                .unwrap_or_default(),
            shields: self.is_on("browser.enabled") && self.is_on("browser.shields"),
            shields_off: self.list("browser.shieldsOff"),
            agent_hosts: self.list("browser.agentHosts"),
        }
    }

    /// Which links the browser here takes; none while it is off.
    pub fn links(&self) -> overterm_browser::links::Policy {
        use overterm_browser::links::Policy;
        let word = self.word("browser.openLinks");
        let set = Policy::ALL.into_iter().find(|it| it.name() == word);
        if self.is_on("browser.enabled") { set.unwrap_or(Policy::Local) } else { Policy::None }
    }

    fn list(&self, key: &str) -> Vec<String> {
        self.value(key).and_then(|it| it.as_list().map(<[_]>::to_vec)).unwrap_or_default()
    }

    /// The browser's profiles, Default first.
    pub fn browser_profiles(&self) -> Vec<overterm_browser_column::Profile> {
        // Its entries as JSON: the text the settings file holds.
        let entries = self.value("browser.profiles").map(|it| it.json()).unwrap_or_default();
        let entries = serde_json::from_str(&entries).unwrap_or_default();
        overterm_browser_column::profiles(&entries)
    }

    /// Which disk is almost full, and whether the person is told.
    pub fn low_disk(&self) -> overterm_disk_page::Low {
        let is_on = self.is_on("disk.enabled");
        overterm_disk_page::Low {
            line: is_on.then(|| self.number("disk.lowSpaceGB")),
            says: self.is_on("disk.lowSpaceNotifies"),
        }
    }

    pub fn disk(&self) -> overterm_disk_page::Wishes {
        overterm_disk_page::Wishes {
            is_on: self.is_on("disk.enabled"),
            low: self.number("disk.lowSpaceGB"),
            keeps: self.is_on("disk.keptReadings"),
            history: self.is_on("disk.history"),
            docker: overterm_disk_page::Docker {
                is_on: self.is_on("docker.enabled"),
                endpoint: self.word("docker.endpoint"),
                context: self.word("docker.context"),
            },
        }
    }

    /// The clipboard history's, Settings ▸ Clipboard: a key every app needs is no key.
    pub fn clipboard(&self) -> overterm_clipboard::ClipboardOptions {
        let combo = overterm_settings::keys::KeyCombo::parse(&self.word("clipboard.hotkey"));
        let hot_key = combo
            .map(|it| it.text())
            .filter(|it| !overterm_clipboard::ClipboardOptions::refuses_hot_key(it));
        let whole = |key: &str| self.number(key).max(0.0) as i64;
        overterm_clipboard::ClipboardOptions {
            enabled: self.is_on("clipboard.history"),
            hot_key,
            max_items: whole("clipboard.maxItems"),
            retention_days: whole("clipboard.retentionDays"),
            max_image_bytes: (whole("clipboard.maxImageMB") as usize).saturating_mul(1_000_000),
            record_secrets: self.is_on("clipboard.recordSecrets"),
            excluded_apps: overterm_clipboard::ClipboardOptions::apps(
                &self.list("clipboard.excludedApps"),
            ),
        }
    }

    /// What is minded of the agents that end.
    pub fn minds(&self) -> overterm_activity_page::Minds {
        let looks = self.is_on("activity.enabled");
        let tells = looks && self.is_on("activity.leftBehindNotice");
        overterm_activity_page::Minds { looks, tells }
    }

    /// What goes over the person's Ghostty configuration: what they set here of
    /// what it has too.
    pub fn over_ghostty(&self) -> Vec<(String, String)> {
        let set = |key: &str| self.value(key).filter(|_| self.now.set.contains(key));
        let mut lines = Vec::new();
        lines.extend(self.theme().map(|theme| ("theme".to_owned(), theme)));
        for spec in SPECS.iter() {
            let Some((name, value)) = spec.ghostty.zip(set(spec.key)) else { continue };
            let own = ghostty(name, &value).into_iter();
            // The theme is the two settings' together.
            lines.extend(own.filter(|(name, _)| name != "theme"));
        }
        // By itself a picture is as strong and lies as it says here, not as it would in
        // Ghostty: whole, and letters are hard to read on it.
        if !self.word("appearance.backgroundImage").is_empty() {
            for key in ["appearance.backgroundImageOpacity", "appearance.backgroundImageFit"] {
                let own = spec(key).and_then(|it| it.ghostty).zip(self.value(key));
                if let Some((name, value)) = own.filter(|_| !self.now.set.contains(key)) {
                    lines.extend(ghostty(name, &value));
                }
            }
        }
        lines
    }

    /// A theme by its name. One by a path would be any file on this computer, and
    /// a theme's lines may name a program to start.
    fn theme(&self) -> Option<String> {
        let name = |key: &str| {
            let name = self.now.set.contains(key).then(|| self.word(key))?;
            (!name.is_empty() && !is_path(&name)).then_some(name)
        };
        let dark = name("appearance.theme")?;
        let light = name("appearance.themeLight");
        match light.filter(|_| self.is_on("appearance.followSystemAppearance")) {
            Some(light) => Some(format!("light:{light},dark:{dark}")),
            None => Some(dark),
        }
    }

    // What they have to say.

    /// Has a window say what is wrong with the file and ask about what is held,
    /// while it is the one in front.
    pub fn speak_in(settings: &Entity<Self>, window: &mut Window, cx: &mut Context<Workspace>) {
        let own = settings.clone();
        cx.observe_window_activation(window, move |workspace, window, cx| {
            Self::speak(&own, workspace, window, cx);
        })
        .detach();
        here::observe(settings, window, cx, |workspace, settings, window, cx| {
            Self::speak(settings, workspace, window, cx);
        })
        .detach();
        // Once there is a window for it to be in.
        let (own, this) = (settings.clone(), cx.weak_entity());
        window.defer(cx, move |window, cx| {
            let _ = this.update(cx, |it, cx| Self::speak(&own, it, window, cx));
        });
    }

    fn speak(
        settings: &Entity<Self>,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let own = cx.entity_id();
        let has_old = workspace.question().is_some_and(|it| it.title == words::TITLE) && {
            let it = settings.read(cx);
            it.now.about != it.asked.about || it.asked.stands_in != Some(own)
        };
        if has_old {
            workspace.take_question_back(window, cx);
        }
        if !has_old && !window.is_window_active() && overterm_window::windows(cx).len() > 1 {
            return;
        }
        // One at a time: the other at the next occasion.
        let new = settings.update(cx, |it, _| {
            let at = (0..2).find(|at| it.now.faults[*at] != it.said[*at])?;
            it.said[at].clone_from(&it.now.faults[at]);
            Some((at, it.now.faults[at].clone()?))
        });
        if let Some((at, fault)) = new {
            let name = [disk::FILE, disk::KEYS][at];
            let file = settings.read(cx).file().with_file_name(name);
            let corner =
                Corner { title: name.into(), words: fault.words.into(), open: Some("Open".into()) };
            let opens = move |_: &mut Workspace, window: &mut Window, cx: &mut Context<_>| {
                let target = match fault.line {
                    Some(line) => Target::Line { file, line, column: None },
                    None => Target::File(file),
                };
                let here = window.window_handle().downcast();
                cx.defer(move |cx| crate::host::go_to(&target, here, cx));
            };
            workspace.show_corner(corner, opens, window, cx);
        }
        Self::ask(settings, workspace, window, cx);
    }

    /// Asks about what is held, a page of it at a time: only who has seen all of
    /// it can keep it. Whoever changed the file wrote what is said here, and could
    /// put what matters past what is shown.
    fn ask(
        settings: &Entity<Self>,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let own = cx.entity_id();
        let asks = settings.update(cx, |it, _| {
            if it.now.about != it.asked.about {
                it.asked = Asked { about: it.now.about.clone(), ..Asked::default() };
            }
            let asked = &mut it.asked;
            if asked.about.is_empty() || asked.is_aside || asked.stands.upgrade().is_some() {
                return None;
            }
            let mut lines = banner_lines(asked.about.held.values());
            lines.extend(asked.about.gone.lines());
            let pages = pages(&lines);
            let (page, count) = (asked.page.min(pages.len() - 1), pages.len());
            let stands = Rc::new(());
            (asked.stands, asked.stands_in) = (Rc::downgrade(&stands), Some(own));
            Some((asked.about.clone(), pages[page].clone(), page + 1 == count, stands))
        });
        let Some((about, words, is_last, stands)) = asks else { return };
        let answers = [if is_last { words::KEEP } else { words::NEXT }, words::TAKE_BACK];
        let question = Question {
            title: words::TITLE.into(),
            words: words.into(),
            answers: answers.map(Into::into).into(),
        };
        let own = settings.clone();
        workspace.ask_corner(
            question,
            move |workspace, answer, window, cx| {
                drop(stands);
                own.update(cx, |it, cx| match answer {
                    None => it.asked.is_aside = true,
                    Some(0) if !is_last => it.asked.page += 1,
                    Some(0) => it.does(cx, move |store| about.keep(store)),
                    Some(_) => it.does(cx, move |store| about.take_back(store)),
                });
                if answer == Some(0) && !is_last {
                    Self::ask(&own, workspace, window, cx);
                }
            },
            window,
            cx,
        );
    }
}

fn is_path(theme: &str) -> bool {
    theme.contains(['/', '\\', '\n']) || theme.starts_with('~')
}

/// The first of the two themes that isn't a name, and where it stands.
fn theme_by_path(store: &Store<Disk>) -> Option<Fault> {
    let is_one =
        |key: &&str| store.value(key).and_then(|it| it.as_str().map(is_path)) == Some(true);
    let key = ["appearance.theme", "appearance.themeLight"].into_iter().find(is_one)?;
    let text = store.file_text();
    let is_its = |line: &str| {
        let after = line.trim_start().trim_start_matches(['"', '\'']).strip_prefix(key);
        after.is_some_and(|it| !it.starts_with(char::is_alphanumeric))
    };
    Some(Fault::no_theme(key, text.lines().position(is_its).map(|at| at + 1)))
}

/// A setting as Ghostty's lines say it, as the Swift app writes them.
fn ghostty(name: &str, value: &Value) -> Vec<(String, String)> {
    let line = |name: &str, value: String| (name.to_owned(), value);
    let number = value.as_number();
    let whole = |of: fn(i64) -> String| number.map(|it| of(it as i64));
    match name {
        // One family and not one more of a list.
        "font-family" => match value.as_str() {
            Some(family) if !family.is_empty() => {
                vec![line(name, String::new()), line(name, family.to_owned())]
            }
            _ => Vec::new(),
        },
        "font-feature" => match value.as_bool() {
            Some(false) => ["-calt", "-liga", "-dlig"].map(|it| line(name, it.into())).into(),
            _ => Vec::new(),
        },
        "bold-color" => match value.as_bool() {
            Some(true) => vec![line(name, "bright".into())],
            _ => Vec::new(),
        },
        "adjust-cell-height" | "adjust-cell-width" => {
            whole(|it| format!("{it}%")).map(|it| line(name, it)).into_iter().collect()
        }
        "window-padding" => whole(|it| it.to_string())
            .map(|it| ["window-padding-x", "window-padding-y"].map(|name| line(name, it.clone())))
            .into_iter()
            .flatten()
            .collect(),
        "scrollback-limit" => whole(|it| it.saturating_mul(1_000_000).to_string())
            .map(|it| line(name, it))
            .into_iter()
            .collect(),
        // Two settings and the person's own line are one there.
        "shell-integration-features" => Vec::new(),
        _ => match value {
            Value::String(text) if text.is_empty() => Vec::new(),
            Value::String(text) => vec![line(name, text.clone())],
            Value::Entries(_) | Value::List(_) => Vec::new(),
            other => vec![line(name, other.json())],
        },
    }
}

#[cfg(test)]
mod tests;

/// What the settings page asks of the settings: the same store, the page's own
/// edits written in place as any of the app's are.
pub struct Page {
    pub settings: Entity<Settings>,
    /// What the system says of what Accessibility's rows follow.
    pub platform: Platform,
    /// Whose starts Agents' table is made of.
    pub agents: Entity<crate::agents::Agents>,
    /// The person's folder of Ghostty themes; an isolated run's own.
    pub themes: Option<PathBuf>,
    /// Settings ▸ About's version and update.
    pub updates: Entity<crate::updates::Updates>,
    /// Where a theme of the person's goes when deleted; an isolated run's own.
    pub trash: overterm_platform::trash::Trash,
    /// Features' own parts of a section: the browser's Site Permissions.
    pub parts: Vec<(overterm_settings::schema::Section, gpui::AnyView)>,
}

impl overterm_settings_page::Hands for Page {
    fn part(&self, section: overterm_settings::schema::Section, _: &App) -> Option<gpui::AnyView> {
        self.parts.iter().find(|it| it.0 == section).map(|it| it.1.clone())
    }

    fn value(&self, key: &str, cx: &App) -> Option<Value> {
        self.settings.read(cx).value(key)
    }

    fn is_set(&self, key: &str, cx: &App) -> bool {
        self.settings.read(cx).is_set(key)
    }

    fn set(&self, key: &'static str, value: Option<Value>, cx: &mut App) {
        self.settings.update(cx, |it, cx| it.set_by(key, value, Writer::SETTINGS_PAGE, cx));
    }

    fn history(&self, cx: &App) -> Task<overterm_settings::history::Reading> {
        self.settings.read(cx).history(cx)
    }

    fn agents(&self, cx: &App) -> Vec<overterm_settings_page::AgentRow> {
        self.agents.read(cx).table(cx)
    }

    fn follows(&self, key: &str, _: &App) -> Option<bool> {
        match key {
            "accessibility.motion" => self.platform.reduces_motion(),
            "accessibility.contrast" => self.platform.increases_contrast(),
            "accessibility.statusShapes" => self.platform.differentiates_without_colour(),
            _ => None,
        }
    }

    fn is_held(&self, key: &str, cx: &App) -> bool {
        self.settings.read(cx).is_held(key)
    }

    fn reset(&self, keys: Vec<&'static str>, cx: &mut App) {
        self.settings.update(cx, |it, cx| it.reset(keys, cx));
    }

    fn file(&self, which: overterm_settings_page::File, cx: &App) -> PathBuf {
        let file = self.settings.read(cx).file().to_owned();
        match which {
            overterm_settings_page::File::Settings => file,
            overterm_settings_page::File::Keys => file.with_file_name(disk::KEYS),
        }
    }

    fn themes_folder(&self, _: &App) -> Option<PathBuf> {
        self.themes.clone()
    }

    fn trash(&self, path: &Path, _: &App) -> Result<(), String> {
        self.trash.put(path).map(drop).map_err(|it| it.to_string())
    }

    fn text(&self, which: overterm_settings_page::File, cx: &App) -> String {
        let settings = self.settings.read(cx);
        match which {
            overterm_settings_page::File::Settings => settings.text().to_owned(),
            overterm_settings_page::File::Keys => settings
                .keys_text()
                .map_or_else(|| overterm_settings::keybindings::text_of(&[]), str::to_owned),
        }
    }

    fn save(&self, which: overterm_settings_page::File, text: String, cx: &mut App) -> Task<bool> {
        let told = self.settings.update(cx, |it, cx| match which {
            overterm_settings_page::File::Settings => it.save_text(text, cx),
            overterm_settings_page::File::Keys => it.write_keys(text, cx),
        });
        cx.background_executor().spawn(async move { told.await.unwrap_or(false) })
    }

    fn follow(&self, changed: Box<dyn Fn(&mut App)>, cx: &mut App) -> gpui::Subscription {
        let changed = std::rc::Rc::new(changed);
        let again = changed.clone();
        // Anything another value holds for, the keys' file too.
        let settings = cx.observe(&self.settings, move |_, cx| changed(cx));
        let updates = cx.observe(&self.updates, move |_, cx| again(cx));
        gpui::Subscription::join(settings, updates)
    }

    fn about(&self, cx: &App) -> Option<overterm_settings_page::AboutPart> {
        Some(crate::updates::about(&self.updates, cx))
    }
}
