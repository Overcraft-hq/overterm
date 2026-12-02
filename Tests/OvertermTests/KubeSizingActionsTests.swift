import Foundation
import XCTest

@testable import OvertermCore
@testable import OvertermKubernetes

/// K8S-G11: what Sizing's card hands on — its suggestion as `resources:`
/// YAML and as Resize in Place's values — and health checks ignored.
final class KubeSizingActionsTests: XCTestCase {
    private let mi = 1_048_576.0

    func testTheSuggestionAsQuantities() {
        XCTAssertEqual(KubeSizing.cpuQuantity(0.07), "70m")
        XCTAssertEqual(KubeSizing.cpuQuantity(1.5), "1500m")
        XCTAssertEqual(KubeSizing.memoryQuantity(46 * mi), "46Mi")
        let figures = KubeSizingFigures(container: "app", cpu50: 0.03, cpu95: 0.06, cpuMax: 0.09, memory95: 38 * mi, memoryMax: 40 * mi)
        XCTAssertEqual(KubeSizing.suggestion(figures), KubeContainerResources(name: "app", cpuRequest: "70m", memoryRequest: "46Mi", memoryLimit: "46Mi"))
        let cpuOnly = KubeSizingFigures(container: "side", cpu95: 0.2)
        XCTAssertEqual(KubeSizing.suggestion(cpuOnly), KubeContainerResources(name: "side", cpuRequest: "230m"))
    }

    func testSuggestionsFollowTheSpecsOrder() {
        var reading = KubeSizingReading(request: KubeSizingRequest(context: "c", subject: .pod(namespace: "n", name: "p"), asked: Date()))
        reading.figures = [KubeSizingFigures(container: "a", cpu95: 0.1), KubeSizingFigures(container: "b", memoryMax: 10 * mi), KubeSizingFigures(container: "c")]
        XCTAssertEqual(KubeSizing.suggestions(reading, order: ["b", "a"]).map(\.name), ["b", "a"], "a container with nothing suggested is left out")
    }

    func testTheYAMLKeepsACPULimitAndSaysWhenItIsUnder() {
        let suggestions = [
            KubeContainerResources(name: "app", cpuRequest: "70m", memoryRequest: "46Mi", memoryLimit: "46Mi"),
            KubeContainerResources(name: "side", cpuRequest: "600m"),
        ]
        let containers = [KubePodCharts.Container(name: "app", cpuLimit: 0.5), KubePodCharts.Container(name: "side", cpuLimit: 0.5)]
        let yaml = KubeSizing.resourcesYAML(suggestions, containers: containers, window: KubeSizing.span)
        XCTAssertEqual(
            yaml.split(separator: "\n").filter { !$0.hasPrefix("#") }.joined(separator: "\n"),
            """
            containers:
              - name: app
                resources:
                  requests:
                    cpu: 70m
                    memory: 46Mi
                  limits:
                    cpu: 500m  # as it is
                    memory: 46Mi
              - name: side
                resources:
                  requests:
                    cpu: 600m
                  limits:
                    cpu: 500m  # as it is — under the suggested request: raise it too
            """)
        XCTAssertTrue(yaml.hasPrefix("# Sizing's suggestion over 7 days, per pod"), yaml)
    }

    func testResizeIsPrefilledOverThePodsValues() {
        let current = [
            KubeContainerResources(name: "app", cpuRequest: "100m", memoryRequest: "128Mi", memoryLimit: "256Mi"),
            KubeContainerResources(name: "guaranteed", cpuRequest: "1", cpuLimit: "1000m", memoryRequest: "1Gi", memoryLimit: "1Gi"),
            KubeContainerResources(name: "untouched", cpuRequest: "50m"),
        ]
        let suggestions = [
            KubeContainerResources(name: "app", cpuRequest: "70m", memoryRequest: "46Mi", memoryLimit: "46Mi"),
            KubeContainerResources(name: "guaranteed", cpuRequest: "300m", memoryRequest: "200Mi", memoryLimit: "200Mi"),
        ]
        let typed = KubeSizing.prefilled(current, with: suggestions)
        XCTAssertEqual(typed[0], KubeContainerResources(name: "app", cpuRequest: "70m", memoryRequest: "46Mi", memoryLimit: "46Mi"))
        XCTAssertEqual(
            typed[1], KubeContainerResources(name: "guaranteed", cpuRequest: "300m", cpuLimit: "300m", memoryRequest: "200Mi", memoryLimit: "200Mi"),
            "a request equal to its limit moves with it: the pod stays Guaranteed")
        XCTAssertEqual(typed[2], current[2])
        guard case .success(let changes) = KubeResize.plan(current: current, typed: typed) else { return XCTFail("the sheet's own check passes") }
        XCTAssertEqual(changes.count, 7)
    }

