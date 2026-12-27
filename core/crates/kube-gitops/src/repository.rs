//! Which repository an address names, however it is written. It belongs to git
//! and not to a cluster, and goes there once there is a crate for it.

use std::fmt;
use std::hash::{Hash, Hasher};

/// A git repository: its host and its path there, whatever the scheme, the user,
/// the port and the `.git`. Two that are one are equal.
#[derive(Clone, Debug)]
pub struct Repository {
    /// In small letters.
    host: Box<str>,
    /// `acme/shop`, as it is written.
    path: Box<str>,
}

impl Repository {
    /// `None` for what names no git repository: `oci://`, a folder, nothing.
    ///
    /// An alias from an ssh configuration is taken for a host as it is written:
    /// nothing is looked up.
    pub fn of(address: &str) -> Option<Self> {
        let address = address.trim();
        if address.contains(char::is_control) {
            return None;
        }
        let (host, path) = match address.split_once("://") {
            Some((scheme, rest)) => with_scheme(&scheme.to_ascii_lowercase(), rest)?,
            // `git@host:org/repo`, as ssh has it: a colon before any slash.
            None => {
                let (host, path) = address.split_once(':')?;
                let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
                (host, path)
            }
        };
        if host.is_empty() || host.contains(|c: char| c == '/' || c.is_whitespace()) {
            return None;
        }
        let host = host.to_lowercase();
        let path = path.trim_end_matches('/');
        let without_git = path
            .len()
            .checked_sub(4)
            .filter(|at| path.as_bytes()[*at..].eq_ignore_ascii_case(b".git"));
        let mut parts: Vec<&str> = path[..without_git.unwrap_or(path.len())]
            .split('/')
            .filter(|p| !p.is_empty())
            .collect();
        // Those who also answer on the port of https, and the three ways Azure
        // DevOps has of writing `organisation/project/repository`.
        const AZURE: &str = "dev.azure.com";
        let organisation = host.strip_suffix(".visualstudio.com").filter(|of| *of != "vs-ssh");
        let host = match (&*host, organisation) {
            ("ssh.github.com", _) => "github.com",
            ("altssh.gitlab.com", _) => "gitlab.com",
            ("ssh.dev.azure.com" | "vs-ssh.visualstudio.com", _) => {
                if parts.first() == Some(&"v3") {
                    parts.remove(0);
                }
                AZURE
            }
            (AZURE, _) => {
                parts.retain(|part| *part != "_git");
                AZURE
            }
            (_, Some(organisation)) => {
                parts.retain(|part| *part != "_git");
                if parts.first() == Some(&"DefaultCollection") {
                    parts.remove(0);
                }
                parts.insert(0, organisation);
                AZURE
            }
            (host, None) => host,
        };
        if parts.is_empty() {
            return None;
        }
        Some(Self { host: host.into(), path: parts.join("/").into() })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Whether its host takes `Acme/Shop` for `acme/shop`.
    fn ignores_case(&self) -> bool {
        matches!(&*self.host, "github.com" | "gitlab.com" | "bitbucket.org")
    }
}

/// The host and path after `scheme://`.
fn with_scheme<'a>(scheme: &str, rest: &'a str) -> Option<(&'a str, &'a str)> {
    let is_web = matches!(scheme, "https" | "http");
    if !is_web && !matches!(scheme, "ssh" | "git+ssh" | "ssh+git" | "git") {
        return None;
    }
    let rest = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    // All of the user and password: a token needs no `:`.
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    // The port goes, but for a web server of its own on another.
    let end = host.rfind(']').map_or(0, |at| at + 1);
    let host = match host[end..].rsplit_once(':') {
        Some((before, port)) if !is_web || matches!(port, "" | "80" | "443") => {
            &host[..end + before.len()]
        }
        _ => host,
    };
    Some((host, path))
}

impl PartialEq for Repository {
    fn eq(&self, other: &Self) -> bool {
        self.host == other.host
            && match self.ignores_case() {
                true => self.path.eq_ignore_ascii_case(&other.path),
                false => self.path == other.path,
            }
    }
}

impl Eq for Repository {}

impl Hash for Repository {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.host.hash(state);
        match self.ignores_case() {
            true => self.path.to_ascii_lowercase().hash(state),
            false => self.path.as_ref().hash(state),
        }
    }
}

