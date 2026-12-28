//! A WebSocket request as it is opened (Swift's `WebSocketPlan`): the URL,
//! headers and auth as an HTTP request's plan makes them — the collection's
//! and folders' headers, the request's, its auth, every `{{variable}}`
//! filled in — the scheme `ws`/`wss`, and its messages filled the same way.
//! Nothing is opened here.

use crate::bru::BruFile;
use crate::import::trim_spaces;
use crate::plan::{self, Context};
use crate::request::WebSocketMessage;

#[derive(Clone, Debug, PartialEq)]
pub struct WebSocketPlan {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub messages: Vec<WebSocketMessage>,
    /// A ping this often while connected, in seconds; `None` for none.
    pub keep_alive: Option<f64>,
}

impl WebSocketPlan {
    /// The last header of `name`, any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .rev()
            .find(|(it, _)| it.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn make(file: &BruFile, context: &Context) -> Result<WebSocketPlan, String> {
        if trim_spaces(&file.url()).is_empty() {
            return Err("Type the server's address first: ws:// or wss://.".into());
        }
        let made = plan::make(file, context, "").map_err(|it| it.to_string())?;
        // An address typed without a scheme came back http://; http(s) is
        // upgraded as Bruno's client does.
        let (scheme, rest) = made.url.split_once(':').unwrap_or(("", &made.url));
        let scheme = match scheme.to_lowercase().as_str() {
            "ws" | "http" => "ws",
            "wss" | "https" => "wss",
            _ => {
                return Err(format!(
                    "A WebSocket address starts with ws:// or wss:// — “{}” doesn't.",
                    made.url
                ));
            }
        };
        // A host left percent-escaped (an unfilled `{{variable}}`) makes no
        // URL once the scheme is ws: Foundation's `URLComponents.url` is nil.
        if crate::url::components(&made.url)
            .and_then(|it| it.host)
            .is_some_and(|it| it.contains('%'))
        {
            return Err(plan::Problem::BadUrl(made.url.clone()).to_string());
        }
        let variables = plan::variables(file, context);
        let messages = file
            .websocket_messages()
            .into_iter()
            .map(|mut message| {
                message.content = variables.interpolate(&message.content);
                message
            })
            .collect();
        // Bruno's settings name no body for the handshake; a Content-Type left
        // over from the request's body mode means nothing here.
        let headers = made
            .headers
            .into_iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case("Content-Type"))
            .collect();
        Ok(WebSocketPlan {
            url: format!("{scheme}:{rest}"),
            headers,
            messages,
            keep_alive: file.keep_alive_interval().map(|it| it as f64 / 1000.0),
        })
    }
}
