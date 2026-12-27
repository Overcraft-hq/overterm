import XCTest

@testable import OvertermDatabase

/// Prometheus, Loki and Tempo as the client reads them, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseObservabilityAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    private func result(_ r: QueryResult) -> [String: Any] {
        ["columns": r.columns, "rows": r.rows.map { $0.map(orNull) }, "truncated": r.truncated]
    }

    private func series(_ list: [MetricSeries]) -> [Any] {
        list.map { ["labels": $0.labels, "points": $0.points.map { [String($0.time.timeIntervalSince1970), String($0.value)] }, "id": $0.id] }
    }

    func testRanges() {
        SharedAnswers.check(
            "database", "observability-ranges",
            TimeRange.allCases.map { range in
                SharedAnswers.Case(
                    ["range": range.rawValue],
                    ["id": range.id, "seconds": String(range.seconds), "title": range.title, "phrase": range.phrase, "step": range.step])
            })
        let zone = TimeZone(secondsFromGMT: 10800)!
        let pairs: [(Double, Double)] = [
            (1_765_000_000, 1_765_003_600), (1_765_003_600, 1_765_000_000), (1_765_000_000, 1_765_000_000), (1_765_000_000.5, 1_765_100_000),
            (1_764_968_399, 1_764_968_401), (0, 59.9),
        ]
        SharedAnswers.check(
            "database", "observability-custom",
            pairs.map { start, end in
                let range = TimeRange.between(Date(timeIntervalSince1970: start), Date(timeIntervalSince1970: end))
                guard case .custom(let from, let to) = range else { return SharedAnswers.Case(["start": String(start), "end": String(end)], NSNull()) }
                return SharedAnswers.Case(
                    ["start": String(start), "end": String(end)],
                    [
                        "from": String(from.timeIntervalSince1970), "to": String(to.timeIntervalSince1970), "id": range.id, "seconds": String(range.seconds),
                        "step": range.step, "span": TimeRange.span(from, to, zone: zone),
                    ])
            })
        SharedAnswers.check(
            "database", "observability-refresh",
            ObservabilityRefresh.allCases.map { SharedAnswers.Case(["id": $0.rawValue], ["seconds": $0.seconds.map { $0 as Any } ?? NSNull(), "title": $0.title]) })
    }

    func testLevelsAndTraceIDs() {
        let lines: [(String, [String: String])] = [
            ("plain", [:]), ("x", ["level": "WARNING"]), ("x", ["detected_level": "nope", "severity": "err"]), ("ts=1 level=error msg=boom", [:]),
            (#"{"msg":"a","level":"debug"}"#, [:]), ("2024-01-01 ERROR something", [:]), ("INFO: ok", [:]), ("lvl : \"Fatal\"", [:]),
            ("severity=unknown then WARN later", [:]), ("one two three four five six seven eight nine ERROR", [:]), ("ERR short", [:]),
            ("[TRACE] deep", [:]), ("élevel=info", [:]), ("level=información", [:]), ("NOTICE: x", [:]),
        ]
        SharedAnswers.check(
            "database", "observability-levels",
            lines.map { SharedAnswers.Case(["line": $0.0, "labels": $0.1], orNull(LogLevel.of($0.0, labels: $0.1)?.rawValue)) })
        let traces: [(String, [String: String])] = [
            ("traceID=4bf92f3577b34da6a3ce929d0e0e4736 done", [:]), (#"{"trace_id":"00f067aa0ba902b7"}"#, [:]), ("trace-id: ABCDEF0123456789ABCD", [:]),
            ("traceid=123", [:]), ("x", ["traceID": "0123456789abcdef"]), ("x", ["trace_id": "short"]), ("TraceId = \"0123456789abcdef0123456789abcdefff\"", [:]),
            ("no id here", [:]), ("x", ["TraceId": "０１２３４５６７８９ａｂｃｄｅｆ"]),
        ]
        SharedAnswers.check(
            "database", "observability-trace-ids",
            traces.map { SharedAnswers.Case(["line": $0.0, "labels": $0.1], orNull(LokiLine.traceID(inLine: $0.0, labels: $0.1))) })
    }

    func testParsing() {
        let proms = [
            #"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"__name__":"up","job":"a"},"values":[[1700000000,"1"],[1700000015.5,"0.5"]]},{"metric":{"job":"b","n":1},"values":[[1,"NaN"],[2,"+Inf"],"bad",[3]]}]}}"#,
            #"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1700000000,"42"]},{"metric":{"x":"y"}}]}}"#,
            #"{"status":"success","data":{"resultType":"scalar","result":[1700000000,"3.25"]}}"#, #"{"status":"success","data":{"resultType":"string","result":[1,"x"]}}"#,
            #"{"status":"success","data":{"resultType":"other"}}"#, #"{"status":"error","error":"bad query"}"#, #"{"status":"error"}"#, #"{"status":"success"}"#,
            "not json", "", #"{"data":{"resultType":"vector","result":[{"metric":{"a":"b"},"value":["17","1e3"]}]}}"#,
        ]
        SharedAnswers.check(
            "database", "observability-prometheus",
            proms.map { text in
                do {
                    let found = try ObservabilityParse.prometheus(Data(text.utf8))
                    return SharedAnswers.Case(["data": text], ["series": series(found), "rows": result(ObservabilityRows.result(.series(found), limit: 1))])
                } catch {
                    return SharedAnswers.Case(["data": text], ["error": error.localizedDescription])
                }
            })
        let lokis = [
            #"{"status":"success","data":{"resultType":"streams","result":[{"stream":{"app":"a"},"values":[["1700000000000000000","first"],["1700000001500000000","second"],["1700000000000000000","same instant"]]},{"stream":{"app":"b","level":"error"},"values":[["1700000000999999999","b line",{"structuredMetadata":{"traceID":"0123456789abcdef","app":"x"}}],["x","bad"],["1"],[1700000002000000000,"number"]]}]}}"#,
            #"{"status":"success","data":{"resultType":"streams","result":[{"stream":{"app":"c"},"values":[["5","meta",{"trace_id":"0123456789abcdef"}]]}]}}"#,
            #"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"app":"a"},"values":[[1,"2"]]}]}}"#, #"{"status":"success","data":5}"#,
        ]
        SharedAnswers.check(
            "database", "observability-loki",
            lokis.map { text in
                do {
                    let payload = try ObservabilityParse.loki(Data(text.utf8))
                    var answer: [String: Any] = ["rows": result(ObservabilityRows.result(payload, limit: 3))]
                    if case .logs(let lines) = payload {
                        answer["lines"] = lines.map {
                            ["nanos": String($0.nanos), "labels": $0.labels, "line": $0.line, "index": $0.index, "level": orNull($0.level?.rawValue), "trace": orNull($0.traceID)]
                        }
                    }
                    return SharedAnswers.Case(["data": text], answer)
                } catch {
                    return SharedAnswers.Case(["data": text], ["error": error.localizedDescription])
                }
            })
        let names = [#"{"status":"success","data":["b","a","C"]}"#, #"{"status":"success","data":["a",1]}"#, #"{"data":null}"#]
        SharedAnswers.check(
            "database", "observability-names",
            names.map { text in SharedAnswers.Case(["data": text], (try? ObservabilityParse.names(Data(text.utf8))).map { $0 as Any } ?? NSNull()) })
    }

    func testTempo() {
        let searches = [
            #"{"traces":[{"traceID":"abc","rootServiceName":"api","rootTraceName":"GET /","startTimeUnixNano":"1700000000123456789","durationMs":12},{"traceID":"def","durationMs":"0.4"},{"rootServiceName":"x"}]}"#,
            #"{"traces":[{"traceID":"t","startTimeUnixNano":1700000005000000000,"durationMs":1500.5}]}"#, #"{}"#,
        ]
        SharedAnswers.check(
            "database", "observability-tempo-search",
            searches.map { text in
                let found = (try? ObservabilityParse.tempoSearch(Data(text.utf8))) ?? []
                return SharedAnswers.Case(
                    ["data": text],
                    [
                        "traces": found.map { ["id": $0.id, "service": $0.service, "name": $0.name, "start": String($0.start.timeIntervalSince1970), "ms": String($0.durationMs)] },
                        "rows": result(ObservabilityRows.result(.traces(found), limit: 10)),
                    ])
            })
        let tags = [
            #"{"scopes":[{"name":"span","tags":["http.route","a"]},{"name":"intrinsic","tags":["name","status"]},{"name":"resource","tags":["service.name"]},{"tags":["bare"]}]}"#,
            #"{"tagNames":["z","a"]}"#, #"{"scopes":[]}"#,
        ]
        SharedAnswers.check(
            "database", "observability-tempo-tags",
            tags.map { text in SharedAnswers.Case(["data": text], (try? ObservabilityParse.tempoTags(Data(text.utf8))) ?? []) })
        let values = [#"{"tagValues":["b",{"type":"string","value":"a"},{"type":"int"},3]}"#, #"{"tagValues":null}"#]
        SharedAnswers.check(
            "database", "observability-tempo-values",
            values.map { text in SharedAnswers.Case(["data": text], (try? ObservabilityParse.tempoValues(Data(text.utf8))) ?? []) })
        let traces = [
            #"{"batches":[{"resource":{"attributes":[{"key":"service.name","value":{"stringValue":"api"}},{"key":"host","value":{"intValue":"7"}}]},"scopeSpans":[{"spans":[{"spanId":"AAAAAAAAAAE=","name":"root","kind":"SPAN_KIND_SERVER","startTimeUnixNano":"1000000","endTimeUnixNano":"5000000","attributes":[{"key":"http.status","value":{"intValue":200}},{"key":"ok","value":{"boolValue":true}},{"key":"ratio","value":{"doubleValue":0.25}},{"key":"list","value":{"arrayValue":{"values":[{"stringValue":"a"},{"intValue":"2"}]}}},{"key":"empty","value":{}},{"value":{"stringValue":"no key"}}]},{"spanId":"00000000000000AB","parentSpanId":"AAAAAAAAAAE=","name":"child b","startTimeUnixNano":"3000000","endTimeUnixNano":"4000000","status":{"code":"STATUS_CODE_ERROR"}},{"spanId":"00000000000000aa","parentSpanId":"0000000000000001","name":"child a","startTimeUnixNano":"2000000","endTimeUnixNano":"2000500","status":{"code":2}},{"spanId":"00000000000000cc","parentSpanId":"ffffffffffffffff","name":"orphan","startTimeUnixNano":"500000","endTimeUnixNano":"2500000000"}]}]},{"resource":{},"instrumentationLibrarySpans":[{"spans":[{"spanId":"self","parentSpanId":"self","name":"loop","startTimeUnixNano":1,"endTimeUnixNano":2}]}]}]}"#,
            #"{"trace":{"resourceSpans":[{"resource":{"attributes":[{"key":"service.name","value":{"stringValue":"web"}}]},"scopeSpans":[{"spans":[{"spanId":"0102030405060708","name":"only"}]}]}]}}"#,
            #"{"batches":[]}"#, "nope",
        ]
        SharedAnswers.check(
            "database", "observability-tempo-trace",
            traces.map { text in
                do {
                    let trace = try ObservabilityParse.tempoTrace(Data(text.utf8), id: "abc")
                    return SharedAnswers.Case(
                        ["data": text],
                        [
                            "spans": trace.spans.map {
                                [
                                    "id": $0.id, "parent": orNull($0.parent), "service": $0.service, "name": $0.name, "kind": $0.kind, "start": String($0.startNanos),
                                    "end": String($0.endNanos), "failed": $0.failed, "attributes": $0.attributes.map { [$0.key, $0.value] },
                                ] as [String: Any]
                            },
                            "services": trace.services, "duration": String(trace.durationMs), "rows": result(ObservabilityRows.result(.trace(trace), limit: 10)),
                        ])
                } catch {
                    return SharedAnswers.Case(["data": text], ["error": error.localizedDescription])
                }
            })
        let ids = ["0123456789ABCDEF", "AAAAAAAAAAE=", "not base64!", "0123456789abcdef0123456789abcdef", "0123456789abcde", ""]
        SharedAnswers.check("database", "observability-hex-ids", ids.map { SharedAnswers.Case(["text": $0], ObservabilityParse.hexID($0)) })
    }

    func testTargetsAlertsAndNumbers() {
        let targets = [
            #"{"status":"success","data":{"activeTargets":[{"labels":{"job":"b"},"scrapeUrl":"http://b/metrics","health":"up","lastScrapeDuration":0.0123,"lastError":""},{"labels":{"job":"a"},"scrapeUrl":"http://a/metrics","health":"down","lastScrapeDuration":1,"lastError":"refused"},{"labels":{"job":"c"},"health":"up","lastScrapeDuration":0.0025}]}}"#,
            #"{"status":"success","data":{}}"#,
        ]
        SharedAnswers.check(
            "database", "observability-targets",
            targets.map { text in SharedAnswers.Case(["data": text], (try? ObservabilityParse.targets(Data(text.utf8))).map(result) ?? NSNull()) })
        let alerts = [
            #"{"status":"success","data":{"alerts":[{"labels":{"alertname":"Down","severity":"page","job":"a","instance":"i"},"annotations":{"description":"d"},"state":"firing","activeAt":"2026-01-01T00:00:00Z"},{"labels":{"alertname":"Slow"},"annotations":{"summary":"s","description":"d"},"state":"pending"}]}}"#
        ]
        SharedAnswers.check(
            "database", "observability-alerts",
            alerts.map { text in SharedAnswers.Case(["data": text], (try? ObservabilityParse.alerts(Data(text.utf8))).map(result) ?? NSNull()) })
        let numbers: [Double] = [0, -0.0, 1, -42, 1.5, 0.1, 1e15, 1e14, 123456.789, 1234567.891, 0.0001234, 0.00001234, 1e-10, -2.5e20, .nan, .infinity, -.infinity, 999999.5, 100000.25]
        SharedAnswers.check(
            "database", "observability-numbers", numbers.map { SharedAnswers.Case(["value": String($0)], ObservabilityRows.format($0)) })
        let durations: [Double] = [0, 0.0004, 0.5, 0.9996, 1, 12.345, 999.96, 1000, 61234.5]
        SharedAnswers.check(
            "database", "observability-durations", durations.map { SharedAnswers.Case(["ms": String($0)], ObservabilityRows.milliseconds($0)) })
        let stamps: [Double] = [0, 1_700_000_000.123456, 1_700_000_000.9999, -1.5, -62_135_769_600, 1_700_000_001.5]
        SharedAnswers.check(
            "database", "observability-timestamps",
            stamps.map { SharedAnswers.Case(["seconds": String($0)], ObservabilityRows.timestamp(Date(timeIntervalSince1970: $0))) })
    }

    func testConsoleText() {
        let consoles = ["up\n\n# c\nrate(x[5m])\n  sum by (a)\n\n\n", "", "# only\n\n", "a\r\nb\r\n\r\nc", "  \n x \u{2028}y"]
        SharedAnswers.check(
            "database", "observability-statements",
            consoles.map { SharedAnswers.Case(["text": $0], ObservabilityText.statements(in: $0).map { [$0.location, $0.length] }) })
        let queries: [(String, DatabaseKind)] = [
            ("rate(http_requests_total[5m])", .prometheus), ("# c\nnode:cpu:rate5m", .prometheus), ("  ", .prometheus), ("(sum)", .prometheus),
            (".targets", .prometheus), ("{app=\"a\"} |= \"x\"", .loki), ("sum(rate({job=\"x\"}[1m]))", .loki), ("no braces at all in this long loki query text here", .loki),
            ("4bf92f3577b34da6a3ce929d0e0e4736", .tempo), ("{}", .tempo), ("", .tempo), ("{ span.http.status_code = 500 }", .tempo), ("a\n# x\r\nb\n\nc", .prometheus),
            ("métrique_é ok", .prometheus),
        ]
        SharedAnswers.check(
            "database", "observability-subjects",
            queries.map { query, kind in
                SharedAnswers.Case(
                    ["query": query, "kind": kind.rawValue],
                    ["clean": ObservabilityText.clean(query), "subject": orNull(ObservabilityText.subject(of: query, kind: kind))])
            })
        let completions: [(String, DatabaseKind, [String])] = [
            ("ra", .prometheus, ["rate_limit", "ra", "rabbit"]), ("sum(ht", .prometheus, ["http_requests_total", "http_requests_total", "x"]),
            ("{app=\"a\"} | js", .loki, []), ("span.http", .tempo, ["span.http.target"]), ("x ", .prometheus, ["x"]), ("", .loki, []), ("zz", .prometheus, ["a"]),
            ("node:c", .prometheus, ["node:cpu", "node:disk"]),
        ]
        SharedAnswers.check(
            "database", "observability-completion",
            completions.map { before, kind, names in
                let answer = ObservabilityText.complete(before, kind: kind, names: names)
                return SharedAnswers.Case(
                    ["before": before, "kind": kind.rawValue, "names": names],
                    answer.map {
                        ["typed": $0.typed, "candidates": $0.candidates.map { [$0.label, $0.insert, $0.kind == .table ? "table" : "keyword", $0.detail] }] as Any
                    } ?? NSNull())
            })
    }
}
