//! The person's Ghostty configuration: read as the app starts, and again when
//! one of its files changes, the system turns light or dark, or a key asks. The
//! keyboard's layout has a say in it too, and over all of it lies what they set in
//! the app itself (`settings`).

use futures::StreamExt as _;
use futures::channel::mpsc;
use ghostty_config::{
    Action, Appearance, Binding, Keybinds, Loaded, NotApplied, Places, Reader, Theme,
};
use gpui::{
    App, AppContext as _, Context, CursorHideMode, Entity, Subscription, Task, WeakEntity,
    WindowAppearance,
};
use overterm_platform::watch::{Change, Detail, Watch, Watcher};
use overterm_platform::{Folder, Platform};
use overterm_settings::schema::spec;
use overterm_settings::value::Value;
use overterm_terminal::TerminalSettings;
use overterm_window::Access;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::settings::{Changed, Keys, KeysChanged, Settings};

pub struct Configuration {
    reader: Reader,
    /// The keys the person chose in the app itself.
    keys: Keys,
    /// Secure Keyboard Entry by hand, which Ghostty's files don't have.
    is_secure: bool,
    /// The chrome's contrast and status shapes, the system's answer folded in: the app's
    /// own too.
    access: Access,
    platform: Platform,
    loaded: Loaded,
    settings: TerminalSettings,
    appearance: Appearance,
    /// The keyboard's, by the system's name of it.
    layout: String,
    _layouts: Subscription,
    /// The one asked for last: another that is under way is let go of.
    reading: Option<Task<()>>,
    watched: BTreeSet<PathBuf>,
    watching: Option<Task<()>>,
}

/// The key that is the app's wherever the keyboard is, as Ghostty has it.
const QUIT: &str = if cfg!(target_os = "macos") { "cmd+q=quit" } else { "ctrl+shift+q=quit" };

/// The setting that keeps what is typed from other apps, whatever runs.
pub const SECURE: &str = "terminal.secureKeyboardEntry";

/// The settings the chrome's [`Access`] is made of.
const ACCESS: [&str; 2] = ["accessibility.contrast", "accessibility.statusShapes"];

/// What a key can ask for: of the pane it is pressed in, or of its window.
fn performs(action: &Action) -> bool {
    overterm_window::performs(action) || overterm_terminal::performs(action)
}

