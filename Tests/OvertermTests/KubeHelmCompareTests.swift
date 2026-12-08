import Foundation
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

/// The Helm section's History compares two revisions of a release (K8S-G5):
/// Diff with Previous — against the revision kept before it, Helm's
/// history skipping pruned numbers — and Compare with Shown, each the two
/// records read then (one GET each), their user values and manifests diffed
/// masked as a workload's History diffs them, and only the masked diff handed
/// to the changes pane. On production the release's own read asked first; a
/// comparison asks nothing more. The release closing or the page hiding
/// drops a comparison under way. Against `FakeKubeAPI` only: no cluster of
/// the user's, no helm.
@MainActor
final class KubeHelmCompareTests: XCTestCase {
    private static let passwords = [1: "acme-cmp-pw-one-H3k", 2: "acme-cmp-pw-two-P9z", 4: "acme-cmp-pw-four-W2m"]
    nonisolated(unsafe) private var api: FakeKubeAPI!
    private var shown: [KubeChangeDiff] = []
    private var confirms: [(String, () -> Void)] = []

    override func tearDown() {
        if let api {
            XCTAssertEqual(api.writes, [], "reads only")
            XCTAssertEqual(api.requests.filter { $0.method != "GET" }, [], "only GETs")
            api.stop()
        }
    }

    // MARK: Pure

    private func record(_ revision: Int) -> KubeHelmRecord {
        KubeHelmRecord(
            storage: .secret, namespace: "shop", object: "sh.helm.release.v1.web.v\(revision)", release: "web", revision: revision, status: "superseded",
            updated: nil)
    }

    func testThePreviousRevisionIsTheOneKeptBefore() {
        let release = KubeHelmRelease(name: "web", namespace: "shop", storage: .secret, history: [record(7), record(4), record(3)])
        XCTAssertEqual(release.previous(of: record(7))?.revision, 4, "a pruned or skipped number passed over")
        XCTAssertEqual(release.previous(of: record(4))?.revision, 3)
        XCTAssertNil(release.previous(of: record(3)), "the oldest kept: against nothing")
    }

    func testAChangeIsTitledAndLabelledByItsRevisions() {
        func inputs(_ revision: Int) -> KubeHelm.UpgradeInputs {
            let values = try! JSONSerialization.data(withJSONObject: ["auth": ["password": Self.passwords[revision]!]])
            return KubeHelm.UpgradeInputs(values: values, manifest: "", revision: revision, chart: KubeHelmChart(chart: "web"))
        }
        let change = KubeTimeline.helmChange(context: "fake-dev", production: false, release: "web", namespace: "shop", from: inputs(2), to: inputs(4))
        XCTAssertEqual(change.title, "Helm web: revision 2 → 4")
        XCTAssertEqual(change.id, "fake-dev/shop/helm/web/2-4")
        XCTAssertTrue(change.label.contains("against revision 2"), change.label)
        let text = change.diff.items.map(\.diff).joined()
        XCTAssertTrue(text.contains("*** (before)") && text.contains("*** (after)"), text)
        for password in Self.passwords.values { XCTAssertFalse(text.contains(password), text) }
        let first = KubeTimeline.helmChange(context: "fake-dev", production: false, release: "web", namespace: "shop", from: nil, to: inputs(2))
        XCTAssertEqual(first.title, "Helm web: revision – → 2")
        XCTAssertTrue(first.label.contains("against nothing"), first.label)
    }

    // MARK: Against the fake

    private func manifest(_ revision: Int) -> String {
        """
        ---
        # Source: web/templates/secret.yaml
        apiVersion: v1
        kind: Secret
        metadata:
          name: web-auth
        data:
          password: \(Data(Self.passwords[revision]!.utf8).base64EncodedString())
        ---
        # Source: web/templates/deployment.yaml
        apiVersion: apps/v1
        kind: Deployment
        metadata:
          name: web
        spec:
          replicas: \(revision)
        """
    }

    private func pageOverFake() throws -> (KubernetesModel, KubernetesPageModel) {
        let socket = "/tmp/otkc-\(UInt32.random(in: 0...UInt32.max)).sock"
        api = FakeKubeAPI(socket: socket)
        try api.start()
        api.addNamespace("shop")
        // Revision 3 pruned: 4's previous is 2.
        for revision in [1, 2, 4] {
            api.addHelmRelease(
                "web", namespace: "shop", revision: revision, status: revision == 4 ? "deployed" : "superseded",
                config: ["auth": ["password": Self.passwords[revision]!], "image": ["tag": "1.2\(revision)"]], manifest: manifest(revision))
        }
        let model = KubernetesModel(proxies: KubeProxies())
        func context(_ name: String, _ kind: KubeContextClass) -> KubeContext {
            KubeContext(
                name: name, cluster: name, server: "http://127.0.0.1:1", namespace: "shop", user: "anonymous", auth: KubeAuth.none, file: nil,
                contextClass: kind, settings: KubeContextSettings())
        }
        let list = KubeContextList(contexts: [context("fake-dev", .remote), context("fake-prod", .production)], current: "fake-dev")
        model.load = { _ in list }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        model.flushInterval = .milliseconds(20)
        model.statusInterval = .milliseconds(50)
        model.connectOverride = { context in KubeSocketConnection(socket: socket, context: context.name) }
        model.statusOverride = { _ in .open }
        let page = KubernetesPageModel(model: model)
        var actions = KubernetesActions(run: { _ in }, settings: { _ in }, copy: { _ in }, copySecret: { _ in })
        actions.showChange = { [weak self] in self?.shown.append($0) }
        actions.confirm = { [weak self] _, detail, _, then in self?.confirms.append((detail, then)) }
        page.actions = actions
        page.visible = true
        return (model, page)
    }

