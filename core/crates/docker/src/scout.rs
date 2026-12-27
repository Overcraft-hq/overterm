//! Docker Scout's `cves`, as the Vulnerabilities tab runs it: its SARIF read
//! as defensively as it can be (each field on its own, a wrong type
//! ignored), the report's words, the list's filter, and a failure said as a
//! person would want it.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

/// How bad Scout says a vulnerability is, the worst first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Unspecified,
}

impl Severity {
    pub const ALL: [Severity; 5] = [
        Severity::Critical,
        Severity::High,
        Severity::Medium,
        Severity::Low,
        Severity::Unspecified,
    ];

    /// Scout's word, any case; GitHub's moderate, Debian's negligible.
    pub fn of_word(word: Option<&str>) -> Severity {
        match word.unwrap_or("").trim_matches(is_blank).to_lowercase().as_str() {
            "critical" => Severity::Critical,
            "high" => Severity::High,
            "medium" | "moderate" => Severity::Medium,
            "low" | "negligible" => Severity::Low,
            _ => Severity::Unspecified,
        }
    }

    /// SARIF's level: error for critical and high alike.
    pub fn of_level(level: Option<&str>) -> Option<Severity> {
        match level.unwrap_or("").to_lowercase().as_str() {
            "error" => Some(Severity::High),
            "warning" => Some(Severity::Medium),
            "note" => Some(Severity::Low),
            "none" => Some(Severity::Unspecified),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Severity::Critical => "Critical",
            Severity::High => "High",
            Severity::Medium => "Medium",
            Severity::Low => "Low",
            Severity::Unspecified => "Unspecified",
        }
    }

    /// What a short summary says it with: `1C 2H`.
    pub fn letter(self) -> &'static str {
        match self {
            Severity::Critical => "C",
            Severity::High => "H",
            Severity::Medium => "M",
            Severity::Low => "L",
            Severity::Unspecified => "?",
        }
    }
}

