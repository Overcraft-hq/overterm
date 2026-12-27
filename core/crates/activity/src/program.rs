//! What a program's path and names say of whose it is: read once a life, not
//! at each reading.

use std::sync::Arc;

use crate::command::Command;
use crate::role::Role;
use crate::text::{file_name, is_inside};

/// The container engines and what holds their ports, by the name of the file.
const ENGINES: [(&str, &str); 23] = [
    ("com.docker.backend", "Docker"),
    ("com.docker.vpnkit", "Docker"),
    ("vpnkit-bridge", "Docker"),
    ("vpnkit", "Docker"),
    ("com.docker.krun", "Docker"),
    ("com.docker.virtualization", "Docker"),
    ("dockerd", "Docker"),
    ("docker-proxy", "Docker"),
    ("containerd", "Docker"),
    ("containerd-shim-runc-v2", "Docker"),
    ("OrbStack Helper", "OrbStack"),
    ("OrbStack", "OrbStack"),
    ("limactl", "Lima"),
    ("colima", "Colima"),
    ("gvproxy", "Podman"),
    ("vfkit", "Podman"),
    ("krunkit", "Podman"),
    ("podman", "Podman"),
    ("conmon", "Podman"),
    ("rootlessport", "Podman"),
    ("slirp4netns", "Podman"),
    ("pasta", "Podman"),
    ("wslrelay", "WSL"),
];

/// The engines' apps: a virtual machine that one is responsible for is the
/// engine's.
const ENGINE_APPS: [(&str, &str); 5] = [
    ("Docker", "Docker"),
    ("Docker Desktop", "Docker"),
    ("OrbStack", "OrbStack"),
    ("Podman Desktop", "Podman"),
    ("Rancher Desktop", "Rancher Desktop"),
];

/// macOS's own programs that people meet, with what they know them as.
const SYSTEM_AGENTS: [(&str, &str); 9] = [
    ("ControlCenter", "AirPlay Receiver (ControlCenter)"),
    ("rapportd", "Continuity (rapportd)"),
    ("Dock", "the Dock"),
    ("Finder", "the Finder"),
    ("SystemUIServer", "the menu bar (SystemUIServer)"),
    ("WindowServer", "the screen (WindowServer)"),
    ("sharingd", "AirDrop (sharingd)"),
    ("mDNSResponder", "Bonjour (mDNSResponder)"),
    ("launchd", "launchd"),
];

/// What people start to go on without its terminal.
const DETACHED: [&str; 11] = [
    "tmux",
    "screen",
    "ssh-agent",
    "gpg-agent",
    "caffeinate",
    "mosh-server",
    "colima",
    "limactl",
    "dtach",
    "abduco",
    "zellij",
];

fn known(list: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    list.iter().find(|(known, _)| *known == name).map(|(_, said)| *said)
}

/// Of the file that holds a container's port.
pub(crate) fn engine_of(program: &str) -> Option<&'static str> {
    known(&ENGINES, program)
}

pub(crate) fn engine_of_app(app: &str) -> Option<&'static str> {
    known(&ENGINE_APPS, app)
}

