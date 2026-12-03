import Foundation
import XCTest

@testable import OvertermKubernetes

/// K8S-G8: a NetworkPolicy's, a ResourceQuota's, a LimitRange's and a
/// PodDisruptionBudget's own Overview, and the quota's exhausted finding
/// (K403), from the objects alone.
final class KubePolicyOverviewTests: XCTestCase {
    func testNetworkPolicySaysWhomItAppliesToAndItsRulesInTheNetworkTabsWords() {
        let overview = KubeOverview.of([
            "apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
            "metadata": ["name": "web-in", "namespace": "shop"],
            "spec": [
                "podSelector": ["matchLabels": ["app": "web"]],
                "policyTypes": ["Ingress", "Egress"],
                "ingress": [["from": [["podSelector": ["matchLabels": ["app": "api"]]]], "ports": [["port": 8080, "protocol": "TCP"]]]],
            ],
        ])
        XCTAssertEqual(overview.item("Applies to")?.value, "pods app=web in shop")
        XCTAssertEqual(overview.item("Isolates")?.value, "ingress and egress")
        XCTAssertEqual(overview.section("Ingress: who may reach them")?.items.first?.value, "from pods app=api in shop")
        XCTAssertEqual(overview.section("Ingress: who may reach them")?.items.first?.detail, "on TCP 8080")
        XCTAssertEqual(overview.section("Egress: where they may reach")?.items.first?.value, "these pods may reach nothing (DNS included)")
        XCTAssertEqual(overview.pods?.namespace, "shop")
        XCTAssertEqual(overview.pods?.selector, "app=web")
    }

    func testAnEmptyPodSelectorAppliesToEveryPodAndListsThemAll() {
        let overview = KubeOverview.of([
            "apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
            "metadata": ["name": "deny-all", "namespace": "shop"],
            "spec": ["podSelector": [:], "policyTypes": ["Ingress"]],
        ])
        XCTAssertEqual(overview.item("Applies to")?.value, "every pod in shop")
        XCTAssertEqual(overview.item("No rule")?.value, "nothing may reach these pods")
        XCTAssertEqual(overview.pods?.selector, "")
        XCTAssertNil(overview.section("Egress: where they may reach"))
    }

    func testAnUnreadableSelectorListsNoPods() {
        let overview = KubeOverview.of([
            "apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
            "metadata": ["name": "odd", "namespace": "shop"],
            "spec": ["podSelector": ["matchExpressions": [["key": "a", "operator": "Gt"]]]],
        ])
        XCTAssertEqual(overview.item("Applies to")?.tone, .bad)
        XCTAssertNil(overview.pods)
    }

    private func quota(used: [String: String]?) -> [String: Any] {
        var status: [String: Any] = ["hard": ["pods": "10", "requests.cpu": "2", "requests.memory": "4Gi"]]
        if let used { status["used"] = used }
        return [
            "apiVersion": "v1", "kind": "ResourceQuota", "metadata": ["name": "compute", "namespace": "shop"],
            "spec": ["hard": ["pods": "10", "requests.cpu": "2", "requests.memory": "4Gi"]], "status": status,
        ]
    }

    func testResourceQuotaDrawsEachResourceAgainstItsLimit() {
        let overview = KubeOverview.of(quota(used: ["pods": "10", "requests.cpu": "1500m", "requests.memory": "1Gi"]))
        let usage = overview.section("Used of its limits")
        XCTAssertEqual(usage?.items.map(\.label), ["pods", "requests.cpu", "requests.memory"])
        XCTAssertEqual(overview.item("requests.cpu")?.value, "1500m of 2 · 75%")
        XCTAssertEqual(overview.item("requests.cpu")?.fraction ?? 0, 0.75, accuracy: 0.0001)
        XCTAssertEqual(overview.item("requests.memory")?.fraction ?? 0, 0.25, accuracy: 0.0001)
        XCTAssertEqual(overview.item("pods")?.tone, .bad)
        XCTAssertEqual(overview.item("Exhausted")?.value, "pods")
    }

    func testAQuotaNotCountedYetSaysSo() {
        let overview = KubeOverview.of(quota(used: nil))
        XCTAssertEqual(overview.item("Usage")?.value, "not counted yet")
        XCTAssertNil(overview.item("pods")?.fraction)
        XCTAssertTrue(KubeHealth.object(quota(used: nil)).isEmpty)
    }

    func testAnExhaustedQuotaIsAFindingFromItsOwnStatus() {
        let findings = KubeHealth.object(quota(used: ["pods": "10", "requests.cpu": "1", "requests.memory": "1Gi"]))
        XCTAssertEqual(findings.map(\.check), [.quotaExhausted])
        XCTAssertEqual(findings.first?.subject.said, "resourcequota/compute")
        XCTAssertEqual(findings.first?.sentence, "exhausted: pods 10 of 10 — what needs more is refused")
        XCTAssertEqual(findings.first?.severity, .error)
        XCTAssertTrue(KubeHealth.object(quota(used: ["pods": "9", "requests.cpu": "1", "requests.memory": "1Gi"])).isEmpty)
        XCTAssertTrue(KubeHealth.reads.contains { $0.fullName == "resourcequotas" })
    }

    func testLimitRangeAndDisruptionBudget() {
        let limits = KubeOverview.of([
            "apiVersion": "v1", "kind": "LimitRange", "metadata": ["name": "defaults", "namespace": "shop"],
            "spec": ["limits": [["type": "Container", "default": ["cpu": "500m"], "defaultRequest": ["cpu": "100m"], "max": ["memory": "1Gi"]]]],
        ])
        XCTAssertEqual(limits.section("Container limits")?.items.map(\.label), ["cpu", "memory"])
        XCTAssertEqual(limits.item("cpu")?.value, "default limit 500m · default request 100m")

        let budget = KubeOverview.of([
            "apiVersion": "policy/v1", "kind": "PodDisruptionBudget", "metadata": ["name": "web", "namespace": "shop"],
            "spec": ["minAvailable": 2, "selector": ["matchLabels": ["app": "web"]]],
            "status": ["disruptionsAllowed": 0, "expectedPods": 2, "currentHealthy": 2, "desiredHealthy": 2],
        ])
        XCTAssertEqual(budget.item("Disruptions allowed")?.tone, .bad)
        XCTAssertEqual(budget.item("Healthy")?.value, "2 of 2, 2 needed")
        XCTAssertEqual(budget.item("Min available")?.value, "2")
        XCTAssertEqual(budget.pods?.selector, "app=web")
    }
}
