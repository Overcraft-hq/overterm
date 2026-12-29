//! A remote image of a note, fetched when the person asks for it: by this app
//! and not by the page, with no cookies and nothing of the person's sent, an
//! image only and 20 MB at most.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use overterm_browser::url::Url;
use overterm_net::{Address, Cancel, Limits, Net, Request, Response};

const LIMITS: Limits = Limits { body: 20 << 20, timeout: Duration::from_secs(15) };
/// How often a server may send it on.
const REDIRECTS: usize = 5;

/// Where a request goes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    is_tls: bool,
    /// As a socket wants it, and as a header says it.
    host: String,
    named: String,
    port: u16,
    path: String,
}

impl Place {
    fn of(address: &str) -> Option<Self> {
        let url = Url::parse(address)?;
        let is_tls = match url.scheme_lowercased()?.as_str() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let host = url.encoded_host().filter(|it| !it.is_empty())?.to_ascii_lowercase();
        let bare = host.trim_start_matches('[').trim_end_matches(']').to_owned();
        let known = if is_tls { 443 } else { 80 };
        let port = url.port().map_or(Some(known), |it| u16::try_from(it).ok())?;
        let named = if bare.contains(':') { format!("[{bare}]") } else { bare.clone() };
        let named = if port == known { named } else { format!("{named}:{port}") };
        let mut path = url.encoded_path().to_owned();
        if !path.starts_with('/') {
            path.insert(0, '/');
        }
        if let Some(query) = url.query() {
            path = format!("{path}?{query}");
        }
        Some(Self { is_tls, host: bare, named, port, path })
    }

    fn is_here(&self) -> bool {
        ["127.0.0.1", "localhost", "::1"].contains(&self.host.as_str())
    }

    /// The one a server sends to from here.
    fn sent_to(&self, location: &str) -> Option<Self> {
        let scheme = if self.is_tls { "https" } else { "http" };
        let location = location.trim();
        if let Some(rest) = location.strip_prefix("//") {
            return Self::of(&format!("{scheme}://{rest}"));
        }
        if location.starts_with('/') {
            return Self::of(&format!("{scheme}://{}{location}", self.named));
        }
        let has_scheme = location.split(['/', '?', '#']).next().is_some_and(|it| it.contains(':'));
        if has_scheme {
            return Self::of(location);
        }
        let path = self.path.split('?').next().unwrap_or("/");
        let folder = &path[..=path.rfind('/')?];
        Self::of(&format!("{scheme}://{}{folder}{location}", self.named))
    }
}

/// The image as the page takes it, `data:image/…`; None when there is none to
/// be had. Blocks. `only_here`: an isolated run asks this computer alone.
pub fn image(net: &Net, address: &str, only_here: bool) -> Option<String> {
    let mut place = Place::of(address)?;
    for _ in 0..=REDIRECTS {
        if only_here && !place.is_here() {
            return None;
        }
        let (host, port) = (place.host.clone(), place.port);
        let to =
            if place.is_tls { Address::Tls { host, port } } else { Address::Tcp { host, port } };
        let transport = net.transport(to, place.named.clone()).limits(LIMITS);
        let request = Request::get(place.path.clone()).header("Accept", "image/*");
        let answer = transport.send_blocking(request, &Cancel::default()).ok()?;
        if !matches!(answer.status, 301 | 302 | 303 | 307 | 308) {
            return accepted(&answer);
        }
        place = place.sent_to(answer.header("location")?)?;
    }
    None
}

fn accepted(answer: &Response) -> Option<String> {
    let kind = answer.header("content-type")?.split(';').next()?.trim().to_ascii_lowercase();
    let is_word =
        |it: &str| it.bytes().all(|it| it.is_ascii_alphanumeric() || b"+-.".contains(&it));
    let is_image = kind.strip_prefix("image/").is_some_and(|it| !it.is_empty() && is_word(it));
    ((200..300).contains(&answer.status) && is_image && answer.body.len() <= LIMITS.body)
        .then(|| format!("data:{kind};base64,{}", STANDARD.encode(&answer.body)))
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn where_a_request_goes() {
        let place = |it| Place::of(it).map(|it| (it.is_tls, it.host, it.named, it.port, it.path));
        let said = |tls, host: &str, named: &str, port, path: &str| {
            Some((tls, host.to_owned(), named.to_owned(), port, path.to_owned()))
        };
        assert_eq!(
            place("https://A.test/x.png?q=1#f"),
            said(true, "a.test", "a.test", 443, "/x.png?q=1")
        );
        assert_eq!(place("http://a.test:81"), said(false, "a.test", "a.test:81", 81, "/"));
        assert_eq!(place("http://[::1]:81/a"), said(false, "::1", "[::1]:81", 81, "/a"));
        for other in ["file:///etc/passwd", "ftp://a.test/x", "x.png", "https:///x"] {
            assert_eq!(place(other), None, "{other}");
        }
        let from = Place::of("https://a.test/b/c.png?d").unwrap();
        let sent =
            |to| from.sent_to(to).map(|it| format!("{} {} {}", it.is_tls, it.named, it.path));
        assert_eq!(sent("e.png").as_deref(), Some("true a.test /b/e.png"));
        assert_eq!(sent("/e?at=1:2").as_deref(), Some("true a.test /e?at=1:2"));
        assert_eq!(sent("//b.test/e").as_deref(), Some("true b.test /e"));
        assert_eq!(sent("http://b.test/e").as_deref(), Some("false b.test /e"));
        assert_eq!(sent("file:///e"), None);
    }

    #[test]
    fn only_an_image_is_taken_and_nothing_of_the_person_is_sent() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let top = format!("http://{}", server.local_addr().unwrap());
        let serving = std::thread::spawn(move || {
            let mut heard = Vec::new();
            for _ in 0..4 {
                let (mut caller, _) = server.accept().unwrap();
                let mut said = Vec::new();
                let mut part = [0; 1024];
                while !said.windows(4).any(|it| it == b"\r\n\r\n") {
                    let read = caller.read(&mut part).unwrap();
                    assert!(read > 0);
                    said.extend_from_slice(&part[..read]);
                }
                let said = String::from_utf8(said).unwrap().to_ascii_lowercase();
                let answer = match said.split(' ').nth(1).unwrap() {
                    "/moved" => "302 Found\r\nLocation: a.png\r\nContent-Length: 0\r\n\r\n",
                    "/a.png" => {
                        "200 OK\r\nSet-Cookie: a=b\r\nContent-Type: Image/PNG; x=y\r\nContent-Length: 3\r\n\r\nabc"
                    }
                    "/page" => "200 OK\r\nContent-Type: text/html\r\nContent-Length: 3\r\n\r\nabc",
                    _ => "404 Not Found\r\nContent-Type: image/png\r\nContent-Length: 0\r\n\r\n",
                };
                let answer = format!(
                    "HTTP/1.1 {}",
                    answer.replace("\r\n\r\n", "\r\nConnection: close\r\n\r\n")
                );
                caller.write_all(answer.as_bytes()).unwrap();
                heard.push(said);
            }
            heard
        });
        let net = Net::new().unwrap();
        let got = |path: &str| image(&net, &format!("{top}{path}"), true);
        assert_eq!(got("/moved").as_deref(), Some("data:image/png;base64,YWJj"));
        assert_eq!(got("/page"), None);
        assert_eq!(got("/none"), None);
        // An isolated run asks no other computer.
        assert_eq!(image(&net, "http://example.invalid/a.png", true), None);
        let heard = serving.join().unwrap();
        assert!(heard.iter().all(|it| it.contains("accept: image/*") && !it.contains("cookie")));
    }
}