/// Foundation's `.whitespaces`: spaces and tabs, never a line's end.
fn is_blank(it: char) -> bool {
    it.is_whitespace()
        && !matches!(it, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// `removingPercentEncoding`: None for a bad escape or bytes that aren't
/// UTF-8.
fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = text.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn decode(part: &str) -> String {
    percent_decoded(part).unwrap_or_else(|| part.to_owned())
}

/// The package a vulnerability is in, as a package URL says it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Package {
    pub purl: Option<String>,
    /// deb, apk, rpm, npm, golang, maven, pypi…
    pub kind: Option<String>,
    pub namespace: Option<String>,
    pub name: String,
    pub version: Option<String>,
}

impl Package {
    pub fn named(name: &str, version: Option<&str>) -> Package {
        Package {
            purl: None,
            kind: None,
            namespace: None,
            name: name.to_owned(),
            version: version.map(str::to_owned),
        }
    }

    /// `pkg:` then the type, the path and `@version`; qualifiers and subpath
    /// dropped, every part percent-decoded.
    pub fn of_purl(purl: &str) -> Option<Package> {
        let text = purl.trim_matches(is_blank);
        if !text.to_lowercase().starts_with("pkg:") {
            return None;
        }
        let mut rest = text.get(4..)?;
        if let Some(hash) = rest.find('#') {
            rest = &rest[..hash];
        }
        if let Some(question) = rest.find('?') {
            rest = &rest[..question];
        }
        rest = rest.trim_start_matches('/');
        let slash = rest.find('/')?;
        let kind = rest[..slash].to_lowercase();
        let mut path = &rest[slash + 1..];
        let mut version = None;
        // The version follows the last `@` past the last `/`.
        if let Some(at) = path.rfind('@')
            && !path[at..].contains('/')
        {
            version = Some(decode(&path[at + 1..]));
            path = &path[..at];
        }
        let parts: Vec<String> = path.split('/').filter(|it| !it.is_empty()).map(decode).collect();
        let name = parts.last()?.clone();
        if kind.is_empty() || name.is_empty() {
            return None;
        }
        Some(Package {
            purl: Some(text.to_owned()),
            kind: Some(kind),
            namespace: (parts.len() > 1).then(|| parts[..parts.len() - 1].join("/")),
            name,
            version: version.filter(|it| !it.is_empty()),
        })
    }

    /// A result's `Package` line: a package URL, else Scout 0.6's
    /// `name version`, split at the last space.
    pub fn of_message(value: Option<&str>) -> Option<Package> {
        let value = value?.trim_matches(is_blank);
        if value.is_empty() {
            return None;
        }
        if value.to_lowercase().starts_with("pkg:") {
            return Package::of_purl(value);
        }
        let Some(space) = value.rfind(' ') else { return Some(Package::named(value, None)) };
        let name = value[..space].trim_matches(is_blank);
        let version = value[space + 1..].trim_matches(is_blank);
        Some(if name.is_empty() {
            Package::named(version, None)
        } else {
            Package::named(name, (!version.is_empty()).then_some(version))
        })
    }

    /// As its ecosystem names it.
    pub fn display_name(&self) -> String {
        let Some(namespace) = self.namespace.as_deref().filter(|it| !it.is_empty()) else {
            return self.name.clone();
        };
        match self.kind.as_deref() {
            Some("deb" | "apk" | "rpm" | "alpm") => self.name.clone(),
            Some("maven") => format!("{namespace}:{}", self.name),
            _ => format!("{namespace}/{}", self.name),
        }
    }

    /// What Copy Package copies: its URL, else `name@version`.
    pub fn reference(&self) -> String {
        if let Some(purl) = &self.purl {
            return purl.clone();
        }
        match &self.version {
            Some(version) => format!("{}@{version}", self.name),
            None => self.name.clone(),
        }
    }
}

/// One vulnerability in one package.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub vulnerability: String,
    pub severity: Severity,
    pub score: Option<f64>,
    pub package: Package,
    pub affected: Option<String>,
    /// None: no fix yet.
    pub fixed_in: Option<String>,
    /// http or https only.
    pub advisory: Option<String>,
    pub summary: Option<String>,
    pub epss: Option<f64>,
}

impl Finding {
    pub fn id(&self) -> String {
        format!("{} {}", self.vulnerability, self.package.reference())
    }

    pub fn fixable(&self) -> bool {
        self.fixed_in.is_some()
    }
}

/// What a scan found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub findings: Vec<Finding>,
    /// Past [`Report::LIMIT`], left out.
    pub dropped: usize,
    pub scout_version: Option<String>,
    pub packages_indexed: Option<i64>,
}

/// `9.1`, `10.0`.
pub fn score_text(value: f64) -> String {
    format!("{value:.1}")
}

fn string(value: Option<&Value>) -> Option<String> {
    value?.as_str().filter(|it| !it.is_empty()).map(str::to_owned)
}

