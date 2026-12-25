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

/// Saved connections: their file in Overterm's folder, their secrets never in it.
@MainActor
final class DatabaseStoreTests: XCTestCase {
    nonisolated(unsafe) private var file: URL!

    override func setUpWithError() throws {
        file = FileManager.default.temporaryDirectory.appendingPathComponent("db-\(UUID().uuidString)/connections.json")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
    }

    func testConnectionsAreSavedAndTheirSecretsAreNot() throws {
        let secrets = MemoryDatabaseSecrets()
        let store = DatabaseStore(file: file, secrets: secrets)
        var pg = DatabaseConnection(name: "Prod", kind: .postgres)
        pg.host = "db.example.com"
        pg.user = "ada"
        pg.database = "shop"
        pg.sslMode = .require
        try store.save(pg, password: "s3cret-pw")
        var bq = DatabaseConnection(name: "Warehouse", kind: .bigquery)
        bq.project = "my-project"
        bq.bigQueryAuth = .serviceAccount
        try store.save(bq, serviceAccount: #"{"private_key": "KEY-MATERIAL"}"#)

        let written = try String(contentsOf: file, encoding: .utf8)
        XCTAssertFalse(written.contains("s3cret-pw"), "a password in the file")
        XCTAssertFalse(written.contains("KEY-MATERIAL"), "a key in the file")
        XCTAssertEqual(secrets.value(.password, for: pg.id), "s3cret-pw")

        let reloaded = DatabaseStore(file: file, secrets: secrets)
        XCTAssertEqual(reloaded.connections, [pg, bq])
        XCTAssertEqual(reloaded.connections.first?.summary, "ada@db.example.com:5432/shop")

        try reloaded.delete(pg)
        XCTAssertNil(secrets.value(.password, for: pg.id), "a deleted connection's password goes too")
        XCTAssertEqual(DatabaseStore(file: file, secrets: secrets).connections.map(\.name), ["Warehouse"])
    }

    /// A kind a newer Overterm added emptied the list, and the next save
    /// wrote the file over with that empty list.
    func testAnEntryThisVersionCantReadHidesNothingAndIsKept() throws {
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        let first = DatabaseConnection(name: "Shop", kind: .postgres)
        let last = DatabaseConnection(name: "Cache", kind: .redis)
        try store.save(first)
        try store.save(last)
        var saved = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        var entries = try XCTUnwrap(saved["connections"] as? [[String: Any]])
        let newer: [String: Any] = ["id": UUID().uuidString, "name": "Later", "kind": "a-later-kind", "port": 7000, "nested": ["on": true, "path": "a/b"]]
        entries.insert(newer, at: 1)
        saved["connections"] = entries
        try JSONSerialization.data(withJSONObject: saved).write(to: file)

        let reloaded = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        XCTAssertEqual(reloaded.connections, [first, last])
        XCTAssertEqual(reloaded.unreadCount, 1)
        try reloaded.save(DatabaseConnection(name: "New", kind: .mysql))
        try reloaded.delete(first)
        let written = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        let kept = try XCTUnwrap((written["connections"] as? [[String: Any]])?.first { $0["name"] as? String == "Later" })
        XCTAssertEqual(kept as NSDictionary, newer as NSDictionary, "its keys and values as they were")
        XCTAssertEqual(DatabaseStore(file: file, secrets: MemoryDatabaseSecrets()).connections.map(\.name), ["Cache", "New"])
        XCTAssertNil(DatabaseStore.unreadNote(0))
        XCTAssertEqual(DatabaseStore.unreadNote(1), "1 connection isn't shown: this version of Overterm can't read it. Kept in the file as it is.")
    }

    func testAFileThatIsNoListIsSetAsideNotWrittenOver() throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("{ \"connections\": [ {".utf8).write(to: file)
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        XCTAssertTrue(store.connections.isEmpty)
        try store.save(DatabaseConnection(name: "New", kind: .mysql))
        let names = try FileManager.default.contentsOfDirectory(atPath: file.deletingLastPathComponent().path).sorted()
        XCTAssertEqual(names.count, 2, "\(names)")
        let aside = try XCTUnwrap(names.first { $0.hasPrefix("connections.unreadable-") })
        XCTAssertEqual(try String(contentsOf: file.deletingLastPathComponent().appendingPathComponent(aside), encoding: .utf8), "{ \"connections\": [ {")
    }

    func testANewConnectionHasItsKindsDefaultsAndSaysWhatItLacks() {
        XCTAssertEqual(DatabaseConnection(name: "a", kind: .redshift).port, 5439)
        XCTAssertEqual(DatabaseConnection(name: "a", kind: .clickhouse).port, 8123)
        XCTAssertNil(DatabaseConnection(name: "a", kind: .sqlite).port)
        XCTAssertEqual(DatabaseConnection(name: "a", kind: .sqlite).problem, "Choose the database file.")
        XCTAssertEqual(DatabaseConnection(name: "a", kind: .bigquery).problem, "The project, please.")
        XCTAssertEqual(DatabaseConnection(name: " ", kind: .postgres).problem, "A name, please.")
        XCTAssertNil(DatabaseConnection(name: "a", kind: .postgres).problem)
    }
}

/// A server that wants a password nobody gave says `authMechanismRequiresPassword`
/// and nothing more: why there was none is ours to say.
@MainActor
final class DatabaseConnectExplainedTests: XCTestCase {
    struct ServerSaid: Error, CustomStringConvertible {
        var description: String { "PSQLError(code: authMechanismRequiresPassword)" }
    }

    func testNoPasswordSaved() {
        let said = DatabaseSession.explain(ServerSaid(), passwordGiven: false, readProblem: nil)
        XCTAssertTrue(said.contains("none is saved for this connection"), said)
        XCTAssertTrue(said.contains("Edit Connection"), said)
    }

    func testTheKeychainWouldntHandItOver() {
        let problem = DatabaseSecretError(status: errSecAuthFailed, doing: "read the saved password").errorDescription
        let said = DatabaseSession.explain(ServerSaid(), passwordGiven: false, readProblem: problem)
        XCTAssertTrue(said.contains("couldn't be read"), said)
        XCTAssertTrue(said.contains("Keychain Access"), "says where to fix it: \(said)")
    }

    func testAnyOtherFailureIsTheServers() {
        struct Refused: LocalizedError { var errorDescription: String? { "connection refused" } }
        XCTAssertEqual(DatabaseSession.explain(Refused(), passwordGiven: false, readProblem: nil), "connection refused")
        XCTAssertEqual(
            DatabaseSession.explain(ServerSaid(), passwordGiven: true, readProblem: nil), ServerSaid().localizedDescription,
            "a password was given: the server's word stands")
    }

    func testAReadThatFailsIsSaid() {
        let secrets = MemoryDatabaseSecrets()
        let id = UUID()
        secrets.set("hunter2", .password, for: id)
        XCTAssertEqual(secrets.value(.password, for: id), "hunter2")
        secrets.failing["\(id)|password"] = "denied"
        XCTAssertNil(secrets.value(.password, for: id))
        XCTAssertEqual(secrets.readProblem(.password, for: id), "denied")
    }
}
