//! Prometheus, Loki and Tempo, made up in one server on 127.0.0.1, after
//! Swift's `E2EObservabilityServer`: their data is made around the moment it
//! is asked, so every window has some, in the shapes each API documents — a
//! range query's matrix, Loki's streams with nanosecond strings, Tempo's
//! search and a trace's OTLP JSON. Tempo's v2 API is missing, as before 2.5,
//! so its v1 is read. It keeps each request's path.

use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

use super::http::{self, Answer, Request, quoted};
use crate::place;
use crate::serve::{Log, Server};

/// The trace a log line of the `api` app points at, and Tempo has.
pub const TRACE_ID: &str = "4bf92f3577b34da6a3ce929d0e0e4736";

/// The made-up server. Dropped, it stops.
pub struct FakeObservability {
    server: Server,
    asked: Log<String>,
}

impl FakeObservability {
    pub fn start() -> io::Result<FakeObservability> {
        let asked = Log::new();
        let log = asked.clone();
        let server = Server::start(place::on_loopback()?, move |connection| {
            let Ok((request, mut out)) = http::read(connection) else { return };
            log.push(request.target.clone());
            http::respond(&mut out, false, &answer(&request, now()));
        });
        Ok(FakeObservability { server, asked })
    }

    pub fn port(&self) -> u16 {
        self.server.place().port().unwrap_or_default()
    }

    /// Each request's path and query, in order.
    pub fn asked(&self) -> Vec<String> {
        self.asked.all()
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |it| it.as_secs_f64())
}

