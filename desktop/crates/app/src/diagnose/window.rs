//! The app's window with its tabs, in the system's own window: what a picture
//! drawn without one can't show.

use std::fmt::Write as _;
use std::path::PathBuf;

use gpui::{AsyncApp, WindowHandle, WindowKind, WindowOptions, prelude::*};
use overterm_platform::Folder;
use overterm_window::{ShowPanel, Workspace};

use super::{Diagnosis, Result, pause};
use crate::config::Configuration;
use crate::editing::Editing;
use crate::host::{First, window_options, workspace};
use crate::settings::Settings;

/// As a shell of the person's says it, for the tabs to have something in them.
const SAID: [&[u8]; 4] = [
    b"\x1b]2;shop\x07\x1b[32m~/work/shop\x1b[0m $ make\r\nok\r\n\x1b[32m~/work/shop\x1b[0m $ ",
    b"\x1b]2;server\x07\x1b]9;4;1;60\x07listening\r\n",
    b"\x1b]2;tests\x07\x1b]9;4;2;0\x07failed: 2\r\n",
    b"\x1b]2;agent\x07\x1b]9;May I run the tests?\x07",
];

impl Diagnosis {
    /// The app's window as it opens it, but behind what is in front.
    pub(super) async fn open_window(
        &self,
        size: (f32, f32),
        first: First,
        cx: &mut AsyncApp,
    ) -> Result<WindowHandle<Workspace>> {
        let options = Self::options(size, WindowKind::Normal, cx);
        let (launch, servers) = (self.launch.clone(), self.servers.clone());
        let opened = cx.update(|cx| {
            let settings = Settings::open(&launch.platform, cx);
            let configuration = Configuration::open(&launch.platform, &settings, cx);
            crate::bind_keys(&settings, &configuration, cx);
            let editing = Editing::new(launch, settings, configuration, &servers, cx);
            let own = window_options(&Default::default(), cx);
            let options = WindowOptions {
                titlebar: own.titlebar,
                app_owns_titlebar_drag: own.app_owns_titlebar_drag,
                window_decorations: own.window_decorations,
                ..options
            };
            cx.open_window(options, move |window, cx| {
                crate::appearance::true_colors(window);
                cx.new(|cx| workspace(&editing, first, window, cx))
            })
        });
        opened.await.map_err(|error| error.to_string())
    }

    pub(super) async fn window(&self, cx: &mut AsyncApp) -> Result<()> {
        let checkout = self.checkout().map_err(|error| error.to_string())?;
        let first = First::Terminal(Some(checkout.clone()));
        let window = self.open_window((1100., 640.), first, cx).await?;
        let update = |cx: &mut AsyncApp, tabs: &[&'static [u8]]| {
            let tabs = tabs.to_vec();
            window
                .update(cx, |workspace, window, cx| {
                    for said in tabs {
                        workspace.new_tab(window, cx);
                        let terminal = workspace.front_terminal().cloned();
                        if let Some(terminal) = terminal {
                            terminal.update(cx, |pane, cx| pane.feed(said, window, cx));
                        }
                    }
                })
                .map_err(|error| error.to_string())
        };
        pause(cx, 1500).await;
        update(cx, &SAID)?;
        pause(cx, 1500).await;
        self.window_picture(window, "window", cx).await?;
        window
            .update(cx, |workspace, window, cx| {
                workspace.open_file(&checkout.join("src/main.rs"), window, cx);
            })
            .map_err(|error| error.to_string())?;
        pause(cx, 1500).await;
        self.window_picture(window, "window-file", cx).await?;
        // Each page and panel, for whoever joined them: the run's own home has no cluster and
        // no terraform, and Activity shows what runs on this computer.
        for panel in crate::host::PANELS {
            window
                .update(cx, |_, window, cx| {
                    window.dispatch_action(Box::new(ShowPanel(panel.id)), cx);
                })
                .map_err(|error| error.to_string())?;
            pause(cx, 3000).await;
            self.window_picture(window, &format!("window-{}", panel.id), cx).await?;
        }
        let mut report = String::new();
        let lights = window
            .update(cx, |_, window, _| crate::appearance::lights(window))
            .map_err(|error| error.to_string())?;
        for (name, place) in lights {
            let _ = writeln!(report, "{name}: {place:?}");
        }
        print!("{report}");
        self.write("window.txt", &report)?;
        let _ = window.update(cx, |_, window, _| window.remove_window());
        Ok(())
    }

    /// A folder of someone's work, in this run's own home.
    fn checkout(&self) -> std::io::Result<PathBuf> {
        let top = self.launch.platform.folders().path(Folder::Home).join("work/shop");
        for (file, text) in [
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("Cargo.toml", "[package]\nname = \"shop\"\n"),
            ("README.md", "# Shop\n"),
            ("docs/guide.md", "# How to sell\n"),
            ("src/cart/mod.rs", "pub struct Cart;\n"),
            ("src/main.rs", "mod cart;\n\nfn main() {\n    println!(\"open\");\n}\n"),
            ("tests/cart.rs", "#[test]\nfn it_is_empty() {}\n"),
        ] {
            let file = top.join(file);
            std::fs::create_dir_all(file.parent().unwrap_or(&top))?;
            std::fs::write(file, text)?;
        }
        Ok(top)
    }

    pub(super) async fn window_picture(
        &self,
        shown: WindowHandle<Workspace>,
        name: &str,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        for _ in 0..2 {
            let _ = gpui::AnyWindowHandle::from(shown).update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            pause(cx, 200).await;
        }
        let taken = shown.update(cx, |_, window, _| window.render_to_image());
        if let Ok(Ok(image)) = taken {
            let file = self.folder.join(format!("{name}.png"));
            return image.save(&file).map_err(|error| error.to_string());
        }
        // GPUI can't on Linux: the screen has to be taken from outside.
        self.write("showing", name)?;
        pause(cx, 2500).await;
        Ok(())
    }
}
