//! The keys a browser has, heard while it has the keyboard (Swift's
//! `BrowserViewController`'s key equivalents): those of the settings'
//! registry, `browser: true`, or those the person chose for them.

use std::rc::Rc;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, actions};
use overterm_field::chosen;
use overterm_settings::keybindings::{COMMANDS, System, other_keys};

actions!(
    browser,
    [
        NewPage,
        ClosePage,
        ReopenPage,
        OpenLocation,
        Reload,
        ReloadFromOrigin,
        Back,
        Forward,
        Stop,
        NextPage,
        PreviousPage,
        History,
        DeviceMode,
    ]
);

/// The column's own place for its keys, inside the window's.
pub const BROWSER: &str = "OvertermBrowser";

struct Command {
    id: &'static str,
    action: fn() -> Box<dyn Action>,
}

/// Every command of the registry that the column does. The rest of its
/// browser keys (the inspector, the console, Find, Print…) come with what
/// they do.
const ALL: &[Command] = &[
    Command { id: "browser.newPage", action: || Box::new(NewPage) },
    Command { id: "browser.closePage", action: || Box::new(ClosePage) },
    Command { id: "browser.reopenPage", action: || Box::new(ReopenPage) },
    Command { id: "browser.openLocation", action: || Box::new(OpenLocation) },
    Command { id: "browser.reload", action: || Box::new(Reload) },
    Command { id: "browser.reloadFromOrigin", action: || Box::new(ReloadFromOrigin) },
    Command { id: "browser.back", action: || Box::new(Back) },
    Command { id: "browser.forward", action: || Box::new(Forward) },
    Command { id: "browser.stop", action: || Box::new(Stop) },
];

/// The window's commands the column answers while it has the keyboard: the
/// History view is the column's own (Swift's is the rail's Browser panel).
const ALSO: &[Command] = &[
    Command { id: "browser.history", action: || Box::new(History) },
    Command { id: "browser.deviceMode", action: || Box::new(DeviceMode) },
];

/// The registry's key of a command on a system, as GPUI writes it.
pub fn ours(id: &str, system: System) -> Option<String> {
    let key = match system {
        System::Mac => COMMANDS.iter().find(|it| it.id == id)?.key,
        System::Linux => other_keys(id)?.linux,
        System::Windows => other_keys(id)?.windows,
    };
    key.map(|it| it.split(' ').map(|one| one.replace('+', "-")).collect::<Vec<_>>().join(" "))
}

/// The keys of every command. The app calls it again after it has cleared
/// all of them.
pub fn bind_keys(cx: &mut App) {
    let place = KeyBindingContextPredicate::parse(BROWSER).map(Rc::new).expect("a name");
    let mut bindings = Vec::new();
    // Of two on one key the later is asked first: the person's after ours.
    let (chosen, ours_only) =
        ALL.iter().chain(ALSO).partition::<Vec<_>, _>(|it| chosen::is_chosen(it.id, cx));
    for command in ours_only.into_iter().chain(chosen) {
        let default = ours(command.id, System::current());
        for keys in chosen::keys(
            command.id,
            default.as_slice().iter().map(String::as_str).collect::<Vec<_>>().as_slice(),
            cx,
        ) {
            let keys = chosen::heard(&keys, cx);
            match KeyBinding::load(&keys, (command.action)(), Some(place.clone()), true, None, cx) {
                Ok(binding) => bindings.push(binding),
                Err(error) => debug_assert!(false, "{keys}: {error}"),
            }
        }
    }
    cx.bind_keys(bindings);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_the_registrys_and_a_browsers_own() {
        for command in ALL {
            let it = COMMANDS.iter().find(|it| it.id == command.id).expect("in the registry");
            assert!(it.browser, "{} is heard only in the browser", it.id);
        }
        for command in ALSO {
            assert!(COMMANDS.iter().any(|it| it.id == command.id), "{}", command.id);
        }
        assert_eq!(ours("browser.history", System::Mac).as_deref(), Some("cmd-y"));
        assert_eq!(ours("browser.reloadFromOrigin", System::Mac).as_deref(), Some("shift-cmd-r"));
        assert_eq!(ours("browser.back", System::Linux).as_deref(), Some("alt-left"));
        assert_eq!(ours("browser.stop", System::Windows), None);
        assert_eq!(ours("browser.toggle", System::Linux).as_deref(), Some("ctrl-shift-x shift-b"));
    }
}
