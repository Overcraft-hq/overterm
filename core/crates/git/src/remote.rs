//! A remote's address, as anything that shows or compares one reads it:
//! never with the credentials it can carry (`https://bot:token@host/…`, a
//! token alone). [`RemoteUrl`] is the repository it names, normalised so that
//! every way of writing one compares equal (Swift's `GitRemoteURL`).

/// The repository an address names.
#[derive(Clone, Debug)]
pub struct RemoteUrl {
    /// Lowercased: `git.acme.example`.
    pub host: String,
    /// `acme/shop`, `acme/group/sub/shop`, as written.
    pub path: String,
}

/// The hosts whose paths compare without regard to case.
pub const CASE_INSENSITIVE_HOSTS: [&str; 3] = ["github.com", "gitlab.com", "bitbucket.org"];

impl PartialEq for RemoteUrl {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for RemoteUrl {}

impl std::hash::Hash for RemoteUrl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl std::fmt::Display for RemoteUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.host, self.path)
    }
}

impl RemoteUrl {
    /// What two addresses compare by.
    pub fn key(&self) -> String {
        match CASE_INSENSITIVE_HOSTS.contains(&self.host.as_str()) {
            true => format!("{}/{}", self.host, self.path.to_lowercase()),
            false => format!("{}/{}", self.host, self.path),
        }
    }

    /// The repository `raw` names; `None` for what names none (`oci://`, a
    /// local path, an empty one).
    pub fn parse(raw: &str) -> Option<RemoteUrl> {
        let text = raw.trim();
        if text.is_empty() || text.contains('\0') {
            return None;
        }
        let (mut host, path) = match text.find("://") {
            Some(at) => {
                let scheme = text[..at].to_lowercase();
                if !["https", "http", "ssh", "git+ssh", "ssh+git", "git"].contains(&scheme.as_str())
                {
                    return None;
                }
                let rest = &text[at + 3..];
                let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
                let mut tail = &rest[authority.len()..];
                if let Some(end) = tail.find(['?', '#']) {
                    tail = &tail[..end];
                }
                // The whole userinfo, to the authority's last `@`: a token may have no `:`.
                let mut host_port =
                    authority.rfind('@').map_or(authority, |at| &authority[at + 1..]);
                // ssh and git lose any port; http(s) its default ones.
                if host_port.starts_with('[')
                    && let Some(close) = host_port.find(']')
                {
                    host_port = &host_port[..=close];
                } else if let Some(colon) = host_port.rfind(':') {
                    let port = &host_port[colon + 1..];
                    if !scheme.starts_with("http")
                        || port == "443"
                        || port == "80"
                        || port.is_empty()
                    {
                        host_port = &host_port[..colon];
                    }
                }
                (host_port.to_owned(), tail.to_owned())
            }
            None => {
                // scp: `[user@]host:path`, a `:` before any `/`.
                let colon = text.find(':')?;
                let before = &text[..colon];
                if before.contains('/') {
                    return None;
                }
                (
                    before.rfind('@').map_or(before, |at| &before[at + 1..]).to_owned(),
                    text[colon + 1..].to_owned(),
                )
            }
        };
        host = host.to_lowercase();
        if host.is_empty() || host.contains(' ') {
            return None;
        }
        match host.as_str() {
            "ssh.github.com" => host = "github.com".to_owned(),
            "altssh.gitlab.com" => host = "gitlab.com".to_owned(),
            _ => {}
        }
        let path = trimmed(&path);
        // Azure DevOps: dev.azure.com/o/p/_git/r, ssh.dev.azure.com:v3/o/p/r, o.visualstudio.com/p/_git/r.
        let mut parts: Vec<String> =
            path.split('/').filter(|it| !it.is_empty()).map(str::to_owned).collect();
        if host == "ssh.dev.azure.com" || host == "vs-ssh.visualstudio.com" {
            if parts.first().is_some_and(|it| it == "v3") {
                parts.remove(0);
            }
            host = "dev.azure.com".to_owned();
        } else if host == "dev.azure.com" {
            parts.retain(|it| it != "_git");
        } else if let Some(organisation) = host.strip_suffix(".visualstudio.com").map(str::to_owned)
        {
            parts.retain(|it| it != "_git");
            if parts.first().is_some_and(|it| it == "DefaultCollection") {
                parts.remove(0);
            }
            parts.insert(0, organisation);
            host = "dev.azure.com".to_owned();
        }
        let path = parts.join("/");
        if path.is_empty() {
            return None;
        }
        Some(RemoteUrl { host, path })
    }
}

