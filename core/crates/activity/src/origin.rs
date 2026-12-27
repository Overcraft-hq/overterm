//! Which run of Overterm started a process: said by names in its environment,
//! or, for a program whose environment nobody may read, by paths in its
//! command line. None of it is a secret.

use std::fmt;
use std::str::FromStr;

use crate::process::Id;

/// The names that are read of an environment. No other entry of it ever
/// becomes a text: `OVERTERM_MCP_TOKEN`, which a pane has too, is a secret.
pub const NAMES: [&str; 4] =
    ["OVERTERM_TAB_ID", "OVERTERM_RUN", "OVERTERM_HELPER", "XPC_SERVICE_NAME"];

/// What Windows is told of an environment that one of Cygwin's programs gives
/// to another.
#[cfg(any(windows, test))]
const CYGWINS: [&str; 5] = ["PATH", "MSYSTEM", "SYSTEMDRIVE", "SYSTEMROOT", "WINDIR"];

/// No value of these is longer.
const LONGEST: usize = 512;

/// What [`NAMES`] say of a process.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Markers {
    /// The pane it was started in.
    pub tab: Option<String>,
    /// The run of Overterm that did.
    pub run: Option<String>,
    /// Which of Overterm's own programs it is.
    pub helper: Option<String>,
    /// The job of launchd's it is, or was started by. macOS only.
    pub service: Option<String>,
}

impl Markers {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// From an environment as the system keeps it, `NAME=value` with a NUL
    /// after each. An empty entry ends it.
    pub fn read(mut environment: &[u8]) -> Self {
        let mut found = Self::default();
        while !environment.is_empty() && environment[0] != 0 {
            let end = environment.iter().position(|byte| *byte == 0).unwrap_or(environment.len());
            let (entry, rest) = environment.split_at(end);
            environment = rest.get(1..).unwrap_or(&[]);
            // The four begin with one of these.
            if !matches!(entry[0], b'O' | b'X') {
                continue;
            }
            for (name, value) in NAMES.iter().zip(found.values()) {
                let after = entry.strip_prefix(name.as_bytes());
                let Some(said) = after.and_then(|after| after.strip_prefix(b"=")) else { continue };
                if value.is_none() && said.len() <= LONGEST {
                    *value = Some(String::from_utf8_lossy(said).into_owned());
                }
                break;
            }
        }
        found
    }

    /// The same of Windows' two bytes to a letter. No other entry is even made
    /// a text.
    ///
    /// `None` if it doesn't say: Git's programs, which are built on Cygwin,
    /// hand their environment to each other in a way of their own, and all that
    /// Windows has of one is [`CYGWINS`]. Its marks, if it has any, aren't seen.
    #[cfg(any(windows, test))]
    pub(crate) fn read_wide(environment: &[u16]) -> Option<Self> {
        let mut found = Self::default();
        let mut says = false;
        let is = |entry: &[u16], name: &str| {
            let same = |(byte, unit): (u8, &u16)| {
                u8::try_from(*unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&byte))
            };
            entry.get(name.len()) == Some(&u16::from(b'=')) && name.bytes().zip(entry).all(same)
        };
        for entry in environment.split(|unit| *unit == 0).take_while(|entry| !entry.is_empty()) {
            says = says || !CYGWINS.iter().any(|name| is(entry, name));
            for (name, value) in NAMES.iter().zip(found.values()) {
                if !is(entry, name) {
                    continue;
                }
                let said = &entry[name.len() + 1..];
                if value.is_none() && said.len() <= LONGEST {
                    *value = Some(String::from_utf16_lossy(said));
                }
                break;
            }
        }
        says.then_some(found)
    }

    fn values(&mut self) -> [&mut Option<String>; 4] {
        [&mut self.tab, &mut self.run, &mut self.helper, &mut self.service]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunKind {
    Release,
    Dev,
    /// A test's: what it leaves is a test's, never the app's.
    Isolated,
}

/// One run of Overterm. Its text, `<kind>.<pid>.<start>`, is what
/// `OVERTERM_RUN` holds in every pane and every program it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Run {
    pub kind: RunKind,
    pub id: Id,
}

