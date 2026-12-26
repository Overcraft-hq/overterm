//! The person's Ghostty configuration: read as the app starts, and again when
//! one of its files changes, the system turns light or dark, or a key asks.

use futures::StreamExt as _;
use futures::channel::mpsc;
use ghostty_config::{
    Action, Appearance, Binding, CloseTab, Keybinds, Loaded, NotApplied, Places, Reader, Theme,
};
use gpui::{App, AppContext as _, Context, CursorHideMode, Entity, Task, WindowAppearance};
use overterm_platform::watch::{Change, Detail, Watch, Watcher};
use overterm_platform::{Folder, Platform};
use overterm_terminal::TerminalSettings;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub struct Configuration {
    reader: Reader,
    loaded: Loaded,
    settings: TerminalSettings,
    appearance: Appearance,
    /// The one asked for last: another that is under way is let go of.
    reading: Option<Task<()>>,
    watched: BTreeSet<PathBuf>,
    watching: Option<Task<()>>,
}

/// The window's and the app's own keys, as lines of the configuration.
const CLOSE: &str =
    if cfg!(target_os = "macos") { "cmd+w=close_window" } else { "ctrl+shift+w=close_window" };
const QUIT: &str = if cfg!(target_os = "macos") { "cmd+q=quit" } else { "ctrl+shift+q=quit" };

/// What the app does of what the pane can't.
fn performs(action: &Action) -> bool {
    let own = matches!(
        action,
        Action::CloseSurface
            | Action::CloseTab(CloseTab::This)
            | Action::CloseWindow
            | Action::Quit
            | Action::ReloadConfig
    );
    own || overterm_terminal::performs(action)
}

/// Where the files are. An isolated run has a home of its own, and reads
/// nothing outside it.
pub fn places(platform: &Platform) -> Places {
    let home = platform.folders().path(Folder::Home);
    let environment = platform.environment();
    let set = |name| environment.get(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let mut config_home = set("XDG_CONFIG_HOME");
    if cfg!(windows) {
        config_home = config_home.or_else(|| set("LOCALAPPDATA"));
    }
    let mut places = Places::new(home, config_home.as_deref());
    places.within = platform.is_isolated().then(|| home.to_owned());
    places
}

impl Configuration {
    /// It waits for the disk, for a few small files: the first window needs
    /// what is in them.
    pub fn open(platform: &Platform, cx: &mut App) -> Entity<Self> {
        let mut keys = TerminalSettings::keys();
        for binding in Keybinds::of(&[CLOSE, QUIT]).iter() {
            keys.bind(binding.clone());
        }
        let all = |binding: &Binding| binding.actions.iter().all(performs);
        let reader = Reader::new(places(platform), keys, all);
        let appearance = appearance(cx.window_appearance());
        let loaded = reader.read(appearance);
        tell(&loaded.not_applied);
        cx.new(|cx| {
            let mut configuration = Self {
                settings: TerminalSettings::of(&loaded.config),
                reader,
                loaded,
                appearance,
                reading: None,
                watched: BTreeSet::new(),
                watching: None,
            };
            configuration.follow(cx);
            configuration.watch(cx);
            configuration
        })
    }

    pub fn settings(&self) -> &TerminalSettings {
        &self.settings
    }

    /// Whether a key of the app's own is still what it was.
    fn has(&self, line: &str) -> bool {
        let own = Keybinds::of(&[line]);
        self.settings.keybinds.iter().any(|binding| own.iter().any(|own| own == binding))
    }

    pub fn closes(&self) -> bool {
        self.has(CLOSE)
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
                    configuration.settings = TerminalSettings::of(&configuration.loaded.config);
                    configuration.follow(cx);
                    cx.notify();
                }
                configuration.watch(cx);
            });
        }));
    }

    /// What is the whole app's rather than a pane's.
    fn follow(&self, cx: &mut Context<Self>) {
        cx.set_cursor_hide_mode(match self.loaded.config.hide_mouse_while_typing {
            Some(true) => CursorHideMode::OnTyping,
            Some(false) => CursorHideMode::Never,
            None => CursorHideMode::default(),
        });
    }

    /// Watches the folders its files are in, others once they are others.
    /// Where folders can't be watched (Windows, for now), a key or a new start
    /// reads it again.
    fn watch(&mut self, cx: &mut Context<Self>) {
        let folders = folders(self.reader.places(), &self.loaded.files);
        if folders == self.watched {
            return;
        }
        self.watched.clone_from(&folders);
        self.watching = Some(cx.spawn(async move |configuration, cx| {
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
                if configuration.update(cx, Self::reload).is_err() {
                    return;
                }
            }
        }));
    }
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

    fn write(platform: &Platform, text: &str) -> PathBuf {
        let folder = platform.folders().path(Folder::Home).join(".config/ghostty");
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

    #[test]
    fn home_itself_is_not_watched() {
        let platform = Platform::isolated(crate::APP).unwrap();
        let file = write(&platform, "");
        let home = platform.folders().path(Folder::Home).canonicalize().unwrap();
        fs::create_dir(home.join("dotfiles")).unwrap();
        let mut files = vec![file, home.join("beside"), home.join("dotfiles/ghostty")];
        for file in &files {
            fs::write(file, "").unwrap();
        }
        files.push("/gone/file".into());
        let watched = folders(&places(&platform), &files);
        assert_eq!(watched, [home.join(".config/ghostty"), home.join("dotfiles")].into());
    }

    #[gpui::test]
    fn it_is_read_at_the_start_and_again(cx: &mut TestAppContext) {
        // Watching has threads of its own, which a test's clock doesn't know.
        cx.executor().allow_parking();
        let platform = Platform::isolated(crate::APP).unwrap();
        write(&platform, "cursor-style = bar\nkeybind = cmd+q=unbind\n");
        let configuration = cx.update(|cx| Configuration::open(&platform, cx));
        configuration.read_with(cx, |configuration, _| {
            assert_eq!(configuration.settings().cursor, ghostty_vt::CursorShape::Bar);
            assert!(configuration.closes());
            assert_eq!(configuration.quits(), !cfg!(target_os = "macos"));
        });
        write(&platform, "cursor-style = underline\nkeybind = clear\nkeybind = a=reload_config\n");
        configuration.update(cx, Configuration::reload);
        cx.run_until_parked();
        configuration.read_with(cx, |configuration, _| {
            assert_eq!(configuration.settings().cursor, ghostty_vt::CursorShape::Underline);
            assert!(!configuration.closes() && !configuration.quits());
            assert_eq!(configuration.settings().keybinds.iter().count(), 1);
        });
    }
}