fn success(data: &str) -> Answer {
    Answer::json(200, format!(r#"{{"status":"success","data":{data}}}"#))
}

fn names(items: &[&str]) -> String {
    format!("[{}]", items.iter().map(|it| quoted(it)).collect::<Vec<_>>().join(","))
}

fn number(request: &Request, name: &str) -> Option<f64> {
    request.get(name).and_then(|it| it.parse().ok())
}

/// Nanoseconds since 1970, as Loki and Tempo write them.
#[expect(clippy::cast_possible_truncation, reason = "nanoseconds since 1970 fit")]
fn nanos(seconds: f64) -> String {
    ((seconds * 1e9) as i64).to_string()
}

fn answer(request: &Request, now: f64) -> Answer {
    let path = request.path();
    match path {
        // Prometheus
        "/api/v1/status/buildinfo" => success(r#"{"version":"2.53.0"}"#),
        "/api/v1/label/__name__/values" => {
            success(&names(&["http_requests_total", "process_cpu_seconds_total", "up"]))
        }
        "/api/v1/labels" => success(&names(&["__name__", "code", "instance", "job"])),
        "/api/v1/query_range" => {
            let promql = request.get("query").unwrap_or_default();
            if promql.contains('(') && !promql.contains(')') {
                return Answer::json(
                    400,
                    r#"{"status":"error","errorType":"bad_data","error":"1:6: parse error: unclosed left parenthesis"}"#,
                );
            }
            let start = number(request, "start").unwrap_or(now - 3600.0);
            let end = number(request, "end").unwrap_or(now);
            let step = number(request, "step").unwrap_or(15.0).max(1.0);
            let values = |scale: f64| {
                let mut points = Vec::new();
                let mut time = start;
                let mut at = 0_u32;
                while time <= end && points.len() < 11_000 {
                    points.push(format!("[{time},\"{}\"]", scale * f64::from(at % 20)));
                    time += step;
                    at += 1;
                }
                points.join(",")
            };
            success(&format!(
                r#"{{"resultType":"matrix","result":[{{"metric":{{"__name__":"http_requests_total","code":"200","job":"api"}},"values":[{}]}},{{"metric":{{"__name__":"http_requests_total","code":"500","job":"api"}},"values":[{}]}}]}}"#,
                values(2.0),
                values(0.5)
            ))
        }
        "/api/v1/query" => success(&format!(
            r#"{{"resultType":"vector","result":[{{"metric":{{"__name__":"up","job":"api"}},"value":[{now},"1"]}}]}}"#
        )),
        // Loki
        "/loki/api/v1/labels" => success(&names(&["app", "level", "namespace"])),
        "/loki/api/v1/label/app/values" => success(&names(&["api", "worker"])),
        "/loki/api/v1/label/level/values" => success(&names(&["error", "info"])),
        "/loki/api/v1/query_range" => {
            let logql = request.get("query").unwrap_or_default();
            if !logql.contains('{') {
                return Answer::of(
                    400,
                    "text/plain",
                    b"parse error at line 1, col 1: syntax error: unexpected IDENTIFIER".to_vec(),
                );
            }
            let end = number(request, "end").map_or(now, |it| it / 1e9);
            if request.get("direction").as_deref() == Some("forward") {
                let line = format!(
                    r#"{{"stream":{{"app":"api","level":"info"}},"values":[[{},"tailed line"]]}}"#,
                    quoted(&nanos(now))
                );
                return success(&format!(r#"{{"resultType":"streams","result":[{line}]}}"#));
            }
            let at = |ago: f64| quoted(&nanos(end - ago));
            let lines = [
                (5.0, format!("level=error msg=\"payment failed\" traceID={TRACE_ID}")),
                (30.0, "level=info msg=\"GET /orders 200\" duration=12ms".to_owned()),
                (60.0, "level=info msg=\"started\"".to_owned()),
            ];
            let values: Vec<String> = lines
                .iter()
                .map(|(ago, line)| format!("[{},{}]", at(*ago), quoted(line)))
                .collect();
            success(&format!(
                r#"{{"resultType":"streams","result":[{{"stream":{{"app":"api","namespace":"shop"}},"values":[{}]}}]}}"#,
                values.join(",")
            ))
        }
        // Tempo
        "/api/echo" => Answer::of(200, "text/plain", b"echo".to_vec()),
        "/api/search/tags" => {
            Answer::json(200, r#"{"tagNames":["service.name","http.status_code"]}"#)
        }
        "/api/search/tag/service.name/values" => {
            Answer::json(200, r#"{"tagValues":["api","worker"]}"#)
        }
        "/api/search" => {
            let start = nanos(now - 120.0);
            Answer::json(
                200,
                format!(
                    r#"{{"traces":[{{"traceID":"{TRACE_ID}","rootServiceName":"api","rootTraceName":"POST /pay","startTimeUnixNano":{},"durationMs":84}}]}}"#,
                    quoted(&start)
                ),
            )
        }
        _ if path == format!("/api/traces/{TRACE_ID}") => {
            let (start, middle, end) =
                (nanos(now - 120.0), nanos(now - 119.97), nanos(now - 119.916));
            let span = |id: &str, parent: &str, name: &str, from: &str, to: &str| {
                format!(
                    r#"{{"traceId":"{TRACE_ID}","spanId":"{id}","parentSpanId":"{parent}","name":"{name}","kind":"SPAN_KIND_SERVER","startTimeUnixNano":{},"endTimeUnixNano":{}}}"#,
                    quoted(from),
                    quoted(to)
                )
            };
            let batch = |service: &str, spans: String| {
                format!(
                    r#"{{"resource":{{"attributes":[{{"key":"service.name","value":{{"stringValue":"{service}"}}}}]}},"scopeSpans":[{{"spans":[{spans}]}}]}}"#
                )
            };
            Answer::json(
                200,
                format!(
                    r#"{{"batches":[{},{}]}}"#,
                    batch("api", span("00f067aa0ba902b7", "", "POST /pay", &start, &end)),
                    batch(
                        "payments",
                        span("00f067aa0ba902b8", "00f067aa0ba902b7", "charge", &middle, &end)
                    ),
                ),
            )
        }
        _ => Answer::of(404, "text/plain", b"404 page not found".to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(target: &str) -> (u16, String) {
        let request = Request { method: "GET".into(), target: target.into(), ..Request::default() };
        let answer = answer(&request, 1_800_000_000.0);
        (answer.status, String::from_utf8(answer.body).unwrap())
    }

    #[test]
    fn each_api_answers_in_its_shape() {
        let (status, body) =
            asked("/api/v1/query_range?query=up&start=1799999940&end=1800000000&step=30");
        assert_eq!(status, 200);
        assert!(
            body.contains(r#""values":[[1799999940,"0"],[1799999970,"2"],[1800000000,"4"]]"#),
            "{body}"
        );
        assert_eq!(asked("/api/v1/query_range?query=rate(").0, 400);
        let (_, logs) =
            asked("/loki/api/v1/query_range?query=%7Bapp%3D%22api%22%7D&end=1800000000000000000");
        assert!(
            logs.contains(r#"["1799999995000000000","level=error msg=\"payment failed\" traceID="#),
            "{logs}"
        );
        assert_eq!(asked("/loki/api/v1/query_range?query=up").0, 400);
        assert_eq!(asked(&format!("/api/v2/traces/{TRACE_ID}")).0, 404, "Tempo before 2.5");
        let (status, trace) = asked(&format!("/api/traces/{TRACE_ID}"));
        assert_eq!(status, 200);
        assert!(trace.contains(r#""stringValue":"payments""#), "{trace}");
    }
}
