import XCTest

@testable import OvertermDatabase

/// InfluxDB's Server page (`InfluxOps`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). InfluxQL answers are given as the server writes
/// them, read by `InfluxParse.influxQL` (Rust: its port).
final class DatabaseInfluxMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    private func series(_ text: String) -> [InfluxParse.Series] {
        (try? InfluxParse.influxQL(Data(text.utf8)))?.last ?? []
    }

    func testDurations() {
        let texts = ["1h2m3.5s", "150ms", "12µs", "12μs", "3us", "5ns", "2m", "", "1x", "s", "1.5", " 4s ", "1h1h", "1.2.3s", "٣s"]
        SharedAnswers.check(
            "database", "monitoring-influx-durations",
            texts.map { SharedAnswers.Case($0, InfluxOps.goDuration($0).map { J.number($0) } ?? NSNull()) })
    }

    func testVersion1() {
        let diagnostics = [
            #"{"results":[{"statement_id":0,"series":[{"name":"build","columns":["Branch","Commit","Version"],"values":[["1.11","abcdef1234567890","1.11.8"]]},{"name":"system","columns":["PID","currentTime","started","uptime"],"values":[[1,"t","s","26h3m2.5s"]]}]}]}"#,
            #"{"results":[{"statement_id":0,"series":[{"name":"system","columns":["uptime"],"values":[["forever"]]}]}]}"#, #"{"results":[{}]}"#,
        ]
        let stats = [
            #"{"results":[{"statement_id":0,"series":[{"name":"database","tags":{"database":"shop"},"columns":["numMeasurements","numSeries"],"values":[[3,120]]},{"name":"database","tags":{"database":"_internal"},"columns":["numSeries"],"values":[[30]]},{"name":"runtime","columns":["HeapInUse","NumGoroutine"],"values":[[10485760,42]]},{"name":"queryExecutor","columns":["queriesActive","queriesExecuted"],"values":[[1,900]]},{"name":"httpd","columns":["pointsWrittenOK","writeReq"],"values":[[5000,50]]},{"name":"shard","tags":{"database":"shop","retentionPolicy":"autogen"},"columns":["diskBytes"],"values":[[2048]]},{"name":"shard","tags":{"database":"shop","retentionPolicy":"autogen"},"columns":["diskBytes"],"values":[[1024]]},{"name":"shard","tags":{"database":"_internal","retentionPolicy":"monitor"},"columns":["diskBytes"],"values":[[512]]},{"name":"shard","columns":["diskBytes"],"values":[[null]]}]}]}"#,
            #"{"results":[{}]}"#,
        ]
        var cases: [SharedAnswers.Case] = []
        for diagnostic in diagnostics {
            for stat in stats {
                cases.append(
                    SharedAnswers.Case(
                        ["diagnostics": diagnostic, "stats": stat], J.overview(InfluxOps.overview1(diagnostics: series(diagnostic), stats: series(stat)))))
            }
        }
        SharedAnswers.check("database", "monitoring-influx-overview1", cases)
        SharedAnswers.check(
            "database", "monitoring-influx-shards", stats.map { SharedAnswers.Case($0, J.sizes(InfluxOps.shardSizes(series($0)))) })
        let queries = [
            #"{"results":[{"statement_id":0,"series":[{"columns":["qid","query","database","duration","status"],"values":[[12,"SELECT * FROM cpu","shop","1m2s","running"],[13," show queries ","","45µs",null],[null,"x","y","1s","z"]]}]}]}"#,
            #"{"results":[{}]}"#,
        ]
        SharedAnswers.check(
            "database", "monitoring-influx-queries", queries.map { SharedAnswers.Case($0, InfluxOps.queries(series($0)).map(J.session)) })
        let sessions = [DatabaseActivity(id: "12", database: "shop", statement: "SELECT *\n FROM cpu"), DatabaseActivity(id: "13")]
        SharedAnswers.check(
            "database", "monitoring-influx-stops",
            sessions.map { SharedAnswers.Case(J.session($0), (InfluxDBDriver.sessionStops(for: $0, kind: .influxdb) ?? []).map(J.stop)) })
    }

    private let metricsText = """
        # HELP influxdb_uptime_seconds How long the server has run.
        # TYPE influxdb_uptime_seconds gauge
        influxdb_uptime_seconds{id="abc",version="v2.7.10"} 90061.5
        influxdb_buckets_total 7
        influxdb_organizations_total 2
        influxdb_users_total 3
        influxdb_tokens_total 9
        storage_shard_disk_size{bucket="b1",engine="tsm1",id="1",path="/x",walPath="/w"} 4096
        storage_shard_disk_size{bucket="b1",engine="tsm1",id="2"} 1024
        storage_shard_disk_size{bucket="b2",id="3"} 2.5e6
        go_memstats_alloc_bytes 104857600
        qc_executing_active 2
        qc_queueing_active 0
        broken line
        weird{a=,=b,c="d"} 1
        inf_value +Inf
        """

    func testVersion2() {
        let samples = InfluxOps.metrics(metricsText)
        SharedAnswers.check(
            "database", "monitoring-influx-metrics",
            [metricsText, ""].map { text in
                SharedAnswers.Case(
                    text,
                    InfluxOps.metrics(text).map { sample -> [String: Any] in
                        ["name": sample.name, "labels": sample.labels.keys.sorted().map { [$0, sample.labels[$0]!] }, "value": J.number(sample.value)]
                    })
            })
        let healths = [#"{"name":"influxdb","message":"ready for queries and writes","status":"pass","version":"v2.7.10"}"#, #"{"message":"database is down","status":"fail"}"#, "{}"]
        var cases: [SharedAnswers.Case] = []
        for health in healths {
            for text in [metricsText, ""] {
                let object = MonitoringJSON.parse(health) as? [String: Any] ?? [:]
                cases.append(SharedAnswers.Case(["health": health, "metrics": text], J.overview(InfluxOps.overview2(health: object, metrics: InfluxOps.metrics(text)))))
            }
        }
        SharedAnswers.check("database", "monitoring-influx-overview2", cases)
        let buckets =
            #"[{"id":"b1","name":"metrics","retentionRules":[{"everySeconds":2592000}]},{"id":"b2","name":"_monitoring","type":"system","retentionRules":[{"everySeconds":604800}]},{"id":"b3","name":"forever","retentionRules":[]},{"id":"b4","name":"also-forever"},{"name":"nameless-id"},{"id":"b5"}]"#
        let list = (MonitoringJSON.parse(buckets) as? [[String: Any]]) ?? []
        SharedAnswers.check(
            "database", "monitoring-influx-buckets",
            [true, false].map { withMetrics in
                SharedAnswers.Case(
                    ["buckets": buckets, "metrics": withMetrics ? metricsText as Any : NSNull()],
                    J.sizes(InfluxOps.bucketSizes(list, metrics: withMetrics ? samples : nil)))
            })
    }
}
