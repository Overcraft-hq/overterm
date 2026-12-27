//! One answer from a server (Swift's `HTTPResponse`, `HTTPError`).

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// The first header of `name`, any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The server's own error message (`{"message": …}`: Docker's error,
    /// Kubernetes' Status), else the body's start, else the status.
    pub fn error_message(&self) -> String {
        if let Ok(serde_json::Value::Object(object)) =
            serde_json::from_slice::<serde_json::Value>(&self.body)
            && let Some(serde_json::Value::String(message)) = object.get("message")
        {
            return message.clone();
        }
        let start = String::from_utf8_lossy(&self.body[..self.body.len().min(400)]).into_owned();
        if start.is_empty() { format!("HTTP {}", self.status) } else { start }
    }

    /// Whether the status is 2xx.
    pub fn succeeded(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Itself when it succeeded, else its error.
    pub fn ok(self) -> Result<Response, HttpError> {
        if self.succeeded() { Ok(self) } else { Err(HttpError::from(self)) }
    }
}

/// A server's error status and its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpError {
    pub status: u16,
    pub message: String,
    pub response: Option<Response>,
}

impl From<Response> for HttpError {
    fn from(response: Response) -> HttpError {
        HttpError {
            status: response.status,
            message: response.error_message(),
            response: Some(response),
        }
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HttpError {}
