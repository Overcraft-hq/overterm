//! A made-up folder of the shipped app's, in an isolated run's own place.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use super::*;

/// As on a Mac, where the shipped app is: Windows lets nobody read what is locked.
#[cfg(unix)]
mod histories;

const PREVIEW: App = App::PREVIEW;

struct Stage {
    platform: Platform,
}

impl Stage {
    fn new() -> Self {
        Self { platform: Platform::isolated(PREVIEW).unwrap() }
    }

    fn theirs(&self, what: What) -> PathBuf {
        what.path(&self.platform.folders_of(App::OVERTERM).unwrap())
    }

    fn ours(&self, what: What) -> PathBuf {
        what.path(self.platform.folders())
    }

    /// As the shipped app has them, each with something in it.
    fn filled() -> Self {
        let stage = Self::new();
        let settings = "{\n  // mine\n  \"terminal.fontSize\": 15,\n  \
                        \"terraform.agentWriteGuard\": false,\n}\n";
        let snippet = |it: usize| {
            format!(
                "{{\"id\":\"7F1B1C0E-0000-4000-8000-00000000000{it}\",\"name\":\"s{it}\",\"command\":\"ls\"}}"
            )
        };
        let snippets = (1..=2).map(snippet).collect::<Vec<_>>().join(",");
        stage.write(What::Settings, settings);
        stage.write(What::Keys, "[{ key: 'cmd+k', command: 'palette' }]");
        stage.write(What::Snippets, &format!("[{snippets}]"));
        stage.write(What::Layouts, "[]");
        stage.write(What::Presets, "{\"/r/shop\":[{\"name\":\"Fix\"},{\"name\":\"Docs\"}]}");
        stage.write(What::Setups, "{\"/r/shop\":{\"command\":\"npm ci\"}}");
        stage.write(What::Connections, "{\"connections\":[{\"kind\":\"one of tomorrow\"}]}");
        stage
    }

    fn write(&self, what: What, text: &str) {
        let file = self.theirs(what);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn start(&self) -> Taken {
        Import::new(&self.platform).unwrap().at_start()
    }

    fn stands(&self, what: What) -> Stands {
        Import::new(&self.platform).unwrap().stands(what)
    }
}

/// Every file and folder there: its name, what is in it, and when it was changed.
fn all(folder: &Path) -> Vec<(PathBuf, Option<Vec<u8>>, SystemTime)> {
    let mut all = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for one in fs::read_dir(&folder).unwrap() {
            let path = one.unwrap().path();
            let what = fs::symlink_metadata(&path).unwrap();
            let bytes = what.is_file().then(|| fs::read(&path).unwrap());
            if what.is_dir() {
                folders.push(path.clone());
            }
            all.push((path, bytes, what.modified().unwrap()));
        }
    }
    all.sort();
    all
}

#[test]
fn what_a_person_has_is_there_at_the_first_start() {
    let stage = Stage::filled();
    let taken = stage.start();
    assert_eq!(
        taken.says().unwrap(),
        "Took your settings, keys, 2 snippets, 2 task presets, 1 task setup and 1 connection from \
         Overterm."
    );
    assert_eq!(taken.problems, Vec::<String>::new());
    // What loosens a guard is named, and what is only a taste isn't.
    let lines = taken.lines();
    let guard =
        lines.iter().filter(|it| it.starts_with("What agents may do: ")).collect::<Vec<_>>();
    assert_eq!(guard, ["What agents may do: terraform.agentWriteGuard: now false (was true)"]);
    for what in What::ALL {
        assert_eq!(fs::read(stage.ours(what)).unwrap(), fs::read(stage.theirs(what)).unwrap());
        assert_eq!(stage.stands(what), Stands::Follows, "{what:?}");
    }
    // It is said once.
    let again = stage.start();
    assert_eq!((again.says(), again.lines()), (None, Vec::new()));
}