/// `as? Int`: a whole number, a boolean as 0 or 1.
fn as_int(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64().or_else(|| {
            let float = number.as_f64()?;
            (float.fract() == 0.0 && float.abs() < 9.2e18).then_some(float as i64)
        }),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

/// Swift's `Double(text)`: digits, a point, an exponent, `inf` and `nan`.
fn swift_double(text: &str) -> Option<f64> {
    let lower = text.to_lowercase();
    let digits = lower.strip_prefix(['+', '-']).unwrap_or(&lower);
    if matches!(digits, "inf" | "infinity" | "nan") {
        return lower.parse().ok();
    }
    if digits.is_empty()
        || !digits.bytes().all(|it| it.is_ascii_digit() || matches!(it, b'.' | b'e' | b'+' | b'-'))
    {
        return None;
    }
    text.parse().ok()
}

/// What URL(string:) takes as a web page: `http`/`https`, a host, no
/// character a URL can't hold.
fn web_page(value: &str) -> bool {
    let allowed = |it: char| it.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(it);
    if !value.chars().all(allowed) {
        return false;
    }
    let Some((scheme, rest)) = value.split_once(':') else { return false };
    if !matches!(scheme.to_lowercase().as_str(), "http" | "https") {
        return false;
    }
    let Some(authority) = rest.strip_prefix("//") else { return false };
    let authority = authority.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = if host.starts_with('[') { host } else { host.split(':').next().unwrap_or("") };
    !host.is_empty()
}

static PACKAGE_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^Package\s*:").expect("a pattern of our own"));

impl Report {
    pub const LIMIT: usize = 5000;

    pub fn count(&self, severity: Severity) -> usize {
        self.findings.iter().filter(|it| it.severity == severity).count()
    }

    pub fn fixable(&self) -> usize {
        self.findings.iter().filter(|it| it.fixable()).count()
    }

    /// The vulnerable packages, each once.
    pub fn packages(&self) -> usize {
        self.findings.iter().map(|it| it.package.reference()).collect::<HashSet<_>>().len()
    }

    /// `1C 2H 5M`: an image's row.
    pub fn short_summary(&self) -> String {
        let parts: Vec<String> = Severity::ALL
            .iter()
            .filter_map(|it| {
                let count = self.count(*it);
                (count > 0).then(|| format!("{count}{}", it.letter()))
            })
            .collect();
        if parts.is_empty() { "no CVEs".to_owned() } else { parts.join(" ") }
    }

    /// `1 critical, 2 high, 5 medium (3 fixable)`.
    pub fn sentence(&self) -> String {
        let parts: Vec<String> = Severity::ALL
            .iter()
            .filter_map(|it| {
                let count = self.count(*it);
                (count > 0).then(|| format!("{count} {}", it.title().to_lowercase()))
            })
            .collect();
        if parts.is_empty() {
            "No known vulnerabilities".to_owned()
        } else {
            format!("{} ({} fixable)", parts.join(", "), self.fixable())
        }
    }

    /// One line each, `limit` lines and `characters` at most, the `… and N
    /// more` that ends them.
    pub fn lines(&self, findings: &[Finding], limit: usize, characters: Option<usize>) -> String {
        let budget = characters.map_or(usize::MAX, |it| it.saturating_sub(24));
        let mut lines: Vec<String> = Vec::new();
        let mut used = 0;
        for finding in findings.iter().take(limit) {
            let mut line =
                format!("- {} {}", finding.vulnerability, finding.severity.title().to_lowercase());
            if let Some(score) = finding.score
                && finding.severity != Severity::Unspecified
            {
                line.push(' ');
                line.push_str(&score_text(score));
            }
            line.push_str(": ");
            line.push_str(&finding.package.display_name());
            if let Some(version) = &finding.package.version {
                line.push(' ');
                line.push_str(version);
            }
            if let Some(kind) = &finding.package.kind {
                line.push_str(&format!(" ({kind})"));
            }
            match &finding.fixed_in {
                Some(fixed) => line.push_str(&format!(" — fixed in {fixed}")),
                None => line.push_str(" — no fix yet"),
            }
            if let Some(advisory) = &finding.advisory {
                line.push_str(" — ");
                line.push_str(advisory);
            }
            used += line.chars().count() + 1;
            if used > budget {
                break;
            }
            lines.push(line);
        }
        if findings.len() > lines.len() {
            lines.push(format!("… and {} more", findings.len() - lines.len()));
        }
        lines.join("\n")
    }

    /// Scout's `cves --format sarif`; None when it isn't a SARIF report.
    pub fn parse(output: &str) -> Option<Report> {
        let root = json(output)?;
        let runs = root.as_object()?.get("runs")?.as_array()?;
        let mut report = Report::default();
        let mut seen = HashSet::new();
        for run in runs.iter().filter_map(Value::as_object) {
            let driver = run
                .get("tool")
                .and_then(Value::as_object)
                .and_then(|it| it.get("driver"))
                .and_then(Value::as_object);
            if report.scout_version.is_none()
                && let Some(version) = string(driver.and_then(|it| it.get("version")))
            {
                report.scout_version = Some(version);
            }
            let rules: Vec<Option<&Map<String, Value>>> = driver
                .and_then(|it| it.get("rules"))
                .and_then(Value::as_array)
                .map(|it| it.iter().map(Value::as_object).collect())
                .unwrap_or_default();
            let mut by_id: BTreeMap<String, &Map<String, Value>> = BTreeMap::new();
            for rule in rules.iter().flatten() {
                if let Some(id) = string(rule.get("id")) {
                    by_id.entry(id).or_insert(rule);
                }
            }
            for result in run
                .get("results")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
            {
                let Some(finding) = finding(result, &rules, &by_id) else { continue };
                if !seen.insert(finding.id()) {
                    continue;
                }
                if report.findings.len() < Self::LIMIT {
                    report.findings.push(finding);
                } else {
                    report.dropped += 1;
                }
            }
        }
        Some(report)
    }
}

fn finding(
    result: &Map<String, Value>,
    rules: &[Option<&Map<String, Value>>],
    by_id: &BTreeMap<String, &Map<String, Value>>,
) -> Option<Finding> {
    let rule_id = string(result.get("ruleId"));
    let mut rule: Option<&Map<String, Value>> = None;
    let indexed = as_int(result.get("ruleIndex"))
        .and_then(|it| usize::try_from(it).ok())
        .and_then(|it| rules.get(it).copied().flatten())
        .filter(|candidate| rule_id.is_none() || string(candidate.get("id")) == rule_id);
    if let Some(candidate) = indexed {
        rule = Some(candidate);
    } else if let Some(id) = &rule_id {
        rule = by_id.get(id).copied();
    }
    let id = rule_id.clone().or_else(|| string(rule.and_then(|it| it.get("id"))))?;
    let message = fields(
        &string(result.get("message").and_then(Value::as_object).and_then(|it| it.get("text")))
            .unwrap_or_default(),
    );
    let empty = Map::new();
    let properties =
        rule.and_then(|it| it.get("properties")).and_then(Value::as_object).unwrap_or(&empty);
    let strings = |key: &str| -> Vec<String> {
        properties
            .get(key)
            .and_then(Value::as_array)
            .map(|it| it.iter().filter_map(|it| string(Some(it))).collect())
            .unwrap_or_default()
    };
    let purls = strings("purls");
    let tags = strings("tags");
    let words: Vec<String> = [
        message.get("severity").cloned(),
        string(properties.get("cvssV3_severity")),
        tags.first().cloned(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let severity = match words
        .iter()
        .map(|it| Severity::of_word(Some(it)))
        .find(|it| *it != Severity::Unspecified)
    {
        Some(said) => said,
        None => Severity::of_level(string(result.get("level")).as_deref())
            .unwrap_or(Severity::Unspecified),
    };
    let package = Package::of_message(message.get("package").map(String::as_str))
        .or_else(|| purls.iter().find_map(|it| Package::of_purl(it)))
        .unwrap_or_else(|| Package::named("unknown", None));
    let fixed = message
        .get("fixed version")
        .cloned()
        .or_else(|| string(properties.get("fixed_version")))
        .filter(|it| !matches!(it.to_lowercase().as_str(), "" | "-" | "not fixed" | "none"));
    Some(Finding {
        severity,
        score: score(properties.get("security-severity")),
        package,
        affected: message
            .get("affected range")
            .cloned()
            .or_else(|| string(properties.get("affected_version"))),
        fixed_in: fixed,
        advisory: advisory(string(rule.and_then(|it| it.get("helpUri"))).as_deref(), &id),
        summary: summary(rule, &id),
        epss: message.get("epss score").and_then(|it| swift_double(it)),
        vulnerability: id,
    })
}

/// `security-severity`: 0–10 or nothing.
fn score(value: Option<&Value>) -> Option<f64> {
    let number = match value? {
        Value::String(text) => swift_double(text.trim_matches(is_blank)),
        Value::Number(number) => number.as_f64(),
        _ => None,
    }?;
    (number.is_finite() && (0.0..=10.0).contains(&number)).then_some(number)
}

/// The rule's link if it is a web page; else Scout's page for a CVE or a
/// GitHub advisory.
fn advisory(value: Option<&str>, id: &str) -> Option<String> {
    if let Some(value) = value
        && web_page(value)
    {
        return Some(value.to_owned());
    }
    if !id.starts_with("CVE-") && !id.starts_with("GHSA-") {
        return None;
    }
    let keeps = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&byte);
    let encoded: String = id
        .bytes()
        .map(|byte| if keeps(byte) { (byte as char).to_string() } else { format!("%{byte:02X}") })
        .collect();
    Some(format!("https://scout.docker.com/v/{encoded}"))
}

fn collapse(text: &str) -> String {
    text.split(char::is_whitespace).filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The advisory's words, on one line, 400 characters at most.
fn summary(rule: Option<&Map<String, Value>>, id: &str) -> Option<String> {
    let text = |key: &str| {
        string(
            rule.and_then(|it| it.get(key))
                .and_then(Value::as_object)
                .and_then(|it| it.get("text")),
        )
    };
    let mut kept = Vec::new();
    for line in text("help").unwrap_or_default().split('\n') {
        let trimmed = line.trim_matches(is_blank);
        if trimmed.starts_with("---") || trimmed.starts_with('|') || PACKAGE_LINE.is_match(trimmed)
        {
            break;
        }
        kept.push(trimmed.to_owned());
    }
    let mut summary = collapse(&kept.join(" "));
    if summary.is_empty()
        && let Some(short) = text("shortDescription").map(|it| collapse(&it))
        && short != id
    {
        summary = short;
    }
    if summary.is_empty()
        && let Some(full) = text("fullDescription").map(|it| collapse(&it))
        && full != id
    {
        summary = full;
    }
    if summary.is_empty() {
        return None;
    }
    if summary.chars().count() > 400 {
        return Some(summary.chars().take(399).chain(['…']).collect());
    }
    Some(summary)
}

/// A message's `  Key        : value` lines, by the key in lower case.
fn fields(text: &str) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    for line in text.split('\n') {
        let Some(colon) = line.find(':') else { continue };
        let key = line[..colon].trim_matches(is_blank).to_lowercase();
        let value = line[colon + 1..].trim_matches(is_blank).to_owned();
        if !key.is_empty() && !value.is_empty() {
            fields.entry(key).or_insert(value);
        }
    }
    fields
}

/// A document Foundation reads: an object or an array.
fn document(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok().filter(|it| it.is_object() || it.is_array())
}

/// The whole output as JSON; else from the first line that opens an object
/// to a closing brace — text Scout printed after the report left out.
fn json(output: &str) -> Option<Value> {
    if let Some(value) = document(output) {
        return Some(value);
    }
    let start = if output.starts_with('{') { 0 } else { output.find("\n{")? + 1 };
    let text = &output[start..];
    let mut end = text.len();
    for _ in 0..8 {
        let brace = text[..end].rfind('}')?;
        if let Some(value) = document(&text[..=brace]) {
            return Some(value);
        }
        end = brace;
    }
    None
}

/// What the list shows of a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub severities: HashSet<Severity>,
    pub fixable_only: bool,
    pub text: String,
}

impl Default for Filter {
    fn default() -> Filter {
        Filter {
            severities: Severity::ALL.into_iter().collect(),
            fixable_only: false,
            text: String::new(),
        }
    }
}

/// The findings of one severity.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub severity: Severity,
    pub findings: Vec<Finding>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.severities.len() == Severity::ALL.len()
            && !self.fixable_only
            && self.text.trim_matches(is_blank).is_empty()
    }

    pub fn matches(&self, finding: &Finding) -> bool {
        if !self.severities.contains(&finding.severity) || (self.fixable_only && !finding.fixable())
        {
            return false;
        }
        let lower = self.text.to_lowercase();
        let words: Vec<&str> =
            lower.split(char::is_whitespace).filter(|it| !it.is_empty()).collect();
        if words.is_empty() {
            return true;
        }
        let haystack = [
            finding.vulnerability.clone(),
            finding.package.display_name(),
            finding.package.purl.clone().unwrap_or_default(),
        ]
        .join(" ")
        .to_lowercase();
        words.iter().all(|word| haystack.contains(word))
    }

    /// By severity, the worst first, none empty; the highest score first
    /// (none last), then by id and package.
    pub fn groups(&self, findings: &[Finding]) -> Vec<Group> {
        let shown: Vec<&Finding> = findings.iter().filter(|it| self.matches(it)).collect();
        Severity::ALL
            .iter()
            .filter_map(|severity| {
                let mut these: Vec<Finding> = shown
                    .iter()
                    .filter(|it| it.severity == *severity)
                    .map(|it| (*it).clone())
                    .collect();
                these.sort_by(|a, b| match (a.score, b.score) {
                    (Some(x), Some(y)) if x != y => y.total_cmp(&x),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    _ => (&a.vulnerability, a.package.display_name())
                        .cmp(&(&b.vulnerability, b.package.display_name())),
                });
                (!these.is_empty()).then_some(Group { severity: *severity, findings: these })
            })
            .collect()
    }
}

