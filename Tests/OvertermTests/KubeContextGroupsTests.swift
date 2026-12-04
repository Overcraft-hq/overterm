import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// The page's context list (K8S-U8): pinned first in their own order, then
/// production, remote, local, each in kubectl's order; hidden ones left
/// out and counted unless shown or picked; `hidden` written into the
/// context's `kubernetes.contexts` entry, the rest kept.
@MainActor
final class KubeContextGroupsTests: XCTestCase {
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-ctxgroups-\(UUID().uuidString)")
    private var url: URL { dir.appendingPathComponent("settings.json") }

    override func tearDown() { try? FileManager.default.removeItem(at: dir) }

    private func context(_ name: String, hidden: Bool? = nil, set: KubeContextClass? = nil) -> KubeContext {
        KubeContext(
            name: name, cluster: name, server: "https://\(name)", namespace: nil, user: "u", auth: nil, file: nil,
            contextClass: KubeClassifier.classify(context: name, cluster: name, set: set), settings: KubeContextSettings(contextClass: set, hidden: hidden))
    }

    private var contexts: [KubeContext] {
        [context("kind-a"), context("acme-dev"), context("acme-prod"), context("minikube"), context("eu-live"), context("acme-stage")]
    }

    private func names(_ listing: KubeContextGroups.Listing) -> [String: [String]] {
        Dictionary(uniqueKeysWithValues: listing.groups.map { ($0.id, $0.contexts.map(\.name)) })
    }

    func testPinnedFirstThenByClassInKubectlsOrder() {
        let listing = KubeContextGroups.listing(contexts, pinned: ["minikube", "acme-dev", "gone"], showHidden: false, keep: nil)
        XCTAssertEqual(listing.groups.map(\.heading), [.pinned, .production, .remote, .local])
        XCTAssertEqual(listing.groups[0].contexts.map(\.name), ["minikube", "acme-dev"], "the pinned list's order; a name not in the kubeconfig passed over")
        XCTAssertEqual(names(listing)["production"], ["acme-prod", "eu-live"])
        XCTAssertEqual(names(listing)["remote"], ["acme-stage"])
        XCTAssertEqual(names(listing)["local"], ["kind-a"])
        XCTAssertEqual(listing.contexts.count, contexts.count, "each once")
        XCTAssertTrue(listing.headed)
    }

    func testOneGroupIsNotHeaded() {
        let listing = KubeContextGroups.listing([context("a"), context("b")], pinned: [], showHidden: false, keep: nil)
        XCTAssertEqual(listing.groups.map(\.heading), [.remote])
        XCTAssertFalse(listing.headed)
        XCTAssertTrue(KubeContextGroups.listing([], pinned: ["x"], showHidden: false, keep: nil).groups.isEmpty)
    }

    func testAClassSetByHandGroupsItThere() {
        let listing = KubeContextGroups.listing([context("kind-a", set: .production), context("b")], pinned: [], showHidden: false, keep: nil)
        XCTAssertEqual(names(listing)["production"], ["kind-a"])
    }

    func testHiddenLeftOutCountedShownOnAskAndThePickedOneKept() {
        let list = [context("acme-prod"), context("old-dev", hidden: true), context("kind-a", hidden: true), context("b")]
        let hidden = KubeContextGroups.listing(list, pinned: ["kind-a"], showHidden: false, keep: "acme-prod")
        XCTAssertEqual(hidden.contexts.map(\.name), ["acme-prod", "b"], "a pinned one hidden too")
        XCTAssertEqual(hidden.hidden, ["old-dev", "kind-a"])
        let picked = KubeContextGroups.listing(list, pinned: [], showHidden: false, keep: "old-dev")
        XCTAssertEqual(picked.contexts.map(\.name), ["acme-prod", "old-dev", "b"], "the row the page is on never drops out")
        XCTAssertEqual(picked.hidden, ["old-dev", "kind-a"], "still counted")
        let shown = KubeContextGroups.listing(list, pinned: ["kind-a"], showHidden: true, keep: nil)
        XCTAssertEqual(shown.groups.first?.contexts.map(\.name), ["kind-a"])
        XCTAssertEqual(shown.contexts.count, 4)
    }

    func testHiddenIsReadFromTheEntry() {
        XCTAssertEqual(KubeContextSettings(fields: ["hidden": .bool(true)]).hidden, true)
        XCTAssertNil(KubeContextSettings(fields: [:]).hidden)
        XCTAssertTrue(KubeContextSettings.fields.contains { $0.name == "hidden" }, "the schema knows the field")
    }

    func testHideWritesTheFieldKeepingTheEntryAndShowTakesItOut() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try """
        {
          "kubernetes.contexts": {
            // dev's
            "fake-dev": {"displayName": "Dev"}
          }
        }

        """.write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let model = KubernetesModel(proxies: KubeProxies())
        model.watchesSettings = false
        model.remembersSelection = false
        let page = KubernetesPageModel(model: model)
        page.settingsStore = settings
        page.setHidden("fake-dev", true)
        page.setHidden("fake-prod", true)
        var entries = try XCTUnwrap(settings.fileValue("kubernetes.contexts")?.entries)
        XCTAssertEqual(entries["fake-dev"], ["displayName": .string("Dev"), "hidden": .bool(true)])
        XCTAssertEqual(entries["fake-prod"], ["hidden": .bool(true)])
        XCTAssertTrue(page.isHidden("fake-dev"))
        XCTAssertTrue((try String(contentsOf: url, encoding: .utf8)).contains("// dev's"), "edited in place")
        page.setHidden("fake-dev", false)
        page.setHidden("fake-prod", false)
        entries = try XCTUnwrap(settings.fileValue("kubernetes.contexts")?.entries)
        XCTAssertEqual(entries["fake-dev"], ["displayName": .string("Dev")])
        XCTAssertNil(entries["fake-prod"], "an entry left empty taken out")
        XCTAssertFalse(page.isHidden("fake-dev"))
    }

    func testAFileThatDoesNotParseIsNotWritten() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "{ not json".write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let page = KubernetesPageModel(model: KubernetesModel(proxies: KubeProxies()))
        page.settingsStore = settings
        page.setHidden("fake-dev", true)
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "{ not json")
        guard case .failed(let why) = page.writeStatus else { return XCTFail("not said") }
        XCTAssertTrue(why.contains("doesn't parse"), why)
    }
}
