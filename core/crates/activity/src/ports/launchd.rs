//! macOS's launchd: the jobs of the user's that it runs, and the sockets it
//! holds for jobs until somebody connects. Read from their property lists;
//! here is what is made of them. Nothing of this is on the other systems.

use std::collections::HashMap;

use serde_json::Value;

use crate::process::{Id, User};
use crate::sockets::Protocol;
use crate::table::Table;
use crate::text::on_one_line;

/// A property list of the user's own jobs: its label and its program, links
/// resolved.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JobFile {
    pub label: String,
    pub program: String,
}

/// A job that runs a process.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Job {
    pub label: String,
}

const BREW: &str = "homebrew.mxcl.";

impl Job {
    /// `XPC_SERVICE_NAME`, as launchd sets it: `0` for what is no job, and
    /// `application.…` for every app.
    pub fn of_service(name: &str) -> Option<Self> {
        let is_none = name.is_empty() || name == "0" || name.starts_with("application.");
        (!is_none).then(|| Self { label: name.to_owned() })
    }

    /// For one whose environment macOS hides: launchd started it, from
    /// exactly this file.
    pub fn of_program(path: &str, parent: u32, files: &[JobFile]) -> Option<Self> {
        let file = files.iter().find(|file| parent == 1 && file.program == path)?;
        Some(Self { label: file.label.clone() })
    }

    /// `homebrew.mxcl.postgresql@16` is Homebrew's `postgresql@16`.
    pub fn formula(&self) -> Option<&str> {
        self.label.strip_prefix(BREW).filter(|formula| !formula.is_empty())
    }

    /// `brew service postgresql@16`, `launchd job com.example.dev`.
    pub fn title(&self) -> String {
        match self.formula() {
            Some(formula) => format!("brew service {formula}"),
            None => format!("launchd job {}", self.label),
        }
    }
}

/// The letters launchd's own labels have. A command is only made with such a
/// one: the file it comes from is anybody's to write.
pub fn is_plain_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 255
        && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._@+-".contains(&byte))
}

/// The job's own process in what `launchctl print` says: a line with one tab
/// before it. Deeper ones are its sockets'.
pub fn job_process(printed: &str) -> Option<u32> {
    let line = printed.lines().find_map(|line| line.strip_prefix("\tpid = "))?;
    line.trim().parse().ok().filter(|pid| *pid > 1)
}

/// The job's process is `holder`, or one above it. The variable alone names
/// no job: a program sets it as it likes, and its children have it too.
pub fn runs(holder: Id, job: Option<u32>, table: &Table) -> bool {
    let Some(job) = job.filter(|pid| *pid > 1) else { return false };
    holder.pid == job
        || table
            .ancestors(holder)
            .take(64)
            .take_while(|process| process.pid() > 1)
            .any(|process| process.pid() == job)
}

/// Whose a job is that launchd holds a socket for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Domain {
    /// Part of macOS, whatever its label begins with: SSH's is
    /// `com.openssh.sshd`.
    MacOs,
    /// The computer's.
    System,
    /// The computer's, loaded for every user.
    EveryUser,
    /// The user's own.
    Mine,
}

/// A socket that launchd holds until somebody connects, and for whom.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HeldSocket {
    pub label: String,
    pub port: u16,
    pub protocol: Protocol,
    pub domain: Domain,
    /// The user's own job that names the same socket: neither is stopped
    /// then.
    pub shared_with: Option<String>,
}

/// One of a property list's `Sockets`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SocketEntry {
    /// `SockServiceName`: a number, or a name of `/etc/services`.
    pub service: String,
    /// `SockType` is `dgram`.
    pub is_datagram: bool,
    /// It has a `SockPathName`: no port.
    pub is_file: bool,
}

/// What a property list says of a job, as JSON: its program, and the sockets
/// that are held for it. Only the job of the user's own files is looked for by
/// its program.
pub fn read_job(
    list: &Value,
    domain: Domain,
    services: &Services,
) -> (Option<JobFile>, Vec<HeldSocket>) {
    let Some(label) = list["Label"].as_str().filter(|label| !label.is_empty()) else {
        return (None, Vec::new());
    };
    let program = list["Program"].as_str().or_else(|| list["ProgramArguments"][0].as_str());
    let program = program.filter(|program| program.starts_with('/'));
    let job =
        program.map(|program| JobFile { label: label.to_owned(), program: program.to_owned() });
    // One of a name, or several.
    let entries =
        list["Sockets"].as_object().into_iter().flatten().flat_map(|(_, entry)| {
            entry.as_array().map_or(std::slice::from_ref(entry), Vec::as_slice)
        });
    let entry = |entry: &Value| {
        let service = &entry["SockServiceName"];
        let service = service
            .as_str()
            .map(str::to_owned)
            .or_else(|| service.as_u64().map(|number| number.to_string()));
        let kind = entry["SockType"].as_str().unwrap_or("");
        SocketEntry {
            service: service.unwrap_or_default(),
            is_datagram: kind.eq_ignore_ascii_case("dgram"),
            is_file: !entry["SockPathName"].is_null(),
        }
    };
    let entries: Vec<_> = entries.map(entry).collect();
    (job, HeldSocket::of(label, &entries, domain, services))
}

