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

/// A context's settings in one sheet: read from `kubernetes.contexts` and
/// `kubernetes.agentWrites`, written back with the entry's other fields and
/// the other entries kept, checked by SettingsSchema; writable by default
/// on every class, production's `writable: false` a field like any other.
@MainActor
final class KubeContextSettingsDraftTests: XCTestCase {
    private let context = KubeWritesTests.context
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-ctxsettings-\(UUID().uuidString)")
    private var url: URL { dir.appendingPathComponent("settings.json") }

    override func tearDown() { try? FileManager.default.removeItem(at: dir) }

    private func text() -> String { (try? String(contentsOf: url, encoding: .utf8)) ?? "" }

    /// Older in Loki (K8S-N7): the Loki and Tempo connections' names, read and written back; the rest kept.
    func testLokiAndTempoRoundTrip() throws {
        let contexts = SettingValue.entries(["kind-fake": ["loki": .string("Shop Logs"), "displayName": .string("Kind")]])
        var draft = KubeContextSettingsDraft(context: context("kind-fake", KubeContextSettings(), false), contexts: contexts, agentWrites: [])
        XCTAssertEqual(draft.loki, "Shop Logs")
        XCTAssertEqual(draft.tempo, "")
        draft.tempo = "Shop Traces"
        draft.loki = ""
        let applied = try draft.applied(contexts: contexts, agentWrites: []).get()
        let entry = try XCTUnwrap(applied.contexts.entries?["kind-fake"])
        XCTAssertEqual(entry["tempo"]?.string, "Shop Traces")
        XCTAssertNil(entry["loki"])
        XCTAssertEqual(entry["displayName"]?.string, "Kind")
    }

    func testItReadsTheEntryAndTheAgentsList() {
        let contexts = SettingValue.entries([
            "kind-fake": [
                "class": .string("remote"), "writable": .bool(true), "metrics": .string("prometheus"), "prometheus": .string("monitoring/prom:9090"),
                "nodeShell": .bool(true), "nodeShellImage": .string("acme/node-tools:1"), "defaultNamespace": .string("shop"),
            ]
        ])
        let draft = KubeContextSettingsDraft(context: context("kind-fake", KubeContextSettings(), false), contexts: contexts, agentWrites: ["kind-fake"])
        XCTAssertEqual(draft.contextClass, .remote)
        XCTAssertEqual(draft.unsetClass, .local, "for not set")
        XCTAssertEqual(draft.writable, true)
        XCTAssertEqual(draft.metrics, .prometheus)
        XCTAssertEqual(draft.prometheus, "monitoring/prom:9090")
        XCTAssertTrue(draft.nodeShell)
        XCTAssertEqual(draft.nodeShellImage, "acme/node-tools:1")
        XCTAssertEqual(draft.defaultNamespace, "shop")
        XCTAssertTrue(draft.agentWrites)
        XCTAssertFalse(draft.applyOnProduction)
        let none = KubeContextSettingsDraft(context: context("fake-dev", KubeContextSettings(), false), contexts: nil, agentWrites: [])
        XCTAssertNil(none.contextClass)
        XCTAssertNil(none.writable)
        XCTAssertFalse(none.agentWrites)
        XCTAssertEqual(
            none.writableSaid, "Writable (the default). Agents write here only with Writable set, as well as Agents below.",
            "every class's default; a remote one's agents need it set")
    }

