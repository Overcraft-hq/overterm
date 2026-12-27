//! A `.apns` payload read before it is pushed (Swift's `SimulatorPush`):
//! `simctl push` takes a JSON object with an `aps` key, 4096 bytes at most,
//! and the app either from its "Simulator Target Bundle" key or as an
//! argument.

use serde_json::Value;

use crate::setting;

/// `simctl push`'s limit on a payload.
pub const MAX_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    TooLarge(usize),
    NotAnObject,
    NoAps,
}

impl Problem {
    /// After the file's name: "order.apns is 5000 bytes — …".
    pub fn said(&self) -> String {
        match self {
            Problem::TooLarge(bytes) => {
                format!("is {bytes} bytes — a push payload is {MAX_BYTES} at most")
            }
            Problem::NotAnObject => "isn't a JSON object".to_owned(),
            Problem::NoAps => "has no \"aps\" key".to_owned(),
        }
    }
}

/// The payload's own target, none when it names none — then the bundle
/// identifier is asked.
pub fn target_bundle(data: &[u8]) -> Result<Option<String>, Problem> {
    if data.len() > MAX_BYTES {
        return Err(Problem::TooLarge(data.len()));
    }
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        return Err(Problem::NotAnObject);
    };
    if !object.contains_key("aps") {
        return Err(Problem::NoAps);
    }
    Ok(object
        .get("Simulator Target Bundle")
        .and_then(Value::as_str)
        .and_then(setting::bundle_identifier))
}
