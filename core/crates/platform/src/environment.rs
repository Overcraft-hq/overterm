//! What a child starts from: the person's variables, or in an isolated run
//! the few a program needs to run at all.
//!
//! The isolated list says what stays, not what goes: any variable may name
//! something of the person's (`KUBECONFIG`, `AWS_PROFILE`, a token, a proxy
//! with a password), and a list of those always misses one.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::folders::{Folder, Folders};
use crate::platform::ISOLATED;
use crate::process::Environment;

/// What stays in an isolated run, each because programs fail or misread
/// without it, and none a way to an account. To add one, say here why it is
/// both.
const KEPT: &[&str] = &[
    // Where programs are. Only names of folders: what they find still looks
    // for its settings in the run's own home.
    "PATH",
    // Which letters and which language: without them UTF-8 is broken up. The
    // LC_ ones are kept by their beginning.
    "LANG", "LANGUAGE", // What the terminal can draw, and the clock on the wall.
    "TERM", "TZ",
    // Who runs it, and the shell a terminal opens. Names, not keys: shells
    // and tools read them before they ask the system, which says the same.
    "USER", "LOGNAME", "SHELL",
];

/// A window's screen: without one no app opens. Wayland's is a name in the
/// person's runtime folder, and X's key a file in their home, so both are
/// made full paths: neither folder is handed on.
#[cfg(target_os = "linux")]
const SYSTEMS_OWN: &[&str] = &["DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY"];

/// The system's own places, the same for every user. Without `SystemRoot` a
/// program can't even open a socket; `PATHEXT` and `ComSpec` are how programs
/// are found and scripts run; tools look for each other in `ProgramFiles`.
#[cfg(windows)]
const SYSTEMS_OWN: &[&str] = &[
    "SystemRoot",
    "windir",
    "SystemDrive",
    "ComSpec",
    "PATHEXT",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "PROCESSOR_ARCHITECTURE",
    "USERNAME",
];

#[cfg(target_os = "macos")]
const SYSTEMS_OWN: &[&str] = &[];

/// How the names begin of what a terminal of Overterm's has in its environment for
/// its agent to reach the app by: the address and the key of that one terminal
/// (`overterm-bridge`).
const WAYS_IN: &[&str] = &["OVERTERM_MCP_", "OVERTERM_HOOK_"];

/// Whether a variable of this name opens a terminal's way into the app that has it.
/// An app that is started from such a terminal has them too, and none of them is its
/// own to hand on.
pub fn is_a_way_in(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    WAYS_IN.iter().any(|start| {
        let head = name.get(..start.len()).unwrap_or_default();
        if cfg!(windows) { head.eq_ignore_ascii_case(start) } else { head == *start }
    })
}

/// The person's own, but for what an Overterm was given that was started from a
/// terminal of another: the switch, since it decides for itself, and that terminal's
/// key. With it the agents in all its panes would speak to the other app, in that
/// terminal's name.
pub(crate) fn persons(start: Environment) -> Environment {
    let mut environment = start.without(ISOLATED);
    environment.retain(|name, _| !is_a_way_in(name));
    environment
}

/// What of `start` an isolated run in `root` hands on, and what it sets.
pub(crate) fn isolated(start: &Environment, folders: &Folders, root: &Path) -> Environment {
    let mut environment = Environment::empty();
    for (name, value) in start.iter() {
        if let Some(name) = kept_as(name) {
            environment.set(name, value);
        }
    }
    #[cfg(target_os = "linux")]
    name_the_screen(start, &mut environment);

    environment.set("HOME", folders.path(Folder::Home));
    environment.set("TMPDIR", folders.path(Folder::Temporary));
    environment.set(ISOLATED, root);
    // Git's settings for the whole computer name the keychain (Apple's and
    // Homebrew's do) or Windows' credential manager: with them `git fetch`
    // logs in as the person, wherever its home is.
    environment.set("GIT_CONFIG_NOSYSTEM", "1");
    if cfg!(windows) {
        environment.set("USERPROFILE", folders.path(Folder::Home));
        environment.set("APPDATA", folders.path(Folder::Settings));
        environment.set("LOCALAPPDATA", folders.path(Folder::Support));
        environment.set("TEMP", folders.path(Folder::Temporary));
        environment.set("TMP", folders.path(Folder::Temporary));
    }
    environment
}