/// Byte for byte, and no date is another: by a start, by taking again what was
/// changed here, and by one that can write nothing there.
#[test]
fn nothing_is_written_there() {
    let stage = Stage::filled();
    let folder = stage.theirs(What::Settings).parent().unwrap().parent().unwrap().to_owned();
    let before = all(&folder);
    assert!(before.len() >= 5 + 3, "{before:?}");
    stage.start();
    fs::write(stage.ours(What::Settings), "{}").unwrap();
    stage.start();
    Import::new(&stage.platform).unwrap().take_again(What::Settings).unwrap();
    assert_eq!(all(&folder), before);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let is_there = |it: &Path, mode| fs::set_permissions(it, fs::Permissions::from_mode(mode));
        let files: Vec<PathBuf> = before.iter().map(|it| it.0.clone()).chain([folder]).collect();
        files
            .iter()
            .rev()
            .for_each(|it| is_there(it, if it.is_dir() { 0o500 } else { 0o400 }).unwrap());
        let other = Import {
            source: Source::new(stage.platform.folders_of(App::OVERTERM).unwrap()),
            own: Platform::isolated(PREVIEW).unwrap().folders().clone(),
            ledger: BTreeMap::new(),
            is_first: true,
        };
        let mut other = other;
        let taken = other.at_start();
        files.iter().for_each(|it| is_there(it, 0o700).unwrap());
        assert_eq!((taken.files.len(), taken.problems), (What::ALL.len(), Vec::new()));
    }
}

#[test]
fn a_file_follows_until_it_is_changed_here() {
    let stage = Stage::filled();
    stage.start();
    stage.write(What::Settings, "{ \"terminal.fontSize\": 16, \"terraform.agentWriteGuard\": false, \"kubernetes.agentAccess\": false }");
    let taken = stage.start();
    assert_eq!(taken.says().unwrap(), "Took your changed settings from Overterm.");
    // Changed since, it is a change from outside like any other here: held, and
    // asked about there.
    assert_eq!(taken.guards, Vec::<String>::new());

    fs::write(stage.ours(What::Settings), "{ \"terminal.fontSize\": 20 }").unwrap();
    assert_eq!(stage.stands(What::Settings), Stands::Own);
    stage.write(What::Settings, "{ \"terminal.fontSize\": 17 }");
    assert_eq!(stage.start().says(), None);
    assert!(fs::read_to_string(stage.ours(What::Settings)).unwrap().contains("20"));

    // Asked for: theirs is here, and ours beside it.
    let mut import = Import::new(&stage.platform).unwrap();
    assert_eq!(
        import.standing(&Wishes::default()).lines(),
        [
            "Keys, snippets, layouts, task presets, task setups and connections are Overterm's, \
             and follow it until you change them here.",
            "Settings are your own here, and stay as they are.",
        ]
    );
    let aside = import.take_again(What::Settings).unwrap().unwrap();
    let says = What::Settings.is_taken_again(Some(&aside));
    let begins = "Took Overterm's settings. Yours are kept beside them: settings.before-";
    assert!(says.starts_with(begins), "{says}");
    assert!(fs::read_to_string(&aside).unwrap().contains("20"));
    assert!(fs::read_to_string(stage.ours(What::Settings)).unwrap().contains("17"));
    assert_eq!(stage.stands(What::Settings), Stands::Follows);
    // And it follows again.
    stage.write(What::Settings, "{ \"terminal.fontSize\": 18 }");
    assert_eq!(stage.start().files, [(What::Settings, 1)]);
}

/// Removed here, or here before the shipped app's was: a person's own doing.
#[test]
fn what_was_done_here_stays() {
    let stage = Stage::new();
    assert_eq!(
        (stage.start(), stage.stands(What::Keys)),
        (Taken { is_first: true, ..Taken::default() }, Stands::Alone)
    );
    let standing = Import::new(&stage.platform).unwrap().standing(&Wishes::default());
    assert_eq!(standing.lines(), ["Nothing of Overterm's was found."]);
    fs::create_dir_all(stage.ours(What::Keys).parent().unwrap()).unwrap();
    fs::write(stage.ours(What::Keys), "[]").unwrap();
    stage.write(What::Keys, "[{ key: 'cmd+j', command: 'palette' }]");
    stage.write(What::Snippets, "[]");
    // Nothing to speak of is taken, and nothing said.
    let taken = stage.start();
    assert_eq!((taken.files.as_slice(), taken.says()), (&[(What::Snippets, 0)][..], None));
    assert_eq!(fs::read_to_string(stage.ours(What::Keys)).unwrap(), "[]");
    assert_eq!(stage.stands(What::Keys), Stands::Own);
    fs::remove_file(stage.ours(What::Snippets)).unwrap();
    stage.write(
        What::Snippets,
        "[{\"id\":\"7F1B1C0E-0000-4000-8000-000000000001\",\"name\":\"a\",\"command\":\"ls\"}]",
    );
    stage.start();
    assert!(!stage.ours(What::Snippets).exists());
    // What nobody can read any more about the past: nothing here is written over.
    fs::write(stage.platform.folders().path(Folder::Support).join(LEDGER), "{ not").unwrap();
    stage.start();
    assert_eq!(fs::read_to_string(stage.ours(What::Keys)).unwrap(), "[]");
}