/// Where the files are. An isolated run has a home of its own, and reads
/// nothing outside it.
pub fn places(platform: &Platform) -> Places {
    let home = platform.folders().path(Folder::Home);
    let environment = platform.environment();
    let set = |name| environment.get(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let mut config_home = set("XDG_CONFIG_HOME");
    if cfg!(windows) {
        // An isolated run's own is beside its home, not in it.
        config_home = config_home.or_else(|| match platform.is_isolated() {
            true => Some(home.join("AppData").join("Local")),
            false => set("LOCALAPPDATA"),
        });
    }
    let mut places = Places::new(home, config_home.as_deref());
    places.within = platform.is_isolated().then(|| home.to_owned());
    places
}

/// On or off, as a person says it in the menu: in their settings from then on.
pub fn toggle_secure_entry(own: &Entity<Settings>, cx: &mut App) {
    own.update(cx, |own, cx| {
        let is_on = own.is_on(SECURE);
        own.set(SECURE, Some(Value::Bool(!is_on)), cx);
    });
}

impl Configuration {
    /// It waits for the disk, for a few small files: the first window needs
    /// what is in them.
    pub fn open(platform: &Platform, own: &Entity<Settings>, cx: &mut App) -> Entity<Self> {
        let all = |binding: &Binding| binding.actions.iter().all(performs);
        let mut reader = Reader::new(places(platform), TerminalSettings::keys(), all);
        lay_over(&mut reader, own.read(cx));
        let appearance = appearance(cx.window_appearance());
        let loaded = reader.read(appearance);
        tell(&loaded.not_applied);
        let layout = cx.keyboard_layout().id().to_owned();
        cx.new(|cx| {
            let this: WeakEntity<Self> = cx.weak_entity();
            let layouts = cx.on_keyboard_layout_change(move |cx| {
                let layout = cx.keyboard_layout().id().to_owned();
                let _ = this.update(cx, |configuration, cx| configuration.types_on(layout, cx));
            });
            let mut configuration = Self {
                settings: TerminalSettings::default(),
                keys: own.read(cx).keys().clone(),
                is_secure: own.read(cx).is_on(SECURE),
                access: own.read(cx).access(platform),
                platform: platform.clone(),
                layout,
                _layouts: layouts,
                reader,
                loaded,
                appearance,
                reading: None,
                watched: BTreeSet::new(),
                watching: None,
            };
            configuration.settings = configuration.made();
            configuration.follow(cx);
            configuration.watch(cx);
            cx.subscribe(own, |configuration, own, _: &KeysChanged, cx| {
                configuration.keys = own.read(cx).keys().clone();
                configuration.settle(cx);
            })
            .detach();
            cx.subscribe(own, |configuration, own, Changed(keys), cx| {
                if keys.contains(SECURE) {
                    configuration.is_secure = own.read(cx).is_on(SECURE);
                    configuration.settle(cx);
                }
                if ACCESS.iter().any(|it| keys.contains(*it)) {
                    configuration.access = own.read(cx).access(&configuration.platform);
                    configuration.settle(cx);
                }
                let is_ghosttys = |key: &&str| spec(key).is_some_and(|it| it.ghostty.is_some());
                if keys.iter().any(is_ghosttys) {
                    lay_over(&mut configuration.reader, own.read(cx));
                    configuration.reload(cx);
                }
            })
            .detach();
            configuration
        })
    }

    /// Whether letters are to be drawn bolder than their font has them.
    pub fn thickens(&self) -> bool {
        self.loaded.config.font_thicken == Some(true)
    }

    pub fn settings(&self) -> &TerminalSettings {
        &self.settings
    }

    /// Whether a key of the app's own is still what it was.
    fn has(&self, line: &str) -> bool {
        let own = Keybinds::of(&[line]);
        self.settings.keybinds.iter().any(|binding| own.iter().any(|own| own == binding))
    }

    pub fn quits(&self) -> bool {
        self.has(QUIT)
    }

    /// The system turned light or dark: only a theme with one of each cares.
    pub fn look(&mut self, now: WindowAppearance, cx: &mut Context<Self>) {
        let now = appearance(now);
        if now != self.appearance {
            self.appearance = now;
            if matches!(self.loaded.config.theme, Some(Theme::Two { .. })) {
                self.reload(cx);
            }
        }
    }

    /// The person chose another keyboard: whether Option is Alt may go by it.
    fn types_on(&mut self, layout: String, cx: &mut Context<Self>) {
        self.layout = layout;
        self.settle(cx);
    }

    fn made(&self) -> TerminalSettings {
        let mut settings = TerminalSettings::of(&self.loaded.config, &self.layout, performs);
        self.keys.over(&mut settings.keybinds, performs);
        settings.secure_input = self.is_secure;
        settings.high_contrast = self.access.high_contrast;
        settings.status_shapes = self.access.shapes;
        settings
    }

    /// Makes the settings again of what was read.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let settings = self.made();
        if settings != self.settings {
            self.settings = settings;
            cx.notify();
        }
    }

    /// Reads it again, beside the interface, and tells who observes it if it
    /// is another.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let (reader, before) = (self.reader.clone(), self.loaded.clone());
        let appearance = self.appearance;
        let read =
            cx.background_executor().spawn(async move { reader.reload(&before, appearance) });
        self.reading = Some(cx.spawn(async move |configuration, cx| {
            let (loaded, changed) = read.await;
            let _ = configuration.update(cx, |configuration, cx| {
                if loaded.not_applied != configuration.loaded.not_applied {
                    tell(&loaded.not_applied);
                }
                configuration.loaded = loaded;
                if !changed.is_empty() {
                    configuration.follow(cx);
                    configuration.settle(cx);
                }
                configuration.watch(cx);
            });
        }));
    }

    /// What is the whole app's rather than a pane's.
    fn follow(&self, cx: &mut Context<Self>) {
        cx.set_cursor_hide_mode(match self.loaded.config.hide_mouse_while_typing {
            Some(true) => CursorHideMode::OnTyping,
            Some(false) | None => CursorHideMode::Never,
        });
    }

    /// Watches the folders its files are in, others once they are others.
    /// Where folders can't be watched, a key or a new start reads it again.
    fn watch(&mut self, cx: &mut Context<Self>) {
        let folders = folders(self.reader.places(), &self.loaded.files);
        if folders == self.watched {
            return;
        }
        self.watched.clone_from(&folders);
        self.watching = Some(watching(folders, cx, Self::reload));
    }
}

/// What the person set in the app has the last word.
fn lay_over(reader: &mut Reader, own: &Settings) {
    reader.over(own.file(), own.over_ghostty());
}

