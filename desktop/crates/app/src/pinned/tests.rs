//! A terminal that went to a cluster, open again in the shell that is every system's own
//! here: with a made-up kubeconfig, and nobody who asks a cluster anything.

use std::path::Path;

use gpui::{TestAppContext, WindowHandle};
use overterm_platform::{Folder, Platform};
use overterm_window::Workspace;
use tempfile::TempDir;

use super::*;
use crate::host::{First, workspace};

const CONFIG: &str = "contexts:
- {name: dev, context: {cluster: shop, user: jane}}
- {name: live, context: {cluster: shop, user: jane}}
current-context: live
clusters:
- {name: shop, cluster: {server: 'https://shop.acme.example'}}
users:
- {name: jane, user: {token: ghp_fake}}
";
const SHELL: &str = if cfg!(windows) { "powershell" } else { "/bin/bash" };

struct Rig {
    editing: Editing,
    window: WindowHandle<Workspace>,
    home: PathBuf,
}

/// A test that fails half way leaves none of its programs either: nobody else ends them.
impl Drop for Rig {
    fn drop(&mut self) {
        self.editing.launch.processes.shutdown(Duration::from_millis(200));
    }
}

fn until(cx: &mut TestAppContext, what: &str, mut is_so: impl FnMut(&mut TestAppContext) -> bool) {
    let begun = Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed() < Duration::from_secs(40), "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
}

fn writes(root: &TempDir, config: &str) {
    let platform = Platform::isolated_in(crate::APP, root.path()).unwrap();
    let kube = platform.folders().make(Folder::Home).unwrap().join(".kube");
    std::fs::create_dir_all(&kube).unwrap();
    std::fs::write(kube.join("config"), config).unwrap();
}

impl Rig {
    /// The app as it is started in the home below `root`, with what was left there.
    fn opened(root: &TempDir, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut launch = crate::isolated();
        launch.platform = Platform::isolated_in(crate::APP, root.path()).unwrap();
        launch.shell = Some(SHELL.into());
        let home = launch.platform.folders().make(Folder::Home).unwrap();
        // It sets one of its own, and its prompt is a plain one.
        std::fs::write(home.join(".profile"), "PS1='$ '\nexport KUBECONFIG=/theirs\n").unwrap();
        // Its own modules and no other: to look through all there are takes too long.
        let profile = "$env:PSModulePath = \"$PSHOME\\Modules\"\n\
                       [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false\n\
                       function prompt { '$ > ' }\n$env:KUBECONFIG = '/theirs'\n";
        std::fs::write(home.join("profile.ps1"), profile).unwrap();
        let editing = cx.update(|cx| Editing::isolated_in(launch, cx));
        let left = cx.update(|cx| editing.session.update(cx, |it, cx| it.left(cx)));
        let first = match left.into_iter().next() {
            Some(session) => First::Session(Box::new(session)),
            None => First::Terminal(Some(home.clone())),
        };
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        Self { editing, window, home }
    }

    fn front(&self, cx: &mut TestAppContext) -> Entity<TerminalPane> {
        self.window.update(cx, |it, _, _| it.front_terminal().unwrap().clone()).unwrap()
    }

    /// What its bar says of the cluster, once its shell was told.
    fn settled(&self, cx: &mut TestAppContext) -> String {
        let id = self.front(cx).entity_id();
        let word = |cx: &mut TestAppContext| {
            self.editing.clusters.read_with(cx, |it, _| it.word_of(id)).expect("it is said").word
        };
        until(cx, "it was told", |cx| !word(cx).ends_with("not yet"));
        word(cx).to_string()
    }

    /// What its shell has.
    fn kubeconfig(&self, cx: &mut TestAppContext) -> String {
        let front = self.front(cx);
        until(cx, "a prompt", |cx| front.read_with(cx, |it, _| it.waits_for_a_line())());
        let (making, told) = (self.home.join("making"), self.home.join("told"));
        let (from, to) = (making.display(), told.display());
        let line = if cfg!(windows) {
            format!(
                "[IO.File]::WriteAllText('{from}', $env:KUBECONFIG); [IO.File]::Move('{from}', \
                 '{to}')"
            )
        } else {
            format!("printf %s \"$KUBECONFIG\" > '{from}'; mv '{from}' '{to}'")
        };
        front.update(cx, |it, cx| {
            it.paste_text(&line, cx);
            it.press(ghostty_vt::Key::Enter, ghostty_vt::Modifiers::NONE, cx);
        });
        until(cx, "it says", |_| told.exists());
        let said = std::fs::read_to_string(&told).unwrap();
        std::fs::remove_file(told).unwrap();
        said
    }

    fn quits(self, cx: &mut TestAppContext) {
        cx.update(|cx| self.editing.session.update(cx, |it, cx| it.quits(cx)));
        let _ = self.window.update(cx, |_, window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn the_systems_own_shell_goes_there_again_or_nowhere(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    writes(&root, CONFIG);
    let rig = Rig::opened(&root, cx);
    let pin = SavedPin {
        context: "dev".into(),
        cluster: "shop".into(),
        user: "jane".into(),
        namespace: Some("till".into()),
        display_name: "dev".into(),
        ..SavedPin::default()
    };
    let front = rig.front(cx);
    rig.editing.clusters.update(cx, |it, cx| it.pins(&front, pin, cx));
    rig.quits(cx);

    let rig = Rig::opened(&root, cx);
    assert_eq!(rig.settled(cx), "dev");
    let told = rig.kubeconfig(cx);
    let files: Vec<_> = std::env::split_paths(&told).collect();
    assert_eq!(files.len(), 2, "{told}");
    let own = std::fs::read_to_string(&files[0]).unwrap();
    assert!(own.contains(r#""current-context": "dev""#) && own.contains("till"), "{own}");
    assert!(!own.contains("ghp_fake"), "{own}");
    assert!(files[1].ends_with(Path::new(".kube").join("config")), "{told}");
    rig.quits(cx);

    writes(&root, &CONFIG.replace("name: dev", "name: dev-2"));
    let rig = Rig::opened(&root, cx);
    assert_eq!(rig.settled(cx), "dev — pin lost");
    assert_eq!(rig.kubeconfig(cx), NOWHERE, "and never to the current context");
}
