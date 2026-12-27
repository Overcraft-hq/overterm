//! Builds read and folded as Swift does (`Tests/Answers/docker`).

use overterm_answers::{load, text, texts};
use overterm_docker::builds::{self, BuildDetail, BuildProgress, BuildRecord, Time};
use serde_json::{Value, json};

fn seconds(value: f64) -> String {
    format!("{value:.6}")
}

fn unix(time: Option<Time>) -> Value {
    json!(time.map(|it| seconds(it.unix())))
}

#[test]
fn records() {
    let now = Time::from_unix(1_793_181_600.0);
    let answers = load("docker", "build-records");
    answers.check(|input| {
        json!(
            BuildRecord::parse(text(input, "output"))
                .iter()
                .map(|record| json!({
                    "ref": record.r#ref, "name": record.name, "status": record.status, "createdAt": record.created_at,
                    "completedAt": record.completed_at, "totalSteps": record.total_steps, "cachedSteps": record.cached_steps,
                    "completedSteps": record.completed_steps, "shortRef": record.short_ref(), "failed": record.failed(),
                    "running": record.running(), "duration": record.duration().map(seconds), "elapsed": seconds(record.elapsed(now)),
                }))
                .collect::<Vec<_>>()
        )
    });
    answers.survives("output", 128, BuildRecord::parse);
    load("docker", "build-duration").check(|input| {
        json!(BuildRecord::duration_text(input["seconds"].as_f64().expect("seconds")))
    });
}

fn detail(detail: Option<BuildDetail>) -> Value {
    let Some(detail) = detail else { return Value::Null };
    json!({
        "context": detail.context, "dockerfile": detail.dockerfile,
        "buildArgs": detail.build_args.iter().map(|(key, value)| json!([key, value])).collect::<Vec<_>>(),
        "repository": detail.repository, "revision": detail.revision, "error": detail.error, "status": detail.status,
        "errorStep": detail.error_step, "errorSource": detail.error_source, "secrets": detail.secrets, "platforms": detail.platforms,
    })
}

#[test]
fn details() {
    let answers = load("docker", "build-detail");
    answers.check(|input| detail(BuildDetail::parse(text(input, "output"))));
    answers.survives("output", 128, BuildDetail::parse);
    let plain = load("docker", "build-detail-plain");
    plain.check(|input| detail(BuildDetail::parse_plain(text(input, "output"))));
    plain.survives("output", 128, BuildDetail::parse_plain);
}

fn progress(progress: &BuildProgress, now: Time) -> Value {
    let until = progress.last_seen.unwrap_or(now);
    let summary = progress.summary();
    json!({
        "steps": progress.steps.iter().map(|step| json!({
            "digest": step.digest, "number": step.number, "name": step.name, "cached": step.cached, "error": step.error,
            "state": progress.state_of(step).name(), "isInternal": step.is_internal(), "duration": seconds(step.duration(until)),
            "merged": step.merged().iter().map(|(start, stop)| json!([seconds(start.unix()), stop.map(|it| seconds(it.unix()))])).collect::<Vec<_>>(),
            "statuses": step.statuses.iter().map(builds::Status::plain).collect::<Vec<_>>(),
            "log": step.log.iter().map(|it| json!([it.offset_text(), it.text, it.stderr])).collect::<Vec<_>>(),
            "logBytes": step.log_bytes, "clipped": step.clipped,
            "warnings": step.warnings.iter().map(|it| &it.short).collect::<Vec<_>>(),
            "lastOutput": unix(step.last_output),
        })).collect::<Vec<_>>(),
        "warnings": progress.warnings.iter().map(|it| json!({
            "short": it.short, "detail": it.detail, "url": it.url, "file": it.file, "line": it.line, "source": it.source, "step": it.step,
        })).collect::<Vec<_>>(),
        "said": progress.said, "ended": progress.ended, "lost": progress.lost, "lastSeen": unix(progress.last_seen),
        "failedStep": progress.failed_step().map(|it| it.number), "automaticStep": progress.automatic_step().map(|it| it.number),
        "summary": {
            "steps": summary.steps, "running": summary.running, "done": summary.done, "cached": summary.cached, "failed": summary.failed,
            "canceled": summary.canceled, "unknown": summary.unknown, "started": unix(summary.started), "finished": unix(summary.finished),
        },
        "elapsed": progress.elapsed(now).map(seconds), "plain": progress.plain_text(&[], now),
        "redacted": progress.plain_text(&["npm-secret", "made-up"], now),
    })
}

#[test]
fn folding() {
    let now = Time::from_unix(1_793_181_700.0);
    let answers = load("docker", "build-progress");
    answers.check(|input| {
        let mut folded = BuildProgress::new(input["logLimit"].as_u64().expect("a limit") as usize);
        for line in texts(input, "lines") {
            folded.add(&line);
        }
        match text(input, "ending") {
            "end" => folded.end(),
            "lose" => folded.lose(),
            _ => {}
        }
        progress(&folded, now)
    });
    answers.survives("name", 64, |line| {
        let mut folded = BuildProgress::default();
        folded.add(line);
        folded.end();
        folded.plain_text(&[], now)
    });
    load("docker", "build-bytes")
        .check(|input| json!(builds::bytes_text(input["count"].as_i64().expect("a count"))));
    load("docker", "build-time").check(|input| unix(builds::solve_time(text(input, "stamp"))));
}

#[test]
fn garbled_lines_fold_without_a_panic() {
    let answers = load("docker", "build-progress");
    for case in answers.cases().iter().take(3) {
        for line in texts(&case.input, "lines") {
            for seed in 0..16 {
                let mut folded = BuildProgress::new(1024);
                folded.add(&overterm_answers::garble(&line, seed));
                folded.lose();
                let _ = folded.plain_text(&[], Time(0.0));
                let _ = folded.automatic_step();
            }
        }
    }
}