pub(crate) fn system_agent(name: &str) -> Option<&'static str> {
    known(&SYSTEM_AGENTS, name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Words {
    executable: String,
    /// The outermost `.app` on its path.
    pub app: Option<Arc<str>>,
    /// The `.app` whose own program this is: neither a tool that came in it
    /// nor a framework's.
    pub bundle: Option<String>,
    /// A part of an app that macOS starts for it, or a virtual machine.
    pub is_service: bool,
    pub is_machine: bool,
    /// Another Overterm.
    pub overterm: Option<Arc<str>>,
    pub engine: Option<&'static str>,
    pub system_agent: Option<&'static str>,
    /// In a folder that is macOS's own.
    pub is_system_path: bool,
    /// Started to go on without its terminal.
    pub is_detached: bool,
    /// Its role, not looking at what it listens on.
    pub role: Role,
}

impl Words {
    pub fn of(name: &str, path: Option<&str>, command: Option<&Command>) -> Self {
        let file = path.map(file_name).filter(|file| !file.is_empty());
        let executable = file.unwrap_or(name);
        let executable = executable.strip_suffix(".exe").unwrap_or(executable);
        let command = command.map(Command::text);
        let bundle = path.and_then(app_bundle);
        let is_machine =
            executable.contains("Virtualization") || executable.contains("VirtualMachine");
        let overterm = bundle
            .and_then(app_name)
            .filter(|app| executable == "Overterm" && app.starts_with("Overterm"))
            .map(Arc::from);
        Self {
            app: path.and_then(app_name).map(Arc::from),
            bundle: bundle.map(str::to_owned),
            is_service: path.is_some_and(|path| {
                path.contains(".xpc/") || path.contains("/XPCServices/") || is_machine
            }),
            is_machine,
            overterm,
            engine: known(&ENGINES, executable).or_else(|| known(&ENGINES, name)),
            system_agent: system_agent(executable).or_else(|| system_agent(name)),
            is_system_path: path.is_some_and(|path| {
                ["/System/", "/usr/libexec/", "/usr/sbin/"]
                    .iter()
                    .any(|folder| path.starts_with(folder))
            }),
            is_detached: DETACHED.contains(&executable) || is_emacs_daemon(executable, command),
            role: Role::of(name, command, false),
            executable: executable.to_owned(),
        }
    }

    pub fn executable(&self) -> &str {
        &self.executable
    }

    /// It is an app's own program, and the app isn't one that is built in one
    /// of these checkouts.
    pub fn is_app_outside(&self, checkouts: &[String]) -> bool {
        self.bundle
            .as_deref()
            .is_some_and(|app| !checkouts.iter().any(|checkout| is_inside(app, checkout)))
    }
}

fn is_emacs_daemon(executable: &str, command: Option<&str>) -> bool {
    executable.eq_ignore_ascii_case("emacs")
        && command.is_some_and(|command| {
            command.split(' ').any(|word| {
                word == "--daemon"
                    || ["--daemon=", "--bg-daemon", "--fg-daemon"]
                        .iter()
                        .any(|flag| word.starts_with(flag))
            })
        })
}

/// The name of the outermost `.app` that a path goes through.
pub fn app_name(path: &str) -> Option<&str> {
    path.split('/').find_map(|part| part.strip_suffix(".app").filter(|name| !name.is_empty()))
}

/// The outermost `.app` of a path that is an app's own program:
/// `<name>.app/Contents/MacOS/<file>`, no part of it in a framework, in a
/// toolchain or among what an app brings along.
pub fn app_bundle(path: &str) -> Option<&str> {
    if !path.contains(".app/Contents/MacOS/") {
        return None;
    }
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let [.., app, "Contents", "MacOS", _] = parts.as_slice() else { return None };
    let brought = |pair: &[&str]| matches!(pair, ["Contents", "Developer" | "Resources"]);
    if !app.ends_with(".app")
        || parts.iter().any(|part| part.ends_with(".framework"))
        || parts.windows(2).any(brought)
    {
        return None;
    }
    path.find(".app/").map(|at| &path[..at + 4])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_the_outermost_bundle() {
        let helper =
            "/Applications/Globex.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper";
        assert_eq!(app_name(helper), Some("Globex"));
        assert_eq!(app_bundle(helper), Some("/Applications/Globex.app"));
        assert_eq!(app_name("/usr/bin/perl"), None);
        assert_eq!(app_name("/opt/.app/x"), None);
        for tool in [
            "/Applications/Xcode.app/Contents/Developer/usr/bin/clang",
            "/Applications/Docker.app/Contents/Resources/bin/docker",
            "/opt/Python.framework/Versions/3/Resources/Python.app/Contents/MacOS/Python",
            "/opt/thing.app",
        ] {
            assert_eq!(app_bundle(tool), None, "{tool}");
        }
    }

    #[test]
    fn a_daemon_is_told_from_an_editor() {
        let words = |line: &str| {
            let raw =
                crate::command::RawArguments::new(line.split(' ').map(str::to_owned).collect());
            let command = Command::masked(raw, None, &crate::made::Bullets);
            Words::of("Emacs", Some("/opt/bin/emacs"), Some(&command)).is_detached
        };
        assert!(words("emacs --daemon=x"));
        assert!(!words("emacs notes.txt"));
        assert!(Words::of("tmux: server", Some("/usr/bin/tmux"), None).is_detached);
    }
}