/// The name it stays under, if it stays. Windows doesn't tell `Path` from
/// `PATH`, and gets the list's spelling, which [`Environment::get`] is asked by.
fn kept_as(name: &OsStr) -> Option<OsString> {
    let text = name.to_str()?;
    let is_same =
        |kept: &str| if cfg!(windows) { kept.eq_ignore_ascii_case(text) } else { kept == text };
    if let Some(kept) = KEPT.iter().chain(SYSTEMS_OWN).find(|kept| is_same(kept)) {
        return Some(OsString::from(*kept));
    }
    text.starts_with("LC_").then(|| name.to_owned())
}

#[cfg(target_os = "linux")]
fn name_the_screen(start: &Environment, environment: &mut Environment) {
    if let Some(screen) =
        start.get("WAYLAND_DISPLAY").filter(|screen| Path::new(screen).is_relative())
        && let Some(runtime) = start.get("XDG_RUNTIME_DIR")
    {
        environment.set("WAYLAND_DISPLAY", Path::new(runtime).join(screen));
    }
    if start.get("DISPLAY").is_some()
        && start.get("XAUTHORITY").is_none()
        && let Some(home) = start.get("HOME")
    {
        environment.set("XAUTHORITY", Path::new(home).join(".Xauthority"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::App;

    /// Some of what names a person's things: a cluster, an account, a key.
    const THEIRS: &[&str] = &[
        "KUBECONFIG",
        "DOCKER_HOST",
        "DOCKER_CONFIG",
        "DOCKER_CONTEXT",
        "AWS_PROFILE",
        "AWS_SECRET_ACCESS_KEY",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "CLOUDSDK_CONFIG",
        "AZURE_CONFIG_DIR",
        "ARM_CLIENT_SECRET",
        "TF_CLI_CONFIG_FILE",
        "TF_VAR_password",
        "VAULT_TOKEN",
        "VAULT_ADDR",
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
        "GIT_CONFIG_GLOBAL",
        "GIT_SSH_COMMAND",
        "GIT_DIR",
        "GIT_ASKPASS",
        "ZDOTDIR",
        "BASH_ENV",
        "ENV",
        "https_proxy",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "SSH_AUTH_SOCK",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "PGPASSWORD",
        "DATABASE_URL",
        "NPM_TOKEN",
        "MISE_DATA_DIR",
        "OneDrive",
        "HOMEPATH",
        "SOMETHING_NOBODY_THOUGHT_OF",
        "OVERTERM_MCP_TOKEN",
        "OVERTERM_HOOK_URL",
        // Near a kept one's name.
        "PATH_TO_KEY",
        "USER_TOKEN",
        "TERM_PROGRAM",
    ];

    fn names(environment: &Environment) -> Vec<String> {
        environment.iter().map(|(name, _)| name.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn an_isolated_run_hands_on_nothing_that_names_the_persons() {
        let root = Path::new("/isolated");
        let folders = Folders::under(root, App::OVERTERM);
        let theirs = THEIRS.iter().map(|name| (*name, "/the/persons"));
        let start: Environment = theirs
            .chain([
                ("PATH", "/bin"),
                ("HOME", "/the/persons"),
                ("TMPDIR", "/the/persons"),
                ("LC_ALL", "C"),
            ])
            .chain([
                ("LANG", "C"),
                ("TERM", "xterm"),
                ("USER", "me"),
                ("SHELL", "/bin/zsh"),
                ("TZ", "UTC"),
            ])
            .collect();
        let handed = isolated(&start, &folders, root);
        for (name, value) in handed.iter() {
            assert!(!value.to_string_lossy().contains("persons"), "{name:?}");
        }
        for name in THEIRS {
            assert_eq!(handed.get(name), None, "{name}");
        }
        // All of it, so that whatever is added is looked at.
        let mut expected =
            vec!["GIT_CONFIG_NOSYSTEM", "HOME", "LANG", "LC_ALL", ISOLATED, "PATH", "SHELL"];
        expected.extend(["TERM", "TMPDIR", "TZ", "USER"]);
        if cfg!(windows) {
            expected.extend(["USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP"]);
        }
        expected.sort_unstable();
        assert_eq!(names(&handed), expected);
        assert_eq!(handed.get("PATH"), Some(OsStr::new("/bin")));
        assert_eq!(handed.get(ISOLATED), Some(root.as_os_str()));
    }

    #[test]
    fn the_person_gets_all_of_theirs_but_the_switch() {
        let start: Environment =
            [("KUBECONFIG", "/k"), ("HOME", "/h"), (ISOLATED, "0")].into_iter().collect();
        assert_eq!(names(&persons(start)), ["HOME", "KUBECONFIG"]);
    }

    /// Started from a terminal of Overterm's, by hand or by an agent there.
    #[test]
    fn the_key_of_the_terminal_it_was_started_from_is_not_handed_on() {
        let start: Environment = [
            ("OVERTERM_MCP_CONFIG", "/pane.json"),
            ("OVERTERM_MCP_TOKEN", "made-up"),
            ("OVERTERM_MCP_URL", "http://127.0.0.1:1/pane"),
            ("OVERTERM_HOOK_URL", "http://127.0.0.1:1/pane/hook"),
            // Another's name, and what is only like ours.
            ("CONTEXT7_MCP_TOKEN", "theirs"),
            ("OVERTERM_MCP", "0"),
            ("OVERTERM_DUMP_LAYOUT", "1"),
        ]
        .into_iter()
        .collect();
        let expected = ["CONTEXT7_MCP_TOKEN", "OVERTERM_DUMP_LAYOUT", "OVERTERM_MCP"];
        assert_eq!(names(&persons(start)), expected);
        assert_eq!(is_a_way_in(OsStr::new("overterm_mcp_token")), cfg!(windows));
        assert!(!is_a_way_in(OsStr::new("ÖVERTERM_MCP_TOKEN")) && !is_a_way_in(OsStr::new("")));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_screen_is_named_in_full_without_the_folders_it_is_in() {
        let root = Path::new("/isolated");
        let folders = Folders::under(root, App::OVERTERM);
        let screen =
            |start: &[(&str, &str)]| isolated(&start.iter().copied().collect(), &folders, root);
        let named = screen(&[
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
            ("DISPLAY", ":0"),
            ("HOME", "/home/me"),
        ]);
        assert_eq!(named.get("WAYLAND_DISPLAY"), Some(OsStr::new("/run/user/1000/wayland-0")));
        assert_eq!(named.get("XAUTHORITY"), Some(OsStr::new("/home/me/.Xauthority")));
        assert_eq!(named.get("DISPLAY"), Some(OsStr::new(":0")));
        assert_eq!(named.get("XDG_RUNTIME_DIR"), None);
        let given = screen(&[("WAYLAND_DISPLAY", "/w"), ("DISPLAY", ":0"), ("XAUTHORITY", "/x")]);
        assert_eq!(given.get("WAYLAND_DISPLAY"), Some(OsStr::new("/w")));
        assert_eq!(given.get("XAUTHORITY"), Some(OsStr::new("/x")));
        let none = screen(&[("HOME", "/home/me")]);
        assert_eq!((none.get("XAUTHORITY"), none.get("WAYLAND_DISPLAY")), (None, None));
    }

    #[cfg(windows)]
    #[test]
    fn a_name_is_the_same_in_any_case_and_the_system_is_found() {
        let root = Path::new(r"C:\isolated");
        let folders = Folders::under(root, App::OVERTERM);
        let start =
            [("Path", "p"), ("SYSTEMROOT", "s"), ("kubeconfig", "k"), ("ProgramFiles(x86)", "x")];
        let handed = isolated(&start.into_iter().collect(), &folders, root);
        assert_eq!(handed.get("PATH"), Some(OsStr::new("p")));
        assert_eq!(handed.get("SystemRoot"), Some(OsStr::new("s")));
        assert_eq!(handed.get("ProgramFiles(x86)"), Some(OsStr::new("x")));
        assert!(!names(&handed).iter().any(|name| name.eq_ignore_ascii_case("kubeconfig")));
    }
}
