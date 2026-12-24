import XCTest

@testable import OvertermKubernetes

/// The Overview of the kinds that set things up, and of a custom resource.
final class KubeKindOverviewTests: XCTestCase {
    private func overview(_ apiVersion: String, _ kind: String, _ fields: [String: Any], namespace: String? = "shop") -> KubeOverview {
        var metadata: [String: Any] = ["name": "it"]
        metadata["namespace"] = namespace
        return KubeOverview.of(["apiVersion": apiVersion, "kind": kind, "metadata": metadata].merging(fields) { $1 })
    }

    func testAnAutoscalerSaysItsTargetAndMetrics() {
        let said = overview(
            "autoscaling/v2", "HorizontalPodAutoscaler",
            [
                "spec": [
                    "minReplicas": 2, "maxReplicas": 6, "scaleTargetRef": ["apiVersion": "apps/v1", "kind": "Deployment", "name": "web"],
                    "metrics": [["type": "Resource", "resource": ["name": "cpu", "target": ["type": "Utilization", "averageUtilization": 70]]]],
                    "behavior": ["scaleDown": ["stabilizationWindowSeconds": 300, "policies": [["type": "Percent", "value": 10, "periodSeconds": 60]]]],
                ] as [String: Any],
                "status": [
                    "currentReplicas": 4, "desiredReplicas": 6,
                    "currentMetrics": [["type": "Resource", "resource": ["name": "cpu", "current": ["averageUtilization": 91]]]],
                ] as [String: Any],
            ])
        XCTAssertEqual(said.item("Scales")?.link, KubeLink(apiVersion: "apps/v1", kind: "Deployment", namespace: "shop", name: "web"))
        XCTAssertEqual(said.item("Replicas")?.value, "4, going to 6")
        XCTAssertEqual(said.item("Replicas")?.detail, "between 2 and 6")
        XCTAssertEqual(said.item("cpu")?.value, "91% of 70%")
        XCTAssertEqual(said.item("Down")?.value, "10% every 60 s · steady for 300 s first")
    }

    func testARoleSaysWhatItAllowsAndABindingToWhom() {
        let role = overview(
            "rbac.authorization.k8s.io/v1", "Role",
            ["rules": [["apiGroups": [""], "resources": ["pods", "secrets"], "verbs": ["get"], "resourceNames": ["web"]], ["apiGroups": ["*"], "resources": ["*"], "verbs": ["*"]]]])
        XCTAssertEqual(role.section("Allows")?.items.map(\.label), ["get", "every verb"])
        XCTAssertEqual(role.section("Allows")?.items.map(\.value), ["pods, secrets", "every resource"])
        XCTAssertEqual(role.section("Allows")?.items.first?.detail, "in core · only web")
        XCTAssertEqual(role.section("Allows")?.items.last?.tone, .waiting)
        let binding = overview(
            "rbac.authorization.k8s.io/v1", "RoleBinding",
            ["roleRef": ["kind": "ClusterRole", "name": "view"], "subjects": [["kind": "ServiceAccount", "name": "ci", "namespace": "build"], ["kind": "Group", "name": "devs"]]])
        XCTAssertEqual(binding.item("Gives")?.link, KubeLink(apiVersion: "rbac.authorization.k8s.io/v1", kind: "ClusterRole", namespace: nil, name: "view"))
        XCTAssertEqual(binding.item("Where")?.value, "in shop")
        XCTAssertEqual(binding.section("To")?.items.first?.link, KubeLink(apiVersion: "v1", kind: "ServiceAccount", namespace: "build", name: "ci"))
        XCTAssertNil(binding.section("To")?.items.last?.link)
    }

    func testAStorageClassAndAWebhook() {
        let storage = overview(
            "storage.k8s.io/v1", "StorageClass",
            ["provisioner": "ebs.csi.aws.com", "volumeBindingMode": "WaitForFirstConsumer", "parameters": ["type": "gp3", "adminSecret": "hunter2"]], namespace: nil)
        XCTAssertEqual(storage.item("Provisioner")?.value, "ebs.csi.aws.com")
        XCTAssertEqual(storage.item("type")?.value, "gp3")
        XCTAssertNotEqual(storage.item("adminSecret")?.value, "hunter2")
        let hook = overview(
            "admissionregistration.k8s.io/v1", "ValidatingWebhookConfiguration",
            [
                "webhooks": [
                    [
                        "name": "check.example.com", "clientConfig": ["service": ["name": "gate", "namespace": "ops", "path": "/v"]],
                        "rules": [["operations": ["CREATE"], "apiGroups": [""], "resources": ["pods"]]],
                    ] as [String: Any]
                ]
            ], namespace: nil
        ).section("check.example.com")
        XCTAssertEqual(hook?.items.first?.link, KubeLink(apiVersion: "v1", kind: "Service", namespace: "ops", name: "gate"))
        XCTAssertEqual(hook?.items.map(\.value), ["Service ops/gate", "the request is refused", "pods"])
    }

    func testACustomResourcesSpecIsRowsAndItsCredentialsMasked() {
        let said = overview(
            "example.com/v1", "Widget",
            [
                "spec": [
                    "size": 3, "enabled": true, "colors": ["red", "blue"], "admin": ["password": "hunter2", "user": "root"],
                    "secretName": "widget-tls", "tokenSecretRef": ["name": "widget-token", "key": "value"], "url": "postgres://app:hunter2@db/shop",
                    "deep": ["a": ["b": ["c": 1, "d": 2]]], "parts": [["name": "one"]],
                ] as [String: Any],
                "status": ["phase": "Ready", "observedGeneration": 4, "conditions": [["type": "Ready", "status": "True"]]] as [String: Any],
            ])
        let spec = said.section("Spec")
        func value(_ label: String) -> String? { spec?.items.first { $0.label == label }?.value }
        XCTAssertEqual(value("size"), "3")
        XCTAssertEqual(value("enabled"), "true")
        XCTAssertEqual(value("colors"), "red, blue")
        XCTAssertEqual(value("admin.user"), "root")
        XCTAssertEqual(value("secretName"), "widget-tls", "a Secret's name isn't one")
        XCTAssertEqual(value("tokenSecretRef.name"), "widget-token")
        XCTAssertEqual(value("deep.a.b"), "2 fields, in the YAML tab")
        XCTAssertEqual(value("parts"), "1 item, in the YAML tab")
        XCTAssertFalse((spec?.items ?? []).contains { $0.value.contains("hunter2") }, "\(spec?.items.map(\.value) ?? [])")
        XCTAssertEqual(said.section("Status")?.items.map(\.label), ["phase"], "conditions have their own section")
    }

    func testALongSpecIsCutAndSaysSo() {
        let fields = Dictionary(uniqueKeysWithValues: (0..<60).map { ("k\($0)", $0 as Any) })
        let rows = KubeOverview.rows(fields)
        XCTAssertEqual(rows.count, KubeOverview.maxGenericRows + 1)
        XCTAssertEqual(rows.last?.value, "and 20 more, in the YAML tab")
    }

    func testASecretsDataIsNeverASection() {
        let said = overview("v1", "Secret", ["type": "Opaque", "data": ["password": "aHVudGVyMg=="]])
        XCTAssertFalse(said.sections.flatMap(\.items).contains { $0.value.contains("aHVudGVyMg") })
    }
}
