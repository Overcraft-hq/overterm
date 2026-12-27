//! Who a request may reach, by its head alone: nothing else of it is read
//! before.

use http::header::{AUTHORIZATION, HOST, ORIGIN};
use http::request::Parts;
use http::{HeaderMap, HeaderName, StatusCode};

use crate::panes::Panes;

/// What of a pane a request reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Route {
    Tools(String),
    /// What its agent says of itself, on its way to the window.
    Hook(String),
}

/// The pane that `head` may reach on this server at `port`, or the status it is
/// refused with.
///
/// A page in a browser can send a request here too. It says where it comes from
/// (`Origin`), or came by a name of its own that leads here (`Host`), and is
/// refused by either, before its key is looked at.
pub(crate) fn route(head: &Parts, port: u16, panes: &Panes) -> Result<Route, StatusCode> {
    let host = host(head)?;
    let mut parts = head.uri.path().split('/').filter(|part| !part.is_empty());
    let (what, tag, more) = (parts.next(), parts.next().unwrap_or_default(), parts.next());
    // What else this computer is called is the pane's to say.
    let is_known = host == format!("127.0.0.1:{port}")
        || panes.with(tag, |pane| pane.hosts.iter().any(|own| own == host)).unwrap_or(false);
    if !is_known || is_from_a_page(&head.headers, host) {
        return Err(StatusCode::FORBIDDEN);
    }
    let route = match (what, more) {
        (Some("mcp"), None) if !tag.is_empty() => Route::Tools(tag.to_owned()),
        (Some("hook"), None) if !tag.is_empty() => Route::Hook(tag.to_owned()),
        _ => return Err(StatusCode::NOT_FOUND),
    };
    let key = the_only(&head.headers, &AUTHORIZATION).ok_or(StatusCode::UNAUTHORIZED)?;
    match panes.with(tag, |pane| pane.key.opens(key)) {
        Some(true) => Ok(route),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

/// The host it was sent to: in its one `Host`, and in its address where that
/// has one.
fn host(head: &Parts) -> Result<&str, StatusCode> {
    let host = the_only(&head.headers, &HOST).and_then(|host| std::str::from_utf8(host).ok());
    let host = host.ok_or(StatusCode::BAD_REQUEST)?;
    match head.uri.authority() {
        Some(authority) if authority != host => Err(StatusCode::BAD_REQUEST),
        _ => Ok(host),
    }
}

/// A browser says so of whatever a page sends. This server has no pages, so its
/// own address is only what some client says that isn't a browser.
fn is_from_a_page(headers: &HeaderMap, host: &str) -> bool {
    let is_own = |origin: &http::HeaderValue| {
        origin.as_bytes().strip_prefix(b"http://") == Some(host.as_bytes())
    };
    !headers.get_all(ORIGIN).iter().all(is_own)
}

/// The value of `name` where it is there once: of two, who reads takes one and
/// who checks the other.
pub(crate) fn the_only<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a [u8]> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => Some(value.as_bytes()),
        _ => None,
    }
}
