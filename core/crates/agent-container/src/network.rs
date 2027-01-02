//! What a container reaches: Docker's own network, or one of its own without a way out,
//! behind the egress ([`crate::egress`]).

use std::collections::HashSet;

/// The network of an agent's container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Docker's default: the internet, and what listens on this computer alone too, by
    /// `host.docker.internal`.
    Open,
    /// Any public host by way of the egress; never this computer's servers nor a private
    /// address.
    Internet,
    /// The same, and only the hosts of `agents.containerAllowedHosts`.
    Allowed,
}

/// The egress' name on the container's network.
pub const EGRESS: &str = "egress";
pub const PROXY_PORT: u16 = 3128;
/// Where the egress hands on to Overterm's server for agents.
pub const BRIDGE_PORT: u16 = 8765;
/// This computer's name in a container with an open network.
pub const HOST: &str = "host.docker.internal";

impl Network {
    pub const ALL: [Self; 3] = [Self::Open, Self::Internet, Self::Allowed];

    /// As the settings and the files have it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Internet => "internet",
            Self::Allowed => "allowed",
        }
    }

    /// A word that nobody here knows is the narrowest: it was meant to be something.
    pub fn of(key: &str) -> Self {
        Self::ALL.into_iter().find(|it| it.key() == key).unwrap_or(Self::Allowed)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Internet => "Internet only",
            Self::Allowed => "Allowed hosts only",
        }
    }

    /// In the pane's bar.
    pub fn word(self) -> &'static str {
        match self {
            Self::Open => "Container, open network",
            Self::Internet => "Container, internet only",
            Self::Allowed => "Container, allowed hosts only",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Open => {
                "It reaches the internet and every server on this computer: a database, \
                 another worktree’s."
            }
            Self::Internet => {
                "It reaches any public host, and no server on this computer or in the local \
                 network. A program that takes no proxy reaches nothing."
            }
            Self::Allowed => {
                "It reaches the hosts of Settings ▸ Agents ▸ Container allowed hosts, on ports \
                 80 and 443, and nothing else."
            }
        }
    }

    /// Whether the egress stands in front of it.
    pub fn is_held(self) -> bool {
        self != Self::Open
    }

    /// Overterm's server for agents as it is called inside, and its port where that isn't
    /// the one it listens at here.
    pub fn bridge(self) -> (&'static str, Option<u16>) {
        if self.is_held() { (EGRESS, Some(BRIDGE_PORT)) } else { (HOST, None) }
    }

    /// The variables that lead a program's requests to the egress, in both cases: each
    /// program reads one of them.
    pub(crate) fn environment(self) -> Vec<String> {
        if !self.is_held() {
            return Vec::new();
        }
        let proxy = format!("http://{EGRESS}:{PROXY_PORT}");
        let around = format!("{EGRESS},localhost,127.0.0.1,::1");
        let proxied = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"];
        let proxied = proxied.iter().map(|it| format!("{it}={proxy}"));
        proxied.chain(["NO_PROXY", "no_proxy"].iter().map(|it| format!("{it}={around}"))).collect()
    }
}

/// How a session's file and a task call an agent in a container, before its network:
/// `container:allowed`. Alone it says none, as a saved layout does.
pub const WAY: &str = "container";

/// The file's word for a container with this network.
pub fn way(network: Network) -> String {
    format!("{WAY}:{}", network.key())
}

/// The network that such a word says, or that it says none. None: it is another way.
pub fn of_way(word: &str) -> Option<Option<Network>> {
    match word.split_once(':') {
        None => (word == WAY).then_some(None),
        Some((way, network)) => (way == WAY).then(|| Some(Network::of(network))),
    }
}

/// The hosts as the egress compares them: small letters, no scheme, port, path or dot at
/// the end, each once. What can be no host is left out.
pub fn hosts<T: AsRef<str>>(all: &[T]) -> Vec<String> {
    let mut seen = HashSet::new();
    let read = |it: &T| {
        let text = it.as_ref().trim().to_lowercase();
        let text = text.split_once("://").map_or(text.as_str(), |it| it.1);
        let text = text.split('/').next().unwrap_or_default();
        let host = match text.strip_prefix('[').and_then(|it| it.split_once(']')) {
            Some((address, _)) => address,
            None if text.matches(':').count() == 1 => text.split(':').next().unwrap_or_default(),
            None => text,
        };
        let host = host.trim_end_matches('.');
        let is_plain = |it: char| it.is_alphanumeric() || "*.-_:".contains(it);
        (!host.is_empty() && host.chars().all(is_plain)).then(|| host.to_owned())
    };
    all.iter().filter_map(read).filter(|it| seen.insert(it.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_read_as_a_person_may_write_it() {
        let written = [
            " API.Anthropic.com. ",
            "*.githubusercontent.com",
            "",
            "api.anthropic.com",
            "https://registry.npmjs.org/left-pad",
            "localhost:3000",
            "[fd00::1]:80",
            "a b.com",
            "x;y",
        ];
        let read = [
            "api.anthropic.com",
            "*.githubusercontent.com",
            "registry.npmjs.org",
            "localhost",
            "fd00::1",
        ];
        assert_eq!(hosts(&written), read);
    }

    #[test]
    fn a_files_word_says_which_network() {
        for network in Network::ALL {
            assert_eq!(of_way(&way(network)), Some(Some(network)));
        }
        assert_eq!(of_way("container"), Some(None));
        // Never a wider one than was meant.
        assert_eq!(of_way("container:vpn"), Some(Some(Network::Allowed)));
        assert_eq!((of_way("sandbox"), of_way("containers:open")), (None, None));
    }

    #[test]
    fn an_unknown_network_is_the_narrowest() {
        for network in Network::ALL {
            assert_eq!(Network::of(network.key()), network);
        }
        assert_eq!(Network::of("bridge"), Network::Allowed);
        assert_eq!(Network::of(""), Network::Allowed);
        assert!(Network::Open.environment().is_empty());
        assert_eq!(Network::Open.bridge(), ("host.docker.internal", None));
        assert_eq!(Network::Internet.bridge(), ("egress", Some(8765)));
        // The egress itself isn't asked by way of the egress.
        let environment = Network::Allowed.environment();
        assert!(environment.contains(&"NO_PROXY=egress,localhost,127.0.0.1,::1".to_owned()));
        assert!(environment.contains(&"https_proxy=http://egress:3128".to_owned()));
    }
}