/// A port by its name, from `/etc/services`.
#[derive(Debug, Clone, Default)]
pub struct Services(HashMap<(String, Protocol), u16>);

impl Services {
    pub fn read(text: &str) -> Self {
        let mut ports = HashMap::new();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("");
            let mut words = line.split_whitespace();
            let (Some(name), Some(port)) = (words.next(), words.next()) else { continue };
            let Some((port, protocol)) = port.split_once('/') else { continue };
            let Some(port) = port.parse().ok().filter(|port| *port != 0) else { continue };
            let protocol = match protocol {
                "tcp" => Protocol::Tcp,
                "udp" => Protocol::Udp,
                _ => continue,
            };
            for name in [name].into_iter().chain(words) {
                ports.entry((name.to_owned(), protocol)).or_insert(port);
            }
        }
        Self(ports)
    }
}

impl HeldSocket {
    /// Those of one property list. One whose name is no port's is left out.
    pub fn of(
        label: &str,
        entries: &[SocketEntry],
        domain: Domain,
        services: &Services,
    ) -> Vec<Self> {
        let mut found = Vec::new();
        for entry in entries.iter().filter(|entry| !entry.is_file && !label.is_empty()) {
            let protocol = if entry.is_datagram { Protocol::Udp } else { Protocol::Tcp };
            let port = entry
                .service
                .parse()
                .ok()
                .or_else(|| services.0.get(&(entry.service.clone(), protocol)).copied());
            let Some(port) = port.filter(|port| *port != 0) else { continue };
            let socket =
                Self { label: label.to_owned(), port, protocol, domain, shared_with: None };
            if !found.contains(&socket) {
                found.push(socket);
            }
        }
        found
    }

    /// Whom launchd holds `port` for. The user's own file may be old, and is
    /// anybody's to write: another's job that names the socket too goes
    /// first, and says so.
    pub fn on(port: u16, protocol: Protocol, sockets: &[Self]) -> Option<Self> {
        let here = || {
            sockets.iter().filter(move |socket| socket.port == port && socket.protocol == protocol)
        };
        let mine = here().find(|socket| socket.domain == Domain::Mine);
        let Some(theirs) = here().find(|socket| socket.domain != Domain::Mine) else {
            return mine.cloned();
        };
        let shared_with = mine.map(|socket| socket.label.clone());
        Some(Self { shared_with, ..theirs.clone() })
    }

    pub fn is_apple(&self) -> bool {
        self.domain == Domain::MacOs || self.label.starts_with("com.apple.")
    }