/// Why a scan has no report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// An isolated run, or a test: the real Scout is never run there.
    Isolated,
    NoDocker,
    NotInstalled,
    SignedOut,
    NotFound(String),
    TimedOut {
        minutes: i64,
    },
    Unreadable,
    Failed(String),
}

impl Failure {
    pub fn message(&self) -> String {
        match self {
            Failure::Isolated => "This run doesn't run Docker Scout (an isolated run, or a test).".to_owned(),
            Failure::NoDocker => "docker isn't on this Mac: Scout is its plugin.".to_owned(),
            Failure::NotInstalled => "Docker Scout isn't installed: it comes with Docker Desktop, or as a CLI plugin (github.com/docker/scout-cli).".to_owned(),
            Failure::SignedOut => "Docker Scout needs you signed in to Docker: sign in once with docker login, or in Docker Desktop, then scan again.".to_owned(),
            Failure::NotFound(image) => format!("Scout couldn't find {image} on the engine."),
            Failure::TimedOut { minutes } => format!(
                "Scout didn't finish in {minutes} minute{}. A big image's first scan can take that long — run it in a tab to watch it.",
                if *minutes == 1 { "" } else { "s" }
            ),
            Failure::Unreadable => "Scout answered with something other than a report — run it in a tab to see what it says.".to_owned(),
            Failure::Failed(words) => format!("Docker Scout: {words}"),
        }
    }

