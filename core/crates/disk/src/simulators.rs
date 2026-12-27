//! The iOS simulators' rows, as `simctl` tells of them: nothing is walked, and
//! what goes, goes by `simctl`'s own command. Only on a Mac.

use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use overterm_platform::process::{Cancel, Command, Environment, Keep, Processes, Run};
use serde_json::Value;

use crate::sources::{Does, Source, SourceRow, Typed};
use crate::text;

/// An answer longer than this is not `simctl`'s.
const LONGEST: usize = 8_000_000;
const PATIENCE: Duration = Duration::from_secs(20);

/// Asks `xcrun simctl`.
#[derive(Debug, Clone)]
pub struct Simulators {
    processes: Processes,
    environment: Environment,
    xcrun: PathBuf,
    home: PathBuf,
}

impl Simulators {
    /// `xcrun`: `/usr/bin/xcrun`, or a stand-in.
    pub fn new(
        processes: &Processes,
        environment: &Environment,
        xcrun: PathBuf,
        home: &Path,
    ) -> Self {
        let (processes, environment) = (processes.clone(), environment.clone());
        Self { processes, environment, xcrun, home: home.to_owned() }
    }

    /// `None`: it didn't answer.
    fn ask(&self, arguments: &[&str]) -> Option<Value> {
        let command = Command::new(&self.xcrun, self.environment.clone())
            .args(["simctl"])
            .args(arguments.iter().copied())
            .directory(&self.home);
        let run =
            Run::new(command).timeout(Some(PATIENCE)).keep_stdout(Keep::FirstThenStop(LONGEST));
        let ended = self.processes.run(run, &Cancel::default()).ok()?;
        serde_json::from_slice(&ended.stdout).ok().filter(|_| ended.succeeded())
    }
}

impl Source for Simulators {
    fn id(&self) -> &str {
        "simulators"
    }

    fn roots(&self) -> Vec<PathBuf> {
        vec![self.home.join("Library/Developer")]
    }

    fn read(&self) -> Vec<SourceRow> {
        // Without them `xcrun` would offer to install Xcode's tools.
        if !self.home.join("Library/Developer/CoreSimulator").is_dir() {
            return Vec::new();
        }
        let devices = self.ask(&["list", "-j", "devices"]).unwrap_or_default();
        let systems = self.ask(&["runtime", "list", "-j"]).unwrap_or_default();
        rows(&devices, &systems, &self.home)
    }
}

