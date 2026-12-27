import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-N5: a variable given another value in one checkout — kept in
/// Overterm's folder, sent instead of the file's, never written into it.
@MainActor
final class APIEnvironmentOverridesTests: XCTestCase {
    private var dir: URL!

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("api-overrides-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func collection(_ name: String) throws -> URL {
        let root = dir.appendingPathComponent(name, isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try #"{"version":"1","name":"Shop","type":"collection"}"#.write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        try "vars {\n  baseUrl: http://localhost:3000\n  ~off: x\n}\nvars:secret [\n  token\n]\n".write(
            to: root.appendingPathComponent("environments/Local.bru"), atomically: true, encoding: .utf8)
        return root
    }

    func testAStoreKeepsValuesByCheckoutAndEnvironment() throws {
        let file = dir.appendingPathComponent("overrides.json")
        let store = APIEnvironmentOverrides(url: file)
        let one = dir.appendingPathComponent("one")
        let two = dir.appendingPathComponent("two")
        store.set("http://localhost:3001", name: "baseUrl", environment: "Local", collection: one)
        XCTAssertEqual(store.values(collection: one, environment: "Local"), ["baseUrl": "http://localhost:3001"])
        XCTAssertEqual(store.values(collection: two, environment: "Local"), [:], "another worktree keeps its own")
        XCTAssertEqual(APIEnvironmentOverrides(url: file).values(collection: one, environment: "Local")["baseUrl"], "http://localhost:3001", "read back")
        store.set(nil, name: "baseUrl", environment: "Local", collection: one)
        XCTAssertEqual(APIEnvironmentOverrides(url: file).values(collection: one, environment: "Local"), [:])
    }

    func testARequestHereSendsTheCheckoutsValueAndTheFileStaysAsItIs() throws {
        let root = try collection("api")
        let environment = root.appendingPathComponent("environments/Local.bru")
        let before = try String(contentsOf: environment, encoding: .utf8)
        let store = APIEnvironmentOverrides(url: dir.appendingPathComponent("overrides.json"))
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.overrides = store
        workspace.setRoot(dir)
        workspace.loadNow()
        let shop = try XCTUnwrap(workspace.collections.first)
        store.set("http://localhost:3001", name: "baseUrl", environment: "Local", collection: shop.root)
        store.set("leaked", name: "token", environment: "Local", collection: shop.root)
        store.set("new", name: "nowhere", environment: "Local", collection: shop.root)
        let values = workspace.environmentValues(shop, name: "Local")
        XCTAssertEqual(values["baseUrl"], "http://localhost:3001")
        XCTAssertNotEqual(values["token"], "leaked", "a secret isn't overridden here")
        XCTAssertNil(values["nowhere"], "no variable the file doesn't have")
        XCTAssertEqual(try String(contentsOf: environment, encoding: .utf8), before, "the file is Bruno's, untouched")
    }

    func testTheTableMarksAndClearsAnOverride() throws {
        let root = try collection("api")
        let environment = root.appendingPathComponent("environments/Local.bru")
        let store = APIEnvironmentOverrides(url: dir.appendingPathComponent("overrides.json"))
        let model = APIEnvironmentModel(
            url: environment, text: try String(contentsOf: environment, encoding: .utf8), secrets: MemorySecretStore(), collectionRoot: root, overrides: store)
        let base = try XCTUnwrap(model.rows.firstIndex { $0.name == "baseUrl" })
        let secret = try XCTUnwrap(model.rows.firstIndex { $0.name == "token" })
        XCTAssertTrue(model.canOverride(at: base))
        XCTAssertFalse(model.canOverride(at: secret))
        model.setOverride(at: base, "http://localhost:3002")
        XCTAssertEqual(model.override(at: base), "http://localhost:3002")
        XCTAssertEqual(store.values(collection: root, environment: "Local")["baseUrl"], "http://localhost:3002")
        XCTAssertEqual(model.rows[base].value, "http://localhost:3000", "the file's value is left")
        model.setOverride(at: base, nil)
        XCTAssertNil(model.override(at: base))
    }

    func testASecretLookingNameIsNotOverriddenInAPlainFile() throws {
        let root = try collection("api")
        let environment = root.appendingPathComponent("environments/Local.bru")
        try "vars {\n  baseUrl: http://localhost:3000\n  apiKey: k\n}\n".write(to: environment, atomically: true, encoding: .utf8)
        let store = APIEnvironmentOverrides(url: dir.appendingPathComponent("overrides.json"))
        let model = APIEnvironmentModel(
            url: environment, text: try String(contentsOf: environment, encoding: .utf8), secrets: MemorySecretStore(), collectionRoot: root, overrides: store)
        let key = try XCTUnwrap(model.rows.firstIndex { $0.name == "apiKey" })
        XCTAssertFalse(model.canOverride(at: key))
        XCTAssertEqual(model.overrideRefusal(at: key)?.hasPrefix("A secret-looking name: make it a secret"), true)
        model.setOverride(at: key, "leaked")
        XCTAssertEqual(store.values(collection: root, environment: "Local"), [:], "nothing kept")
        // One kept before can still be taken away.
        store.set("old", name: "apiKey", environment: "Local", collection: root)
        let again = APIEnvironmentModel(
            url: environment, text: try String(contentsOf: environment, encoding: .utf8), secrets: MemorySecretStore(), collectionRoot: root, overrides: store)
        again.setOverride(at: key, nil)
        XCTAssertEqual(store.values(collection: root, environment: "Local"), [:])
    }

    /// A review's posted run is masked with its own collection's secrets
    /// (API-N9): the keychain's, a secret-looking plain or overridden
    /// value, what scripts set — never the URLs.
    func testACollectionsSecretValuesAreWhatItCouldHaveSent() throws {
        let root = try collection("api")
        try "vars {\n  baseUrl: http://localhost:3000\n  apiKey: plain-key-1234\n}\nvars:secret [\n  token\n]\n".write(
            to: root.appendingPathComponent("environments/Local.bru"), atomically: true, encoding: .utf8)
        let secrets = MemorySecretStore()
        let store = APIEnvironmentOverrides(url: dir.appendingPathComponent("overrides.json"))
        let workspace = APIWorkspace(secrets: secrets, scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.overrides = store
        workspace.setRoot(dir)
        workspace.loadNow()
        let shop = try XCTUnwrap(workspace.collections.first)
        secrets.set("keychain-token-1", collection: shop.root, environment: "Local", name: "token")
        store.set("http://localhost:3001", name: "baseUrl", environment: "Local", collection: shop.root)
        store.set("override-key-2", name: "apiKey", environment: "Local", collection: shop.root)
        workspace.session.runtime[shop.root] = ["sessionToken": "script-set-3", "copied": "Bearer keychain-token-1", "page": "2"]
        let values = Set(workspace.secretValues(of: shop))
        for value in ["keychain-token-1", "plain-key-1234", "override-key-2", "script-set-3", "Bearer keychain-token-1"] {
            XCTAssertTrue(values.contains(value), value)
        }
        for value in ["http://localhost:3000", "http://localhost:3001", "2"] { XCTAssertFalse(values.contains(value), value) }
        // As curl's line writes an apostrophe.
        secrets.set("it's mine", collection: shop.root, environment: "Local", name: "token")
        XCTAssertTrue(workspace.holdsSecret(#"curl -d 'a=it'\''s mine'"#))
        XCTAssertFalse(workspace.holdsSecret("curl -d 'a=its mine'"))
    }
}