    func testItWritesOnlyItsOwnFieldsKeepingTheRest() throws {
        let contexts = SettingValue.entries([
            "kind-fake": ["displayName": .string("Kind"), "debugImage": .string("alpine:3.20"), "writable": .bool(false)],
            "fake-dev": ["class": .string("remote")],
        ])
        var draft = KubeContextSettingsDraft(context: context("kind-fake", KubeContextSettings(), false), contexts: contexts, agentWrites: ["fake-dev"])
        draft.writable = nil
        draft.metrics = KubeMetricsSource.none
        draft.prometheus = "  "
        draft.defaultNamespace = " shop "
        draft.agentWrites = true
        let (written, agents) = try draft.applied(contexts: contexts, agentWrites: ["fake-dev"]).get()
        XCTAssertEqual(
            written,
            .entries([
                "kind-fake": ["displayName": .string("Kind"), "debugImage": .string("alpine:3.20"), "metrics": .string("none"), "defaultNamespace": .string("shop")],
                "fake-dev": ["class": .string("remote")],
            ]), "unset fields out, blank text out, the other fields and entries as they were")
        XCTAssertEqual(agents, ["fake-dev", "kind-fake"])
        draft.agentWrites = false
        XCTAssertEqual(try draft.applied(contexts: contexts, agentWrites: ["fake-dev", "kind-fake"]).get().agentWrites, ["fake-dev"])

        // An entry left with nothing goes.
        var bare = KubeContextSettingsDraft(context: context("fake-dev", KubeContextSettings(), false), contexts: contexts, agentWrites: [])
        bare.contextClass = nil
        XCTAssertEqual(try bare.applied(contexts: contexts, agentWrites: []).get().contexts.entries?["fake-dev"], nil)
    }

    func testBadValuesAreRefusedBeforeAnythingIsWritten() {
        var draft = KubeContextSettingsDraft(context: context("kind-fake", KubeContextSettings(), false), contexts: nil, agentWrites: [])
        draft.prometheus = "prometheus"
        XCTAssertNotNil(draft.validation)
        guard case .failure = draft.applied(contexts: nil, agentWrites: []) else { return XCTFail("taken") }
        draft.prometheus = "monitoring/prometheus-server:80"
        draft.nodeShellImage = "node tools; id"
        XCTAssertEqual(draft.validation, "node tools; id isn't an image reference (name[:tag][@digest]).")
        draft.nodeShellImage = ""
        draft.defaultNamespace = "Shop"
        XCTAssertEqual(draft.validation, "Default namespace: Lowercase only: shop?")
        draft.defaultNamespace = "shop"
        XCTAssertNil(draft.validation)
    }

    /// Production is writable by default, its changes asked; its entry's
    /// `writable: false` is written like any other class's — and taken out
    /// again when set back to the default.
    func testProductionsWritableIsAFieldLikeAnyOther() throws {
        let marked: SettingValue = .entries(["fake-prod": ["class": .string("production")]])
        let prod = context("fake-prod", KubeContextSettings(contextClass: .production), false)
        var draft = KubeContextSettingsDraft(context: prod, contexts: marked, agentWrites: [])
        XCTAssertTrue(draft.isProduction)
        XCTAssertNil(draft.writable)
        XCTAssertEqual(
            draft.writableSaid,
            "Writable (the default). Production: each change is asked, naming the context, and a destructive one asks for its name. "
                + "Agents write here only with Writable set, as well as Agents below.")
        draft.writable = true
        XCTAssertEqual(
            draft.writableSaid, "Writable. Production: each change is asked, naming the context, and a destructive one asks for its name.")
        draft.writable = false
        draft.applyOnProduction = true
        XCTAssertTrue(draft.writableSaid.hasPrefix("Read-only"), draft.writableSaid)
        let written = try draft.applied(contexts: marked, agentWrites: []).get().contexts
        XCTAssertEqual(
            written, .entries(["fake-prod": ["class": .string("production"), "applyOnProduction": .bool(true), "writable": .bool(false)]]))
        XCTAssertEqual(KubeContextSettings(fields: written.entries?["fake-prod"] ?? [:]).writable, false)
        var back = KubeContextSettingsDraft(context: prod, contexts: written, agentWrites: [])
        XCTAssertEqual(back.writable, false)
        back.writable = nil
        XCTAssertEqual(
            try back.applied(contexts: written, agentWrites: []).get().contexts,
            .entries(["fake-prod": ["class": .string("production"), "applyOnProduction": .bool(true)]]))
        XCTAssertFalse((written.entries?["fake-prod"] ?? [:]).keys.contains { $0.lowercased().contains("session") }, "no session field")
    }

