//! Shields (Swift's `BrowserShields`): EasyList and EasyPrivacy as WebKit
//! content rule lists, on a page unless it is this Mac's own or its
//! network's, one of `browser.agentHosts` (as named, never `*`), or a site
//! the person turned them off for (`browser.shieldsOff`). Pure.

use crate::agent_hosts;
use crate::links;
use crate::url::Url;

/// Whether a page on `url` gets the lists.
pub fn applies(
    url: Option<&Url>,
    enabled: bool,
    site_off: &[String],
    agent_hosts: &[String],
) -> bool {
    let Some(url) = url.filter(|_| enabled) else { return false };
    if !matches!(url.scheme_lowercased().as_deref(), Some("http" | "https")) {
        return false;
    }
    let Some(host) = agent_hosts::host_of(url) else { return false };
    if links::is_local(url) {
        return false;
    }
    // The agents' hosts as named — never "*", which would turn Shields off everywhere.
    let named: Vec<&String> = agent_hosts.iter().filter(|it| *it != "*").collect();
    if agent_hosts::allows(&host, &named) {
        return false;
    }
    !agent_hosts::allows(&host, site_off)
}

/// A site's entry in `browser.shieldsOff`: its host, lowercased.
pub fn site_of(url: Option<&Url>) -> Option<String> {
    url.and_then(agent_hosts::host_of)
}

/// `browser.shieldsOff` with `site` turned off or on again.
pub fn toggling(site: &str, list: &[String], off: bool) -> Vec<String> {
    let mut rest: Vec<String> =
        list.iter().filter(|it| !it.eq_ignore_ascii_case(site)).cloned().collect();
    if off {
        rest.push(site.to_owned());
    }
    rest
}
