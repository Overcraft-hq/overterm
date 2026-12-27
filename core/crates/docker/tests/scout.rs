//! Docker Scout read as Swift reads it (`Tests/Answers/docker`).

use overterm_answers::{load, text, texts};
use overterm_docker::scout::{self, Failure, Filter, Finding, Package, Report, Severity};
use serde_json::{Value, json};

fn package(package: &Package) -> Value {
    json!({
        "purl": package.purl, "type": package.kind, "namespace": package.namespace, "name": package.name,
        "version": package.version, "displayName": package.display_name(), "reference": package.reference(),
    })
}

fn finding(finding: &Finding) -> Value {
    json!({
        "vulnerability": finding.vulnerability, "severity": finding.severity.title(), "score": finding.score.map(scout::score_text),
        "package": package(&finding.package), "affected": finding.affected, "fixedIn": finding.fixed_in, "advisory": finding.advisory,
        "summary": finding.summary, "epss": finding.epss.map(|it| format!("{it:.6}")), "id": finding.id(), "fixable": finding.fixable(),
    })
}

#[test]
fn reports() {
    let answers = load("docker", "scout-report");
    answers.check(|input| {
        let Some(report) = Report::parse(text(input, "output")) else { return Value::Null };
        let ordered: Vec<Finding> = Filter::default().groups(&report.findings).into_iter().flat_map(|it| it.findings).collect();
        json!({
            "findings": report.findings.iter().map(finding).collect::<Vec<_>>(), "dropped": report.dropped, "scoutVersion": report.scout_version,
            "counts": Severity::ALL.map(|it| report.count(it)), "fixable": report.fixable(), "packages": report.packages(),
            "shortSummary": report.short_summary(), "sentence": report.sentence(), "lines": report.lines(&ordered, 300, None),
            "linesShort": report.lines(&ordered, 3, None), "linesBudget": report.lines(&ordered, 300, Some(300)),
        })
    });
    answers.survives("output", 64, Report::parse);
}

#[test]
fn packages() {
    let answers = load("docker", "scout-purl");
    answers.check(|input| json!(Package::of_purl(text(input, "purl")).map(|it| package(&it))));
    answers.survives("purl", 128, Package::of_purl);
    load("docker", "scout-package-message").check(|input| {
        json!(Package::of_message(input["message"].as_str()).map(|it| package(&it)))
    });
    load("docker", "scout-severity").check(|input| {
        let word = input["word"].as_str();
        json!({
            "word": Severity::of_word(word).title(), "letter": Severity::of_word(word).letter(),
            "level": Severity::of_level(word).map(Severity::title),
        })
    });
}

#[test]
fn filters() {
    load("docker", "scout-filter").check(|input| {
        let report = Report::parse(text(input, "output")).expect("the fixture");
        let wanted = texts(input, "severities");
        let filter = Filter {
            severities: Severity::ALL.into_iter().filter(|it| wanted.iter().any(|name| name == it.title())).collect(),
            fixable_only: input["fixableOnly"].as_bool().expect("fixable"),
            text: text(input, "text").to_owned(),
        };
        json!({
            "isEmpty": filter.is_empty(),
            "groups": filter.groups(&report.findings).iter().map(|group| json!({
                "severity": group.severity.title(), "findings": group.findings.iter().map(Finding::id).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    });
}

#[test]
fn failures() {
    let answers = load("docker", "scout-failure");
    answers.check(|input| {
        let status = input["status"].as_i64().expect("a status") as i32;
        json!(
            Failure::classify(status, text(input, "stderr"), text(input, "stdout"), "redis:7", 10)
                .message()
        )
    });
    answers.survives("stderr", 128, |stderr| Failure::classify(2, stderr, "", "x", 10).message());
    load("docker", "scout-failure-words").check(|input| {
        let failure = match text(input, "failure") {
            "isolated" => Failure::Isolated,
            "noDocker" => Failure::NoDocker,
            "notInstalled" => Failure::NotInstalled,
            "signedOut" => Failure::SignedOut,
            "notFound(\"x\")" => Failure::NotFound("x".to_owned()),
            "timedOut(minutes: 1)" => Failure::TimedOut { minutes: 1 },
            "timedOut(minutes: 3)" => Failure::TimedOut { minutes: 3 },
            _ => Failure::Unreadable,
        };
        json!(failure.message())
    });
}

#[test]
fn progress() {
    let answers = load("docker", "scout-progress");
    answers.check(|input| {
        let text = text(input, "text");
        json!({
            "progress": scout::progress(text), "indexed": scout::indexed_packages(text),
            "lines": scout::lines_of(&scout::clean(text)), "clean": scout::clean(text),
        })
    });
    answers.survives("text", 128, scout::progress);
    load("docker", "scout-output").check(|input| {
        let mut output = scout::Output::default();
        json!(
            texts(input, "pieces")
                .iter()
                .map(|it| output.append(it.as_bytes()))
                .collect::<Vec<_>>()
        )
    });
    load("docker", "scout-arguments")
        .check(|input| json!(scout::arguments(text(input, "image"), input["platform"].as_str())));
}