    func testSavedThroughSettingsInPlaceCommentsKept() async throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "{\n  // mine\n  \"kubernetes.contexts\": {\"fake-dev\": {\"class\": \"remote\"}}, // why\n  \"general.restoreTabs\": false\n}\n".write(
            to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let model = KubernetesModel(proxies: KubeProxies())
        let list = KubeContextList(contexts: [context("fake-dev", KubeContextSettings(), false), context("kind-fake", KubeContextSettings(), false)], current: "kind-fake")
        model.load = { _ in list }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        let page = KubernetesPageModel(model: model)
        page.settingsStore = settings
        page.openContextSettings(list.contexts[1])
        XCTAssertEqual(page.contextSettingsDraft?.context, "kind-fake")
        XCTAssertTrue(page.press("x") == false && page.contextSettingsDraft != nil, "the sheet's fields have the keys")
        page.contextSettingsDraft?.writable = false
        page.contextSettingsDraft?.agentWrites = true
        page.contextSettingsDraft?.prometheus = "bad"
        page.saveContextSettings()
        XCTAssertNotNil(page.contextSettingsDraft?.problem, "refused, the sheet stays")
        XCTAssertFalse(text().contains("kind-fake"), "nothing written")
        page.contextSettingsDraft?.prometheus = ""
        page.saveContextSettings()
        XCTAssertNil(page.contextSettingsDraft, "saved, closed")
        XCTAssertTrue(text().contains("// mine") && text().contains("// why"), text())
        XCTAssertTrue(text().contains(#""kind-fake": {"writable": false}"#) && text().contains(#""fake-dev": {"class": "remote"}"#), text())
        XCTAssertEqual(settings.value("kubernetes.agentWrites"), .list(["kind-fake"]))
        XCTAssertEqual(settings.kubernetesContexts["kind-fake"]?.writable, false)
        page.openContextSettings(list.contexts[1])
        XCTAssertTrue(page.press("\u{1B}"))
        XCTAssertNil(page.contextSettingsDraft, "Esc closes it")
    }

    /// K8S-U7: the name it is shown by and its favourite namespaces, set in
    /// the sheet rather than by hand in settings.json.
    func testDisplayNameAndFavouritesWrittenBack() throws {
        let contexts = SettingValue.entries(["kind-fake": ["displayName": .string("Kind"), "favouriteNamespaces": .list(["shop"]), "debugImage": .string("busybox")]])
        var draft = KubeContextSettingsDraft(context: context("kind-fake", KubeContextSettings(), false), contexts: contexts, agentWrites: [])
        XCTAssertEqual(draft.displayName, "Kind")
        XCTAssertEqual(draft.favouriteNamespaces, "shop")
        draft.displayName = "  Local kind "
        draft.favouriteNamespaces = "shop, payments shop  ,"
        XCTAssertEqual(draft.favourites, ["shop", "payments"], "in order, each once")
        var entry = try XCTUnwrap(try draft.applied(contexts: contexts, agentWrites: []).get().contexts.entries?["kind-fake"])
        XCTAssertEqual(entry["displayName"]?.string, "Local kind")
        XCTAssertEqual(entry["favouriteNamespaces"], .list(["shop", "payments"]))
        XCTAssertEqual(entry["debugImage"]?.string, "busybox", "a field the sheet doesn't hold kept")

        draft.favouriteNamespaces = "shop, Not_A_Namespace"
        guard case .failure(let refused) = draft.applied(contexts: contexts, agentWrites: []) else { return XCTFail("a bad namespace written") }
        XCTAssertTrue(refused.reason.hasPrefix("Favourite namespaces: "), refused.reason)

        draft.displayName = ""
        draft.favouriteNamespaces = ""
        entry = try XCTUnwrap(try draft.applied(contexts: contexts, agentWrites: []).get().contexts.entries?["kind-fake"])
        XCTAssertNil(entry["displayName"], "empty: its own name")
        XCTAssertNil(entry["favouriteNamespaces"])
    }

    /// A kind's star, through the store: the file edited in place, the others' order kept.
    func testAFavouriteKindThroughTheStore() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "{\n  // mine\n  \"kubernetes.favoriteKinds\": [\"secrets\"]\n}\n".write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let page = page(settings, [context("fake-dev", KubeContextSettings(), false)])
        page.setFavorite(.pods, true)
        page.setFavorite(.pods, true)
        XCTAssertEqual(settings.kubernetesFavoriteKinds, ["secrets", "pods"], "last, and once")
        XCTAssertEqual(KubernetesModel.Configuration(settings).favoriteKinds, ["secrets", "pods"])
        XCTAssertTrue(text().contains("// mine"), text())
        page.setFavorite(.pods, false)
        XCTAssertEqual(settings.kubernetesFavoriteKinds, ["secrets"])

        try "{ not json".write(to: url, atomically: true, encoding: .utf8)
        page.setFavorite(.pods, true)
        XCTAssertEqual(text(), "{ not json", "a file that doesn't parse is left as it is")
        XCTAssertNotNil(page.writeStatus)
    }

    func testASectionFoldsAndGoingToItUnfoldsIt() {
        let page = page(Settings(url: url, watch: false), [context("fake-dev", KubeContextSettings(), false)])
        func open() -> [KubeSection] { KubeSection.allCases.filter { page.isOpen($0) } }
        XCTAssertEqual(open(), [.workloads], "the one shown")
        page.toggleSection(.config)
        XCTAssertEqual(open(), [.workloads, .config], "unfolded beside it")
        XCTAssertEqual(page.section, .workloads, "and not gone to")
        page.toggleSection(.workloads)
        XCTAssertEqual(open(), [.config])
        page.showSection(.workloads)
        XCTAssertEqual(open(), [.workloads, .config], "gone to again")
        page.showSection(.helm)
        XCTAssertEqual(open(), [.config, .helm], "one only gone to folds when left; the chevron's stays")
    }

    /// K8S-U7: pinned from the context's menu or the sheet, through the store —
    /// settings.json edited in place, the others' order kept.
    func testPinnedThroughTheStore() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "{\n  // mine\n  \"kubernetes.pinnedContexts\": [\"fake-prod\"]\n}\n".write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let page = page(settings, [context("fake-dev", KubeContextSettings(), false), context("kind-fake", KubeContextSettings(), false)])
        XCTAssertFalse(page.isPinned("kind-fake"))
        XCTAssertTrue(page.isPinned("fake-prod"))
        page.setPinned("kind-fake", true)
        XCTAssertTrue(page.isPinned("kind-fake"))
        XCTAssertEqual(settings.kubernetesPinnedContexts, ["fake-prod", "kind-fake"], "after those pinned before")
        XCTAssertTrue(text().contains("// mine"), text())
        page.setPinned("kind-fake", true)
        XCTAssertEqual(settings.kubernetesPinnedContexts, ["fake-prod", "kind-fake"], "once")
        page.setPinned("fake-prod", false)
        XCTAssertEqual(settings.kubernetesPinnedContexts, ["kind-fake"])

        try "{ not json".write(to: url, atomically: true, encoding: .utf8)
        settings.reload()
        page.setPinned("fake-dev", true)
        XCTAssertEqual(text(), "{ not json", "a file that doesn't parse is the user's to fix")
        guard case .failed(let why) = page.writeStatus else { return XCTFail("not said") }
        XCTAssertTrue(why.contains("doesn't parse"), why)
    }

