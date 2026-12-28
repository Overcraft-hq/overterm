import XCTest

@testable import OvertermDatabase

/// RabbitMQ's Server page read from the management API's answers
/// (`RabbitOps`), for the Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseRabbitMonitoringAnswerTests: XCTestCase {
    private func objects(_ text: String) -> [[String: Any]] { MonitoringJSON.parse(text) as? [[String: Any]] ?? [] }

    func testOverview() {
        let overviews = [
            #"{"rabbitmq_version": "3.13.7", "erlang_version": "26.2.5", "cluster_name": "rabbit@ot", "object_totals": {"connections": 3, "channels": 5, "queues": 12, "consumers": 4}, "queue_totals": {"messages": 1500, "messages_ready": 1200, "messages_unacknowledged": 300}, "message_stats": {"publish_details": {"rate": 12.345}, "deliver_get_details": {"rate": 3.05}}}"#,
            #"{"rabbitmq_version": "4.0.1", "object_totals": {}, "queue_totals": {}, "message_stats": {"deliver_get_details": {"rate": 1}}}"#,
            "{}",
        ]
        let nodes: [String?] = [
            #"[{"name": "rabbit@ot", "running": true, "mem_used": 104857600, "mem_limit": 3355443200, "disk_free": 52428800000, "disk_free_limit": 50000000, "fd_used": 40, "fd_total": 1048576, "uptime": 90061000, "mem_alarm": false, "disk_free_alarm": false}]"#,
            #"[{"name": "rabbit@a", "running": false}, {"name": "rabbit@b", "mem_used": 2048, "disk_free": 1024, "fd_used": 1, "mem_alarm": true, "disk_free_alarm": true}, {"running": true, "uptime": 500}]"#,
            "[]", nil,
        ]
        var cases: [SharedAnswers.Case] = []
        for overview in overviews {
            for node in nodes {
                let parsedNodes = node.map { objects($0) }
                let answer = RabbitOps.overview(MonitoringJSON.parse(overview) as? [String: Any] ?? [:], nodes: parsedNodes)
                cases.append(SharedAnswers.Case(["overview": overview, "nodes": node.map { $0 as Any } ?? NSNull()], MonitoringJSON.overview(answer)))
            }
        }
        SharedAnswers.check("database", "monitoring-rabbit-overview", cases)
    }

    func testActivity() {
        let connections = [
            #"[{"name": "10.0.0.2:5555 -> 10.0.0.1:5672", "user": "ot", "vhost": "/", "peer_host": "10.0.0.2", "peer_port": 5555, "client_properties": {"connection_name": "orders-worker", "product": "pika", "version": "1.3"}, "state": "running", "channels": 2, "connected_at": 1700000000000, "protocol": "AMQP 0-9-1", "recv_oct_details": {"rate": 2048.4}, "send_oct_details": {"rate": 0}}, {"name": "b", "client_properties": {"product": "amqp-client"}, "state": "blocked", "peer_host": "h"}, {"name": "c", "client_properties": {}, "state": "flow", "connected_at": 1800000000000}, {"user": "nameless"}]"#,
            "[]",
        ]
        let channels = [
            #"[{"connection_details": {"name": "10.0.0.2:5555 -> 10.0.0.1:5672"}, "consumer_count": 3, "messages_unacknowledged": 7}, {"connection_details": {"name": "10.0.0.2:5555 -> 10.0.0.1:5672"}, "consumer_count": 1}, {"connection_details": {"name": "b"}}, {"consumer_count": 9}]"#,
            "[]",
        ]
        var cases: [SharedAnswers.Case] = []
        for connection in connections {
            for channel in channels {
                let sessions = RabbitOps.activity(objects(connection), channels: objects(channel), now: Date(timeIntervalSince1970: 1_700_000_100))
                cases.append(
                    SharedAnswers.Case(
                        ["connections": connection, "channels": channel, "now": 1_700_000_100], sessions.map(MonitoringJSON.session)))
            }
        }
        SharedAnswers.check("database", "monitoring-rabbit-activity", cases)
        let session = DatabaseActivity(
            id: "10.0.0.2:5555 -> 10.0.0.1:5672", user: "ot", database: "/", client: "10.0.0.2:5555", application: "orders-worker", statement: "2 channels")
        let bare = DatabaseActivity(id: "a/b c")
        SharedAnswers.check(
            "database", "monitoring-rabbit-stops",
            [session, bare].map { session in
                SharedAnswers.Case(
                    MonitoringJSON.session(session),
                    (RabbitMQDriver.sessionStops(for: session, kind: .rabbitmq) ?? []).map(MonitoringJSON.stop))
            })
    }

    func testSizes() {
        var many: [[String: Any]] = []
        for index in 0..<205 { many.append(["name": "q\(index)", "vhost": index % 2 == 0 ? "/" : "jobs", "message_bytes": index * 10, "messages": index]) }
        let manyText = String(data: try! JSONSerialization.data(withJSONObject: many, options: [.sortedKeys]), encoding: .utf8)!
        let queues = [
            #"[{"name": "orders", "vhost": "/", "type": "quorum", "state": "running", "messages": 10, "messages_ready": 8, "messages_unacknowledged": 2, "message_bytes": 4096, "consumers": 2, "message_stats": {"publish_details": {"rate": 1.25}, "deliver_get_details": {"rate": 0.5}}}, {"name": "dead", "vhost": "jobs", "type": "classic", "state": "down", "messages": 0, "message_bytes": 0}, {"name": "same", "vhost": "/", "message_bytes": 4096, "messages": 1}, {"vhost": "x"}]"#,
            "[]", manyText,
        ]
        SharedAnswers.check(
            "database", "monitoring-rabbit-sizes",
            queues.map { SharedAnswers.Case(["queues": $0], MonitoringJSON.sizes(RabbitOps.sizes(objects($0)))) })
    }
}
