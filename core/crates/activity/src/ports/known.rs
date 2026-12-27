//! Listeners that people meet without having started them: what each is, and
//! where it is turned off.

use crate::process::{Id, Os};
use crate::program::engine_of;
use crate::snapshot::Snapshot;
use crate::text::is_inside;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KnownHolder {
    /// As people know it: `AirPlay Receiver`.
    pub name: String,
    /// What it is, and where it is turned off.
    pub note: String,
    /// The system's own, which is never stopped from here.
    pub is_system: bool,
    /// The filter's `owner:`.
    pub(crate) word: &'static str,
}

impl KnownHolder {
    fn system(name: &str, note: String) -> Self {
        Self { name: name.to_owned(), note, is_system: true, word: "macos" }
    }

    fn tool(name: &str, note: &str) -> Self {
        let (name, note) = (name.to_owned(), note.to_owned());
        Self { name, note, is_system: false, word: "elsewhere" }
    }

    pub fn is_air_play(&self) -> bool {
        self.name == AIR_PLAY
    }
}

pub(crate) const AIR_PLAY: &str = "AirPlay Receiver";

/// Control Center has them while it is on.
const AIR_PLAY_PORTS: [u16; 2] = [5000, 7000];

const SHARING: &str = "System Settings ▸ General ▸ Sharing";

/// macOS's, by the name of the file, and where it has a switch.
const MAC: [(&str, &str, &str); 23] = [
    ("mDNSResponder", "Bonjour", ""),
    ("netbiosd", "NetBIOS names for Windows file sharing", ""),
    ("syslogd", "The system log", ""),
    ("remotepairingd", "Pairing with your devices", ""),
    ("remoted", "Remote device services", ""),
    ("cupsd", "Printing", "Printer Sharing is in System Settings ▸ General ▸ Sharing"),
    ("screensharingd", "Screen Sharing", SHARING),
    ("ARDAgent", "Remote Management", SHARING),
    ("smbd", "File Sharing", SHARING),
    ("sshd", "Remote Login", SHARING),
    ("sshd-session", "Remote Login", SHARING),
    ("bootpd", "Internet Sharing", SHARING),
    ("kdc", "Kerberos", ""),
    ("timed", "Time sync", ""),
    ("configd", "Network configuration", ""),
    ("identityservicesd", "iMessage and FaceTime", ""),
    ("apsd", "Push notifications", ""),
    ("UserEventAgent", "System events", ""),
    ("AirPlayXPCHelper", "AirPlay", ""),
    ("WiFiAgent", "Wi-Fi", ""),
    ("airportd", "Wi-Fi", ""),
    ("symptomsd", "Network diagnostics", ""),
    ("launchd", "launchd", ""),
];

/// The user's own tools whose listeners aren't servers they asked for, and
/// the port each is known on; 0 for any.
const TOOLS: [(&str, &str, &str, u16); 6] = [
    (
        "ngrok",
        "ngrok’s inspector",
        "ngrok’s web inspector of the requests it forwards (4040): it goes with ngrok",
        4040,
    ),
    (
        "cloudflared",
        "Cloudflare Tunnel",
        "cloudflared, Cloudflare Tunnel’s client: its metrics port; it forwards a local server \
         to the internet",
        0,
    ),
    ("tailscaled", "Tailscale", "Tailscale’s daemon (tailscaled): quit Tailscale to stop it", 0),
    (
        "Dropbox",
        "Dropbox’s LAN sync",
        "Dropbox’s LAN sync (17500): turned off in Dropbox’s settings",
        17_500,
    ),
    ("Spotify", "Spotify Connect", "Spotify Connect (57621): it goes with Spotify", 57_621),
    (
        "ollama",
        "Ollama",
        "Ollama’s server (11434): it goes with the Ollama app, or `ollama serve`’s terminal",
        11_434,
    ),
];

/// The holder of `port` whose file or name is `program`.
pub(crate) fn known(program: &str, port: u16, os: Os) -> Option<KnownHolder> {
    let program = program.strip_suffix(".exe").unwrap_or(program);
    if os == Os::Mac {
        let part_of =
            |what: &str| Some(KnownHolder::system(what, format!("{what}, part of macOS")));
        match program {
            "ControlCenter" if AIR_PLAY_PORTS.contains(&port) => {
                let note = "AirPlay Receiver (ControlCenter): turned off in System Settings ▸ \
                            General ▸ AirDrop & Handoff";
                return Some(KnownHolder::system(AIR_PLAY, note.to_owned()));
            }
            "ControlCenter" => return part_of("Control Center"),
            "rapportd" => {
                let note = "Continuity (rapportd): Handoff and the Universal Clipboard, part of \
                            macOS";
                return Some(KnownHolder::system("Continuity", note.to_owned()));
            }
            "sharingd" => {
                let note = "AirDrop (sharingd), part of macOS".to_owned();
                return Some(KnownHolder::system("AirDrop", note));
            }
            _ => {}
        }
        if let Some((_, name, switch)) = MAC.iter().find(|(file, ..)| *file == program) {
            let switch = if switch.is_empty() { String::new() } else { format!(": {switch}") };
            let note = format!("{name} ({program}), part of macOS{switch}");
            return Some(KnownHolder::system(name, note));
        }
    }
    if program == "adb" {
        let note = "Android Debug Bridge’s server (adb): `adb kill-server` stops it";
        return Some(KnownHolder::tool("Android Debug Bridge", note));
    }
    let tool = TOOLS.iter().find(|(file, _, _, its)| *file == program && [0, port].contains(its));
    if let Some((_, name, note, _)) = tool {
        return Some(KnownHolder::tool(name, note));
    }
    let engine = engine_of(program)?;
    let name = format!("{engine}’s engine");
    let note = format!("{name}: it holds the ports its containers publish");
    Some(KnownHolder { name, note, is_system: false, word: "container" })
}

/// Its file is the system's: a name is anybody's to take, and an `sshd` of
/// the user's own is theirs.
pub(crate) fn is_system_file(id: Id, snapshot: &Snapshot) -> bool {
    let Some(program) = snapshot.program(id) else { return false };
    program.signing.is_some_and(|signing| signing.system)
        || program.path.as_deref().is_some_and(|path| {
            !is_inside(path, "/usr/local")
                && ["/usr", "/System", "/Library/Apple"].iter().any(|own| is_inside(path, own))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_holder_says_what_it_is() {
        let of = |program, port| known(program, port, Os::Mac);
        assert_eq!(of("mDNSResponder", 5353).unwrap().word, "macos");
        assert_eq!(
            of("screensharingd", 5900).unwrap().note,
            "Screen Sharing (screensharingd), part of macOS: System Settings ▸ General ▸ Sharing"
        );
        assert!(of("ControlCenter", 5000).unwrap().is_air_play());
        assert!(!of("ControlCenter", 5001).unwrap().is_air_play());
        assert_eq!(of("ngrok", 4040).unwrap().name, "ngrok’s inspector");
        assert_eq!(of("ngrok", 8080), None, "its other ports aren't the inspector's");
        assert!(!of("cloudflared", 20_241).unwrap().is_system);
        assert_eq!(of("acme-server", 3000), None);
        assert_eq!(known("sshd", 22, Os::Linux), None);
        assert_eq!(known("adb.exe", 5037, Os::Windows).unwrap().name, "Android Debug Bridge");
    }
}