/// Has `changed` hear of a change in one of these folders, and not of what
/// happens below them, for as long as the task is kept. Where folders can't be
/// watched it hears of nothing.
pub fn watching<T: 'static>(
    folders: BTreeSet<PathBuf>,
    cx: &mut Context<T>,
    changed: fn(&mut T, &mut Context<T>),
) -> Task<()> {
    cx.spawn(async move |it, cx| {
        let (tell, mut told) = mpsc::unbounded();
        let start = async move {
            let mut roots = folders.iter().cloned();
            let mut watch = Watch::new(roots.next()?, Detail::Folders);
            for root in roots {
                watch = watch.and(root);
            }
            // Not what is below them, which may be a great deal.
            let wanted = folders.clone();
            let watch = watch.skipping(move |folder| !wanted.contains(folder));
            Watcher::start(watch, move |changes| {
                let ours = changes.iter().any(|change| match change {
                    Change::In(folder) => folders.contains(folder),
                    _ => true,
                });
                if ours {
                    let _ = tell.unbounded_send(());
                }
            })
            .ok()
        };
        let watcher = cx.background_executor().spawn(start).await;
        while watcher.is_some() && told.next().await.is_some() {
            if it.update(cx, changed).is_err() {
                return;
            }
        }
    })
}

fn appearance(appearance: WindowAppearance) -> Appearance {
    match appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
    }
}

/// Each file's own, by its name and by where a link leads. Never home nor what
/// home is in: everything a person does happens there.
fn folders(places: &Places, files: &[PathBuf]) -> BTreeSet<PathBuf> {
    let home = places.home.as_ref().and_then(|home| home.canonicalize().ok());
    let above = files.iter().flat_map(|file| [Some(file.clone()), file.canonicalize().ok()]);
    let above = above.flatten().filter_map(|file| file.parent().map(Path::to_owned));
    let folders = places.folders.iter().cloned().chain(above);
    folders
        .filter_map(|folder| folder.canonicalize().ok())
        .filter(|folder| !home.as_ref().is_some_and(|home| home.starts_with(folder)))
        .collect()
}

