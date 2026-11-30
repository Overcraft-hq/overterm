import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// Fix in Checkout (K8S-N3): which findings it is offered on, the files
/// that name the object (its namespace, or none in the bound one), what is
/// said when none do, the object masked, a committed Secret never handed
/// over, `git show`'s argument checked, and the brief's words — never an
/// apply to the cluster.
final class KubeFixInCheckoutTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("fix-in-checkout-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: root) }

    private func write(_ text: String, _ path: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func finding(_ check: KubeHealth.Check, kind: String = "Deployment", apiVersion: String = "apps/v1", namespace: String? = "shop", name: String = "web")
        -> KubeHealth.Finding
    {
        KubeHealth.Finding(
            check: check, subject: KubeHealth.Subject(apiVersion: apiVersion, kind: kind, namespace: namespace, name: name), sentence: "container web has no readiness probe")
    }

    func testOfferedOnlyOnWhatAManifestFixes() {
        for check in [KubeHealth.Check.noReadinessProbe, .noLivenessProbe, .noRequests, .noLimits, .latestImage, .ingressMissingService, .ingressMissingPort] {
            XCTAssertTrue(KubeFixInCheckout.offers(finding(check)), check.code)
        }
        for check in [KubeHealth.Check.serviceSelectsNone, .pdbNoDisruption, .hpaAtMax, .recentRestarts, .pendingLong, .notReady, .argoDegraded, .argoOutOfSync] {
            XCTAssertFalse(KubeFixInCheckout.offers(finding(check)), check.code)
        }
    }

    func testTheFilesThatNameTheObject() throws {
        try write("apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n  namespace: shop\n", "deploy/base/web.yaml")
        try write("apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n", "deploy/overlays/prod/web.yaml")
        try write("apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n  namespace: other\n", "deploy/other.yaml")
        try write("apiVersion: v1\nkind: Service\nmetadata:\n  name: web\n  namespace: shop\n", "deploy/service.yaml")
        let read = KubeCheckoutManifests.read(root, paths: ["deploy/base/web.yaml", "deploy/overlays/prod/web.yaml", "deploy/other.yaml", "deploy/service.yaml"])
        XCTAssertEqual(read.definedIn[KubeCheckoutManifests.Identity(group: "apps", kind: "Deployment", namespace: "shop", name: "web")], ["deploy/base/web.yaml"])

        let subject = finding(.noReadinessProbe).subject
        XCTAssertEqual(KubeFixInCheckout.files(for: subject, in: read, boundNamespace: "shop"), ["deploy/overlays/prod/web.yaml", "deploy/base/web.yaml"])
        // Bound elsewhere: the one with no namespace isn't this object's.
        XCTAssertEqual(KubeFixInCheckout.files(for: subject, in: read, boundNamespace: "payments"), ["deploy/base/web.yaml"])
        // The Service of the same name isn't the Deployment.
        XCTAssertEqual(KubeFixInCheckout.files(for: finding(.noReadinessProbe, name: "api").subject, in: read, boundNamespace: "shop"), [])
    }

    func testNoneNameItSaysWhatCouldNotBeCompared() throws {
        try write("apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: {{ .Release.Name }}\n", "charts/web/templates/deployment.yaml")
        let read = KubeCheckoutManifests.read(root, paths: ["charts/web/templates/deployment.yaml"])
        XCTAssertEqual(
            KubeFixInCheckout.notFound(finding(.noLimits).subject, checkout: "shop", read: read),
            "No committed manifest in shop names Deployment shop/web (1 Helm template not rendered).")
        var failed = KubeCheckoutManifests.Read()
        failed.failed = "the checkout's files couldn't be listed"
        XCTAssertEqual(KubeFixInCheckout.notFound(finding(.noLimits).subject, checkout: "shop", read: failed), "Couldn't look in shop: the checkout's files couldn't be listed.")
    }

    func testTheObjectIsMasked() throws {
        let deployment: [String: Any] = [
            "kind": "Deployment",
            "spec": [
                "template": [
                    "metadata": ["labels": ["app": "web", "pod-template-hash": "7d9"]],
                    "spec": [
                        "containers": [
                            [
                                "name": "web", "image": "shop/web:latest", "args": ["--db-password", "hunter2-very-secret"],
                                "env": [["name": "DB_PASSWORD", "value": "hunter2-very-secret"], ["name": "MODE", "value": "fast"]],
                            ]
                        ]
                    ],
                ]
            ],
        ]
        let shown = try XCTUnwrap(KubeFixInCheckout.shown(deployment))
        XCTAssertEqual(shown.title, "its pod template as the cluster has it (masked)")
        XCTAssertFalse(shown.text.contains("hunter2-very-secret"), shown.text)
        XCTAssertFalse(shown.text.contains("pod-template-hash"))
        XCTAssertTrue(shown.text.contains("shop/web:latest"))
        XCTAssertTrue(shown.text.contains("fast"))

        let cronJob: [String: Any] = ["kind": "CronJob", "spec": ["jobTemplate": ["spec": ["template": ["spec": ["containers": [["name": "job", "image": "shop/job:1"]]]]]]]]
        XCTAssertEqual(KubeFixInCheckout.shown(cronJob)?.title, "its job's pod template as the cluster has it (masked)")
        let ingress: [String: Any] = ["kind": "Ingress", "spec": ["rules": [["host": "shop.example"]]]]
        XCTAssertTrue(try XCTUnwrap(KubeFixInCheckout.shown(ingress)).text.contains("shop.example"))
        XCTAssertNil(KubeFixInCheckout.shown(["kind": "Deployment"]))
    }

    func testACommittedSecretIsNeverHandedOver() {
        XCTAssertNil(KubeFixInCheckout.fileText("apiVersion: v1\nkind: Secret\nmetadata:\n  name: db\nstringData:\n  password: hunter2\n"))
        XCTAssertNil(KubeFixInCheckout.fileText("apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n---\napiVersion: v1\nkind: Secret\nmetadata:\n  name: db\n"))
        // A template the grammar can't read, with a Secret in it.
        XCTAssertNil(KubeFixInCheckout.fileText("kind: Secret\nmetadata:\n  name: {{ .Release.Name }\n  x: [\n"))
        XCTAssertEqual(KubeFixInCheckout.fileText("apiVersion: apps/v1\nkind: Deployment\n"), "apiVersion: apps/v1\nkind: Deployment\n")
        let long = String(repeating: "# a comment line\n", count: 2_000)
        XCTAssertLessThan(KubeFixInCheckout.fileText(long)?.utf8.count ?? .max, KubeFixInCheckout.maxFileBytes + 100)
    }

    func testGitShowsOnlyACheckoutPath() {
        XCTAssertEqual(KubeFixInCheckout.showArgument("deploy/web.yaml"), "HEAD:deploy/web.yaml")
        XCTAssertNil(KubeFixInCheckout.showArgument("/etc/passwd"))
        XCTAssertNil(KubeFixInCheckout.showArgument("--output=x"))
        XCTAssertNil(KubeFixInCheckout.showArgument("deploy/../../x.yaml"))
        XCTAssertNil(KubeFixInCheckout.showArgument(""))
    }

    func testTheBrief() {
        let context = KubeBriefContext(name: "prod-eu", production: true, writable: true)
        let brief = KubeFixInCheckout.brief(
            finding(.noReadinessProbe), context: context, checkout: "/work/shop", checkoutName: "shop",
            files: [("deploy/web.yaml", "kind: Deployment\n"), ("deploy/prod/web.yaml", nil)], moreFiles: 1,
            object: ("its pod template as the cluster has it (masked)", "spec: {}\n"), scrub: { $0 })
        XCTAssertEqual(brief.message, "Fix K101 (no readiness probe) on deployment/web in this checkout's manifests — not in the cluster.")
        XCTAssertEqual(brief.subject, "deployment/web K101")
        XCTAssertEqual(brief.checkout, "/work/shop")
        XCTAssertEqual(brief.context, "prod-eu")
        XCTAssertEqual(brief.namespace, "shop")
        XCTAssertTrue(brief.production)
        XCTAssertTrue(brief.text.contains("context prod-eu (PRODUCTION)"))
        XCTAssertTrue(brief.text.contains("container web has no readiness probe."))
        XCTAssertTrue(brief.text.contains("Never apply it to the cluster"))
        XCTAssertTrue(brief.text.contains("Files in shop that name it: deploy/web.yaml, deploy/prod/web.yaml (and 1 more)"))
        XCTAssertEqual(brief.parts.map(\.title), ["deployment/web — its pod template as the cluster has it (masked)", "deploy/web.yaml at HEAD", "deploy/prod/web.yaml at HEAD"])
        XCTAssertTrue(brief.parts[2].text.hasPrefix("Not included"))
        // Every word through the scrubber.
        let scrubbed = KubeFixInCheckout.brief(
            finding(.latestImage), context: context, checkout: "/work/shop", checkoutName: "shop", files: [("a.yaml", "x")], moreFiles: 0, object: nil,
            scrub: { $0.replacingOccurrences(of: "web", with: "•••") })
        XCTAssertFalse(scrubbed.text.contains("web"))
        XCTAssertFalse(scrubbed.message.contains("web"))
    }
}