impl Run {
    /// What everything in a pane gets in its environment. `tag`: a name that no
    /// other pane has had, of this run or another.
    pub fn in_pane(&self, tag: &str) -> [(&'static str, String); 2] {
        [(NAMES[0], tag.to_owned()), (NAMES[1], self.to_string())]
    }

    /// What a program that Overterm starts for itself gets in its environment,
    /// in place of what it would inherit from another's pane.
    pub fn markers(&self, helper: &str) -> [(&'static str, String); 2] {
        [(NAMES[1], self.to_string()), (NAMES[2], helper.to_owned())]
    }
}

impl fmt::Display for Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            RunKind::Release => "release",
            RunKind::Dev => "dev",
            RunKind::Isolated => "isolated",
        };
        write!(f, "{kind}.{}.{}", self.id.pid, self.id.start)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotARun;

impl FromStr for Run {
    type Err = NotARun;

    fn from_str(text: &str) -> Result<Self, NotARun> {
        let mut parts = text.split('.');
        let (Some(kind), Some(pid), Some(start), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(NotARun);
        };
        let kind = match kind {
            "release" => RunKind::Release,
            "dev" => RunKind::Dev,
            "isolated" => RunKind::Isolated,
            _ => return Err(NotARun),
        };
        Ok(Self { kind, id: id(pid, start.parse().ok()).ok_or(NotARun)? })
    }
}

fn id(pid: &str, start: Option<u64>) -> Option<Id> {
    let pid = pid.parse::<i32>().ok().filter(|pid| *pid > 0)?;
    Some(Id::new(pid.cast_unsigned(), start?))
}

/// A run named in a command line, by the paths Overterm gives its programs.
/// Each has the run's number and its start, so a later run with the same
/// number isn't taken for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sign {
    Run(Id),
    /// A test's folder.
    Test,
}

const KUBE: &str = "ot-kube-";
const DOCKER: &str = "ot-docker-";
const TUNNEL: &str = "ot-run-";
const SCRATCH: &str = "overterm-e2e-";

/// `ot-kube-<user>-<pid>-<start>`: the folder of a `kubectl proxy`'s socket.
pub fn kube_folder(user: u32, run: Id) -> String {
    format!("{KUBE}{user}-{}-{}", run.pid, base36(run.start))
}

/// `ot-docker-<pid>-<start>-<key>.sock`: the near end of a forwarded engine.
pub fn docker_socket(run: Id, key: &str) -> String {
    format!("{DOCKER}{}-{}-{key}.sock", run.pid, base36(run.start))
}

/// `ot-run-<pid>-<start>`: the folder in the path a database's ssh is given,
/// with `db-…` after it.
pub fn tunnel_folder(run: Id) -> String {
    format!("{TUNNEL}{}-{}", run.pid, base36(run.start))
}

impl Sign {
    /// Every sign in a command line. They are paths, which masking leaves.
    pub fn all_in(command: &str) -> Vec<Self> {
        if !command.contains("ot-") && !command.contains(SCRATCH) {
            return Vec::new();
        }
        let named = |pid: &str, start: &str| id(pid, from_base36(start)).map(Self::Run);
        let until = |text: &'_ str, ends: &[char]| text.find(ends).unwrap_or(text.len());
        let mut found = Vec::new();
        for (in_path, rest) in after_each(command, KUBE) {
            let folder = &rest[..until(rest, &['/'])];
            if let (true, [user, pid, start]) = (in_path, parts(folder).as_slice())
                && user.parse::<u32>().is_ok()
            {
                found.extend(named(pid, start));
            }
        }
        for (_, rest) in after_each(command, DOCKER) {
            let name = rest[..until(rest, &['/', ':', ' '])].strip_suffix(".sock");
            if let [pid, start, _] = parts(name.unwrap_or("")).as_slice() {
                found.extend(named(pid, start));
            }
        }
        for (in_path, rest) in after_each(command, TUNNEL) {
            let (folder, after) = rest.split_at(until(rest, &['/']));
            if let (true, true, [pid, start]) =
                (in_path, after.starts_with("/db-"), parts(folder).as_slice())
            {
                found.extend(named(pid, start));
            }
        }
        for (in_path, rest) in after_each(command, SCRATCH) {
            if in_path && is_uuid(&rest[..until(rest, &['/', ' ', '\''])]) {
                found.push(Self::Test);
            }
        }
        found
    }
}