/// Until there is a page to show them on. Without their values: `env` has
/// secrets in it.
fn tell(not_applied: &[NotApplied]) {
    for NotApplied { file, line, key, reason, .. } in not_applied {
        let line = line.map(|line| format!(":{line}")).unwrap_or_default();
        let key = if key.is_empty() { String::new() } else { format!("{key}: ") };
        eprintln!("overterm: {}{line}: {key}{reason}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use std::fs;

    fn open(platform: &Platform, cx: &mut TestAppContext) -> Entity<Configuration> {
        cx.update(|cx| {
            let own = Settings::open(platform, cx);
            Configuration::open(platform, &own, cx)
        })
    }

    /// Where this system has it.
    fn write(platform: &Platform, text: &str) -> PathBuf {
        let folder = places(platform).folders.remove(0);
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("config.ghostty");
        fs::write(&file, text).unwrap();
        file
    }

    /// The hard rule: a test or a check of the app never reads the person's.
    #[test]
    fn an_isolated_run_looks_only_in_its_own_home() {
        let platform = Platform::isolated(crate::APP).unwrap();
        let places = places(&platform);
        let home = platform.folders().path(Folder::Home);
        assert_eq!(places.within.as_deref(), Some(home));
        assert_eq!(places.home.as_deref(), Some(home));
        assert!(places.files().count() >= 2);
        for path in places.files().chain(places.themes.clone()) {
            assert!(path.starts_with(home), "{}", path.display());
        }
        let outside = tempfile::NamedTempFile::new().unwrap();
        fs::write(outside.path(), "font-size = 99\n").unwrap();
        write(&platform, &format!("config-file = {}\n", outside.path().display()));
        let loaded =
            Reader::new(places, Keybinds::new(), |_: &Binding| true).read(Appearance::Dark);
        assert_eq!(loaded.config.font_size, None);
        assert_eq!(loaded.not_applied.len(), 1);
    }

    #[gpui::test]
    fn secure_entry_by_hand_is_the_apps_own_setting(cx: &mut TestAppContext) {
        let platform = Platform::isolated(crate::APP).unwrap();
        let own = cx.update(|cx| Settings::open(&platform, cx));
        let configuration = cx.update(|cx| Configuration::open(&platform, &own, cx));
        let is_on =
            |cx: &mut TestAppContext| configuration.read_with(cx, |it, _| it.settings.secure_input);
        assert!(!is_on(cx));
        cx.executor().allow_parking();
        for wanted in [true, false] {
            cx.update(|cx| toggle_secure_entry(&own, cx));
            let begun = std::time::Instant::now();
            while is_on(cx) != wanted {
                assert!(begun.elapsed().as_secs() < 20, "not taken");
                std::thread::sleep(std::time::Duration::from_millis(5));
                cx.run_until_parked();
            }
        }
    }

    #[test]
    fn home_itself_is_not_watched() {
        let platform = Platform::isolated(crate::APP).unwrap();
        let file = write(&platform, "");
        let home = platform.folders().path(Folder::Home).canonicalize().unwrap();
        fs::create_dir(home.join("dotfiles")).unwrap();
        let own = file.parent().unwrap().canonicalize().unwrap();
        let mut files = vec![file, home.join("beside"), home.join("dotfiles/ghostty")];
        for file in &files {
            fs::write(file, "").unwrap();
        }
        files.push("/gone/file".into());
        let watched = folders(&places(&platform), &files);
        assert_eq!(watched, [own, home.join("dotfiles")].into());
    }

    #[gpui::test]
    fn it_is_read_at_the_start_and_again(cx: &mut TestAppContext) {
        // Watching has threads of its own, which a test's clock doesn't know.
        cx.executor().allow_parking();
        let platform = Platform::isolated(crate::APP).unwrap();
        write(&platform, "cursor-style = bar\nkeybind = cmd+q=unbind\n");
        let configuration = open(&platform, cx);
        configuration.read_with(cx, |configuration, _| {
            assert_eq!(configuration.settings().cursor, ghostty_vt::CursorShape::Bar);
            assert_eq!(configuration.quits(), !cfg!(target_os = "macos"));
        });
        write(&platform, "cursor-style = underline\nkeybind = clear\nkeybind = a=reload_config\n");
        configuration.update(cx, Configuration::reload);
        cx.run_until_parked();
        configuration.read_with(cx, |configuration, _| {
            assert_eq!(configuration.settings().cursor, ghostty_vt::CursorShape::Underline);
            assert!(!configuration.quits());
            assert_eq!(configuration.settings().keybinds.iter().count(), 1);
        });
    }

    #[gpui::test]
    fn with_no_file_it_is_ghosttys_and_only_the_persons_lines_are_told_of(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let platform = Platform::isolated(crate::APP).unwrap();
        let named = |configuration: &Configuration, name: &str| {
            let keys = configuration.settings().keybinds.iter();
            keys.filter(|binding| binding.actions[0].name() == name).count()
        };
        let configuration = open(&platform, cx);
        configuration.read_with(cx, |configuration, _| {
            assert!(configuration.quits());
            assert_eq!(configuration.loaded.not_applied, []);
            assert_eq!(named(configuration, "reload_config"), 1);
            assert!(named(configuration, "new_tab") >= 1);
            // What nobody does yet is left to the program.
            assert_eq!(named(configuration, "inspector"), 0);
            assert!(
                TerminalSettings::keys().iter().any(|own| own.actions[0].name() == "inspector")
            );
        });
        write(&platform, "keybind = ctrl+x=inspector:toggle\nkeybind = ctrl+y=select_all\n");
        configuration.update(cx, Configuration::reload);
        cx.run_until_parked();
        configuration.read_with(cx, |configuration, _| {
            let told: Vec<_> =
                configuration.loaded.not_applied.iter().map(|one| one.line).collect();
            assert_eq!(told, [Some(1)]);
            assert_eq!(named(configuration, "select_all"), 2);
        });
    }

    #[gpui::test]
    fn option_follows_the_keyboard_unless_the_person_says(cx: &mut TestAppContext) {
        use ghostty_vt::OptionAsAlt;
        cx.executor().allow_parking();
        let platform = Platform::isolated(crate::APP).unwrap();
        let configuration = open(&platform, cx);
        let on = |layout: &str, cx: &mut TestAppContext| {
            configuration.update(cx, |configuration, cx| {
                configuration.types_on(format!("com.apple.keylayout.{layout}"), cx);
                configuration.settings().option_as_alt
            })
        };
        assert_eq!(on("US", cx), OptionAsAlt::Both);
        assert_eq!(on("German", cx), OptionAsAlt::None);
        assert_eq!(on("USInternational", cx), OptionAsAlt::Both);
        write(&platform, "macos-option-as-alt = left\n");
        configuration.update(cx, Configuration::reload);
        cx.run_until_parked();
        assert_eq!(on("German", cx), OptionAsAlt::Left);
    }
}
