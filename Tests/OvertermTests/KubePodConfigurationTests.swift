import XCTest

@testable import OvertermKubernetes

final class KubePodConfigurationTests: XCTestCase {
    private func sections() throws -> [KubeOverview.Section] {
        let json = #"""
            {"nodeSelector":{"disk":"ssd"},"terminationGracePeriodSeconds":30,
             "tolerations":[{"key":"node.kubernetes.io/not-ready","effect":"NoExecute","tolerationSeconds":300},{"key":"gpu","value":"yes","effect":"NoSchedule"}],
             "volumes":[{"name":"cfg","configMap":{"name":"web-config"}},{"name":"tls","secret":{"secretName":"web-tls"}},{"name":"tmp","emptyDir":{}},
                        {"name":"data","persistentVolumeClaim":{"claimName":"web-data"}}],
             "containers":[{"name":"app","image":"web:1",
               "resources":{"requests":{"cpu":"100m","memory":"128Mi"}},
               "readinessProbe":{"httpGet":{"port":8080,"path":"/ready"}},
               "command":["serve","--password=hunter2"],
               "env":[{"name":"MODE","value":"fast"},{"name":"DB_PASSWORD","value":"hunter2"},{"name":"TOKEN","valueFrom":{"secretKeyRef":{"name":"web-db","key":"token"}}}],
               "envFrom":[{"configMapRef":{"name":"shared"}}],
               "volumeMounts":[{"name":"cfg","mountPath":"/etc/web","readOnly":true},{"name":"data","mountPath":"/data","subPath":"web"}]}]}
            """#
        let spec = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any])
        return KubePodConfiguration.sections(spec, namespace: "shop")
    }

    func testAPodsSpecSaidWithoutItsYAML() throws {
        let sections = try sections()
        XCTAssertEqual(sections.map(\.title), ["app · configuration", "app · environment", "app · mounts", "Volumes", "Scheduling"])
        XCTAssertEqual(sections.map(\.folds), [false, true, true, true, false])
        func item(_ section: Int, _ label: String) -> KubeOverview.Item? { sections[section].items.first { $0.label == label } }
        XCTAssertEqual(item(0, "Requests")?.value, "cpu 100m, memory 128Mi")
        XCTAssertEqual(item(0, "Limits")?.value, "none")
        XCTAssertEqual(item(0, "Readiness")?.value, "HTTP GET :8080/ready, every 10s, timeout 1s, 3 failures")
        XCTAssertEqual(item(1, "MODE")?.value, "fast")
        XCTAssertEqual(item(1, "TOKEN")?.link, KubeLink(apiVersion: "v1", kind: "Secret", namespace: "shop", name: "web-db"))
        XCTAssertEqual(item(1, "TOKEN")?.detail, "key token")
        XCTAssertEqual(item(1, "every key of")?.value, "ConfigMap shared")
        XCTAssertEqual(item(2, "/etc/web")?.value, "ConfigMap web-config")
        XCTAssertEqual(item(2, "/etc/web")?.detail, "cfg · read-only")
        XCTAssertEqual(item(2, "/data")?.detail, "data · only web")
        XCTAssertEqual(item(2, "/data")?.link?.kind, "PersistentVolumeClaim")
        XCTAssertEqual(item(3, "tmp")?.value, "Empty folder")
        XCTAssertEqual(sections[4].items.filter { $0.label == "Tolerates" }.map(\.value), ["gpu=yes:NoSchedule"], "not the server's own")
    }

    func testAValueThatLooksSecretIsMasked() throws {
        let said = try sections().flatMap(\.items).map { "\($0.value) \($0.detail ?? "")" }.joined(separator: "\n")
        XCTAssertFalse(said.contains("hunter2"), said)
    }

    func testAWorkloadsTemplateIsReadTheSame() throws {
        let object: [String: Any] = [
            "apiVersion": "apps/v1", "kind": "Deployment", "metadata": ["name": "web", "namespace": "shop"],
            "spec": ["template": ["spec": ["containers": [["name": "app", "image": "web:1", "env": [["name": "MODE", "value": "fast"]]]]]]],
        ]
        let overview = KubeOverview.of(object)
        XCTAssertEqual(overview.section("app · environment")?.items.map(\.value), ["fast"])
    }
}