    // MARK: Ignored checks

    private func finding(_ check: KubeHealth.Check, _ kind: String, _ namespace: String?, _ name: String) -> KubeHealth.Finding {
        KubeHealth.Finding(check: check, subject: KubeHealth.Subject(apiVersion: "apps/v1", kind: kind, namespace: namespace, name: name), sentence: "s \(name)")
    }

    func testAnIgnoreHidesItsObjectOrItsNamespaceOnItsContext() throws {
        let web = finding(.noLimits, "Deployment", "shop", "web")
        let api = finding(.noLimits, "Deployment", "shop", "api")
        let other = finding(.noLimits, "Deployment", "blog", "web")
        let probe = finding(.noReadinessProbe, "Deployment", "shop", "web")
        let node = finding(.notReady, "Node", nil, "n1")
        let object = KubeHealthIgnore.object(web, context: "dev")
        XCTAssertTrue(object.matches(web, context: "dev"))
        XCTAssertFalse(object.matches(web, context: "prod"), "per context")
        XCTAssertFalse(object.matches(api, context: "dev"))
        XCTAssertFalse(object.matches(other, context: "dev"))
        XCTAssertFalse(object.matches(probe, context: "dev"), "per check")
        let namespace = KubeHealthIgnore.namespace(web, context: "dev")
        let rule = try XCTUnwrap(namespace)
        XCTAssertEqual([web, api, other, probe].filter { rule.matches($0, context: "dev") }, [web, api])
        XCTAssertNil(KubeHealthIgnore.namespace(node, context: "dev"), "a cluster-wide object has no namespace to ignore")
        XCTAssertEqual(object.said, "K104 (No resource limits) for deployment/web in shop")
        XCTAssertEqual(namespace?.said, "K104 (No resource limits) in namespace shop")

        var report = KubeHealth.Report(findings: [web, api, probe, node], checked: 4)
        report.ran = [.noLimits]
        let (shown, ignored) = KubeHealthIgnores.apply(report, rules: [object], context: "dev")
        XCTAssertEqual(shown.findings, [api, probe, node])
        XCTAssertEqual(shown.warnings, report.warnings - 1, "the counts follow")
        XCTAssertEqual(shown.ran, report.ran)
        XCTAssertEqual(ignored, [web])
        XCTAssertEqual(KubeHealthIgnores.apply(report, rules: [object], context: "prod").ignored, [])
        XCTAssertEqual(KubeHealthIgnores.matching(ignored, rules: [object, namespace!], context: "dev"), [object, namespace!])
        XCTAssertEqual(KubeHealthIgnores.said(3), "3 ignored")
    }

    @MainActor
    func testTheIgnoresAreKeptInTheirFile() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ignores-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("health-ignores.json")
        let store = KubeHealthIgnoreStore(file: file)
        let rule = KubeHealthIgnore.object(finding(.latestImage, "Deployment", "shop", "web"), context: "dev")
        store.add(rule)
        store.add(rule)
        XCTAssertEqual(store.rules, [rule], "once")
        XCTAssertEqual(KubeHealthIgnoreStore(file: file).rules, [rule], "read back")
        XCTAssertEqual(store.rules(on: "prod"), [])
        store.remove(rule)
        XCTAssertEqual(KubeHealthIgnoreStore(file: file).rules, [])
        XCTAssertNil(store.problem)
    }
}
