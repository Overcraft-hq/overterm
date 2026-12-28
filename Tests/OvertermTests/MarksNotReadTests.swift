import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes
@testable import OvertermTerraform

/// A mark of production nobody can understand — a pattern that is none, a
/// class with a letter too few, an account of eleven digits — is "not
/// read", never "nothing marked": what guards agents stays shut.
@MainActor
final class MarksNotReadTests: XCTestCase {
    private var before: String?

    override func setUp() async throws {
        before = try? String(contentsOf: Settings.shared.url, encoding: .utf8)
    }

    override func tearDown() async throws {
        Settings.shared.save(text: before ?? "{\n}\n")
        Settings.shared.keep(Settings.shared.held)
    }

    /// Said by the person, in the JSON view.
    private func say(_ text: String) {
        Settings.shared.save(text: text)
        Settings.shared.keep(Settings.shared.held)
    }

    private static let broken = [
        #"{ "terraform.productionPattern": "(prod" }"#,
        #"{ "terraform.productionPattern": null }"#,
        #"{ "terraform.productionAccounts": ["12345678901"] }"#,
        #"{ "terraform.productionAccounts": [123456789012] }"#,
        #"{ "terraform.roots": { "envs/prod": { "class": "prodution" } } }"#,
        #"{ "terraform.roots": { "envs/prod": { "clas": "production" } } }"#,
        #"{ "terraform.roots": { "envs/prod": { "class": null } } }"#,
        #"{ "terraform.roots": { "envs/prod": "production" } }"#,
        #"{ "kubernetes.contexts": { "acme-prod": { "class": "prod" } } }"#,
        #"{ "kubernetes.contexts": { "acme-prod": { "writable": "no" } } }"#,
    ]

    func testAMarkNotUnderstoodKeepsTheGuardShut() {
        let checkout = FileManager.default.temporaryDirectory.appendingPathComponent("acme-\(UUID().uuidString)")
        for text in Self.broken {
            say(text)
            XCTAssertTrue(TerraformClassSettings.current.marksProduction, text)
            let guards = TerraformAgentGuards()
            XCTAssertNotEqual(guards.known(checkout), false, text)
            guards.record(checkout, roots: [], complete: true, settings: .current, identities: TerraformRootStore.shared.productionIdentities)
            XCTAssertNotEqual(guards.known(checkout), false, "a complete read says nothing of a mark not read: \(text)")
            XCTAssertEqual(guards.launch(for: .claude, in: checkout), .denied, text)
        }
    }

    func testNoMarkNoGuard() {
        let checkout = FileManager.default.temporaryDirectory.appendingPathComponent("acme-\(UUID().uuidString)")
        for text in [
            "{\n}\n", #"{ "terraform.productionPattern": "", "terraform.productionAccounts": [], "terraform.roots": {} }"#,
            #"{ "terraform.roots": { "envs/dev": { "class": "remote", "displayName": 5 } } }"#,
        ] {
            say(text)
            XCTAssertFalse(TerraformClassSettings.current.marksProduction, text)
            XCTAssertEqual(TerraformAgentGuards().launch(for: .claude, in: checkout), .none, text)
        }
    }

