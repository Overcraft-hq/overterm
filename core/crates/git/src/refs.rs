//! Branches, tags and remotes: `for-each-ref` and `remote -v`.

use crate::remote;

/// One record a line, fields NUL-separated; the subject last, folded into
/// one line by `%(contents:subject)`, so a newline is always a boundary.
pub const BRANCH_FORMAT: &str = "--format=%(refname)%00%(objectname:short)%00%(upstream:short)%00%(upstream:track)%00%(committerdate:unix)%00%(contents:subject)";

pub fn branch_arguments(include_remotes: bool) -> Vec<String> {
    let mut arguments: Vec<String> =
        ["for-each-ref", "--sort=-committerdate", BRANCH_FORMAT, "refs/heads"]
            .iter()
            .map(|it| (*it).to_owned())
            .collect();
    if include_remotes {
        arguments.push("refs/remotes".to_owned());
    }
    arguments
}

pub fn tag_arguments(limit: usize) -> Vec<String> {
    vec![
        "for-each-ref".to_owned(),
        "--sort=-creatordate".to_owned(),
        format!("--count={}", limit.max(1)),
        "--format=%(refname:short)%00%(objectname:short)%00%(creatordate:unix)%00%(contents:subject)".to_owned(),
        "refs/tags".to_owned(),
    ]
}

pub const REMOTE_ARGUMENTS: [&str; 2] = ["remote", "-v"];

/// A branch, local or a remote's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub remote: bool,
    pub sha: String,
    pub upstream: Option<String>,
    pub ahead: i64,
    pub behind: i64,
    /// Its upstream is gone.
    pub gone: bool,
    pub date: i64,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub sha: String,
    pub date: i64,
    pub subject: String,
}

/// A remote, its address as git says it but without the userinfo a URL can
/// carry: the raw output is never kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub url: String,
}

impl Remote {
    pub fn new(name: &str, url: &str) -> Remote {
        Remote { name: name.to_owned(), url: remote::without_userinfo(url) }
    }

    /// The repository it names, normalised; `None` for one that names none.
    pub fn repository(&self) -> Option<remote::RemoteUrl> {
        remote::RemoteUrl::parse(&self.url)
    }

    /// The host, for the row's subtitle: out of an https URL or
    /// `git@github.com:owner/repo.git`.
    pub fn host(&self) -> Option<String> {
        if let Some(host) = remote::url_host(&self.url) {
            return Some(host);
        }
        let at = self.url.find('@')?;
        let rest = &self.url[at + 1..];
        Some(rest.split(':').next().unwrap_or(rest).to_owned())
    }
}

/// `for-each-ref` with [`BRANCH_FORMAT`]. `origin/HEAD` is a pointer at the
/// remote's default branch, nobody's branch: left out.
pub fn branches(output: &str) -> Vec<Branch> {
    output
        .split('\n')
        .filter(|it| !it.is_empty())
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\0').collect();
            if f.len() < 6 {
                return None;
            }
            let remote = f[0].starts_with("refs/remotes/");
            let prefix = if remote { "refs/remotes/" } else { "refs/heads/" };
            let name: String = f[0].chars().skip(prefix.chars().count()).collect();
            if name.is_empty() || name.ends_with("/HEAD") {
                return None;
            }
            let (ahead, behind, gone) = track(f[3]);
            Some(Branch {
                name,
                remote,
                sha: f[1].to_owned(),
                upstream: (!f[2].is_empty()).then(|| f[2].to_owned()),
                ahead,
                behind,
                gone,
                date: crate::seconds(f[4]),
                subject: f[5].to_owned(),
            })
        })
        .collect()
}

/// `%(upstream:track)`: `[ahead 2, behind 1]`, `[gone]`, or nothing when the
/// branch is level with its upstream.
pub fn track(text: &str) -> (i64, i64, bool) {
    if text.is_empty() {
        return (0, 0, false);
    }
    if text.contains("gone") {
        return (0, 0, true);
    }
    let number = |word: &str| {
        let Some(at) = text.find(&format!("{word} ")) else { return 0 };
        let digits: String =
            text[at + word.len() + 1..].chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap_or(0)
    };
    (number("ahead"), number("behind"), false)
}

pub fn tags(output: &str) -> Vec<Tag> {
    output
        .split('\n')
        .filter(|it| !it.is_empty())
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\0').collect();
            if f.len() < 4 || f[0].is_empty() {
                return None;
            }
            Some(Tag {
                name: f[0].to_owned(),
                sha: f[1].to_owned(),
                date: crate::seconds(f[2]),
                subject: f[3].to_owned(),
            })
        })
        .collect()
}

/// `git remote -v`: `origin\t<url>\t(fetch)`, twice a remote. The fetch
/// address is the one shown; a push-only remote keeps its own.
pub fn remotes(output: &str) -> Vec<Remote> {
    let mut urls: Vec<(String, String)> = Vec::new();
    for line in output.split('\n').filter(|it| !it.is_empty()) {
        let parts: Vec<&str> = line.split('\t').filter(|it| !it.is_empty()).collect();
        if parts.len() < 2 {
            continue;
        }
        let name = parts[0];
        let url = parts[1].split(' ').find(|it| !it.is_empty()).unwrap_or("");
        let fetch = parts.len() < 3 || parts[2].contains("fetch");
        match urls.iter_mut().find(|(known, _)| known == name) {
            Some((_, known)) if fetch => *known = url.to_owned(),
            Some(_) => {}
            None => urls.push((name.to_owned(), url.to_owned())),
        }
    }
    urls.iter().map(|(name, url)| Remote::new(name, url)).collect()
}