    /// What its exit and its words mean: a timeout, no plugin, signed out,
    /// no such image — else its last lines.
    pub fn classify(
        status: i32,
        stderr: &str,
        stdout: &str,
        image: &str,
        timeout_minutes: i64,
    ) -> Failure {
        let text = clean(&format!("{stderr}\n{stdout}"));
        let lower = text.to_lowercase();
        if status == -1 && lower.contains("timed out") {
            return Failure::TimedOut { minutes: timeout_minutes };
        }
        if lower.contains("is not a docker command") {
            return Failure::NotInstalled;
        }
        if ["log in with your docker id", "docker login", "not logged in", "unauthorized"]
            .iter()
            .any(|it| lower.contains(it))
        {
            return Failure::SignedOut;
        }
        if ["image not found", "no such image", "not found in containerd store"]
            .iter()
            .any(|it| lower.contains(it))
        {
            return Failure::NotFound(image.to_owned());
        }
        let lines = lines_of(&text);
        let words = lines[lines.len().saturating_sub(6)..].join("\n");
        if words.is_empty() {
            return Failure::Failed(format!("docker scout exited with {status}"));
        }
        let count = words.chars().count();
        Failure::Failed(if count > 600 {
            format!("…{}", words.chars().skip(count - 599).collect::<String>())
        } else {
            words
        })
    }
}