    private func page(_ settings: Settings, _ contexts: [KubeContext]) -> KubernetesPageModel {
        let model = KubernetesModel(proxies: KubeProxies())
        let list = KubeContextList(contexts: contexts, current: contexts[0].name)
        model.load = { _ in list }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        let page = KubernetesPageModel(model: model)
        page.settingsStore = settings
        return page
    }

    /// The file's own values are the base: a field this build doesn't know,
    /// or can't use, in another entry — or in this one — is written back.
    func testFieldsThisBuildCantReadAreKept() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try """
        {
          "kubernetes.contexts": {
            // prod's: never writable
            "acme-prod": {"clas": "production", "futureField": "x"},
            "fake-dev": {"class": "remote", "writable": "yes"}
          }
        }

        """.write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        XCTAssertNil(settings.value("kubernetes.contexts")?.entries?["acme-prod"]?["clas"], "fitted: the typo isn't applied")
        let dev = context("fake-dev", KubeContextSettings(), false)
        let page = page(settings, [dev])
        page.openContextSettings(dev)
        page.contextSettingsDraft?.defaultNamespace = "shop"
        page.saveContextSettings()
        XCTAssertNil(page.contextSettingsDraft, "saved: \(page.contextSettingsDraft?.problem ?? "")")
        let entries = try XCTUnwrap(settings.fileValue("kubernetes.contexts")?.entries)
        XCTAssertEqual(entries["acme-prod"], ["clas": .string("production"), "futureField": .string("x")], "another entry's unknown fields kept")
        XCTAssertEqual(entries["fake-dev"]?["writable"], .string("yes"), "this entry's bad value isn't the sheet's to drop")
        XCTAssertEqual(entries["fake-dev"]?["defaultNamespace"], .string("shop"))
        XCTAssertTrue(text().contains("// prod's: never writable"), text())
    }

    /// A context's saved queries (`charts`, a list of objects) aren't the
    /// sheet's: a Save writes them back as the file has them.
    func testSavedQueriesAreKeptByASave() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try #"""
        {
          "kubernetes.contexts": {
            "fake-dev": {"metrics": "prometheus", "charts": [{"title": "Requests", "query": "sum(rate(a{namespace=\"$ns\",pod=~\"$pod\"}[$w]))", "unit": "perSecond"}]}
          }
        }

        """#.write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        XCTAssertEqual(settings.kubernetesContexts["fake-dev"]?.charts.map(\.title), ["Requests"])
        let dev = context("fake-dev", KubeContextSettings(), false)
        let page = page(settings, [dev])
        page.openContextSettings(dev)
        page.contextSettingsDraft?.defaultNamespace = "shop"
        page.saveContextSettings()
        XCTAssertNil(page.contextSettingsDraft, "saved: \(page.contextSettingsDraft?.problem ?? "")")
        XCTAssertEqual(settings.kubernetesContexts["fake-dev"]?.defaultNamespace, "shop")
        XCTAssertEqual(
            settings.kubernetesContexts["fake-dev"]?.charts,
            [KubeSavedChart(title: "Requests", query: #"sum(rate(a{namespace="$ns",pod=~"$pod"}[$w]))"#, unit: .perSecond)], text())
    }

    /// The entry refused, agents aren't given their leave to write either:
    /// the sheet says that nothing was written.
    func testAgentsGetNoLeaveWhereTheEntryIsRefused() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let written = #"{ "kubernetes.contexts": { "acme-prod": { "class": null }, "fake-dev": {} } }"#
        try written.write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let dev = context("fake-dev", KubeContextSettings(), false)
        let page = page(settings, [dev])
        page.openContextSettings(dev)
        page.contextSettingsDraft?.defaultNamespace = "shop"
        page.contextSettingsDraft?.agentWrites = true
        page.saveContextSettings()
        XCTAssertTrue(page.contextSettingsDraft?.problem?.contains("Nothing was written") == true, page.contextSettingsDraft?.problem ?? "saved")
        XCTAssertEqual(text(), written)
        XCTAssertEqual(settings.value("kubernetes.agentWrites")?.list ?? [], [])
    }

    /// Production made remote or local: asked in red, the name typed, and
    /// only then written.
    func testMakingProductionLessStrictNeedsItsNameTyped() throws {
        let prod = context("acme-prod", KubeContextSettings(), false)
        // Its name alone: remote, nothing to ask.
        var unmarked = KubeContextSettingsDraft(context: prod, contexts: nil, agentWrites: [])
        XCTAssertEqual(unmarked.resolvedClass, .remote)
        unmarked.contextClass = .local
        XCTAssertFalse(unmarked.lessStrict(entry: nil))
        let marked = SettingValue.entries(["acme-prod": ["class": .string("production")]])
        var draft = KubeContextSettingsDraft(context: prod, contexts: marked, agentWrites: [])
        XCTAssertFalse(draft.lessStrict(entry: nil), "unchanged")
        draft.contextClass = .local
        draft.agentWrites = true
        XCTAssertTrue(draft.lessStrict(entry: nil))
        XCTAssertTrue(draft.lessStrictSaid.contains("no longer asked as production's"), draft.lessStrictSaid)
        XCTAssertTrue(draft.lessStrictSaid.contains("agents may change it"), draft.lessStrictSaid)
        XCTAssertTrue(draft.lessStrictSaid.hasSuffix("Type acme-prod to confirm."), draft.lessStrictSaid)
        guard case .failure(let refused) = draft.applied(contexts: marked, agentWrites: []) else { return XCTFail("written without the name") }
        XCTAssertTrue(refused.reason.contains("needs its name typed"), refused.reason)
        draft.typedName = "acme-pro"
        guard case .failure = draft.applied(contexts: marked, agentWrites: []) else { return XCTFail("a wrong name taken") }
        draft.typedName = " acme-prod "
        XCTAssertEqual(try draft.applied(contexts: marked, agentWrites: []).get().contexts, .entries(["acme-prod": ["class": .string("local")]]))

        // Back to not set: the same.
        let dev = context("fake-dev", KubeContextSettings(), false)
        let saved = SettingValue.entries(["fake-dev": ["class": .string("production")]])
        var byEntry = KubeContextSettingsDraft(context: dev, contexts: saved, agentWrites: [])
        byEntry.contextClass = nil
        XCTAssertEqual(byEntry.resolvedClass, .remote)
        XCTAssertTrue(byEntry.lessStrict(entry: nil))
        XCTAssertTrue(byEntry.lessStrictSaid.contains("no longer asked as production's"), byEntry.lessStrictSaid)
        byEntry.writable = false
        XCTAssertTrue(byEntry.lessStrictSaid.contains("stays read-only"), byEntry.lessStrictSaid)
        byEntry.writable = nil
        guard case .failure = byEntry.applied(contexts: saved, agentWrites: []) else { return XCTFail("written without the name") }
        // Made production: nothing to ask.
        var stricter = KubeContextSettingsDraft(context: dev, contexts: nil, agentWrites: [])
        stricter.contextClass = .production
        XCTAssertFalse(stricter.lessStrict(entry: nil))
    }

    func testThePageAsksBeforeMakingProductionLessStrict() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "{\n  \"kubernetes.contexts\": {\"acme-prod\": {\"class\": \"production\"}}\n}\n".write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let prod = context("acme-prod", KubeContextSettings(), false)
        let page = page(settings, [prod])
        page.openContextSettings(prod)
        page.contextSettingsDraft?.contextClass = .local
        page.saveContextSettings()
        XCTAssertEqual(page.contextSettingsDraft?.confirmingLessStrict, true, "asked first")
        XCTAssertEqual(settings.fileValue("kubernetes.contexts")?.entries?["acme-prod"], ["class": .string("production")], "nothing written")
        page.saveContextSettings()
        XCTAssertNotNil(page.contextSettingsDraft?.problem, "no name typed: refused")
        XCTAssertEqual(settings.fileValue("kubernetes.contexts")?.entries?["acme-prod"], ["class": .string("production")])
        page.contextSettingsDraft?.typedName = "acme-prod"
        page.saveContextSettings()
        XCTAssertNil(page.contextSettingsDraft, "saved, closed")
        XCTAssertEqual(settings.fileValue("kubernetes.contexts")?.entries?["acme-prod"], ["class": .string("local")])
    }
}