#[test]
fn what_is_broken_is_left_and_said() {
    let stage = Stage::filled();
    stage.write(What::Settings, "{ \"terminal.fontSize\": ");
    stage.write(What::Connections, "[]");
    stage.write(What::Presets, "[]");
    fs::remove_file(stage.theirs(What::Keys)).unwrap();
    fs::create_dir(stage.theirs(What::Keys)).unwrap();
    let taken = stage.start();
    assert_eq!(taken.files, [(What::Snippets, 2), (What::Layouts, 0), (What::Setups, 1)]);
    assert_eq!(
        taken.problems,
        [
            "Overterm's settings weren't taken: it isn't what it should be.",
            "Overterm's keys weren't taken: it is no file.",
            "Overterm's task presets weren't taken: it isn't what it should be.",
            "Overterm's connections weren't taken: it isn't what it should be.",
        ]
    );
    assert!(!stage.ours(What::Settings).exists());
    // Whole again, it is taken.
    stage.write(What::Settings, "{ \"terminal.fontSize\": 15 }");
    assert_eq!(stage.start().files, [(What::Settings, 1)]);
}

/// A person's own commands and servers are in them.
#[cfg(unix)]
#[test]
fn nobody_else_can_read_the_copies() {
    use std::os::unix::fs::PermissionsExt as _;
    let stage = Stage::filled();
    stage.start();
    for file in What::ALL.map(|it| stage.ours(it)) {
        assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o077, 0);
    }
}

/// As the shipped app writes it, with much that this one doesn't know.
const SESSION: &str = r#"{
  "selectedIndex": 3, "scrollbackSavedAt": 788000000,
  "groups": [
    { "name": "shop", "color": "blue", "isCollapsed": false, "isStashed": false },
    { "name": "old", "color": "red", "isCollapsed": false, "isStashed": false,
      "restoresOnLaunch": false }
  ],
  "tabs": [
    { "workingDirectory": "/work/shop", "isPinned": true, "scrollback": "a-1", "group": 0 },
    { "workingDirectory": "/work/shop", "isPinned": false, "customTitle": "prod",
      "kubeContext": { "context": "prod-eu", "namespace": "shop" } },
    { "workingDirectory": "/work/old", "isPinned": false, "group": 1 },
    { "workingDirectory": "/work/api", "isPinned": false, "agent": "claude",
      "paneAgents": [{ "agent": "claude", "session": "7F1B" }, null],
      "focusedPane": 1, "panes": { "split": { "axis": "vertical", "ratio": 0.5,
        "first": { "pane": { "directory": "/work/api", "scrollback": "b-1" } },
        "second": { "pane": { "directory": "/work/web" } } } } }
  ],
  "otherWindows": [
    { "selectedIndex": 0, "tabs": [
      { "workingDirectory": "/work", "isPinned": false, "panes": { "pane": {} },
        "paneKubeContexts": [null, { "context": "dev" }] } ] },
    { "tabs": [{ "workingDirectory": "/docs", "isPinned": false }] }
  ]
}"#;

#[test]
fn the_shipped_apps_tabs_are_opened_with_new_shells() {
    let stage = Stage::filled();
    let tabs = |stage: &Stage| Import::new(&stage.platform).unwrap().tabs();
    assert_eq!(tabs(&stage), Ok(None));
    let file = stage.theirs(What::Snippets).with_file_name("session.json");
    fs::write(&file, SESSION).unwrap();
    let found = tabs(&stage).unwrap().unwrap();
    // The window whose one tab was of a cluster doesn't come at all.
    assert_eq!((found.windows.len(), found.left_out), (2, 2));
    let first = &found.windows[0];
    let folders: Vec<&str> = first
        .tabs
        .iter()
        .map(|it| it.working_directory.as_ref().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(folders, ["/work/shop", "/work/old", "/work/api"]);
    // The one in front is the same one, and an island is still its own.
    assert_eq!((first.selected_index, first.tabs[0].group), (Some(2), Some(0)));
    assert!(first.tabs[2].panes.is_some() && first.tabs[2].focused_pane == Some(1));
    // Nothing of what was printed, nor of a conversation, is asked for here.
    let said = serde_json::to_string(&found.windows).unwrap();
    assert!(!said.contains("a-1") && !said.contains("b-1") && !said.contains("7F1B"), "{said}");
    assert_eq!(
        found.says(),
        "Opened Overterm's 3 tabs here, each with a new shell. 2 tabs of clusters stay there."
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), SESSION);
    fs::write(&file, "[]").unwrap();
    assert!(tabs(&stage).unwrap_err().contains("isn't what it should be"));
}