/// What follows each `needle`, and whether a `/` stands before it.
fn after_each<'a>(text: &'a str, needle: &'a str) -> impl Iterator<Item = (bool, &'a str)> {
    text.match_indices(needle)
        .map(|(at, found)| (text[..at].ends_with('/'), &text[at + found.len()..]))
}

fn parts(name: &str) -> Vec<&str> {
    name.split('-').collect()
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// Short enough for a socket's path, and exact.
fn base36(mut number: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((number % 36) as u32, 36).unwrap_or('0'));
        number /= 36;
        if number == 0 {
            return digits.iter().rev().collect();
        }
    }
}

fn from_base36(text: &str) -> Option<u64> {
    let plain = |byte: u8| byte.is_ascii_digit() || byte.is_ascii_lowercase();
    (!text.is_empty() && text.bytes().all(plain)).then(|| u64::from_str_radix(text, 36).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: Id = Id { start: 1_767_225_600_123_456, pid: 4242 };

    #[test]
    fn only_the_four_names_are_read() {
        let environment = b"PATH=/bin\0OVERTERM_MCP_TOKEN=s3cret\0OVERTERM_TAB_ID=pane-1\0\
            XOVERTERM_RUN=no\0OVERTERM_RUN=release.7.9\0OVERTERM_RUN=second\0\
            XPC_SERVICE_NAME=0\0\0OVERTERM_HELPER=after-the-end\0";
        let markers = Markers::read(environment);
        assert_eq!(markers.tab.as_deref(), Some("pane-1"));
        assert_eq!(markers.run.as_deref(), Some("release.7.9"), "the first of a name counts");
        assert_eq!(markers.service.as_deref(), Some("0"));
        assert_eq!(markers.helper, None);
        assert!(!format!("{markers:?}").contains("s3cret"));
        let long = format!("OVERTERM_TAB_ID={}\0", "x".repeat(LONGEST + 1));
        assert!(Markers::read(long.as_bytes()).is_empty());
        assert!(Markers::read(b"OVERTERM_TAB_I").is_empty());
    }

    #[test]
    fn a_run_is_read_back_from_its_text() {
        let run = Run { kind: RunKind::Isolated, id: RUN };
        assert_eq!(run.to_string(), "isolated.4242.1767225600123456");
        assert_eq!(run.to_string().parse(), Ok(run));
        let pane = run.in_pane("7").map(|(name, value)| format!("{name}={value}\0")).concat();
        let markers = Markers::read(pane.as_bytes());
        assert_eq!((markers.tab.as_deref(), markers.run), (Some("7"), Some(run.to_string())));
        for text in ["", "release.1", "beta.1.2", "release.0.2", "release.-1.2", "release.1.2.3"] {
            assert_eq!(text.parse::<Run>(), Err(NotARun), "{text}");
        }
    }

    #[test]
    fn a_command_line_names_its_run() {
        let kube = format!("kubectl proxy -u /tmp/{}/a.sock", kube_folder(501, RUN));
        let docker = format!("ssh -L {}:/var/run/docker.sock h", docker_socket(RUN, "ab"));
        let tunnel = format!("ssh -o ControlPath=/tmp/{}/db-1 h", tunnel_folder(RUN));
        for line in [&kube, &docker, &tunnel] {
            assert_eq!(Sign::all_in(line), [Sign::Run(RUN)], "{line}");
        }
        let id = "0F1E2D3C-AAAA-BBBB-CCCC-0123456789AB";
        assert_eq!(Sign::all_in(&format!("sh /tmp/overterm-e2e-{id}/bin/x")), [Sign::Test]);
        for line in [
            "kubectl proxy",
            "vim ot-kube-501-4242-abc/x",
            "ls /tmp/ot-kube-501-x-abc/",
            "ls /tmp/ot-kube-501-4242-ABC/",
            "ls /tmp/ot-run-4242-abc/other",
            "ls /tmp/overterm-e2e-notes/x",
            "ssh ot-docker-1-a.sock",
        ] {
            assert!(Sign::all_in(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn numbers_survive_base_36() {
        for number in [0, 35, 36, RUN.start, u64::MAX] {
            assert_eq!(from_base36(&base36(number)), Some(number));
        }
        assert_eq!(from_base36("zzzzzzzzzzzzzz"), None);
        assert_eq!(from_base36("+1"), None);
    }
}