    private func until(_ timeout: TimeInterval = 5, _ what: String = "", _ condition: () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() {
            if Date() > deadline { return XCTFail("timed out: \(what)") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private var recordGETs: [String] { api.requests.filter { $0.path.contains("/secrets/") }.map(\.path) }

    private func openWeb(_ model: KubernetesModel, _ page: KubernetesPageModel) async throws -> KubeHelmRelease {
        model.show()
        try await until(5, "a context") { model.selectedName == "fake-dev" && model.scope == .namespace("shop") }
        XCTAssertTrue(page.press("8"))
        try await until(5, "releases") { page.helm.listState == .live && page.helm.releases.count == 1 }
        let web = try XCTUnwrap(page.helm.releases.first)
        XCTAssertEqual(web.history.map(\.revision), [4, 2, 1])
        page.openHelm(web)
        try await until(5, "shown") { page.helm.opened?.detail != nil }
        return web
    }

    func testDiffWithPreviousReadsTheTwoRecordsAndShowsThemMasked() async throws {
        let (model, page) = try pageOverFake()
        defer { model.hide() }
        let web = try await openWeb(model, page)
        api.forgetRequests()

        page.diffHelmWithPrevious(web.history[0])
        XCTAssertEqual(page.helm.comparing, KubeHelmComparison(release: web.id, from: 2, to: 4))
        try await until(5, "the diff shown") { self.shown.count == 1 }
        XCTAssertNil(page.helm.comparing)
        XCTAssertEqual(
            Set(recordGETs), ["/api/v1/namespaces/shop/secrets/sh.helm.release.v1.web.v4", "/api/v1/namespaces/shop/secrets/sh.helm.release.v1.web.v2"],
            "its two records, one GET each — 3 was pruned")
        XCTAssertEqual(recordGETs.count, 2)
        let change = try XCTUnwrap(shown.first)
        XCTAssertEqual(change.title, "Helm web: revision 2 → 4")
        XCTAssertEqual(change.context, "fake-dev")
        XCTAssertFalse(change.production)
        XCTAssertEqual(change.diff.items.map(\.id), ["values", "Secret/shop/web-auth", "Deployment/shop/web"])
        let text = change.diff.items.map(\.diff).joined()
        XCTAssertTrue(text.contains("tag: \"1.22\"") && text.contains("tag: \"1.24\""), "the values' change: \(text)")
        XCTAssertTrue(text.contains("-  replicas: 2") && text.contains("+  replicas: 4"), "the manifest's: \(text)")
        XCTAssertTrue(text.contains("*** (before)") && text.contains("*** (after)"), "a secret that changed says so: \(text)")
        for password in Self.passwords.values {
            XCTAssertFalse(text.contains(password), text)
            XCTAssertFalse(text.contains(Data(password.utf8).base64EncodedString()), text)
        }
        XCTAssertFalse(String(describing: page.helm.opened as Any).contains(Self.passwords[2]!), "the session keeps no raw record")

        // The oldest: against nothing, its one record read.
        api.forgetRequests()
        page.diffHelmWithPrevious(try XCTUnwrap(web.history.last))
        try await until(5, "the oldest's") { self.shown.count == 2 }
        XCTAssertEqual(recordGETs, ["/api/v1/namespaces/shop/secrets/sh.helm.release.v1.web.v1"])
        XCTAssertEqual(shown.last?.title, "Helm web: revision – → 1")
        XCTAssertTrue(shown.last?.diff.items.allSatisfy { $0.change == .added } == true)

        // Compare with Shown: revision 1 against the 4 open.
        page.compareHelm(web.history[0], against: web.history[2])
        try await until(5, "1 against 4") { self.shown.count == 3 }
        XCTAssertEqual(shown.last?.title, "Helm web: revision 1 → 4")
        XCTAssertTrue(confirms.isEmpty, "a dev context asks nothing")
    }

    func testClosingOrHidingDropsAComparisonUnderWay() async throws {
        let (model, page) = try pageOverFake()
        defer { model.hide() }
        let web = try await openWeb(model, page)
        page.diffHelmWithPrevious(web.history[0])
        XCTAssertNotNil(page.helm.comparing)
        page.helm.close()
        XCTAssertNil(page.helm.comparing, "the release closed: its comparison goes")
        page.openHelm(web)
        try await until(5, "open again") { page.helm.opened?.detail != nil }
        page.diffHelmWithPrevious(web.history[0])
        page.visible = false
        XCTAssertNil(page.helm.comparing, "the page hid: its comparison goes")
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertTrue(shown.isEmpty, "nothing shown for a comparison dropped: \(shown.map(\.title))")
    }

    func testOnProductionTheReleasesReadWasTheAsk() async throws {
        let (model, page) = try pageOverFake()
        defer { model.hide() }
        _ = try await openWeb(model, page)
        model.select("fake-prod")
        let helm = page.helm
        try await until(5, "fake-prod's") { helm.context == "fake-prod" && helm.listState == .live && helm.releases.count == 1 }
        let web = try XCTUnwrap(helm.releases.first)
        page.openHelm(web)
        XCTAssertEqual(helm.opened?.state, .confirming)
        page.diffHelmWithPrevious(web.history[0])
        XCTAssertNil(helm.comparing, "nothing compared while the release's own read is asked")
        helm.confirm()
        try await until(5, "shown") { helm.opened?.detail != nil }
        page.diffHelmWithPrevious(web.history[0])
        try await until(5, "compared") { self.shown.count == 1 }
        XCTAssertTrue(confirms.isEmpty, "the release's read was the session's ask")
        XCTAssertEqual(shown.first?.production, true)
    }
}
