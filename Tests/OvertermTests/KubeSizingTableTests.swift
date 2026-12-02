import Foundation
import XCTest

@testable import OvertermCore
@testable import OvertermKubernetes

/// K8S-N4: a namespace's workloads against their requests — the queries
/// within Sizing's bounds, the rows folded per workload and container, the
/// order, the CSV — and Write to Checkout's brief.
final class KubeSizingTableTests: XCTestCase {
    private let mi = 1_048_576.0

    private func series(_ labels: [String: String], _ value: Double) -> KubeSeries {
        KubeSeries(labels: labels, points: [KubeSeriesPoint(time: Date(timeIntervalSince1970: 0), value: value)])
    }

    private func profile(rules: Bool, ksm: Bool = true) -> KubePromProfile {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        var profile = KubePromProfile(probed: now)
        var metrics = ["container_cpu_usage_seconds_total": 9000, "container_memory_working_set_bytes": 9000]
        if ksm {
            metrics.merge(["kube_pod_owner": 3000, "kube_replicaset_owner": 900, "kube_pod_container_resource_requests": 8000, "kube_pod_info": 3000]) { $1 }
        }
        if rules {
            metrics.merge([KubePromProfile.containerCPURate5m: 4000, KubePromProfile.containerMemoryRule: 4000, KubePromProfile.workloadRule: 3000]) { $1 }
        }
        profile.metrics = metrics
        profile.scrape = 60
        profile.retention = now.addingTimeInterval(-15 * 86400)
        return profile
    }

    func testTheOwnersAreListedOverTheWindowOrNothingIsRanked() throws {
        let rules = try XCTUnwrap(KubeSizingTable.owners(namespace: "shop", window: KubeSizing.span, profile: profile(rules: true)))
        XCTAssertTrue(rules.hasPrefix("max by (namespace,pod,workload,workload_type)(max_over_time((max by"), rules)
        XCTAssertTrue(rules.contains(KubePromProfile.workloadRule) && rules.hasSuffix("[168h:1h]))"), rules)
        let owners = try XCTUnwrap(KubeSizingTable.owners(namespace: "shop", window: KubeSizing.span, profile: profile(rules: false)))
        XCTAssertTrue(owners.contains("kube_replicaset_owner"), owners)
        XCTAssertNil(KubeSizingTable.owners(namespace: "shop", window: KubeSizing.span, profile: profile(rules: false, ksm: false)))
    }

    func testTheBoundsAreSizingsOwn() {
        XCTAssertNil(KubeSizingTable.refusal(pods: 50, namespace: "shop", window: KubeSizing.span, profile: profile(rules: false)))
        let raw = KubeSizingTable.refusal(pods: 51, namespace: "shop", window: KubeSizing.span, profile: profile(rules: false))
        XCTAssertTrue(raw?.contains("at most 50 pods") == true, raw ?? "none")
        XCTAssertNil(KubeSizingTable.refusal(pods: 2000, namespace: "shop", window: KubeSizing.span, profile: profile(rules: true)))
        let rules = KubeSizingTable.refusal(pods: 2001, namespace: "shop", window: KubeSizing.span, profile: profile(rules: true))
        XCTAssertTrue(rules?.contains("at most 2000") == true, rules ?? "none")
    }