/// `docker scout cves --format sarif local://<name>`: the engine's own copy,
/// as SARIF on stdout, for its own platform when known.
pub fn arguments(image: &str, platform: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = ["scout", "cves", "--format", "sarif"].map(str::to_owned).to_vec();
    if let Some(platform) = platform {
        out.extend(["--platform".to_owned(), platform.to_owned()]);
    }
    out.push(format!("local://{image}"));
    out
}

static OSC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("\u{1B}\\][^\u{07}\u{1B}]*(?:\u{07}|\u{1B}\\\\)").expect("a pattern of our own")
});
static CSI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("\u{1B}\\[[0-9;?]*[ -/]*[@-~]").expect("a pattern of our own"));
static ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("\u{1B}[@-_]").expect("a pattern of our own"));

/// Without ANSI's colours and cursor moves and titles.
pub fn clean(text: &str) -> String {
    let text = OSC.replace_all(text, "");
    let text = CSI.replace_all(&text, "");
    ESCAPE.replace_all(&text, "").into_owned()
}

/// A spinner's frame, a tick, a cross, a bullet.
fn is_glyph(it: char) -> bool {
    "✓✔✗✘•·⨯".contains(it) || (0x2800..=0x28FF).contains(&(it as u32))
}

/// The text's lines as a terminal would leave them: split at each carriage
/// return too, the leading glyphs off, empty ones and half a character left
/// out.
pub fn lines_of(text: &str) -> Vec<String> {
    text.split(['\n', '\r'])
        .filter(|it| !it.is_empty())
        .filter_map(|line| {
            let kept = line.trim_start_matches(|it: char| is_glyph(it) || it.is_whitespace());
            let mut trimmed = kept.trim_matches(is_blank).to_owned();
            while trimmed.ends_with('\u{FFFD}') {
                trimmed.pop();
            }
            let trimmed = trimmed.trim_matches(is_blank).to_owned();
            (!trimmed.is_empty() && !trimmed.chars().all(|it| is_glyph(it) || it.is_whitespace()))
                .then_some(trimmed)
        })
        .collect()
}

