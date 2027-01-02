//! What the Device menu asks for before it runs (Swift's Device ▸ Open URL…,
//! Install…, Launch…, Terminate…, Location…): a line typed under the header,
//! checked before it becomes an argument, then one simctl line on the device
//! shown. What it did, or why not, is said in the note line.

use std::path::{Path, PathBuf};

use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Styled as _, Subscription,
    Window, div, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_platform::process::Cancel;
use overterm_simulator::list::Device;
use overterm_simulator::push;
use overterm_simulator::setting::{self, PrivacyAction, PrivacyService, Setting};
use overterm_simulator::simctl::{self, Failure};
use overterm_simulator::verbs::{self, Verb};

use crate::column::Column;

/// One of the menu's lines that needs words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    OpenUrl,
    Install,
    Launch,
    Terminate,
    Location,
    /// The app a push or a privacy change is for, where it names none.
    Bundle,
}

/// What waits on a bundle identifier typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pending {
    Push(PathBuf),
    Privacy(PrivacyAction, PrivacyService),
}

impl Ask {
    pub(crate) const ALL: [Ask; 5] =
        [Ask::OpenUrl, Ask::Install, Ask::Launch, Ask::Terminate, Ask::Location];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Ask::OpenUrl => "Open URL…",
            Ask::Install => "Install App…",
            Ask::Launch => "Launch App…",
            Ask::Terminate => "Terminate App…",
            Ask::Location => "Set Location…",
            Ask::Bundle => "For which app?",
        }
    }

    /// Its name for a scenario: `simulator.ask.<name>`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Ask::OpenUrl => "open-url",
            Ask::Install => "install",
            Ask::Launch => "launch",
            Ask::Terminate => "terminate",
            Ask::Location => "location",
            Ask::Bundle => "bundle",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Ask::OpenUrl => {
                "An address or a deep link: https://…, localhost:3000, myapp://orders/1"
            }
            Ask::Install => "An app built for the simulator: /path/to/Shop.app",
            Ask::Launch | Ask::Terminate | Ask::Bundle => "A bundle identifier: com.example.shop",
            Ask::Location => "Latitude, longitude: 41.0082, 28.9784",
        }
    }

    /// What was typed, as what it runs; why not, where it can't be.
    fn read(self, typed: &str, pending: Option<&Pending>) -> Result<Run, String> {
        match self {
            Ask::Bundle => {
                let bundle = setting::bundle_identifier(typed)
                    .ok_or_else(|| "A bundle identifier looks like com.example.shop.".to_owned())?;
                Ok(Run::Setting(match pending {
                    Some(Pending::Push(file)) => Setting::Push {
                        file: file.to_string_lossy().into_owned(),
                        bundle: Some(bundle),
                    },
                    Some(Pending::Privacy(action, service)) => Setting::Privacy {
                        action: *action,
                        service: *service,
                        bundle: Some(bundle),
                    },
                    None => return Err("Nothing waits on an app any more.".to_owned()),
                }))
            }
            Ask::OpenUrl => verbs::openable_url(typed)
                .map(|url| Run::Verb(Verb::OpenUrl(url)))
                .ok_or_else(|| "That isn't an address simctl can open.".to_owned()),
            Ask::Install => {
                let path = PathBuf::from(typed.trim());
                let is_app = path.extension().is_some_and(|it| it == "app");
                if !path.is_absolute() || !is_app || !path.is_dir() {
                    return Err(
                        "An app is a folder ending in .app, given by its whole path.".to_owned()
                    );
                }
                Ok(Run::Verb(Verb::Install(path.to_string_lossy().into_owned())))
            }
            Ask::Launch | Ask::Terminate => {
                let bundle = setting::bundle_identifier(typed)
                    .ok_or_else(|| "A bundle identifier looks like com.example.shop.".to_owned())?;
                Ok(Run::Verb(if self == Ask::Launch {
                    Verb::Launch(bundle)
                } else {
                    Verb::Terminate(bundle)
                }))
            }
            Ask::Location => {
                let (latitude, longitude) = setting::coordinate(typed).ok_or_else(|| {
                    "Two numbers: a latitude from -90 to 90 and a longitude from -180 to 180."
                        .to_owned()
                })?;
                Ok(Run::Setting(Setting::Location { latitude, longitude }))
            }
        }
    }
}