    func testItIsSaidAndAgentsToolsRefuse() throws {
        for text in Self.broken {
            say(text)
            XCTAssertEqual(Settings.shared.marksNotRead.count, 1, text)
            XCTAssertTrue(Settings.shared.problems.contains { $0.hasSuffix(SettingsMarks.consequence) }, "\(Settings.shared.problems)")
            XCTAssertNotNil(TerraformClassSettings.current.notReadRefusal, text)
        }
        say(#"{ "kubernetes.contexts": { "acme-prod": { "class": "prod", "writable": true } }, "kubernetes.agentWrites": ["acme-prod"] }"#)
        let configuration = KubernetesModel.Configuration(Settings.shared)
        XCTAssertNotNil(configuration.contextsNotRead)
        say("{\n}\n")
        XCTAssertTrue(Settings.shared.marksNotRead.isEmpty)
        XCTAssertTrue(Settings.shared.problems.isEmpty, "\(Settings.shared.problems)")
        XCTAssertNil(TerraformClassSettings.current.notReadRefusal)
    }

    // MARK: Taken away outside

    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-marks-\(UUID().uuidString)")
    private var url: URL { dir.appendingPathComponent("settings.json") }

    private func write(_ text: String) throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func object() throws -> NSDictionary { try SettingsJSON.object(from: String(contentsOf: url, encoding: .utf8)) as NSDictionary }

    /// The mark taken out of the file by somebody else: still not read,
    /// over a restart too; asked about; Revert puts it back as it stood,
    /// Keep settles it.
    func testAMarkNotUnderstoodThatGoesIsAskedAbout() throws {
        defer { try? FileManager.default.removeItem(at: dir) }
        for text in Self.broken {
            try? FileManager.default.removeItem(at: dir)
            try write(text)
            let stood = try object()
            let first = Settings(url: url, watch: false)
            XCTAssertTrue(first.held.isEmpty, text)
            let words = first.marksNotRead
            XCTAssertEqual(words.count, 1, text)
            try write("{\n}\n")
            first.reload()
            XCTAssertEqual(first.held.count, 1, text)
            XCTAssertEqual(first.marksNotRead, words, text)
            XCTAssertTrue(SettingsHeldBanner.lines(first.held).contains { $0.hasSuffix("is gone") }, "\(SettingsHeldBanner.lines(first.held))")
            let second = Settings(url: url, watch: false)
            XCTAssertEqual(second.held.count, 1, text)
            XCTAssertEqual(second.marksNotRead, words, text)
            second.revert(second.held)
            XCTAssertTrue(second.held.isEmpty, text)
            XCTAssertEqual(second.marksNotRead, words, text)
            XCTAssertEqual(try object(), stood, text)
            try write("{\n}\n")
            second.reload()
            second.keep(second.held)
            XCTAssertTrue(second.held.isEmpty && second.marksNotRead.isEmpty, text)
            XCTAssertTrue(Settings(url: url, watch: false).marksNotRead.isEmpty, text)
        }
    }

    /// Mended by somebody else, it is asked about as well; mended or
    /// cleared by the person it is settled.
    func testMendingIt() throws {
        defer { try? FileManager.default.removeItem(at: dir) }
        try write(#"{ "terraform.productionPattern": "(prod" }"#)
        let settings = Settings(url: url, watch: false)
        try write(#"{ "terraform.productionPattern": "acme-nothing" }"#)
        settings.reload()
        XCTAssertNotNil(settings.held[SettingsMarks.pattern])
        XCTAssertFalse(settings.marksNotRead.isEmpty)
        settings.revert(settings.held)
        XCTAssertTrue(settings.set(SettingsMarks.pattern, .string("prod")))
        XCTAssertTrue(settings.held.isEmpty && settings.marksNotRead.isEmpty)
        try write(#"{ "terraform.productionPattern": "(prod" }"#)
        settings.reload()
        XCTAssertEqual(settings.terraformProductionPattern, "prod", "the good one before it stays")
        XCTAssertTrue(settings.marksNotRead.isEmpty)
        settings.keep(settings.held)
        XCTAssertFalse(settings.marksNotRead.isEmpty, "kept, it still says nothing anybody understands")
        XCTAssertTrue(settings.set(SettingsMarks.pattern, nil), "back to the default, though nothing of it applied")
        XCTAssertTrue(settings.marksNotRead.isEmpty)
        XCTAssertEqual(try object().count, 0)
        XCTAssertTrue(settings.reset([SettingsMarks.pattern]))
    }

    /// Written outside where nothing was marked: held, and not read meanwhile.
    func testWrittenOutsideWhereNoneWas() throws {
        defer { try? FileManager.default.removeItem(at: dir) }
        try write("{\n}\n")
        let settings = Settings(url: url, watch: false)
        try write(#"{ "terraform.productionAccounts": ["1234"] }"#)
        settings.reload()
        XCTAssertNotNil(settings.held[SettingsMarks.accounts])
        XCTAssertFalse(settings.marksNotRead.isEmpty)
        settings.revert(settings.held)
        XCTAssertTrue(settings.held.isEmpty && settings.marksNotRead.isEmpty)
    }

    /// One entry's edit in the app never drops another it can't carry.
    func testAnEditOfOneEntryKeepsTheOther() throws {
        defer { try? FileManager.default.removeItem(at: dir) }
        let text = #"{ "terraform.roots": { "envs/prod": { "class": null }, "envs/dev": {} } }"#
        try write(text)
        let settings = Settings(url: url, watch: false)
        XCTAssertFalse(settings.set(SettingsMarks.roots, .entries(["envs/dev": ["class": .string("remote")]])))
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), text)
        XCTAssertFalse(settings.marksNotRead.isEmpty)
        // One that a setting can hold is carried along, and stays not read.
        try write(#"{ "terraform.roots": { "envs/prod": { "class": "prodution" } } }"#)
        settings.reload()
        settings.keep(settings.held)
        var entries = try XCTUnwrap(settings.fileValue(SettingsMarks.roots)?.entries)
        entries["envs/dev"] = ["class": .string("remote")]
        XCTAssertTrue(settings.set(SettingsMarks.roots, .entries(entries)))
        XCTAssertFalse(settings.marksNotRead.isEmpty)
        XCTAssertTrue(settings.held.isEmpty)
    }

    /// A file nobody could read at the first launch may hold a mark.
    func testAFileThatDoesNotParseAtLaunch() throws {
        defer { try? FileManager.default.removeItem(at: dir) }
        try write("{ \"terraform.productionPattern\": ")
        let settings = Settings(url: url, watch: false)
        XCTAssertEqual(settings.marksNotRead.count, SettingsMarks.keys.count)
        try write("{ \"terraform.productionPattern\": \"prod\" }")
        settings.reload()
        XCTAssertFalse(settings.marksNotRead.isEmpty, "until it is answered")
        for _ in 0..<2 {
            let again = Settings(url: url, watch: false)
            XCTAssertEqual(again.marksNotRead.count, SettingsMarks.keys.count, "another launch is no answer")
            XCTAssertNotNil(again.held[SettingsMarks.pattern])
        }
        settings.keep(settings.held)
        XCTAssertTrue(settings.marksNotRead.isEmpty)
        XCTAssertEqual(settings.terraformProductionPattern, "prod")
        XCTAssertTrue(Settings(url: url, watch: false).marksNotRead.isEmpty, "answered for good")
        // With an earlier word of the person's, that one holds.
        try write("{ \"terraform")
        let next = Settings(url: url, watch: false)
        XCTAssertEqual(next.terraformProductionPattern, "prod")
        XCTAssertTrue(next.marksNotRead.isEmpty)
    }
}
