//! What `simctl list devices --json` says there is (Swift's `SimulatorList`
//! and `SimulatorDevice`), and which device the column shows.

use serde_json::Value;

/// One simulator this Mac has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub udid: String,
    pub name: String,
    /// "iOS 26.2", read from the runtime's identifier ([`runtime_name`]).
    pub runtime: String,
    pub is_booted: bool,
}

impl Device {
    /// "iPhone 17 Pro — iOS 26.2": the picker's, and the tools'.
    pub fn label(&self) -> String {
        format!("{} — {}", self.name, self.runtime)
    }
}

/// The available devices in `json`, booted first, then the newest runtime,
/// a runtime's own devices together (iOS 26.2 before watchOS 26.2), then by
/// name — the picker's order. What isn't as simctl writes it is left out,
/// never guessed: a runtime whose list holds anything but devices, a device
/// without its UDID or name, one whose runtime is gone (`isAvailable` false).
pub fn devices(json: &[u8]) -> Vec<Device> {
    let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(json) else {
        return Vec::new();
    };
    let Some(Value::Object(by_runtime)) = root.get("devices") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (identifier, value) in by_runtime {
        // Swift's `as? [[String: Any]]` takes the whole list or nothing.
        let Some(entries) = value.as_array() else { continue };
        if !entries.iter().all(Value::is_object) {
            continue;
        }
        let runtime = runtime_name(identifier);
        let version = version_of(identifier);
        for entry in entries {
            let (Some(udid), Some(name)) =
                (entry["udid"].as_str(), entry.get("name").and_then(Value::as_str))
            else {
                continue;
            };
            if available(&entry["isAvailable"]) == Some(false) {
                continue;
            }
            let is_booted = entry["state"].as_str() == Some("Booted");
            let order = (
                !is_booted,
                std::cmp::Reverse(version.first().copied().unwrap_or(0)),
                std::cmp::Reverse(version.get(1).copied().unwrap_or(0)),
                runtime.clone(),
                name.to_owned(),
                // Two of one name in one runtime: Swift's order there is
                // its dictionary's, which no run repeats. Ours is the UDID's.
                udid.to_owned(),
            );
            let device = Device {
                udid: udid.to_owned(),
                name: name.to_owned(),
                runtime: runtime.clone(),
                is_booted,
            };
            found.push((order, device));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.into_iter().map(|(_, device)| device).collect()
}

/// `isAvailable` as Foundation's `as? Bool` reads it: a boolean, or the
/// numbers 0 and 1.
fn available(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(it) => Some(*it),
        Value::Number(number) => match number.as_f64() {
            Some(0.0) => Some(false),
            Some(1.0) => Some(true),
            _ => None,
        },
        _ => None,
    }
}

/// The device the pane shows: the one picked when it is up or being booted;
/// else the first booted; else the one picked; else the first listed. The
/// list is read again every few seconds, so a pick has to hold.
pub fn shown<'a>(
    devices: &'a [Device],
    picked: Option<&str>,
    booting: Option<&str>,
) -> Option<&'a Device> {
    let chosen = picked.and_then(|udid| devices.iter().find(|it| it.udid == udid));
    if let Some(chosen) = chosen
        && (chosen.is_booted || Some(chosen.udid.as_str()) == booting)
    {
        return Some(chosen);
    }
    devices.iter().find(|it| it.is_booted).or(chosen).or(devices.first())
}

/// The part after the last `SimRuntime.`.
fn tail(identifier: &str) -> &str {
    identifier.rsplit("SimRuntime.").next().unwrap_or(identifier)
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-26-2` → `iOS 26.2`; a name of
/// another shape is left as it is.
pub fn runtime_name(identifier: &str) -> String {
    let tail = tail(identifier);
    let parts: Vec<&str> = tail.split('-').filter(|it| !it.is_empty()).collect();
    if parts.len() < 2 || !parts[1..].iter().all(|it| it.parse::<i64>().is_ok()) {
        return tail.to_owned();
    }
    format!("{} {}", parts[0], parts[1..].join("."))
}

/// The runtime's version as numbers, for ordering: iOS 26.2 over iOS 18.6.
fn version_of(identifier: &str) -> Vec<i64> {
    tail(identifier)
        .split('-')
        .filter(|it| !it.is_empty())
        .skip(1)
        .filter_map(|it| it.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_is_named_by_its_platform_and_version() {
        assert_eq!(runtime_name("com.apple.CoreSimulator.SimRuntime.iOS-26-2"), "iOS 26.2");
        assert_eq!(runtime_name("something-else"), "something-else");
    }
}
