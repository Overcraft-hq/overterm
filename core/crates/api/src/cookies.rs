//! The API client's cookies, as a session's `HTTPCookieStorage` keeps them
//! for the Swift app: what each response's `Set-Cookie` leaves, and the
//! `Cookie` header a request then carries. One jar a collection, while the
//! app runs, as Bruno keeps one.

use crate::import::trim_spaces;
use crate::url;

#[derive(Clone, Debug, PartialEq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    /// Lower case; a domain cookie's with a leading dot.
    pub domain: String,
    pub path: String,
    pub secure: bool,
    /// Seconds since 1970; `None` for one that lasts the session.
    pub expires: Option<f64>,
    created: u64,
}

impl Cookie {
    fn host_only(&self) -> bool {
        !self.domain.starts_with('.')
    }

    fn matches(&self, scheme: &str, host: &str, path: &str, now: f64) -> bool {
        if self.secure && scheme != "https" {
            return false;
        }
        if self.expires.is_some_and(|it| it <= now) {
            return false;
        }
        let domain_ok = if self.host_only() {
            host == self.domain
        } else {
            host == &self.domain[1..] || host.ends_with(&self.domain)
        };
        domain_ok && path_matches(&self.path, path)
    }
}

/// RFC 6265's path-match.
fn path_matches(cookie: &str, request: &str) -> bool {
    request == cookie
        || (request.starts_with(cookie)
            && (cookie.ends_with('/') || request[cookie.len()..].starts_with('/')))
}

/// The path a cookie with none is for: the request path's folder.
fn default_path(path: &str) -> String {
    if !path.starts_with('/') {
        return "/".into();
    }
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(at) => path[..at].to_owned(),
    }
}

/// `Wdy, DD Mon YYYY HH:MM:SS GMT` (and its RFC 850 and asctime cousins,
/// as far as they read the same way) in seconds since 1970.
fn http_date(text: &str) -> Option<f64> {
    const MONTHS: [&str; 12] =
        ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let words: Vec<&str> = text.split([' ', ',', '-']).filter(|it| !it.is_empty()).collect();
    let mut day = None;
    let mut month = None;
    let mut year = None;
    let mut time = None;
    for word in words {
        let lower = word.to_lowercase();
        if let Some(at) = MONTHS.iter().position(|it| lower.starts_with(it)) {
            month = Some(at as i8 + 1);
        } else if word.contains(':') {
            let parts: Vec<i8> = word.split(':').filter_map(|it| it.parse().ok()).collect();
            if parts.len() == 3 {
                time = Some((parts[0], parts[1], parts[2]));
            }
        } else if let Ok(number) = word.parse::<i16>() {
            if day.is_none() && number <= 31 && word.len() <= 2 {
                day = Some(number as i8);
            } else {
                year = Some(if number < 70 {
                    number + 2000
                } else if number < 100 {
                    number + 1900
                } else {
                    number
                });
            }
        }
    }
    let (hour, minute, second) = time?;
    let date = jiff::civil::date(year?, month?, day?).at(hour, minute, second, 0);
    let stamp = jiff::tz::TimeZone::UTC.to_timestamp(date).ok()?;
    Some(stamp.as_second() as f64)
}

/// A collection's cookies.
#[derive(Clone, Debug, Default)]
pub struct Jar {
    cookies: Vec<Cookie>,
    made: u64,
}

impl Jar {
    /// Takes a response's `Set-Cookie` line for `address`; refused when it
    /// names a domain the address isn't in.
    pub fn take(&mut self, address: &str, line: &str, now: f64) {
        let Some(parts) = url::components(address) else { return };
        let host = parts.bare_host().unwrap_or_default().to_lowercase();
        let mut pieces = line.split(';');
        let Some((name, value)) = pieces.next().and_then(|it| it.split_once('=')) else { return };
        let name = trim_spaces(name).to_owned();
        if name.is_empty() {
            return;
        }
        let mut cookie = Cookie {
            name,
            value: trim_spaces(value).to_owned(),
            domain: host.clone(),
            path: default_path(&parts.path),
            secure: false,
            expires: None,
            created: self.made,
        };
        let mut max_age: Option<f64> = None;
        let mut expires: Option<f64> = None;
        for piece in pieces {
            let (key, value) = piece.split_once('=').unwrap_or((piece, ""));
            let value = trim_spaces(value);
            match trim_spaces(key).to_lowercase().as_str() {
                "domain" if !value.is_empty() => {
                    let domain = value.trim_start_matches('.').to_lowercase();
                    if host != domain && !host.ends_with(&format!(".{domain}")) {
                        return;
                    }
                    cookie.domain = format!(".{domain}");
                }
                "path" if value.starts_with('/') => cookie.path = value.to_owned(),
                "secure" => cookie.secure = true,
                "max-age" => max_age = value.parse::<f64>().ok(),
                "expires" => expires = http_date(value),
                _ => {}
            }
        }
        cookie.expires = max_age.map(|it| now + it).or(expires);
        self.cookies.retain(|it| {
            !(it.name == cookie.name && it.domain == cookie.domain && it.path == cookie.path)
        });
        if cookie.expires.is_some_and(|it| it <= now) {
            return;
        }
        self.made += 1;
        self.cookies.push(cookie);
    }

    /// What a request to `address` carries, longest path first; `None` for nothing.
    pub fn header(&self, address: &str, now: f64) -> Option<String> {
        let parts = url::components(address)?;
        let scheme = parts.scheme.clone().unwrap_or_default().to_lowercase();
        let host = parts.bare_host().unwrap_or_default().to_lowercase();
        let path = if parts.path.is_empty() { "/".to_owned() } else { parts.path.clone() };
        let mut sent: Vec<&Cookie> =
            self.cookies.iter().filter(|it| it.matches(&scheme, &host, &path, now)).collect();
        if sent.is_empty() {
            return None;
        }
        sent.sort_by(|a, b| {
            b.path
                .len()
                .cmp(&a.path.len())
                .then_with(|| a.domain.cmp(&b.domain))
                .then_with(|| a.name.cmp(&b.name))
                .then(a.created.cmp(&b.created))
        });
        Some(
            sent.iter()
                .map(|it| format!("{}={}", it.name, it.value))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }

    /// Every cookie still good.
    pub fn cookies(&self, now: f64) -> Vec<&Cookie> {
        self.cookies.iter().filter(|it| it.expires.is_none_or(|at| at > now)).collect()
    }

    pub fn clear(&mut self) {
        self.cookies.clear();
    }

    pub fn delete(&mut self, name: &str, domain: &str, path: &str) {
        self.cookies.retain(|it| !(it.name == name && it.domain == domain && it.path == path));
    }
}