/// `/acme/shop.git/` is `acme/shop`; `~user` stays.
fn trimmed(path: &str) -> String {
    let mut path = path.trim_end_matches('/');
    if path.len() >= 4
        && path.is_char_boundary(path.len() - 4)
        && path[path.len() - 4..].eq_ignore_ascii_case(".git")
    {
        path = &path[..path.len() - 4];
    }
    path.trim_end_matches('/').trim_start_matches('/').to_owned()
}

/// RFC 3986's scheme: a letter, then letters, digits, `+`, `-` and `.`.
fn is_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
}

/// `url` without its whole userinfo: `https://user:token@host/x` is
/// `https://host/x`, whatever the scheme. The authority ends at the first
/// `/`, `?` or `#`, and is cut at its last `@`. The scp form names a user,
/// never a secret, and stays as written; so does anything without `://`.
/// What doesn't start with a scheme is a text: [`strip_userinfo`].
pub fn without_userinfo(url: &str) -> String {
    let Some(at) = url.find("://") else { return url.to_owned() };
    // What isn't one address from its start, `1https://…`, is a text.
    if !is_scheme(url[..at].trim_start_matches(char::is_whitespace)) {
        return strip_userinfo(url);
    }
    let rest = &url[at + 3..];
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    match authority.rfind('@') {
        Some(user_end) => format!("{}{}", &url[..at + 3], &rest[user_end + 1..]),
        None => url.to_owned(),
    }
}

/// Every `scheme://userinfo@` in `text` without its userinfo: a message can
/// name several addresses. A later `@` in a path stays. As Swift's pattern
/// `([A-Za-z][A-Za-z0-9+.-]*://)[^/?#\s]*@`, replaced by its scheme: the
/// userinfo runs to the last `@` before a `/`, `?`, `#` or space.
pub fn strip_userinfo(text: &str) -> String {
    if !text.contains("://") || !text.contains('@') {
        return text.to_owned();
    }
    let scheme_char = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut taken = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find("://") {
        let colon = from + found;
        from = colon + 3;
        // A scheme: the characters a scheme may have before `://`, a letter among them.
        let before = &text[taken..colon];
        let start = before
            .char_indices()
            .rev()
            .find(|(_, c)| !scheme_char(*c))
            .map_or(0, |(at, c)| at + c.len_utf8());
        let run = &before[start..];
        if !run.chars().any(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let rest = &text[from..];
        let span = &rest[..rest
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .unwrap_or(rest.len())];
        if let Some(at) = span.rfind('@') {
            out.push_str(&text[taken..from]);
            from += at + 1;
            taken = from;
        }
    }
    out.push_str(&text[taken..]);
    out
}

/// An address's host as Foundation's `URL.host` reads it: after a valid
/// scheme's `://`, without userinfo, port or an IPv6 host's brackets.
pub fn url_host(url: &str) -> Option<String> {
    let at = url.find("://")?;
    if !is_scheme(&url[..at]) {
        return None;
    }
    let rest = &url[at + 3..];
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host_port = authority.rfind('@').map_or(authority, |at| &authority[at + 1..]);
    let host = match host_port.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or(inner),
        None => host_port.rsplit_once(':').map_or(host_port, |(host, _)| host),
    };
    (!host.is_empty()).then(|| host.to_owned())
}