enum Run {
    Verb(Verb),
    Setting(Setting),
}

/// The line asked for, while it is.
pub(crate) struct Asking {
    pub(crate) ask: Ask,
    pub(crate) field: Entity<Field>,
    pub(crate) why: Option<String>,
    _hearing: Subscription,
}

impl Column {
    /// The line under the header, its words typed there.
    pub(crate) fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| Field::new(ask.hint(), cx));
        let theme = self.theme;
        let launched = self.launched.clone().filter(|_| ask == Ask::Terminate);
        field.update(cx, |it, cx| {
            it.colors = FieldColors {
                text: theme.text,
                dim: theme.text3,
                selection: theme.accent.opacity(0.4),
            };
            if let Some(bundle) = &launched {
                // Terminate names the app launched last.
                it.set_text(bundle, cx);
                it.select_all(cx);
            }
        });
        let hearing =
            here::subscribe(&field, window, cx, |this, _, event, window, cx| match event {
                FieldEvent::Entered(_) => this.take_asked(window, cx),
                FieldEvent::Escaped => {
                    this.asking = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
                _ => {}
            });
        window.focus(&gpui::Focusable::focus_handle(field.read(cx), cx), cx);
        self.asking = Some(Asking { ask, field, why: None, _hearing: hearing });
        cx.notify();
    }

    /// What was typed, run on the device shown, or why not said beside it.
    pub(crate) fn take_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let device = self.shown_device().filter(|it| it.is_booted).cloned();
        let Some(asking) = &mut self.asking else { return };
        let typed = asking.field.read(cx).text().to_owned();
        let run = match asking.ask.read(&typed, self.pending.as_ref()) {
            Ok(run) => run,
            Err(why) => {
                asking.why = Some(why);
                cx.notify();
                return;
            }
        };
        let Some(device) = device else {
            asking.why = Some("No booted device is shown.".to_owned());
            cx.notify();
            return;
        };
        self.asking = None;
        self.pending = None;
        window.focus(&self.focus, cx);
        self.run_asked(run, device, window, cx);
        cx.notify();
    }

    fn run_asked(&mut self, run: Run, device: Device, window: &mut Window, cx: &mut Context<Self>) {
        let Some(simctl) = self.reach.simctl.clone() else { return };
        // plutil reads an installed app's bundle; not in an isolated run.
        let processes = self.reach.live.clone();
        cx.spawn_in(window, async move |this, cx| {
            let udid = device.udid.clone();
            let said = cx
                .background_spawn(async move {
                    let cancel = Cancel::new();
                    match &run {
                        Run::Verb(verb) => {
                            let done = simctl.perform(verb, &udid, &cancel);
                            // An app installed: its bundle, for Launch and Terminate.
                            let installed = match (verb, &done, &processes) {
                                (Verb::Install(app), Ok(()), Some((processes, environment))) => {
                                    simctl::bundle_identifier(
                                        processes,
                                        Path::new(simctl::PLUTIL),
                                        environment.clone(),
                                        Path::new(app),
                                        &cancel,
                                    )
                                }
                                _ => None,
                            };
                            (said_of_verb(verb, &device, done), installed, launched_of(verb))
                        }
                        Run::Setting(setting) => {
                            let done = simctl.apply(setting, &udid, &cancel);
                            (said_of_setting(setting, &device, done), None, None)
                        }
                    }
                })
                .await;
            let (note, installed, launched) = said;
            let _ = this.update(cx, |it, cx| {
                it.note = Some(note);
                if let Some(bundle) = installed.or(launched) {
                    it.launched = Some(bundle);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A `.apns` file of the checkout pushed: read first, its own app or the
    /// one asked for.
    pub(crate) fn push(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let read = std::fs::read(&file).map_err(|error| error.to_string());
        let name = file.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        match read.map(|data| push::target_bundle(&data)) {
            Err(error) => self.note = Some(format!("Couldn't read {name}: {error}")),
            Ok(Err(problem)) => self.note = Some(format!("{name} {}", problem.said())),
            Ok(Ok(Some(_))) => {
                let setting =
                    Setting::Push { file: file.to_string_lossy().into_owned(), bundle: None };
                self.apply(setting, window, cx);
            }
            Ok(Ok(None)) => {
                self.pending = Some(Pending::Push(file));
                self.ask(Ask::Bundle, window, cx);
            }
        }
        cx.notify();
    }

    /// A privacy change: for one app, asked for where the action needs one.
    pub(crate) fn privacy(
        &mut self,
        action: PrivacyAction,
        service: PrivacyService,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action.needs_bundle() {
            self.pending = Some(Pending::Privacy(action, service));
            self.ask(Ask::Bundle, window, cx);
        } else {
            self.apply(Setting::Privacy { action, service, bundle: None }, window, cx);
        }
    }

    pub(crate) fn asking_row(&self) -> Option<impl IntoElement + use<>> {
        let asking = self.asking.as_ref()?;
        let theme = self.theme;
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .px(px(12.0))
                .py(px(6.0))
                .child(div().text_size(px(11.0)).text_color(theme.text2).child(asking.ask.title()))
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(12.0))
                        .child(asking.field.clone()),
                )
                .children(
                    asking.why.clone().map(|why| {
                        div().text_size(px(11.0)).text_color(theme.orange_text).child(why)
                    }),
                ),
        )
    }
}

/// The bundle a Launch named: what Terminate offers next.
fn launched_of(verb: &Verb) -> Option<String> {
    match verb {
        Verb::Launch(bundle) => Some(bundle.clone()),
        _ => None,
    }
}

fn said_of_verb(verb: &Verb, device: &Device, done: Result<(), Failure>) -> String {
    match done {
        Ok(()) => match verb {
            Verb::OpenUrl(url) => format!("{}: opened {url}", device.name),
            Verb::Install(app) => {
                let name = Path::new(app).file_name().map(|it| it.to_string_lossy().into_owned());
                format!("{}: installed {}", device.name, name.unwrap_or_default())
            }
            Verb::Launch(bundle) => format!("{}: launched {bundle}", device.name),
            Verb::Terminate(bundle) => format!("{}: terminated {bundle}", device.name),
        },
        Err(failure) => format!("{}: {}", verb.failure(), setting::first_line(&failure.said())),
    }
}

fn said_of_setting(setting: &Setting, device: &Device, done: Result<(), Failure>) -> String {
    match done {
        Ok(()) => setting.done(&device.name),
        Err(failure) => format!("{}: {}", setting.failure(), setting::first_line(&failure.said())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_checked_before_it_is_an_argument() {
        let push = Pending::Push(PathBuf::from("/w/order.apns"));
        let bundled = Ask::Bundle.read("com.example.shop", Some(&push)).ok();
        assert!(matches!(bundled, Some(Run::Setting(Setting::Push { bundle: Some(_), .. }))));
        assert!(Ask::Bundle.read("com.example.shop", None).is_err());
        let open = Ask::OpenUrl.read("localhost:3000", None).ok();
        assert!(
            matches!(open, Some(Run::Verb(Verb::OpenUrl(url))) if url == "http://localhost:3000")
        );
        assert!(Ask::OpenUrl.read("not an address", None).is_err());
        assert!(Ask::Launch.read("-rf /", None).is_err());
        assert!(matches!(
            Ask::Terminate.read(" com.example.shop ", None),
            Ok(Run::Verb(Verb::Terminate(_)))
        ));
        assert!(Ask::Install.read("Shop.app", None).is_err(), "a whole path");
        assert!(Ask::Location.read("91, 0", None).is_err());
        assert!(matches!(
            Ask::Location.read("41.0082, 28.9784", None),
            Ok(Run::Setting(Setting::Location { .. }))
        ));
    }
}
