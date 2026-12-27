//! What a forward that was typed in a terminal reaches: `kubectl
//! port-forward`, `ssh -L`. And what an `ssh -R` publishes.

use crate::text::file_name;

/// kubectl's options that take the next word.
const TAKING: [&str; 16] = [
    "-n",
    "--namespace",
    "--context",
    "--kubeconfig",
    "--cluster",
    "--user",
    "--address",
    "--pod-running-timeout",
    "-s",
    "--server",
    "--token",
    "--as",
    "--as-group",
    "--request-timeout",
    "-v",
    "--v",
];

/// ssh's options that take a value: the rest of the word, or the next.
const SSH_TAKING: &str = "BbcDEeFIiJLlmOoPpQRSWw";

/// The forwards of one command line.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub(crate) struct Forwards {
    /// A port here, and what it leads to.
    reached: Vec<(u16, String)>,
    /// A port here, and where it is published.
    published: Vec<(u16, String)>,
}

impl Forwards {
    /// `words` are masked already.
    pub fn of(words: &[String]) -> Self {
        // Past an interpreter that runs the tool's script.
        let tool = words.iter().take(4).enumerate().find_map(|(at, word)| {
            let name = file_name(word);
            let name = name.strip_suffix(".exe").unwrap_or(name);
            matches!(name, "kubectl" | "ssh").then_some((name == "ssh", at + 1))
        });
        match tool {
            Some((true, from)) => Self::of_ssh(&words[from..]),
            Some((false, from)) => Self::of_kubectl(&words[from..]).unwrap_or_default(),
            None => Self::default(),
        }
    }

    /// `port-forward → svc/web:80 · namespace shop`.
    pub fn reached(&self, port: u16) -> Option<&str> {
        find(&self.reached, port)
    }

    /// `ssh -R to example.com:8080`.
    pub fn published(&self, port: u16) -> Option<&str> {
        find(&self.published, port)
    }

    /// `port-forward [flags] TYPE/NAME [LOCAL:]REMOTE…`.
    fn of_kubectl(arguments: &[String]) -> Option<Self> {
        let (mut plain, mut namespace, mut context) = (Vec::new(), None, None);
        let mut arguments = arguments.iter().map(String::as_str);
        while let Some(word) = arguments.next() {
            if !word.starts_with('-') {
                plain.push(word);
                continue;
            }
            let (name, value) = match word.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None if TAKING.contains(&word) => (word, arguments.next()),
                None => (word, None),
            };
            match name {
                "-n" | "--namespace" => namespace = value,
                "--context" => context = value,
                _ => {}
            }
        }
        let ["port-forward", resource, ports @ ..] = plain.as_slice() else { return None };
        let place: Vec<String> = [("namespace", namespace), ("context", context)]
            .into_iter()
            .filter_map(|(what, name)| Some(format!("{what} {}", name?)))
            .collect();
        let place =
            if place.is_empty() { String::new() } else { format!(" · {}", place.join(", ")) };
        let reached = ports.iter().filter_map(|ports| {
            let (local, remote) = ports.split_once(':').unwrap_or((ports, ports));
            Some((number(local)?, format!("port-forward → {resource}:{remote}{place}")))
        });
        Some(Self { reached: reached.collect(), published: Vec::new() })
    }

    fn of_ssh(arguments: &[String]) -> Self {
        let mut options: Vec<(char, &str)> = Vec::new();
        let mut arguments = arguments.iter().map(String::as_str);
        // The first word that no option takes is where it goes, and the rest
        // is run there.
        let mut destination = None;
        while let Some(word) = arguments.next() {
            if word == "--" {
                destination = arguments.next();
                break;
            }
            let Some(letters) = word.strip_prefix('-').filter(|letters| !letters.is_empty()) else {
                destination = Some(word);
                break;
            };
            // `-fNL`: each letter is a flag until the first that takes a
            // value.
            let Some((at, letter)) =
                letters.char_indices().find(|(_, letter)| SSH_TAKING.contains(*letter))
            else {
                continue;
            };
            let rest = &letters[at + letter.len_utf8()..];
            let value = if rest.is_empty() { arguments.next() } else { Some(rest) };
            options.extend(value.map(|value| (letter, value)));
        }
        let via = destination.map(|name| format!(" via {name}")).unwrap_or_default();
        let mut found = Self::default();
        for (letter, value) in options {
            let parts: Vec<&str> = value.split(':').collect();
            match (letter, parts.as_slice()) {
                ('L', [.., local, host, port]) => {
                    let text = format!("ssh -L → {host}:{port}{via}");
                    found.reached.extend(number(local).map(|local| (local, text)));
                }
                ('D', [.., local]) => {
                    let text = format!("ssh -D: a SOCKS proxy{via}");
                    found.reached.extend(number(local).map(|local| (local, text)));
                }
                ('R', [.., published, _, local]) => {
                    let to = destination.unwrap_or("a remote host");
                    let text = format!("ssh -R to {to}:{published}");
                    found.published.extend(number(local).map(|local| (local, text)));
                }
                _ => {}
            }
        }
        found
    }
}

/// 0 is whatever port is free, which nobody knows from the words.
fn number(text: &str) -> Option<u16> {
    text.parse().ok().filter(|port| *port != 0)
}

fn find(ports: &[(u16, String)], port: u16) -> Option<&str> {
    ports.iter().find(|(local, _)| *local == port).map(|(_, text)| text.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASES: &str = include_str!("../../tests/data/typed-forwards.txt");

    #[test]
    fn a_typed_forward_says_what_it_reaches() {
        let mut count = 0;
        for line in CASES.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
            let [command, port, expected] = line.split(" => ").collect::<Vec<_>>()[..] else {
                panic!("not a case: {line}");
            };
            let words: Vec<String> = command.split(' ').map(str::to_owned).collect();
            let forwards = Forwards::of(&words);
            let port = port.parse().unwrap();
            let found = forwards.reached(port).or(forwards.published(port));
            assert_eq!(found.unwrap_or("nothing"), expected, "{command}");
            count += 1;
        }
        assert_eq!(count, 21);
    }
}
