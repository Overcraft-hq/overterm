import Combine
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

/// The window's API client: secrets kept out of the committed file, and a
/// path compared the same whether or not it exists yet.
@MainActor
final class APIWorkspaceTests: XCTestCase {
    private var dir: URL!

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("workspace-\(UUID().uuidString)", isDirectory: true)
        let env = dir.appendingPathComponent("api/environments", isDirectory: true)
        try FileManager.default.createDirectory(at: env, withIntermediateDirectories: true)
        try #"{"version":"1","name":"S"}"#.write(to: dir.appendingPathComponent("api/bruno.json"), atomically: true, encoding: .utf8)
        try "vars {\n  baseUrl: http://x\n  token: committed-by-mistake\n}\n".write(
            to: env.appendingPathComponent("Local.bru"), atomically: true, encoding: .utf8)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func workspaceWithMyRequests() -> (APIWorkspace, URL) {
        let personal = dir.appendingPathComponent("support/api/My Requests", isDirectory: true)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: personal)
        workspace.setRoot(dir)
        workspace.loadNow()
        return (workspace, personal)
    }

    /// Imported with My Requests picked, a Postman collection lands in My
    /// Requests — it went into the checkout's collection, whatever was picked.
    func testAnImportGoesIntoThePickedCollectionEvenAPersonalOne() throws {
        let (workspace, personal) = workspaceWithMyRequests()
        workspace.selectedRoot = personal
        XCTAssertEqual(workspace.collection?.isPersonal, true)
        let postman: [String: Any] = [
            "info": ["name": "Shop", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"],
            "item": [["name": "List orders", "request": ["method": "GET", "url": ["raw": "https://shop.example.com/orders"]]]],
        ]
        let imported = try workspace.write(try PostmanImporter.make(postman))
        XCTAssertTrue(imported.folder.standardizedFileURL.path.hasPrefix(personal.standardizedFileURL.path), imported.folder.path)
        let checkout = try FileManager.default.contentsOfDirectory(atPath: dir.appendingPathComponent("api").path).sorted()
        XCTAssertEqual(checkout, ["bruno.json", "environments"], "nothing written into the checkout")
    }

    /// A collection can always be made — in the checkout beside the one it
    /// has, or of your own beside My Requests.
    func testMoreCollectionsCanBeMadeOfBothKinds() throws {
        let (workspace, personal) = workspaceWithMyRequests()
        let first = try workspace.newCheckoutCollection(named: "Payments")
        let second = try workspace.newCheckoutCollection(named: "Search")
        XCTAssertEqual(first.lastPathComponent, "bruno")
        XCTAssertEqual(second.lastPathComponent, "bruno-Search", "a second one beside the first")
        let mine = try workspace.newPersonalCollection(named: "Scratch")
        XCTAssertEqual(mine.deletingLastPathComponent().standardizedFileURL, personal.deletingLastPathComponent().standardizedFileURL)
        workspace.loadNow()
        XCTAssertEqual(Set(workspace.checkoutCollections.map(\.name)), ["S", "Payments", "Search"])
        XCTAssertEqual(Set(workspace.collections.filter(\.isPersonal).map(\.name)), ["My Requests", "Scratch"])
        XCTAssertEqual(workspace.collection?.root.standardizedFileURL, mine.standardizedFileURL, "the new one is picked")
    }

    /// New Request opens a draft: sent with its collection's environment,
    /// written nowhere in the collection until it is saved — then named and
    /// put in the folder it was started from. Closed unsaved, it is gone.
    func testANewRequestIsADraftUntilSaved() throws {
        APIWorkspace.draftsOverride = dir.appendingPathComponent("drafts", isDirectory: true)
        defer { APIWorkspace.draftsOverride = nil }
        let (workspace, _) = workspaceWithMyRequests()
        let collection = try XCTUnwrap(workspace.checkoutCollections.first)
        workspace.selectedRoot = collection.root
        workspace.environmentName = "Local"
        let draft = try workspace.newDraft(in: collection.root, url: "{{baseUrl}}/orders")
        XCTAssertTrue(workspace.isDraft(draft))
        XCTAssertFalse(draft.path.hasPrefix(collection.root.path), "not in the collection")
        XCTAssertEqual(workspace.collection(containing: draft)?.root, collection.root, "but sent as one of its requests")
        let setup = workspace.setup(for: draft, file: BruFile(parsing: try String(contentsOf: draft, encoding: .utf8)))
        XCTAssertEqual(setup.environment["baseUrl"], "http://x", "with its environment")

        let saved = try workspace.saveDraft(draft, named: "List orders")
        XCTAssertEqual(saved.deletingLastPathComponent().standardizedFileURL, collection.root.standardizedFileURL)
        XCTAssertEqual(saved.lastPathComponent, "List orders.bru")
        XCTAssertEqual(BruFile(parsing: try String(contentsOf: saved, encoding: .utf8)).name, "List orders")
        XCTAssertFalse(FileManager.default.fileExists(atPath: draft.path), "the draft is gone")
        XCTAssertFalse(workspace.isDraft(saved))

        let unsaved = try workspace.newDraft(in: collection.root)
        workspace.discardDraft(unsaved)
        XCTAssertFalse(FileManager.default.fileExists(atPath: unsaved.path), "closed unsaved: gone")
    }

    func testASecretLeavesTheFileForTheStore() throws {
        let store = MemorySecretStore()
        let workspace = APIWorkspace(secrets: store, scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let collection = try XCTUnwrap(workspace.collection)
        try workspace.saveSecrets(["token"], values: ["token": "s3cret"], environment: "Local", in: collection)
        let text = try String(contentsOf: collection.environments[0].url, encoding: .utf8)
        XCTAssertEqual(text, "vars {\n  baseUrl: http://x\n}\n\nvars:secret [\n  token\n]\n")
        XCTAssertFalse(text.contains("s3cret"))
        XCTAssertEqual(store.value(collection: collection.root, environment: "Local", name: "token"), "s3cret")
        XCTAssertEqual(workspace.environmentValues(collection, name: "Local")["token"], "s3cret", "and a request sees it")
        // No longer a secret: its value goes from the store.
        try workspace.saveSecrets([], values: [:], environment: "Local", in: collection)
        XCTAssertNil(store.value(collection: collection.root, environment: "Local", name: "token"))
    }

    /// A switched-off plain `~token:` line is no `token` secret: saving the
    /// secrets keeps it. A `~token` secret is kept under that name.
    func testSavingSecretsKeepsASwitchedOffPlainLine() throws {
        try "vars {\n  baseUrl: http://x\n  ~token: old\n}\n".write(
            to: dir.appendingPathComponent("api/environments/Local.bru"), atomically: true, encoding: .utf8)
        let store = MemorySecretStore()
        let workspace = APIWorkspace(secrets: store, scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let collection = try XCTUnwrap(workspace.collection)
        var told = 0
        let watching = workspace.secretsChanged.sink { told += 1 }
        defer { watching.cancel() }
        try workspace.saveSecrets(["token", "~refresh"], values: ["token": "v", "~refresh": "r"], environment: "Local", in: collection)
        let text = try String(contentsOf: collection.environments[0].url, encoding: .utf8)
        XCTAssertTrue(text.contains("~token: old"), text)
        XCTAssertEqual(store.value(collection: collection.root, environment: "Local", name: "~refresh"), "r")
        XCTAssertEqual(told, 1, "an open environment's table is told")
    }

    /// A request opened from Files, the panel never shown: its collection
    /// is read when it is sent, so its environment applies.
    func testARequestSentWithoutThePanelFindsItsCollection() throws {
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        XCTAssertTrue(workspace.collections.isEmpty, "nothing read while the panel is away")
        let url = dir.appendingPathComponent("api/Ping.bru")
        let setup = workspace.setup(for: url, file: BruFile.newRequest(name: "Ping", url: "{{baseUrl}}/ping", seq: 1), environment: .named("Local"))
        XCTAssertEqual(setup.collectionName, "S")
        XCTAssertEqual(setup.environment["baseUrl"], "http://x")
    }

    /// The selected tab moved to another checkout while a request of this
    /// one stayed open: it is still its collection's.
    func testARequestFromAnotherCheckoutKeepsItsCollection() throws {
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        let other = FileManager.default.temporaryDirectory.appendingPathComponent("elsewhere-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: other) }
        workspace.setRoot(other)
        let url = dir.appendingPathComponent("api/Ping.bru")
        let setup = workspace.setup(for: url, file: BruFile.newRequest(name: "Ping", url: "{{baseUrl}}", seq: 1))
        XCTAssertEqual(setup.collectionName, "S")
        XCTAssertNil(setup.environmentName, "the pick belongs to the collection shown")
        XCTAssertEqual(workspace.setup(for: url, file: BruFile(), environment: .named("Local")).environment["baseUrl"], "http://x")
    }

    func testAPathIsTheSameBeforeAndAfterItExists() throws {
        let made = dir.appendingPathComponent("api/new.bru")
        let before = APIWorkspace.canonicalPath(made)
        try "".write(to: made, atomically: true, encoding: .utf8)
        XCTAssertEqual(before, APIWorkspace.canonicalPath(made))
    }

    /// An import's notes wait in the panel's strip — no alert — until
    /// dismissed or the checkout changes; one without notes leaves none.
    func testAnImportsNotesAreKeptForThePanelsStrip() throws {
        let (workspace, _) = workspaceWithMyRequests()
        workspace.selectedRoot = dir.appendingPathComponent("api")
        let document = try XCTUnwrap(APIImport.parseDocument(Data(E2EEchoServer.openAPI.utf8)))
        let noted = try OpenAPIImporter.make(document)
        XCTAssertFalse(noted.notes.isEmpty, "no server named: said so")
        _ = try workspace.write(noted)
        XCTAssertEqual(workspace.importNotice?.name, noted.name)
        XCTAssertEqual(workspace.importNotice?.summary.isEmpty, false)
        // Local already sets baseUrl to http://x: the same, so no conflict.
        _ = try workspace.write(try OpenAPIImporter.make(document, baseURL: "http://x"))
        XCTAssertNil(workspace.importNotice, "an import with nothing to say clears it")
        _ = try workspace.write(noted)
        workspace.setRoot(dir.appendingPathComponent("api"))
        XCTAssertNil(workspace.importNotice, "another checkout: the notes were of the one left")
    }

    /// The tree by keyboard (API-U1): ↓ from nothing picks the first row, ←
    /// folds an open folder, → opens it and steps in, ← from a request
    /// goes to its folder; the keys and each row's label are pure.
    func testTheTreeWalksByKeyboard() throws {
        let users = dir.appendingPathComponent("api/Users", isDirectory: true)
        try FileManager.default.createDirectory(at: users, withIntermediateDirectories: true)
        try BruFile.newRequest(name: "Ban", url: "http://x", seq: 1).text.write(to: users.appendingPathComponent("Ban.bru"), atomically: true, encoding: .utf8)
        try BruFile.newRequest(name: "Ping", url: "http://x", seq: 1).text.write(
            to: dir.appendingPathComponent("api/Ping.bru"), atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        workspace.seedTree()
        XCTAssertEqual(workspace.treeRows.map(\.item.name), ["Users", "Ban", "Ping"], "the first level starts open")
        workspace.moveTreeSelection(by: 1)
        XCTAssertEqual(workspace.selectedTreeRow?.item.name, "Users")
        workspace.collapseTreeSelection()
        XCTAssertEqual(workspace.treeRows.map(\.item.name), ["Users", "Ping"])
        workspace.expandTreeSelection()
        workspace.expandTreeSelection()
        XCTAssertEqual(workspace.selectedTreeRow?.item.name, "Ban")
        workspace.collapseTreeSelection()
        XCTAssertEqual(workspace.selectedTreeRow?.item.name, "Users", "← from a request: its folder")
        workspace.moveTreeSelection(by: 5)
        XCTAssertEqual(workspace.selectedTreeRow?.item.name, "Ping", "stops at the last")
        XCTAssertEqual(workspace.selectedTreeRow?.accessibilityLabel(result: nil, sending: false), "GET Ping")
        let answered = APIExecution.Result(
            response: APIResponse(status: 404, headers: [], body: Data(), duration: 1), tests: [APITestResult(name: "gone", passed: true)])
        XCTAssertEqual(
            workspace.selectedTreeRow?.accessibilityLabel(result: answered, sending: false), "GET Ping, last status 404, 1 of 1 tests passed")
        XCTAssertEqual(workspace.treeRows.first?.accessibilityLabel(result: nil, sending: false), "Folder Users, expanded")

        XCTAssertEqual(APITreeKey(keyCode: 36, modifiers: .command), .send)
        XCTAssertNil(APITreeKey(keyCode: 36, modifiers: []), "plain ↩ is the sidebar's open")
        XCTAssertEqual(APITreeKey(keyCode: 51, modifiers: []), .trash)
        XCTAssertEqual(APITreeKey(keyCode: 51, modifiers: .command), .trash)
        XCTAssertNil(APITreeKey(keyCode: 51, modifiers: .option))
    }

    /// A request opened from ⌘K is picked in the tree, its folder opened:
    /// the tree's ⌘↩ then sends it, not the row picked before.
    func testARequestOpenedElsewhereIsPickedInTheTree() throws {
        let users = dir.appendingPathComponent("api/Users", isDirectory: true)
        try FileManager.default.createDirectory(at: users, withIntermediateDirectories: true)
        let ban = users.appendingPathComponent("Ban.bru")
        try BruFile.newRequest(name: "Ban", url: "http://x", seq: 1).text.write(to: ban, atomically: true, encoding: .utf8)
        try BruFile.newRequest(name: "Ping", url: "http://x", seq: 1).text.write(
            to: dir.appendingPathComponent("api/Ping.bru"), atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        workspace.treeSelection = workspace.treeRows.first { $0.item.name == "Ping" }?.id
        XCTAssertFalse(workspace.treeRows.contains { $0.item.name == "Ban" }, "its folder closed")
        workspace.revealInTree(ban)
        XCTAssertEqual(workspace.selectedTreeRow?.item.name, "Ban")
        workspace.revealInTree(dir.appendingPathComponent("elsewhere.bru"))
        XCTAssertEqual(workspace.selectedTreeRow?.item.name, "Ban", "a file the collection hasn't: left as it was")
    }

    /// Move Up / Move Down (API-U11): only the siblings whose seq changes
    /// are written, and only that line of each; a folder's request moved
    /// into another goes last there; a folder never into itself.
    func testReorderingWritesOnlyTheAffectedSiblingsSeq() throws {
        let api = dir.appendingPathComponent("api", isDirectory: true)
        func write(_ name: String, seq: Int, in folder: URL) throws -> URL {
            let url = folder.appendingPathComponent("\(name).bru")
            try (BruFile.newRequest(name: name, url: "http://x/\(name)", seq: seq).text + "\ndocs {\n  # \(name)\n}\n").write(
                to: url, atomically: true, encoding: .utf8)
            return url
        }
        let a = try write("A", seq: 1, in: api)
        let b = try write("B", seq: 2, in: api)
        let c = try write("C", seq: 3, in: api)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let before = try [a, b, c].map { try String(contentsOf: $0, encoding: .utf8) }
        let itemB = try XCTUnwrap(workspace.treeItem(atPath: b.standardizedFileURL.path))
        XCTAssertEqual(workspace.siblingRequests(of: itemB).map(\.name), ["A", "B", "C"])
        let written = try workspace.reorder(itemB, to: 2)
        XCTAssertEqual(Set(written.map(\.lastPathComponent)), ["B.bru", "C.bru"], "A keeps its place and its bytes")
        XCTAssertEqual(try String(contentsOf: a, encoding: .utf8), before[0])
        XCTAssertEqual(
            try String(contentsOf: b, encoding: .utf8), before[1].replacingOccurrences(of: "seq: 2", with: "seq: 3"), "only the seq line changes")
        workspace.loadNow()
        XCTAssertEqual(workspace.collection?.tree.children?.map(\.name), ["A", "C", "B"])
        XCTAssertEqual(try workspace.reorder(try XCTUnwrap(workspace.treeItem(atPath: b.standardizedFileURL.path)), to: 9), [], "already last")

        // Numbers that repeat are dealt 1, 2, 3.
        var file = BruFile(parsing: try String(contentsOf: a, encoding: .utf8))
        file.seq = 3
        try file.text.write(to: a, atomically: true, encoding: .utf8)
        workspace.loadNow()
        let itemA = try XCTUnwrap(workspace.treeItem(atPath: a.standardizedFileURL.path))
        try workspace.reorder(itemA, to: 0)
        workspace.loadNow()
        XCTAssertEqual(workspace.collection?.tree.children?.map(\.name), ["A", "C", "B"])
        XCTAssertEqual(workspace.collection?.tree.children?.compactMap(\.seq), [1, 2, 3])

        // Into a folder: last there, through the move.
        let users = try workspace.newFolder(named: "Users", in: api)
        _ = try write("List", seq: 4, in: users)
        workspace.loadNow()
        let moved = try workspace.move(try XCTUnwrap(workspace.treeItem(atPath: c.standardizedFileURL.path)), into: users)
        XCTAssertEqual(moved.standardizedFileURL.path, users.appendingPathComponent("C.bru").standardizedFileURL.path)
        XCTAssertFalse(FileManager.default.fileExists(atPath: c.path))
        XCTAssertEqual(BruFile(parsing: try String(contentsOf: moved, encoding: .utf8)).seq, 5)
        workspace.loadNow()
        let folder = try XCTUnwrap(workspace.treeItem(atPath: users.standardizedFileURL.path))
        XCTAssertThrowsError(try workspace.move(folder, into: users), "a folder into itself")
        XCTAssertFalse(workspace.moveDestinations(for: folder).contains { $0.url.standardizedFileURL.path == users.standardizedFileURL.path })
        XCTAssertEqual(
            workspace.moveDestinations(for: try XCTUnwrap(workspace.treeItem(atPath: moved.standardizedFileURL.path))).map(\.label), ["S"],
            "the collection's top, not where it is")
    }

    /// A second reorder before the tree is read again deals from the
    /// files, not the tree's stale copy.
    func testASecondReorderBeforeTheTreeIsReadAgainUsesTheFiles() throws {
        let api = dir.appendingPathComponent("api", isDirectory: true)
        func write(_ name: String, seq: Int) throws -> URL {
            let url = api.appendingPathComponent("\(name).bru")
            try BruFile.newRequest(name: name, url: "http://x/\(name)", seq: seq).text.write(to: url, atomically: true, encoding: .utf8)
            return url
        }
        let a = try write("A", seq: 1)
        let b = try write("B", seq: 2)
        let c = try write("C", seq: 3)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let itemA = try XCTUnwrap(workspace.treeItem(atPath: a.standardizedFileURL.path))
        let itemC = try XCTUnwrap(workspace.treeItem(atPath: c.standardizedFileURL.path))
        try workspace.reorder(itemA, to: 1)
        // The tree still says A1 B2 C3: C up, from the files' B1 A2 C3.
        try workspace.reorder(itemC, to: 1)
        let seqs = try [a, b, c].map { BruFile(parsing: try String(contentsOf: $0, encoding: .utf8)).seq }
        XCTAssertEqual(seqs, [3, 1, 2], "B1 C2 A3")
    }

    /// A move whose seq can't be written is undone: what is open on the
    /// request follows only a move that succeeded.
    func testAMoveWhoseSeqCantBeWrittenIsUndone() throws {
        let api = dir.appendingPathComponent("api", isDirectory: true)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let users = try workspace.newFolder(named: "Users", in: api)
        let broken = api.appendingPathComponent("Broken.bru")
        try Data([0xFF, 0xFE, 0x00, 0xC3]).write(to: broken)
        let item = APIItem(url: broken, name: "Broken", method: "GET")
        XCTAssertThrowsError(try workspace.move(item, into: users))
        XCTAssertTrue(FileManager.default.fileExists(atPath: broken.path), "where it was")
        XCTAssertFalse(FileManager.default.fileExists(atPath: users.appendingPathComponent("Broken.bru").path))
    }

    /// A drag carries its row's path, and only such text is read back as one.
    func testADragCarriesItsOwnPath() {
        let item = APIItem(url: URL(fileURLWithPath: "/tmp/api/A.bru"), name: "A", method: "GET")
        XCTAssertEqual(APITreeDrag.path(from: APITreeDrag.payload(item)), "/tmp/api/A.bru")
        XCTAssertNil(APITreeDrag.path(from: "/tmp/api/A.bru"), "any other text dropped is no row")
    }

    /// ⌘K's rows come from what was read, never a read of their own: none
    /// before the collection is loaded, then each request with its folders.
    func testThePaletteListsOnlyWhatWasRead() throws {
        let users = dir.appendingPathComponent("api/Users/Admin", isDirectory: true)
        try FileManager.default.createDirectory(at: users, withIntermediateDirectories: true)
        try BruFile.newRequest(name: "Ping", method: "post", url: "http://x", seq: 1).text.write(
            to: dir.appendingPathComponent("api/Ping.bru"), atomically: true, encoding: .utf8)
        try BruFile.newRequest(name: "Ban", url: "http://x", seq: 1).text.write(to: users.appendingPathComponent("Ban.bru"), atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        XCTAssertEqual(workspace.paletteRequests, [], "nothing read, nothing listed")
        XCTAssertEqual(workspace.paletteEnvironments, [])
        workspace.loadNow()
        XCTAssertEqual(workspace.paletteRequests.map(\.name).sorted(), ["Ban", "Ping"])
        XCTAssertEqual(workspace.paletteRequests.first { $0.name == "Ban" }?.folder, "Users / Admin")
        XCTAssertEqual(workspace.paletteRequests.first { $0.name == "Ping" }?.folder, "")
        XCTAssertEqual(workspace.paletteRequests.first { $0.name == "Ping" }?.method, "POST")
        XCTAssertEqual(workspace.paletteEnvironments, ["Local"])
    }
}
