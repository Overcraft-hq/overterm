import XCTest

@testable import OvertermDatabase

/// Elasticsearch's and OpenSearch's Server page (`SearchOps`), for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseSearchMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    private func object(_ text: String) -> [String: Any] { MonitoringJSON.parse(text) as? [String: Any] ?? [:] }

    func testWords() {
        let ids = ["node-1:42", "aB_9-x:0", "node:", ":12", "node:12a", "a b:1", "n:1:2", "", "node:12\n"]
        SharedAnswers.check("database", "monitoring-search-task-ids", ids.map { SharedAnswers.Case($0, SearchOps.isTaskID($0)) })
        let settings = [
            #"{"persistent":{"search.insights.top_queries.latency.enabled":"true"}}"#,
            #"{"transient":{"search.insights.top_queries.latency.enabled":"false"},"persistent":{"search.insights.top_queries.latency.enabled":"true"}}"#,
            #"{"defaults":{"search.insights.top_queries.latency.enabled":true}}"#, #"{"defaults":{"search.insights.top_queries.latency.enabled":false}}"#,
            #"{"defaults":{"search.insights.top_queries.latency.enabled":1}}"#, "{}", "[]",
        ]
        SharedAnswers.check(
            "database", "monitoring-search-insights-off", settings.map { SharedAnswers.Case($0, SearchOps.insightsOff(MonitoringJSON.parse($0))) })
        let cancels = [
            #"{"node_failures":[{"type":"failed_node_exception","reason":"Failed node [x]","caused_by":{"reason":"no such node"}}]}"#,
            #"{"task_failures":[{"task_id":3,"node_id":"x","reason":"task not found"}]}"#, #"{"task_failures":[{"task_id":3}]}"#, #"{"nodes":{}}"#, "not json",
        ]
        SharedAnswers.check(
            "database", "monitoring-search-cancel-failures",
            cancels.map { SharedAnswers.Case($0, SearchOps.cancelFailure(Data($0.utf8)).map { $0 as Any } ?? NSNull()) })
        let hot =
            "::: {node-1}{abc}\n   Hot threads at 2026-01-01, interval=200ms:\n   \n   45.2% (90.4ms out of 200ms) cpu usage by thread 'search[T#1]'\n  10.0% (20ms out of 200ms) cpu usage by thread 'write[T#2]'\n"
        SharedAnswers.check("database", "monitoring-search-hot-threads", [hot, ""].map { SharedAnswers.Case($0, SearchOps.hotThreads($0)) })
        let thresholds = [
            #"{"logs":{"settings":{"index.search.slowlog.threshold.query.warn":"1s","index.search.slowlog.threshold.fetch.info":"-1"}},".kibana":{"settings":{"index.search.slowlog.threshold.query.warn":"5s"}},"orders":{"settings":{}},"apps":{"settings":{"index.search.slowlog.threshold.query.info":"500ms"}}}"#,
            "{}",
        ]
        var gaps: [SharedAnswers.Case] = []
        for text in thresholds {
            for kind in [DatabaseKind.elasticsearch, .opensearch] {
                gaps.append(SharedAnswers.Case(["settings": text, "kind": kind.rawValue], J.gap(SearchOps.slowlogGap(object(text), kind: kind))))
            }
        }
        SharedAnswers.check("database", "monitoring-search-slowlog-gaps", gaps)
    }

    func testOverview() {
        let healths = [
            #"{"cluster_name":"ot","status":"yellow","number_of_nodes":3,"number_of_data_nodes":2,"active_primary_shards":10,"active_shards":18,"relocating_shards":1,"initializing_shards":1,"unassigned_shards":2,"number_of_pending_tasks":1}"#,
            #"{"status":"green","number_of_nodes":1,"active_shards":5,"number_of_pending_tasks":0}"#, "{}",
        ]
        let nodes = [
            #"{"nodes":{"a":{"jvm":{"mem":{"heap_used_in_bytes":536870912,"heap_max_in_bytes":1073741824}},"os":{"cpu":{"percent":12}},"fs":{"total":{"total_in_bytes":107374182400,"available_in_bytes":53687091200}}},"b":{"jvm":{"mem":{"heap_used_in_bytes":805306368,"heap_max_in_bytes":1073741824}},"os":{"cpu":{"percent":40}},"fs":{"total":{"total_in_bytes":107374182400,"available_in_bytes":10737418240}}},"c":{"jvm":{"mem":{"heap_used_in_bytes":1,"heap_max_in_bytes":0}}}}}"#,
            #"{"nodes":{"only":{"jvm":{"mem":{"heap_used_in_bytes":1048576,"heap_max_in_bytes":4194304}},"os":{"cpu":{"percent":3}}}}}"#, "{}",
        ]
        var cases: [SharedAnswers.Case] = []
        for health in healths {
            for node in nodes {
                cases.append(
                    SharedAnswers.Case(
                        ["health": health, "nodes": node], J.overview(SearchOps.overview(product: "Elasticsearch 8.15.0", health: object(health), nodes: object(node)))))
            }
        }
        SharedAnswers.check("database", "monitoring-search-overview", cases)
    }

    func testTasksQueriesAndSizes() {
        let answers = [
            #"{"tasks":[{"node":"n1","id":42,"action":"indices:data/read/search","description":"indices[logs,orders], search_type[QUERY_THEN_FETCH]","running_time_in_nanos":2500000000,"cancellable":true,"headers":{"X-Opaque-Id":"dashboard"}},{"node":"n1","id":43,"action":"cluster:monitor/tasks/lists","running_time_in_nanos":100000,"cancellable":false},{"node":"n2","id":7,"action":"indices:data/write/reindex","running_time_in_nanos":9000000000,"cancelled":true},{"id":8}]}"#,
            #"{"tasks":{"n1:5":{"node":"n1","action":"a","running_time_in_nanos":5},"n1:6":"x"}}"#,
            #"{"nodes":{"n1":{"tasks":{"n1:9":{"node":"n1","action":"b","description":"indices[] q","running_time_in_nanos":70}}}}}"#, "{}",
        ]
        SharedAnswers.check(
            "database", "monitoring-search-tasks", answers.map { SharedAnswers.Case($0, SearchOps.tasks(MonitoringJSON.parse($0) as Any).map(J.session)) })
        let tops = [
            #"{"top_queries":[{"id":"q1","indices":["logs"],"source":{"query":{"match_all":{}}},"measurements":{"latency":{"number":120,"count":4,"aggregationType":"AVERAGE"}}},{"latency":50,"source":{"size":0}},{"id":"q3","indices":["a","b"],"measurements":{"latency":{"number":30,"count":0,"aggregationType":"NONE"}}}]}"#,
            "{}",
        ]
        SharedAnswers.check(
            "database", "monitoring-search-top-queries", tops.map { SharedAnswers.Case($0, SearchOps.topQueries(Data($0.utf8)).map(J.slow)) })
        var many: [[String: Any]] = []
        for index in 0..<52 { many.append(["index": "idx-\(index)", "docs.count": "\(index)", "store.size": "\(index * 100)", "pri": "1", "rep": "0", "health": "green", "status": "open"]) }
        let manyText = String(data: try! JSONSerialization.data(withJSONObject: many, options: [.sortedKeys]), encoding: .utf8)!
        let rows = [
            #"[{"index":"orders","docs.count":"1","store.size":"4096","pri":"1","rep":"1","health":"green","status":"open"},{"index":".kibana","docs.count":"9","store.size":"999"},{"index":"old","docs.count":null,"store.size":2048,"status":"close"},{"docs.count":"3","store.size":"5"},{"index":"plain","docs.count":12,"store.size":"x"}]"#,
            "[]", manyText,
        ]
        SharedAnswers.check(
            "database", "monitoring-search-sizes",
            rows.map { SharedAnswers.Case($0, J.sizes(SearchOps.sizes((MonitoringJSON.parse($0) as? [[String: Any]]) ?? []))) })
        let sessions = [DatabaseActivity(id: "n1:42", client: "n1", application: "dashboard", statement: "indices:data/read/search"), DatabaseActivity(id: "x")]
        SharedAnswers.check(
            "database", "monitoring-search-stops",
            sessions.map { SharedAnswers.Case(J.session($0), (SearchDriver.sessionStops(for: $0, kind: .elasticsearch) ?? []).map(J.stop)) })
    }
}
