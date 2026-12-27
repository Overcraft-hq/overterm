//! The rules about the sites a web extension asks for (Swift's
//! `BrowserExtensionSites`): which pattern a page's site is granted by, and
//! what an extension needs there. A site is never granted silently: one it
//! asks for and nobody answered stays `Ask`, its toolbar button saying so.

use std::time::{Duration, SystemTime};

use crate::url::Url;

/// A site an extension may read and change: for a day, or until taken back.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Grant {
    pub pattern: String,
    pub until: Option<SystemTime>,
}

impl Grant {
    pub fn is_live(&self, now: SystemTime) -> bool {
        self.until.is_none_or(|until| until > now)
    }
}

/// What the person answers when an extension first needs a site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Choice {
    OneDay,
    Always,
    Deny,
}

impl Choice {
    pub const ALL: [Choice; 3] = [Choice::OneDay, Choice::Always, Choice::Deny];

    pub fn name(self) -> &'static str {
        match self {
            Choice::OneDay => "oneDay",
            Choice::Always => "always",
            Choice::Deny => "deny",
        }
    }
}

/// What an extension's record says of sites (Swift's
/// `BrowserExtensionRecord`, its `grants` and `denied`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sites {
    /// The sites it may read and change.
    pub grants: Vec<Grant>,
    /// The sites the person said no to: never asked about again.
    pub denied: Vec<String>,
}

/// What an extension may do on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Access {
    /// Its manifest asks for nothing here.
    NotRequested,
    /// Granted, for a day or always.
    Granted,
    /// The person said no for this site.
    Denied,
    /// It asks for this site and nobody has answered: the toolbar's button
    /// says so, and asks when pressed.
    Ask,
}

impl Access {
    pub fn name(self) -> &'static str {
        match self {
            Access::NotRequested => "notRequested",
            Access::Granted => "granted",
            Access::Denied => "denied",
            Access::Ask => "ask",
        }
    }
}

fn is_web(scheme: &str) -> bool {
    scheme == "http" || scheme == "https"
}

/// The pattern a grant for `url`'s site is kept as: any scheme, its host.
pub fn pattern_for(url: &Url) -> Option<String> {
    let scheme = url.scheme_lowercased()?;
    let host = url.host()?.to_lowercase();
    (is_web(&scheme) && !host.is_empty()).then(|| format!("*://{host}/*"))
}

/// The site a denial is kept as: the host.
pub fn site_of(url: &Url) -> Option<String> {
    url.host().map(|it| it.to_lowercase())
}

pub fn access(sites: &Sites, requested: &[impl AsRef<str>], url: &Url, now: SystemTime) -> Access {
    if !requested.iter().any(|it| matches(it.as_ref(), url)) {
        return Access::NotRequested;
    }
    if sites.grants.iter().any(|it| it.is_live(now) && matches(&it.pattern, url)) {
        return Access::Granted;
    }
    if site_of(url).is_some_and(|site| sites.denied.contains(&site)) {
        return Access::Denied;
    }
    Access::Ask
}

/// The grant an answer makes for `url`'s site; none for a denial or a page
/// no extension may be granted (a file, about:blank).
pub fn grant(choice: Choice, url: &Url, now: SystemTime) -> Option<Grant> {
    let pattern = pattern_for(url)?;
    match choice {
        Choice::OneDay => {
            Some(Grant { pattern, until: Some(now + Duration::from_secs(24 * 60 * 60)) })
        }
        Choice::Always => Some(Grant { pattern, until: None }),
        Choice::Deny => None,
    }
}

/// `sites` once the person answered for `url`'s site.
pub fn answering(sites: &Sites, choice: Choice, url: &Url, now: SystemTime) -> Sites {
    let mut sites = sites.clone();
    let (Some(site), Some(pattern)) = (site_of(url), pattern_for(url)) else { return sites };
    sites.grants.retain(|it| it.pattern != pattern);
    sites.denied.retain(|it| *it != site);
    match grant(choice, url, now) {
        Some(grant) => sites.grants.push(grant),
        None => sites.denied.push(site),
    }
    sites
}

/// Grants past their day, gone.
pub fn pruned(sites: &Sites, now: SystemTime) -> Sites {
    let mut sites = sites.clone();
    sites.grants.retain(|it| it.is_live(now));
    sites
}

/// Whether a match pattern (`<all_urls>`, `*://*/*`,
/// `https://*.example.com/path*`) covers `url`. A host names any port.
pub fn matches(pattern: &str, url: &Url) -> bool {
    let (Some(scheme), Some(host)) = (url.scheme_lowercased(), url.host()) else { return false };
    let host = host.to_lowercase();
    let web = is_web(&scheme);
    if pattern == "<all_urls>" {
        return web || matches!(scheme.as_str(), "file" | "ws" | "wss");
    }
    let Some(split) = pattern.find("://") else { return false };
    let wanted = pattern[..split].to_lowercase();
    let rest = &pattern[split + 3..];
    let slash = rest.find('/').unwrap_or(rest.len());
    let mut host_pattern = rest[..slash].to_lowercase();
    let path_pattern = if slash == rest.len() { "/*" } else { &rest[slash..] };
    if wanted == "*" {
        if !web {
            return false;
        }
    } else if wanted != scheme {
        return false;
    }
    if let Some(colon) = host_pattern.rfind(':')
        && !host_pattern.ends_with(']')
    {
        host_pattern.truncate(colon);
    }
    let host_matches = if host_pattern == "*" {
        true
    } else if let Some(base) = host_pattern.strip_prefix("*.") {
        host == base || host.ends_with(&format!(".{base}"))
    } else {
        host == host_pattern
    };
    if !host_matches {
        return false;
    }
    let path = url.path();
    let path = if path.is_empty() { "/".to_owned() } else { path };
    let query = url.query().map(|it| format!("?{it}")).unwrap_or_default();
    glob(path_pattern, &(path + &query))
}

/// `*` for any run of characters; nothing else is special.
fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let Some(mut rest) = text.strip_prefix(parts[0]) else { return false };
    for (index, part) in parts.iter().enumerate().skip(1) {
        if index == parts.len() - 1 {
            return part.is_empty() || rest.ends_with(part);
        }
        if part.is_empty() {
            continue;
        }
        let Some(found) = rest.find(part) else { return false };
        rest = &rest[found + part.len()..];
    }
    true
}