/// Scout's latest line, 160 characters at most.
pub fn progress(stderr: &str) -> Option<String> {
    let last = lines_of(&clean(stderr)).pop()?;
    Some(if last.chars().count() > 160 {
        last.chars().take(159).chain(['…']).collect()
    } else {
        last
    })
}

static INDEXED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\d+) packages indexed|Indexed (\d+) packages").expect("a pattern of our own")
});

/// How many packages Scout says it indexed.
pub fn indexed_packages(text: &str) -> Option<i64> {
    let found = INDEXED.captures_iter(text).last()?;
    (1..found.len()).find_map(|group| found.get(group).and_then(|it| it.as_str().parse().ok()))
}

/// Scout's stderr as it comes: its latest line, when it changed.
#[derive(Clone, Debug, Default)]
pub struct Output {
    buffer: Vec<u8>,
    said: Option<String>,
}

impl Output {
    const KEPT: usize = 32 << 10;

    pub fn append(&mut self, chunk: &[u8]) -> Option<String> {
        self.buffer.extend_from_slice(chunk);
        if self.buffer.len() > Self::KEPT {
            self.buffer.drain(..self.buffer.len() - Self::KEPT);
        }
        let line = progress(&String::from_utf8_lossy(&self.buffer))?;
        if self.said.as_ref() == Some(&line) {
            return None;
        }
        self.said = Some(line.clone());
        Some(line)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.buffer).into_owned()
    }
}