/// The rows of `simctl list -j devices` and `simctl runtime list -j`. What
/// isn't said there has no row, and is not guessed.
fn rows(devices: &Value, systems: &Value, home: &Path) -> Vec<SourceRow> {
    let time = |value: &Value| value.as_str().and_then(|text| text.parse::<Timestamp>().ok());
    let row = |id: String, name: String, size, note: &str, does| SourceRow {
        id,
        name,
        size: Some(size),
        is_partial: false,
        note: note.to_owned(),
        path: None,
        does,
        last_used: None,
        is_strong: false,
    };
    let mut rows = Vec::new();
    let by_system = devices["devices"].as_object().into_iter().flat_map(|all| all.values());
    let all: Vec<&Value> = by_system.filter_map(Value::as_array).flatten().collect();
    let size = |device: &&&Value| device["dataPathSize"].as_u64();
    if all.iter().any(|device| size(&device).is_some()) {
        let used =
            |device: &&Value| time(&device["lastBootedAt"]).or_else(|| time(&device["lastUsedAt"]));
        rows.push(SourceRow {
            path: Some(home.join("Library/Developer/CoreSimulator/Devices")),
            last_used: all.iter().filter_map(used).max(),
            ..row(
                "devices".to_owned(),
                format!("Simulator devices ({})", all.len()),
                all.iter().filter_map(|device| size(&device)).sum(),
                "each device’s apps and data — a device is deleted in Xcode’s Devices window or \
                 with simctl",
                Does::Nothing("Xcode’s Devices window deletes them".to_owned()),
            )
        });
    }
    let unavailable = || all.iter().filter(|device| device["isAvailable"] == false);
    if unavailable().next().is_some() {
        rows.push(row(
            "unavailable".to_owned(),
            format!("Unavailable simulators ({})", unavailable().count()),
            unavailable().filter_map(|device| size(&device)).sum(),
            "devices whose runtime is gone: nothing launches them",
            Does::Types(Typed::unavailable_simulators()),
        ));
    }
    let mut systems: Vec<(&String, &Value)> = systems.as_object().into_iter().flatten().collect();
    systems.sort_by_key(|(key, _)| *key);
    for (key, system) in systems {
        let Some(size) = system["sizeBytes"].as_u64() else { continue };
        let id = system["identifier"].as_str().unwrap_or(key);
        let version = text::shown(system["version"].as_str().unwrap_or_default());
        let platform = platform(system["platformIdentifier"].as_str().unwrap_or_default());
        let name = [platform, &version, "runtime"];
        let name: Vec<&str> = name.into_iter().filter(|word| !word.is_empty()).collect();
        let typed = Typed::simulator_system(id).filter(|_| system["deletable"] == true);
        let is_strong = typed.is_some();
        let note = if is_strong {
            "Xcode downloads it again, several GB, when a project needs it"
        } else {
            ""
        };
        let does = typed
            .map_or_else(|| Does::Nothing("Xcode’s own, not deletable".to_owned()), Does::Types);
        rows.push(SourceRow {
            last_used: time(&system["lastUsedAt"]),
            is_strong,
            ..row(format!("runtime:{id}"), name.join(" "), size, note, does)
        });
    }
    rows
}

/// `com.apple.platform.iphonesimulator`.
fn platform(id: &str) -> &'static str {
    match id {
        "com.apple.platform.iphonesimulator" => "iOS",
        "com.apple.platform.appletvsimulator" => "tvOS",
        "com.apple.platform.watchsimulator" => "watchOS",
        "com.apple.platform.xrsimulator" => "visionOS",
        _ => "Simulator",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_simctl_says_becomes_rows_and_nothing_is_guessed() {
        let devices = json!({"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-17-2": [
            {"udid": "A", "isAvailable": true, "dataPathSize": 1_000_000,
             "lastBootedAt": "2026-12-01T10:00:00Z"},
            {"udid": "B", "isAvailable": false, "dataPathSize": 500_000},
        ]}});
        let id = "6F2A3E10-8C77-4E0B-9D5A-1B2C3D4E5F60";
        let ios = "com.apple.platform.iphonesimulator";
        let systems = json!({
            id: {"identifier": id, "version": "17.2", "platformIdentifier": ios,
                 "sizeBytes": 7_000_000_000_u64, "deletable": true},
            "X": {"identifier": "X", "version": "16.0", "platformIdentifier": ios,
                  "sizeBytes": 6_000_000_000_u64, "deletable": true},
            "Y": {"version": "1.0"},
        });
        let rows = rows(&devices, &systems, Path::new("/h"));
        let names: Vec<&str> = rows.iter().map(|row| &*row.name).collect();
        assert_eq!(
            names,
            [
                "Simulator devices (2)",
                "Unavailable simulators (1)",
                "iOS 17.2 runtime",
                "iOS 16.0 runtime"
            ]
        );
        assert_eq!(rows[0].size, Some(1_500_000));
        assert_eq!(rows[0].last_used, "2026-12-01T10:00:00Z".parse().ok());
        let line = |row: &SourceRow| match &row.does {
            Does::Types(typed) => typed.line().to_owned(),
            other => format!("{other:?}"),
        };
        assert_eq!(line(&rows[1]), "xcrun simctl delete unavailable");
        assert_eq!(line(&rows[2]), format!("xcrun simctl runtime delete {id}"));
        assert!(matches!(rows[3].does, Does::Nothing(_)), "X is no UUID");
        assert!(super::rows(&Value::Null, &json!([1]), Path::new("/h")).is_empty());
    }
}