/// `git.acme.example/acme/shop`.
impl fmt::Display for Repository {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/{}", self.host, self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(address: &str) -> String {
        Repository::of(address).map_or("none".into(), |repository| repository.to_string())
    }

    #[test]
    fn every_way_of_writing_a_repository_is_the_same_one() {
        let shop = Repository::of("https://git.acme.example/acme/shop").unwrap();
        for form in [
            "https://git.acme.example/acme/shop.git",
            "https://git.acme.example/acme/shop/",
            "  https://git.acme.example/acme/shop.git/  ",
            "http://git.acme.example/acme/shop",
            "https://user:ghp_fake@git.acme.example/acme/shop.git",
            "https://ghp_fake@git.acme.example:443/acme/shop",
            "git@git.acme.example:acme/shop.git",
            "ssh://git@git.acme.example:2222/acme/shop.git",
            "git+ssh://git@git.acme.example/acme/shop",
            "ssh+git://git.acme.example/acme/shop",
            "git://git.acme.example/acme/shop.git",
            "HTTPS://GIT.ACME.EXAMPLE/acme/shop",
            "https://git.acme.example/acme/shop.git?ref=main#readme",
        ] {
            assert_eq!(Repository::of(form).as_ref(), Some(&shop), "{form}");
            assert_eq!(said(form), "git.acme.example/acme/shop", "{form}");
        }
        for other in [
            // A host of one's own may tell them apart.
            "https://git.acme.example/Acme/Shop",
            "https://git.acme.example:8443/acme/shop",
            "https://[::1]:8443/acme/shop",
        ] {
            assert_ne!(Repository::of(other), Some(shop.clone()), "{other}");
        }
    }

    #[test]
    fn hosts_have_ways_of_their_own() {
        for (address, repository) in [
            ("https://ghp_x@github.com/acme/shop.git", "github.com/acme/shop"),
            (
                "https://oauth2:tok@gitlab.com/acme/group/sub/shop.git",
                "gitlab.com/acme/group/sub/shop",
            ),
            ("ssh://git@ssh.github.com:443/acme/shop.git", "github.com/acme/shop"),
            ("ssh://git@altssh.gitlab.com:443/acme/shop.git", "gitlab.com/acme/shop"),
            ("https://dev.azure.com/acme/shop/_git/shop-api", "dev.azure.com/acme/shop/shop-api"),
            (
                "https://acme@dev.azure.com/acme/shop/_git/shop-api",
                "dev.azure.com/acme/shop/shop-api",
            ),
            ("git@ssh.dev.azure.com:v3/acme/shop/shop-api", "dev.azure.com/acme/shop/shop-api"),
            (
                "acme@vs-ssh.visualstudio.com:v3/acme/shop/shop-api",
                "dev.azure.com/acme/shop/shop-api",
            ),
            (
                "https://acme.visualstudio.com/shop/_git/shop-api",
                "dev.azure.com/acme/shop/shop-api",
            ),
            (
                "https://acme.visualstudio.com/DefaultCollection/shop/_git/shop-api",
                "dev.azure.com/acme/shop/shop-api",
            ),
            ("acme-git:acme/shop.git", "acme-git/acme/shop"),
            ("ssh://[::1]:22/acme/shop", "[::1]/acme/shop"),
        ] {
            assert_eq!(said(address), repository, "{address}");
        }
        let of = |address| Repository::of(address).unwrap();
        assert_eq!(of("https://github.com/Acme/Shop"), of("git@github.com:acme/shop.git"));
        assert_eq!(of("https://bitbucket.org/Acme/shop"), of("git@bitbucket.org:acme/shop.git"));
        let both = [of("https://github.com/Acme/Shop"), of("git@github.com:acme/shop.git")];
        assert_eq!(std::collections::HashSet::from(both).len(), 1);
    }

    #[test]
    fn what_names_no_repository() {
        for address in [
            "oci://ghcr.io/acme/charts",
            "s3://acme-bucket/manifests",
            "/srv/git/shop.git",
            "./shop",
            "./shop:x",
            "",
            "https://git.acme.example/",
            "https://git.acme.example/acme\0/shop",
            "https:///acme/shop",
            "https://a b/acme/shop",
            "git@host:",
            ":acme/shop",
        ] {
            assert_eq!(said(address), "none", "{address:?}");
        }
    }
}
