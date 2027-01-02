//! What a send is made of (Swift's `APIWorkspace.setup`): the request's text
//! as the editor holds it, saved or not; its collection's and folders' files;
//! the environment picked, its secrets filled in from the store; what the runs
//! before it left. Pure, but for the files it reads.

use std::collections::BTreeMap;
use std::path::Path;

use overterm_api::bru::BruFile;
use overterm_api::collection::Collection;
use overterm_api::plan::Context;
use overterm_api::response::Options;
use overterm_api::secrets::EnvironmentSecrets;
use overterm_api::variables::Variables;
use overterm_api_script::execution::{RunResult, Setup};

use crate::hub::Wishes;

/// What the runs of a collection leave for the runs after them, for the
/// session (Swift's `APISession`).
#[derive(Clone, Debug, Default)]
pub struct Left {
    pub runtime: BTreeMap<String, String>,
    pub runtime_json: BTreeMap<String, String>,
    /// What `bru.setEnvVar` set, by environment.
    pub environment: BTreeMap<String, BTreeMap<String, String>>,
}

impl Left {
    /// What a run changed, and only that: two requests out at once each began
    /// from the same variables, and the one ending last mustn't write back
    /// over what the other set (Swift's `record`).
    pub fn keep(&mut self, setup: &Setup, result: &RunResult) {
        changed(&mut self.runtime, &setup.runtime, &result.runtime);
        changed(&mut self.runtime_json, &setup.runtime_json, &result.runtime_json);
        if let Some(name) = &setup.environment_name
            && !result.environment.is_empty()
        {
            let kept = self.environment.entry(name.clone()).or_default();
            kept.extend(result.environment.clone());
        }
    }
}

fn changed(
    kept: &mut BTreeMap<String, String>,
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
) {
    let names: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for name in names {
        if before.get(name) != after.get(name) {
            match after.get(name) {
                Some(value) => kept.insert(name.clone(), value.clone()),
                None => kept.remove(name),
            };
        }
    }
}

/// An environment's file, read now.
pub fn environment_file(collection: &Collection, name: &str) -> Option<BruFile> {
    let found = collection.environments.iter().find(|it| it.name == name)?;
    std::fs::read_to_string(&found.path).ok().map(|text| BruFile::parse(&text))
}

/// The environment's variables, its secrets filled in from the store and what
/// scripts set on it this session (Swift's `environmentValues`).
pub fn environment_values(
    collection: &Collection,
    name: Option<&str>,
    secrets: &EnvironmentSecrets,
    left: Option<&Left>,
) -> BTreeMap<String, String> {
    let Some(name) = name else { return BTreeMap::new() };
    let Some(file) = environment_file(collection, name) else { return BTreeMap::new() };
    let mut values = Variables::map(&file.pairs("vars"));
    for secret in file.secret_names() {
        let kept = secrets.value(&collection.root, name, &secret);
        let value = kept.or_else(|| values.get(&secret).cloned()).unwrap_or_default();
        values.insert(secret, value);
    }
    if let Some(set) = left.and_then(|it| it.environment.get(name)) {
        values.extend(set.clone());
    }
    values
}

/// The environment's variables as its file has them, without its secrets.
pub fn open_values(collection: &Collection, name: Option<&str>) -> BTreeMap<String, String> {
    let file = name.and_then(|it| environment_file(collection, it));
    let Some(file) = file else { return BTreeMap::new() };
    let mut values = Variables::map(&file.pairs("vars"));
    for secret in file.secret_names() {
        values.remove(&secret);
    }
    values
}

/// How a request is sent: the app's settings, under its own `settings` block.
pub fn options(
    file: &BruFile,
    wishes: &Wishes,
    relaxed: &std::collections::BTreeSet<String>,
) -> Options {
    let mut options = Options {
        timeout: wishes.timeout,
        follow_redirects: wishes.follow_redirects,
        verify_tls: wishes.verify_tls,
        unverified_hosts: relaxed.clone(),
    };
    if let Some(timeout) = file.request_timeout() {
        options.timeout = timeout as f64 / 1000.0;
    }
    if let Some(follows) = file.follows_redirects() {
        options.follow_redirects = follows;
    }
    options
}

/// What a request's run is given.
pub struct Around<'a> {
    pub collection: Option<&'a Collection>,
    pub environment: Option<String>,
    pub environment_values: BTreeMap<String, String>,
    pub left: Option<&'a Left>,
    /// The program's environment, for `process.env`.
    pub process: BTreeMap<String, String>,
    pub wishes: Wishes,
    /// The collection's hosts whose certificates aren't checked.
    pub relaxed: std::collections::BTreeSet<String>,
    pub boundary: String,
}

/// Everything `file`, at `path`, needs to be run.
pub fn setup(file: &BruFile, path: &Path, around: Around<'_>) -> Setup {
    let mut setup = Setup {
        file: file.clone(),
        request_name: file.name(),
        options: options(file, &around.wishes, &around.relaxed),
        script_flow: "sandwich".into(),
        boundary: around.boundary,
        process_env: around.process,
        ..Setup::default()
    };
    if let Some(collection) = around.collection {
        setup.collection_name = collection.name.clone();
        setup.collection_root = Some(collection.root.to_string_lossy().into_owned());
        setup.collection_file = collection.collection_file();
        setup.folder_files = collection
            .folders_containing(path)
            .iter()
            .filter_map(|it| Collection::folder_file(it))
            .collect();
        setup.script_flow = collection.script_flow.clone();
        setup.environment_name = around.environment;
        setup.environment = around.environment_values;
        if let Some(left) = around.left {
            setup.runtime = left.runtime.clone();
            setup.runtime_json = left.runtime_json.clone();
        }
        setup.process_env.extend(collection.dot_env());
    }
    setup
}

/// The context the URL and headers are filled in with, to name what nothing
/// defines before Send.
pub fn context(setup: &Setup) -> Context {
    Context {
        collection_root: setup.collection_root.clone(),
        collection_file: setup.collection_file.clone(),
        folder_files: setup.folder_files.clone(),
        variables: Variables {
            environment: setup.environment.clone(),
            runtime: setup.runtime.clone(),
            process_env: setup.process_env.clone(),
            ..Variables::default()
        },
        ..Context::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_keeps_only_what_it_changed() {
        let mut left = Left::default();
        left.runtime.insert("token".into(), "new".into());
        let setup = Setup {
            runtime: BTreeMap::from([("token".into(), "old".into()), ("id".into(), "1".into())]),
            environment_name: Some("Local".into()),
            ..Setup::default()
        };
        let result = RunResult {
            runtime: BTreeMap::from([("token".into(), "old".into()), ("id".into(), "2".into())]),
            environment: BTreeMap::from([("host".into(), "h".into())]),
            ..RunResult::default()
        };
        left.keep(&setup, &result);
        assert_eq!(left.runtime["token"], "new", "another run's token stays");
        assert_eq!(left.runtime["id"], "2");
        assert_eq!(left.environment["Local"]["host"], "h");
    }

    #[test]
    fn a_requests_settings_go_over_the_apps() {
        let file = BruFile::parse(
            "get {\n  url: x\n}\n\nsettings {\n  timeout: 2500\n  followRedirects: false\n}\n",
        );
        let options = options(&file, &Wishes::default(), &Default::default());
        assert_eq!(options.timeout, 2.5);
        assert!(!options.follow_redirects);
    }
}