    func testRawQueriesReadTheListedPodsAlone() {
        let queries = KubeSizingTable.queries(namespace: "shop", pods: ["web-2", "web-1"], window: KubeSizing.span, profile: profile(rules: false))
        XCTAssertEqual(queries.map(\.id), ["cpu95", "memoryMax", "cpuRequest", "memoryRequest"])
        XCTAssertTrue(queries[0].promql.contains(#"pod=~"web-1|web-2""#), queries[0].promql)
        XCTAssertTrue(queries[0].promql.contains("[168h:5m]"), "a subquery: \(queries[0].promql)")
        XCTAssertTrue(queries[2].promql.contains(#"resource="cpu""#))
        let rules = KubeSizingTable.queries(namespace: "shop", pods: ["web-1"], window: KubeSizing.span, profile: profile(rules: true))
        XCTAssertFalse(rules.contains { $0.promql.contains(":5m]") }, "no subquery with the rules")
        XCTAssertFalse(rules[0].promql.contains("pod=~"), "the rules read the namespace")
        XCTAssertEqual(
            KubeSizingTable.queries(namespace: "shop", pods: ["web-1"], window: KubeSizing.span, profile: profile(rules: false, ksm: false)).map(\.id),
            ["cpu95", "memoryMax"], "no requests without kube-state-metrics")
    }

    func testRowsAreAWorkloadsContainersHighestPod() {
        let owners = [
            series(["pod": "web-1", "workload": "web", "workload_type": "deployment"], 1),
            series(["pod": "web-old", "workload": "web", "workload_type": "deployment"], 1),
            series(["pod": "db-0", "workload": "db", "workload_type": "StatefulSet"], 1),
        ]
        let answers: [String: [KubeSeries]] = [
            "cpu95": [
                series(["pod": "web-1", "container": "app"], 0.06), series(["pod": "web-old", "container": "app"], 0.09),
                series(["pod": "db-0", "container": "pg"], 0.5), series(["pod": "stray", "container": "x"], 0.01),
                series(["pod": "web-1", "container": "POD"], 0.001),
            ],
            "memoryMax": [series(["pod": "web-1", "container": "app"], 40 * mi), series(["pod": "db-0", "container": "pg"], 900 * mi)],
            "cpuRequest": [
                series(["pod": "web-1", "container": "app"], 1), series(["pod": "db-0", "container": "pg"], 0.5), series(["pod": "gone", "container": "z"], 4),
            ],
            "memoryRequest": [series(["pod": "web-1", "container": "app"], 512 * mi)],
        ]
        let rows = KubeSizingTable.rows(owners: owners, answers: answers)
        XCTAssertEqual(rows.map(\.id), ["Deployment/web/app", "StatefulSet/db/pg", "/stray/x"], "most CPU over need first; a request without usage left out")
        let web = rows[0]
        XCTAssertEqual(web.pods, 2)
        XCTAssertEqual(web.cpu95, 0.09, "the highest pod's")
        XCTAssertEqual(web.cpuSuggested ?? 0, 0.105, accuracy: 1e-9)
        XCTAssertEqual(web.cpuSpare ?? 0, 0.895, accuracy: 1e-9)
        XCTAssertEqual(web.memorySuggested, 46 * mi)
        XCTAssertEqual(web.memorySpare, 466 * mi)
        XCTAssertEqual(web.said, "deployment/web")
        XCTAssertEqual(rows[1].cpuSpare ?? 0, 0.5 - 0.575, accuracy: 1e-9, "under-requested: negative")
        XCTAssertEqual(rows[2].said, "stray", "a pod of nothing under its own name")
        XCTAssertNil(rows[2].cpuSpare)
        XCTAssertEqual(KubeSizingTable.rows(owners: owners, answers: answers).sorted { KubeSizingTable.ordered($0, $1, by: .memory) }.map(\.id).first, "Deployment/web/app")
        XCTAssertEqual(KubeSizingTable.total(rows), "Requested over need, where over: CPU \(KubeMetricsFormat.cpu(0.895)), memory \(KubeMetricsFormat.memory(466 * mi)).")

        let csv = KubeSizingTable.csv(rows, order: .cpu).split(separator: "\n").map(String.init)
        XCTAssertEqual(csv.first, KubeSizingTable.columns.joined(separator: ","))
        XCTAssertEqual(csv[1], "web,Deployment,app,2,1.000,0.090,0.105,0.895,536870912,41943040,48234496,488636416")
        XCTAssertEqual(csv.count, 4)
    }

    func testWriteToCheckoutsBriefSaysTheValuesAndNeverTheCluster() {
        let subject = KubeHealth.Subject(apiVersion: "apps/v1", kind: "Deployment", namespace: "shop", name: "api")
        let yaml = KubeSizing.resourcesYAML(
            [KubeContainerResources(name: "app", cpuRequest: "70m", memoryRequest: "46Mi", memoryLimit: "46Mi")], containers: [], window: KubeSizing.span)
        let brief = KubeSizing.checkoutBrief(
            subject, yaml: yaml, context: KubeBriefContext(name: "fake-dev", production: false, writable: true), checkout: "/repo", checkoutName: "repo",
            files: [("deploy/api.yaml", "kind: Deployment\n")], moreFiles: 1, object: ("its pod template", "spec: {}"), scrub: { $0 })
        XCTAssertEqual(brief.message, "Set the requests and limits Sizing suggests on deployment/api in this checkout's manifests — not in the cluster.")
        XCTAssertTrue(brief.text.contains("cpu: 70m") && brief.text.contains("memory: 46Mi"), brief.text)
        XCTAssertTrue(brief.text.contains("Never apply it to the cluster"), brief.text)
        XCTAssertTrue(brief.text.contains("deploy/api.yaml (and 1 more)"), brief.text)
        XCTAssertEqual(brief.parts.map(\.title), ["deployment/api — its pod template", "deploy/api.yaml at HEAD"])
        XCTAssertEqual(brief.checkout, "/repo")
        XCTAssertEqual(brief.namespace, "shop")
    }
}
