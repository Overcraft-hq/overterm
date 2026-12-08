import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes
@testable import OvertermTerraform

/// SET-N3: every change to a security setting — kept, reverted, changed in
/// the app and where — written to `settings-history.jsonl` beside
/// settings.json, masked, capped, 0600, the newest 1,000.
@MainActor
final class SettingsHistoryTests: XCTestCase {
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-history-\(UUID().uuidString)")
    private var url: URL { dir.appendingPathComponent("settings.json") }
    private var historyURL: URL { dir.appendingPathComponent("settings-history.jsonl") }

    override func setUpWithError() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: dir)
    }

    private func write(_ text: String) throws { try text.write(to: url, atomically: true, encoding: .utf8) }

    private func events(_ settings: Settings) -> [SecuritySettingEvent] { settings.history.read().events }

    /// Beside settings.json, so the shared one is in the support folder an
    /// isolated run or a unit test has of its own, never the user's.
    func testTheFileIsBesideSettingsInTheSupportFolder() {
        XCTAssertEqual(Settings(url: url, watch: false).history.url, historyURL)
        XCTAssertEqual(Settings.shared.history.url.deletingLastPathComponent(), AppEnvironment.supportDirectory)
        XCTAssertTrue(AppEnvironment.isIsolated, "a unit test's support folder is its own")
    }

    func testKeepIsRecordedFromAndTo() throws {
        try write(#"{ "kubernetes.contexts": { "acme-prod": { "class": "production" } } }"#)
        let settings = Settings(url: url, watch: false)
        try write(#"{ "kubernetes.contexts": { "acme-prod": { "class": "local" }, "acme-dev": {} }, "docker.agentWrites": false }"#)
        settings.reload()
        XCTAssertTrue(events(settings).isEmpty, "held, nothing recorded yet")
        settings.keep(settings.held)
        let found = events(settings)
        XCTAssertEqual(found.map(\.key).sorted(), ["docker.agentWrites", "kubernetes.contexts"])
        XCTAssertTrue(found.allSatisfy { $0.kind == .kept && $0.via == nil })
        let docker = try XCTUnwrap(found.first { $0.key == "docker.agentWrites" })
        XCTAssertEqual([docker.from, docker.to], ["true", "false"])
        XCTAssertEqual(docker.changes, [])
        let contexts = try XCTUnwrap(found.first { $0.key == "kubernetes.contexts" })
        XCTAssertEqual([contexts.from, contexts.to], ["1 entry", "2 entries"])
        XCTAssertEqual(contexts.changes, [#""acme-dev" added"#, #""acme-prod": class "production" → "local""#], "what changed by name, never the whole value")
        XCTAssertEqual(contexts.said, "Kept an edit made outside Overterm")
    }

    func testRevertIsRecordedAndItsOwnWriteIsNot() throws {
        try write(#"{ "kubernetes.agentWrites": [] }"#)
        let settings = Settings(url: url, watch: false)
        try write(#"{ "kubernetes.agentWrites": ["acme-prod"] }"#)
        settings.reload()
        settings.revert(settings.held)
        let found = events(settings)
        XCTAssertEqual(found.count, 1, "\(found)")
        XCTAssertEqual(found.first?.kind, .reverted)
        XCTAssertEqual(found.first?.key, "kubernetes.agentWrites")
        XCTAssertEqual([found.first?.from, found.first?.to], ["1 name", "0 names"])
        XCTAssertEqual(found.first?.changes, [#"removes "acme-prod""#])
        settings.reload()
        XCTAssertEqual(events(settings).count, 1)
    }

    /// The page's own edit, the JSON view's Save, and an ordinary setting.
    func testChangesInTheAppSayWhere() throws {
        let settings = Settings(url: url, watch: false)
        settings.set("docker.agentAccess", .bool(false), by: .settingsPage)
        settings.set("docker.agentAccess", .bool(false), by: .settingsPage)
        settings.set("appearance.fontSize", .int(15), by: .settingsPage)
        XCTAssertEqual(events(settings).count, 1, "no change, or no security setting: nothing")
        let text = try String(contentsOf: url, encoding: .utf8).replacingOccurrences(of: "\"docker.agentAccess\": false", with: "\"docker.agentAccess\": true")
        settings.save(text: text)
        // Back to its default, the value in effect unchanged: nothing.
        settings.reset(["docker.agentAccess", "general.newTabDirectory"])
        settings.set("terraform.enabled", .bool(false))
        let found = events(settings)
        XCTAssertEqual(found.map(\.via), ["Overterm", "settings.json on the Settings page", "the Settings page"])
        XCTAssertEqual(found.map(\.kind), [.changed, .changed, .changed])
        XCTAssertEqual(found.last.map { [$0.key, $0.from, $0.to] }, ["docker.agentAccess", "true", "false"])
        XCTAssertEqual(found.first?.said, "Changed in Overterm")
        XCTAssertEqual(found.first?.key, "terraform.enabled", "newest first")
        XCTAssertEqual(found.dropFirst().first.map { [$0.from, $0.to] }, ["false", "true"])
    }

    func testTheKubernetesSheetIsNamed() throws {
        try write("{\n  \"kubernetes.contexts\": {}\n}\n")
        let settings = Settings(url: url, watch: false)
        let context = KubeContext(
            name: "kind-fake", cluster: "kind-fake", server: "http://127.0.0.1:1", namespace: "default", user: "anonymous", auth: KubeAuth.none,
            file: nil, contextClass: .remote, settings: KubeContextSettings())
        let model = KubernetesModel(proxies: KubeProxies())
        let list = KubeContextList(contexts: [context], current: "kind-fake")
        model.load = { _ in list }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        let page = KubernetesPageModel(model: model)
        page.settingsStore = settings
        page.openContextSettings(context)
        page.contextSettingsDraft?.writable = false
        page.contextSettingsDraft?.agentWrites = true
        page.saveContextSettings()
        XCTAssertNil(page.contextSettingsDraft)
        let found = events(settings)
        XCTAssertEqual(Set(found.map(\.key)), ["kubernetes.contexts", "kubernetes.agentWrites"])
        XCTAssertTrue(found.allSatisfy { $0.via == "Kubernetes' Context Settings" }, "\(found.map(\.via))")
        XCTAssertEqual(found.first { $0.key == "kubernetes.contexts" }?.changes, [#""kind-fake" added (writable: false)"#])
        page.setHidden("kind-fake", true)
        XCTAssertEqual(events(settings).first?.changes, [#""kind-fake": hidden unset → true"#])
    }

    func testTheTerraformSheetIsNamed() throws {
        try write("{ \"terraform.roots\": { \"envs/dev\": { \"displayName\": \"Dev\" } } }\n")
        let settings = Settings(url: url, watch: false)
        let card = TerraformRootCard(
            path: "envs/dev", name: "envs/dev", folder: URL(fileURLWithPath: "/tmp/checkout/envs/dev"), kind: .root, facts: TerraformRootFacts(),
            backendSummary: "local", identity: nil, verdict: .init(rootClass: .remote, reason: "backend s3"))
        let panel = TerraformPanelModel()
        panel.openRootSettings(card, settings: settings)
        panel.rootSettingsDraft?.writable = false
        panel.saveRootSettings(settings: settings)
        XCTAssertNil(panel.rootSettingsDraft)
        let found = events(settings)
        XCTAssertEqual(found.map(\.via), ["Terraform's Root Settings"])
        XCTAssertEqual(found.first?.changes, [#""envs/dev": writable unset → false"#])
    }

    /// A value is masked and cut; a big change keeps its first lines and counts the rest.
    func testValuesAreMaskedAndCapped() {
        let token = "ghp_" + String(repeating: "A", count: 36)
        let long = SecuritySettingEvent.make(key: "terraform.path", kind: .changed, via: .settingsPage, from: nil, to: .string("/bin/" + String(repeating: "x", count: 400)))
        XCTAssertLessThanOrEqual(long.to.count, SecuritySettingEvent.maxLength + 1)
        XCTAssertTrue(long.to.hasSuffix("…"))
        let secret = SecuritySettingEvent.make(key: "terraform.path", kind: .changed, via: .settingsPage, from: nil, to: .string("/bin/\(token)"))
        XCTAssertFalse(secret.to.contains(token), secret.to)
        let url = SecuritySettingEvent.make(key: "terraform.path", kind: .changed, via: nil, from: nil, to: .string("https://me:hunter22@example.com/tf"))
        XCTAssertFalse(url.to.contains("hunter22"), url.to)
        let field = SecuritySettingEvent.make(
            key: "kubernetes.contexts", kind: .kept, via: nil, from: .entries([:]), to: .entries(["a": ["apiToken": .string("s3cr3t-value")]]))
        XCTAssertFalse(field.changes.joined().contains("s3cr3t-value"), "\(field.changes)")
        let many = SecuritySettingEvent.make(
            key: "kubernetes.agentWrites", kind: .kept, via: nil, from: .list([]), to: .list((0..<50).map { "ctx-\($0)" }))
        XCTAssertEqual(many.changes.count, SecuritySettingEvent.maxChanges)
        XCTAssertEqual(many.changes.last, "…and 31 more")
        XCTAssertEqual(many.to, "50 names")
    }

    func testTheFileIs0600AndBounded() throws {
        let history = SettingsHistory(url: historyURL, limit: 5)
        for index in 0..<8 {
            history.append([SecuritySettingEvent.make(key: "docker.agentAccess", kind: .changed, via: .settingsPage, from: .bool(true), to: .int(index))])
        }
        let attributes = try FileManager.default.attributesOfItem(atPath: historyURL.path)
        XCTAssertEqual((attributes[.posixPermissions] as? NSNumber)?.intValue, 0o600)
        let reading = history.read()
        XCTAssertEqual(reading.events.map(\.to), ["7", "6", "5", "4", "3"], "the newest kept, newest first")
        XCTAssertNil(reading.problem)
        XCTAssertEqual(SettingsHistory(url: historyURL).limit, 1000)
    }

    /// A corrupt file is said, never a crash, and never stops a change.
    func testACorruptFileIsSaidAndChangesGoOn() throws {
        try Data([0xFF, 0xFE, 0x0A] + Array("{not json\n".utf8)).write(to: historyURL)
        let settings = Settings(url: url, watch: false)
        XCTAssertEqual(settings.history.read().unreadable, 2)
        XCTAssertNotNil(settings.history.read().problem)
        XCTAssertTrue(settings.set("docker.agentAccess", .bool(false), by: .settingsPage))
        XCTAssertFalse(settings.dockerAgentAccessForTest)
        let reading = settings.history.read()
        XCTAssertEqual(reading.events.count, 1)
        XCTAssertEqual(reading.unreadable, 2, "kept as they were")
        // A history that can't be written: the setting changes anyway.
        try? FileManager.default.removeItem(at: historyURL)
        try FileManager.default.createDirectory(at: historyURL, withIntermediateDirectories: true)
        XCTAssertTrue(settings.set("docker.agentAccess", .bool(true), by: .settingsPage))
        XCTAssertTrue(settings.dockerAgentAccessForTest)
        XCTAssertNotNil(settings.history.read().problem)
    }

    /// Read only while the list is on screen; nothing kept once it hides.
    func testTheListReadsOnlyWhileShown() throws {
        let settings = Settings(url: url, watch: false)
        let model = SecuritySettingsHistoryModel()
        settings.set("docker.agentAccess", .bool(false), by: .settingsPage)
        XCTAssertTrue(model.reading.events.isEmpty)
        model.show(settings)
        XCTAssertEqual(model.reading.events.count, 1)
        settings.set("docker.agentAccess", .bool(true), by: .settingsPage)
        XCTAssertEqual(model.reading.events.count, 2, "read again at a new event")
        model.hide()
        XCTAssertTrue(model.reading.events.isEmpty)
        settings.set("docker.agentAccess", .bool(false), by: .settingsPage)
        XCTAssertTrue(model.reading.events.isEmpty, "not read while hidden")
    }
}

extension Settings {
    fileprivate var dockerAgentAccessForTest: Bool { bool("docker.agentAccess") }
}
