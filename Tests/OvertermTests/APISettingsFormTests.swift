import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-U10: an environment as a table, a folder's and the collection's
/// settings as the request's tabs — each an edit to the file's text that
/// leaves every other byte as it was.
@MainActor
final class APISettingsFormTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("api-forms-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try #"{"version":"1","name":"Shop","type":"collection"}"#.write(
            to: folder.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
    }

    func testAFilesKindIsBrunosByItsNameAndPlace() {
        XCTAssertEqual(APIFileKind.of(folder.appendingPathComponent("Users/folder.bru")), .folder)
        XCTAssertEqual(APIFileKind.of(folder.appendingPathComponent("collection.bru")), .collection)
        XCTAssertEqual(APIFileKind.of(folder.appendingPathComponent("environments/Local.bru")), .environment)
        XCTAssertEqual(APIFileKind.of(folder.appendingPathComponent("Users/Get.bru")), .request)
        // An "environments" folder that isn't the collection's holds requests.
        XCTAssertEqual(APIFileKind.of(folder.appendingPathComponent("Users/environments/Get.bru")), .request)
    }

    /// Bruno's own environment file: read as rows, written back unchanged.
    func testAnEnvironmentsRowsRoundTripByteForByte() {
        let text = "vars {\n  baseUrl: http://localhost:3000\n  ~old: x\n}\nvars:secret [\n  token,\n  ~refresh\n]\n"
        let file = BruFile(parsing: text)
        let rows = APIEnvironmentTable.rows(of: file)
        XCTAssertEqual(
            rows,
            [
                .init(name: "baseUrl", value: "http://localhost:3000"), .init(name: "old", value: "x", enabled: false),
                .init(name: "token", value: "", secret: true), .init(name: "refresh", value: "", enabled: false, secret: true),
            ])
        var copy = file
        APIEnvironmentTable.write(rows, into: &copy)
        XCTAssertEqual(copy.text, text)
        // A file Overterm didn't lay out keeps its layout when nothing changes.
        let odd = "# Local\nvars {\n  a:   1\n}\n\n\nvars:secret [\n  token ,\n]\n"
        var oddFile = BruFile(parsing: odd)
        APIEnvironmentTable.write(APIEnvironmentTable.rows(of: oddFile), into: &oddFile)
        XCTAssertEqual(oddFile.text, odd)
    }

    /// Marked secret, the value goes to the store and the file keeps only
    /// the name; unmarked, it comes back and leaves the store.
    func testMarkingASecretMovesItsValueToTheStore() {
        let url = folder.appendingPathComponent("environments/Local.bru")
        let store = MemorySecretStore()
        let model = APIEnvironmentModel(
            url: url, text: "vars {\n  baseUrl: http://x\n  token: s3cret\n}\n", secrets: store, collectionRoot: folder)
        var written: String?
        model.onEdit = { written = $0 }
        model.setSecret(at: 1, true)
        XCTAssertEqual(written, "vars {\n  baseUrl: http://x\n}\n\nvars:secret [\n  token\n]\n")
        XCTAssertFalse(written?.contains("s3cret") ?? true)
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "token"), "s3cret")
        XCTAssertEqual(model.value(at: 1), "s3cret")

        // A secret's value typed: the store, never the text.
        written = nil
        model.setValue(at: 1, "n3w")
        XCTAssertNil(written)
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "token"), "n3w")

        // Renamed, its value goes with it; the old name's stays until the
        // file that no longer names it is saved.
        model.setName(at: 1, "apiToken")
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "apiToken"), "n3w")
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "token"), "n3w")
        model.saved(written ?? "")
        XCTAssertNil(store.value(collection: folder, environment: "Local", name: "token"))

        model.setSecret(at: 1, false)
        XCTAssertEqual(written, "vars {\n  baseUrl: http://x\n  apiToken: n3w\n}\n")
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "apiToken"), "n3w", "not saved yet")
        model.saved(written ?? "")
        XCTAssertNil(store.value(collection: folder, environment: "Local", name: "apiToken"))
    }

    /// A secret removed, unticked or renamed is an edit to the buffer: undone
    /// or never saved, the file still names it, so its value must still be there.
    func testASecretsValueOutlivesAnEditThatIsntSaved() {
        let url = folder.appendingPathComponent("environments/Local.bru")
        let store = MemorySecretStore()
        store.set("v", collection: folder, environment: "Local", name: "token")
        let text = "vars {\n}\nvars:secret [\n  token\n]\n"
        let model = APIEnvironmentModel(url: url, text: text, secrets: store, collectionRoot: folder)
        var written = text
        model.onEdit = { written = $0 }
        model.remove(at: 0)
        XCTAssertFalse(written.contains("token"))
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "token"), "v", "removed only from the buffer")
        // Undone, then saved: named again, so kept.
        model.textChanged(text)
        model.saved(text)
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "token"), "v")
        // Unticked, then closed without saving: nothing saved, nothing removed.
        model.setSecret(at: 0, false)
        XCTAssertTrue(written.contains("token: v"))
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "token"), "v")
    }

    /// A rename takes the store's value now, and never another secret's name.
    func testARenameRefusesATakenNameAndMovesTheValueOfNow() throws {
        let url = folder.appendingPathComponent("environments/Local.bru")
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let text = "vars {\n}\nvars:secret [\n  a,\n  b\n]\n"
        try text.write(to: url, atomically: true, encoding: .utf8)
        let store = MemorySecretStore()
        store.set("A", collection: folder, environment: "Local", name: "a")
        store.set("B", collection: folder, environment: "Local", name: "b")
        let model = APIEnvironmentModel(url: url, text: text, secrets: store, collectionRoot: folder)
        var written = text
        model.onEdit = { written = $0 }
        XCTAssertEqual(model.value(at: 0), "A")
        XCTAssertFalse(model.setName(at: 0, "b"), "another row's name")
        XCTAssertNotNil(model.nameProblem)
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "b"), "B", "never overwritten")
        // The Secrets sheet changed a's value since it was read.
        store.set("A2", collection: folder, environment: "Local", name: "a")
        model.refreshSecrets()
        XCTAssertEqual(model.value(at: 0), "A2")
        store.set("A3", collection: folder, environment: "Local", name: "a")
        XCTAssertTrue(model.setName(at: 0, "c"))
        XCTAssertNil(model.nameProblem)
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "c"), "A3", "the value of now, not the one read")
        // b removed but not saved: the saved file still names it.
        model.remove(at: 1)
        XCTAssertFalse(model.setName(at: 0, "b"), "the saved file's secret")
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "b"), "B")
        XCTAssertFalse(written.contains("  b\n"))
    }

    /// A switched-off secret is kept as `~name`, as the Secrets sheet and a
    /// send read it — what is already in people's keychains.
    func testASwitchedOffSecretIsKeptUnderItsTildeName() {
        let url = folder.appendingPathComponent("environments/Local.bru")
        let store = MemorySecretStore()
        store.set("off", collection: folder, environment: "Local", name: "~token")
        let model = APIEnvironmentModel(url: url, text: "vars:secret [\n  ~token\n]\n", secrets: store, collectionRoot: folder)
        var written = ""
        model.onEdit = { written = $0 }
        XCTAssertEqual(model.rows, [.init(name: "token", value: "", enabled: false, secret: true)])
        XCTAssertEqual(model.value(at: 0), "off")
        model.setValue(at: 0, "off2")
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "~token"), "off2")
        XCTAssertNil(store.value(collection: folder, environment: "Local", name: "token"))
        model.setEnabled(at: 0, true)
        XCTAssertEqual(written, "vars:secret [\n  token\n]\n")
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "token"), "off2")
        model.saved(written)
        XCTAssertNil(store.value(collection: folder, environment: "Local", name: "~token"))
    }

    func testANewVariableAndARemovedSecret() {
        let url = folder.appendingPathComponent("environments/Local.bru")
        let store = MemorySecretStore()
        store.set("v", collection: folder, environment: "Local", name: "token")
        let model = APIEnvironmentModel(url: url, text: "vars {\n}\nvars:secret [\n  token\n]\n", secrets: store, collectionRoot: folder)
        var written = ""
        model.onEdit = { written = $0 }
        model.add()
        model.setName(at: 1, "host")
        model.setValue(at: 1, "h")
        XCTAssertEqual(written, "vars {\n  host: h\n}\nvars:secret [\n  token\n]\n")
        model.remove(at: 0)
        XCTAssertEqual(written, "vars {\n  host: h\n}\n")
        XCTAssertEqual(store.value(collection: folder, environment: "Local", name: "token"), "v", "until it is saved")
        model.saved(written)
        XCTAssertNil(store.value(collection: folder, environment: "Local", name: "token"))
        // A row with no name can't be a secret.
        model.add()
        XCTAssertFalse(model.canBeSecret(at: 1))
    }

    /// folder.bru and collection.bru: the request's tabs that apply, auth in
    /// `auth { mode: }`, and an edit rewriting only its block.
    func testFolderAndCollectionSettingsEditOnlyTheirBlocks() {
        let text = "meta {\n  name: Users\n  seq: 1\n}\n\ndocs {\n  Who   can sign in.\n}\n"
        let model = APIRequestModel(url: folder.appendingPathComponent("Users/folder.bru"), text: text, workspace: nil, kind: .folder)
        var written = ""
        model.onEdit = { written = $0 }
        XCTAssertEqual(model.tabs, [.headers, .auth, .vars, .script, .tests, .docs])
        XCTAssertEqual(model.requestTab, .headers)
        XCTAssertTrue(model.authModes.contains(.inherit))
        model.update { $0.headers = [BruPair(key: "X-Team", value: "users")] }
        model.setAuthMode(.bearer)
        XCTAssertEqual(model.authMode, .bearer)
        XCTAssertTrue(written.hasPrefix("meta {\n  name: Users\n  seq: 1\n}\n"), written)
        XCTAssertTrue(written.contains("headers {\n  X-Team: users\n}\n"), written)
        XCTAssertTrue(written.contains("auth {\n  mode: bearer\n}\n"), written)
        XCTAssertTrue(written.hasSuffix("docs {\n  Who   can sign in.\n}\n"), "the docs untouched: \(written)")
        // Back as it was, byte for byte.
        model.update { $0.headers = [] }
        model.update { $0.remove("auth") }
        XCTAssertEqual(written, text)

        let collection = APIRequestModel(
            url: folder.appendingPathComponent("collection.bru"), text: "headers {\n  X-App: overterm\n}\n", workspace: nil, kind: .collection)
        XCTAssertFalse(collection.authModes.contains(.inherit), "nothing above the collection")
        XCTAssertEqual(collection.file.headers, [BruPair(key: "X-App", value: "overterm")])
        collection.send()
        XCTAssertNil(collection.result)
    }
}