    /// `launchd holds :8021 for com.apple.ftp-proxy, part of macOS`.
    pub fn sentence(&self, user: User) -> String {
        let (label, uid) = (&self.label, user.0);
        let held = format!("launchd holds :{} for {}", self.port, on_one_line(label));
        if let Some(mine) = &self.shared_with {
            return format!(
                "{held} or your job {} — both name it, so neither is stopped from here",
                on_one_line(mine)
            );
        }
        let is_plain = is_plain_label(label);
        let unusual = ": its label isn’t one a command can carry safely, so stop it where its \
                       plist is defined";
        let rest = match self.domain {
            Domain::Mine if is_plain => {
                format!(", your own job: its own stop is `launchctl bootout gui/{uid}/{label}`")
            }
            Domain::Mine => format!(", your own job{unusual}"),
            Domain::MacOs | Domain::System if self.is_apple() => {
                ", part of macOS: turned off where macOS sets it (System Settings ▸ General ▸ \
                 Sharing for Remote Login)"
                    .to_owned()
            }
            Domain::System if is_plain => {
                format!(", another’s job: `sudo launchctl bootout system/{label}` stops it")
            }
            Domain::MacOs | Domain::System => format!(", another’s job{unusual}"),
            Domain::EveryUser if self.is_apple() => ", part of macOS".to_owned(),
            Domain::EveryUser => {
                let how = if is_plain {
                    format!(
                        ": `launchctl bootout gui/{uid}/{label}` stops yours, and its plist is \
                         the system’s"
                    )
                } else {
                    unusual.to_owned()
                };
                format!(", an agent loaded for every user from /Library/LaunchAgents{how}")
            }
        };
        held + &rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVICES: &str = "\
ftp-proxy        8021/udp     # FTP proxy
ftp-proxy        8021/tcp     # FTP proxy
ssh              22/tcp   secure-shell
broken line
nothing          0/tcp
odd              99/sctp
";

    fn entry(service: &str) -> SocketEntry {
        SocketEntry { service: service.to_owned(), ..SocketEntry::default() }
    }

    fn held(label: &str, domain: Domain) -> HeldSocket {
        let services = Services::read(SERVICES);
        HeldSocket::of(label, &[entry("ftp-proxy")], domain, &services).remove(0)
    }

    #[test]
    fn a_job_is_named_by_its_variable_or_its_file() {
        assert_eq!(Job::of_service("0"), None);
        assert_eq!(Job::of_service("application.com.example.fake"), None);
        let brew = Job::of_service("homebrew.mxcl.fake-db@16").unwrap();
        assert_eq!(brew.title(), "brew service fake-db@16");
        let files =
            [JobFile { label: "com.example.two".into(), program: "/opt/acme/bin/two".into() }];
        let job = Job::of_program("/opt/acme/bin/two", 1, &files).unwrap();
        assert_eq!(job.title(), "launchd job com.example.two");
        assert_eq!(Job::of_program("/opt/acme/bin/two", 4242, &files), None);
        assert_eq!(Job::of_program("/opt/acme/bin/tw", 1, &files), None);
    }

    #[test]
    fn only_a_plain_label_goes_into_a_command() {
        assert!(is_plain_label("com.acme.fake-db@16_x+1"));
        for label in ["", "com.acme;rm", "com acme", "com.acmé", &"a".repeat(256)] {
            assert!(!is_plain_label(label), "{label}");
        }
        let odd = held("com.acme`x`", Domain::Mine).sentence(User(501));
        assert!(!odd.contains("launchctl"), "{odd}");
        let broken = held("com.acme\nx", Domain::System).sentence(User(501));
        assert!(!broken.contains('\n'), "{broken}");
    }

    #[test]
    fn a_jobs_own_process_is_the_line_with_one_tab() {
        let printed = "gui/501/x = {\n\tactive count = 1\n\t\tpid = 7\n\tpid = 4242\n}";
        assert_eq!(job_process(printed), Some(4242));
        assert_eq!(job_process("\tpid = 1\n"), None);
        assert_eq!(job_process("\tstate = waiting\n"), None);
    }

    #[test]
    fn a_property_lists_sockets_are_its_ports() {
        let services = Services::read(SERVICES);
        let entries = [
            entry("ftp-proxy"),
            SocketEntry { is_datagram: true, ..entry("ftp-proxy") },
            entry("secure-shell"),
            entry("7070"),
            entry("7070"),
            SocketEntry { is_file: true, ..entry("80") },
            entry("unheard-of"),
            entry("0"),
        ];
        let found = HeldSocket::of("com.acme.x", &entries, Domain::System, &services);
        let ports: Vec<(u16, Protocol)> = found.iter().map(|s| (s.port, s.protocol)).collect();
        use Protocol::{Tcp, Udp};
        assert_eq!(ports, [(8021, Tcp), (8021, Udp), (22, Tcp), (7070, Tcp)]);
    }

    #[test]
    fn anothers_job_goes_before_the_users_own() {
        let theirs = held("com.acme.fake-proxy", Domain::System);
        let mine = held("com.globex.mine", Domain::Mine);
        let user = User(501);
        let on = |sockets: &[HeldSocket]| HeldSocket::on(8021, Protocol::Tcp, sockets);
        let both = on(&[mine.clone(), theirs.clone()]).unwrap();
        assert_eq!(both.label, "com.acme.fake-proxy");
        assert!(both.sentence(user).ends_with("so neither is stopped from here"));
        assert!(on(&[mine]).unwrap().sentence(user).contains("bootout gui/501/com.globex.mine"));
        assert!(on(&[theirs]).unwrap().sentence(user).contains("sudo launchctl bootout system/"));
        assert_eq!(on(&[]), None);
        let apple = held("com.apple.ftp-proxy", Domain::System).sentence(user);
        assert!(apple.contains("part of macOS") && !apple.contains('`'), "{apple}");
    }

    #[test]
    fn what_macos_brings_along_is_never_somebody_elses() {
        let ssh = held("com.openssh.sshd", Domain::MacOs).sentence(User(501));
        assert!(ssh.contains("part of macOS") && !ssh.contains("bootout"), "{ssh}");
        let list = serde_json::json!({
            "Label": "com.example.a", "Program": "bin/relative", "Sockets": { "A": [
                { "SockServiceName": "ssh" }, { "SockServiceName": 99_999 }, { "SockPathName": "/a" },
            ] },
        });
        let (job, sockets) = read_job(&list, Domain::Mine, &Services::read(SERVICES));
        assert!(job.is_none() && sockets.len() == 1 && sockets[0].port == 22);
        assert_eq!(read_job(&Value::Null, Domain::Mine, &Services::default()), (None, vec![]));
    }
}
