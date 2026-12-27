//! What a compose project's files say that its containers' labels don't:
//! which services `compose watch` would watch, which it builds and from
//! where, and the profiles the files name. Asked of `docker compose config`,
//! which reads the files and never the engine; only names are kept. Swift's
//! `ComposeFacts`.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use overterm_platform::process::Cancel;
use unicode_segmentation::UnicodeSegmentation;

use crate::cli::{Cli, CliError};
use crate::compose::ComposeConfig;

/// What the files say; a problem when Compose couldn't read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComposeFacts {
    /// The services `up` starts that have a `develop.watch` of their own.
    pub watched: Vec<String>,
    /// The services the files build (`build:`). None when Compose couldn't say.
    pub built: Option<Vec<String>>,
    /// Every profile the files name, sorted (`config --profiles`).
    pub profiles: Vec<String>,
    /// The folder each built service is built from, absolute, on this
    /// computer (a git URL's left out).
    pub contexts: BTreeMap<String, String>,
    /// What Compose said when it couldn't read them, its first line.
    pub problem: Option<String>,
    /// The problem isn't the files' (no answer in time, no docker): asked
    /// again after [`RETRY_AFTER`]. One that is the files' stands until they
    /// change.
    pub passing: bool,
}

/// How long a view waits before asking again about a problem that isn't the
/// files'.
pub const RETRY_AFTER: Duration = Duration::from_secs(30);

/// `compose -p <name> -f <file>…`: the project by its labels, its files as
/// `up` was given them — or as given (a forgotten override's path left out).
pub fn arguments(name: &str, config_files: &[String], files: Option<&[String]>) -> Vec<String> {
    let mut words = vec!["compose".to_owned(), "-p".to_owned(), name.to_owned()];
    for file in files.unwrap_or(config_files) {
        words.extend(["-f".to_owned(), file.clone()]);
    }
    words
}

/// `config --format json` → what the facts take of it; None when it isn't a
/// project's JSON.
pub fn from_config(json: &str) -> Option<ComposeFacts> {
    let config = ComposeConfig::parse(json).ok()?;
    let mut facts = ComposeFacts {
        watched: config.services.iter().filter(|it| it.watched).map(|it| it.name.clone()).collect(),
        built: Some(
            config
                .services
                .iter()
                .filter(|it| it.build_context.is_some())
                .map(|it| it.name.clone())
                .collect(),
        ),
        ..ComposeFacts::default()
    };
    for service in &config.services {
        if let Some(context) = service.build_context.as_ref().filter(|it| it.starts_with('/')) {
            facts.contexts.insert(service.name.clone(), context.clone());
        }
    }
    Some(facts)
}

/// `config --profiles` → each once, sorted.
pub fn profiles(output: &str) -> Vec<String> {
    let mut found: Vec<String> = output
        .split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
        .map(|it| it.trim_matches(|c: char| c == ' ' || c == '\t'))
        .filter(|it| !it.is_empty())
        .map(str::to_owned)
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Whether Compose ran and said no: the files' problem. No answer in time
/// (-1), a `docker` that didn't start (126, 127) may pass.
pub fn is_the_files(status: i32) -> bool {
    status > 0 && status != 126 && status != 127
}

/// Compose's own words ([`ComposeConfig::message`]), its first line, short.
pub fn problem(status: i32, stderr: &str) -> String {
    let message = ComposeConfig::message(status, stderr);
    let line = message
        .split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
        .find(|it| !it.is_empty())
        .unwrap_or("docker compose config failed.");
    let characters: Vec<&str> = line.graphemes(true).collect();
    if characters.len() > 200 {
        format!("{}…", characters[..199].concat())
    } else {
        line.to_owned()
    }
}

fn said(error: &CliError) -> (String, bool) {
    match error {
        CliError::Exited { status, stderr } => (problem(*status, stderr), !is_the_files(*status)),
        CliError::Cancelled => ("cancelled".to_owned(), true),
    }
}

/// Both asked, `config --format json` and `config --profiles`, through `cli`
/// in `home` (with `-f` the files are found wherever it runs). A failure
/// says Compose's first line and leaves its list empty.
pub fn read(
    cli: &Cli,
    arguments: &[String],
    home: &Path,
    timeout: Duration,
    cancel: &Cancel,
) -> ComposeFacts {
    let ask = |more: &[&str]| {
        let mut words = arguments.to_vec();
        words.extend(more.iter().map(|it| (*it).to_owned()));
        cli.compose_config(&words, Some(home), timeout, cancel)
    };
    let mut facts = ComposeFacts::default();
    let mut problems = Vec::new();
    match ask(&["config", "--format", "json"]) {
        Ok(json) => match from_config(&json) {
            Some(read) => {
                facts.watched = read.watched;
                facts.built = read.built;
                facts.contexts = read.contexts;
            }
            None => problems.push("Compose's config wasn't JSON.".to_owned()),
        },
        Err(error) => {
            let (problem, passing) = said(&error);
            problems.push(problem);
            facts.passing |= passing;
        }
    }
    match ask(&["config", "--profiles"]) {
        Ok(output) => facts.profiles = profiles(&output),
        Err(error) => {
            let (problem, passing) = said(&error);
            problems.push(problem);
            facts.passing |= passing;
        }
    }
    facts.problem = problems.into_iter().next();
    facts
}
