import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// The database client's UX items (issue-tracker#89, DB-U*), as far as a
/// unit test reaches: the tree's and the grid's keys, and the pure parts.
@MainActor
final class DatabaseUXTests: XCTestCase {
    nonisolated(unsafe) private var file: URL!

    override func setUpWithError() throws {
        file = FileManager.default.temporaryDirectory.appendingPathComponent("db-ux-\(UUID().uuidString)/connections.json")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
    }

    // MARK: DB-U1

    func testTheTreesKeysMoveWithinTheRowsShown() {
        XCTAssertNil(DatabaseTreeKeys.move(from: nil, by: 1, in: []))
        XCTAssertEqual(DatabaseTreeKeys.move(from: nil, by: 1, in: ["a", "b"]), "a", "none picked: the first")
        XCTAssertEqual(DatabaseTreeKeys.move(from: nil, by: -1, in: ["a", "b"]), "b", "…or the last")
        XCTAssertEqual(DatabaseTreeKeys.move(from: "a", by: 1, in: ["a", "b"]), "b")
        XCTAssertEqual(DatabaseTreeKeys.move(from: "b", by: 1, in: ["a", "b"]), "b", "it stops at the end")
        XCTAssertEqual(DatabaseTreeKeys.move(from: "gone", by: 1, in: ["a", "b"]), "a", "a row no longer shown: from the top")
    }

    func testTheRowsAreThePanelsAsFarAsItIsOpen() throws {
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        let shop = DatabaseConnection(name: "Shop", kind: .postgres)
        let logs = DatabaseConnection(name: "Logs", kind: .loki)
        try store.save(shop, password: nil)
        try store.save(logs, password: nil)
        let model = DatabaseModel(store: store)
        for query in model.saved { model.remove(query) }
        defer { for query in model.saved { model.remove(query) } }
        let query = model.save("orders", text: "SELECT * FROM orders", on: shop.id)

        let closed = model.keyRows().map(\.key)
        XCTAssertEqual(closed, store.connections.map(\.id.uuidString), "closed connections are a row each, and nothing is read for them")

        // Opened as a click leaves it: →'s own open connects, and a unit test reaches no server.
        model.keyRow = shop.id.uuidString
        model.expanded.insert(shop.id.uuidString)
        let savedKey = "\(shop.id.uuidString)/saved"
        XCTAssertTrue(model.keyRows().contains { $0.key == savedKey }, "its Saved folder is a row")
        model.expandKey()
        XCTAssertEqual(model.keyRow, savedKey, "→ on an open one steps into it")
        model.expandKey()
        model.moveKey(by: 1)
        XCTAssertEqual(model.keyRow, DatabaseModel.savedQueryKey(query), "↓ walks into the open folder")
        guard case .savedQuery(let picked)? = model.keyedRow?.role else { return XCTFail("a saved query's row") }
        XCTAssertEqual(picked.name, "orders")
        model.collapseKey()
        XCTAssertEqual(model.keyRow, savedKey, "← on a leaf goes up")
        model.collapseKey()
        XCTAssertFalse(model.expanded.contains(savedKey), "← on an open folder closes it")
    }

    func testARowsMenuIsTheRightClicksList() throws {
        let connection = DatabaseConnection(name: "Shop", kind: .postgres)
        let table = CatalogTable(schema: "public", name: "orders")
        let actions = DatabaseActions(edit: { _, _ in }, delete: { _ in }, console: { _ in }, run: { _, _ in })
        XCTAssertEqual(
            RowMenuEntry.titles(DatabaseRowMenus.table(table, connection: connection, actions: actions)),
            ["Select Top 100", "New Console", "—", "Copy Name", "Copy Qualified Name", "Copy SELECT", "—", "Import CSV…"],
            "a writable table's: DB-G9's Import CSV… last")
        var kafka = DatabaseConnection(name: "Events", kind: .kafka)
        kafka.readOnly = true
        let topic = CatalogTable(schema: KafkaText.topicsSchema, name: "events")
        XCTAssertTrue(
            RowMenuEntry.titles(DatabaseRowMenus.table(topic, connection: kafka, actions: actions)).contains("(Delete Topic…)"),
            "a write a read-only connection refuses is greyed")
        XCTAssertEqual(DatabaseRowMenus.qualified(CatalogTable(schema: "public", name: "Order Items"), on: DatabaseConnection(name: "x", kind: .postgres)), #"public."Order Items""#)
    }

    func testTheGridsKeys() {
        XCTAssertEqual(GridKey(keyCode: 36, modifiers: [], characters: "\r"), .edit)
        XCTAssertEqual(GridKey(keyCode: 120, modifiers: [.function], characters: nil), .edit, "F2, fn ignored")
        XCTAssertEqual(GridKey(keyCode: 51, modifiers: [], characters: nil), .delete)
        XCTAssertEqual(GridKey(keyCode: 1, modifiers: [.command], characters: "s"), .save)
        XCTAssertNil(GridKey(keyCode: 1, modifiers: [.command, .shift], characters: "s"), "⇧⌘S is Save As")
        XCTAssertNil(GridKey(keyCode: 36, modifiers: [.command], characters: "\r"), "⌘↩ is the console's Run")
    }

    // MARK: DB-U3

    func testStopInterruptsASQLiteStatementOnItsFile() async throws {
        let path = file.deletingLastPathComponent().appendingPathComponent("long.sqlite")
        try FileManager.default.createDirectory(at: path.deletingLastPathComponent(), withIntermediateDirectories: true)
        var connection = DatabaseConnection(name: "Long", kind: .sqlite)
        connection.filePath = path.path
        let driver = SQLiteDriver(connection)
        try await driver.connect()
        let running = Task {
            try await driver.execute("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 2000000000) SELECT count(*) FROM c", limit: 10)
        }
        // Asked until it ends: an interrupt before the statement starts is a no-op.
        let interrupter = Task {
            while !Task.isCancelled {
                try? await driver.cancelRunning()
                try? await Task.sleep(nanoseconds: 50_000_000)
            }
        }
        defer { interrupter.cancel() }
        do {
            _ = try await running.value
            XCTFail("it ran to its end")
        } catch {
            XCTAssertTrue(error.localizedDescription.lowercased().contains("interrupt"), error.localizedDescription)
        }
        await driver.close()
    }

    /// Against Scripts/database-test-servers.sh's servers: a statement that
    /// sleeps ends early, cancelled from beside it.
    func testStopCancelsOnTheTestServers() async throws {
        guard ProcessInfo.processInfo.environment["OVERTERM_DB_TESTS"] == "1" else {
            throw XCTSkip("OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh")
        }
        func server(_ kind: DatabaseKind, port: Int) -> DatabaseConnection {
            var connection = DatabaseConnection(name: kind.title, kind: kind)
            connection.host = "127.0.0.1"
            connection.port = port
            connection.user = "ot"
            connection.database = "shop"
            connection.sslMode = .disable
            return connection
        }
        let cases: [(any DatabaseCancelling, String)] = [
            (PostgresDriver(server(.postgres, port: 55432), password: "otpass"), "SELECT pg_sleep(30)"),
            (MySQLDriver(server(.mysql, port: 53306), password: "otpass"), "SELECT SLEEP(30)"),
            (ClickHouseDriver(server(.clickhouse, port: 58123), password: "otpass"), "SELECT sleepEachRow(3) FROM numbers(10) SETTINGS function_sleep_max_microseconds_per_block = 0"),
        ]
        for (driver, sleep) in cases {
            try await driver.connect()
            let started = Date()
            let running = Task { try await driver.execute(sleep, limit: 10) }
            try await Task.sleep(nanoseconds: 1_000_000_000)
            try await driver.cancelRunning()
            _ = try? await running.value
            XCTAssertLessThan(Date().timeIntervalSince(started), 20, "\(type(of: driver)) stopped it on the server")
            await driver.close()
        }
    }

    func testAStoppedRunSaysWhatTheServerDid() {
        XCTAssertEqual(DatabaseSession.stopped(.stopped), "Stopped on the server.")
        XCTAssertEqual(DatabaseSession.stopped(.endedWithConnection), "Stopped: the server ends the query when its connection closes.")
        XCTAssertTrue(KsqlDBDriver.stopsWhenClosed)
        XCTAssertFalse(SQLiteDriver.stopsWhenClosed)
        XCTAssertTrue(DatabaseSession.stopped(.unsupported).contains("may still be running on the server"))
        XCTAssertTrue(DatabaseSession.stopped(.notStopped("permission denied")).hasSuffix("permission denied"))
    }

    // MARK: DB-U7

    func testALostConnectionIsToldFromAStatementsOwnError() {
        XCTAssertTrue(DatabaseSession.isConnectionLost(DatabaseError.notConnected))
        XCTAssertTrue(DatabaseSession.isConnectionLost(DatabaseError.failed("serverClosedConnection: ioOnClosedChannel")))
        XCTAssertTrue(DatabaseSession.isConnectionLost(DatabaseError.failed("MySQL error: Connection closed.")))
        XCTAssertTrue(DatabaseSession.isConnectionLost(DatabaseError.failed("Redis closed the connection.")))
        XCTAssertTrue(DatabaseSession.isConnectionLost(DatabaseError.failed("terminating connection due to administrator command")))
        XCTAssertFalse(DatabaseSession.isConnectionLost(DatabaseError.failed("relation \"closed_orders\" does not exist")), "a statement's own error")
        XCTAssertFalse(DatabaseSession.isConnectionLost(DatabaseError.readOnly("DELETE")))
        XCTAssertEqual(DatabaseStatusDot.status(.failed(DatabaseSession.lostWords(DatabaseError.notConnected)))?.word, "Connection lost")
        XCTAssertEqual(DatabaseStatusDot.status(.failed("password authentication failed"))?.word, "Connection failed")
    }

    /// A driver closed under the session: a read is asked again on a new
    /// connection; a write is not, and the session says it was lost.
    func testALostConnectionRetriesAReadOnceAndNeverAWrite() async throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        var connection = DatabaseConnection(name: "Lost", kind: .sqlite)
        connection.filePath = file.deletingLastPathComponent().appendingPathComponent("lost.sqlite").path
        let session = DatabaseSession(connection, secrets: MemoryDatabaseSecrets())
        var answer: Result<QueryResult, Error>?
        await session.run(["CREATE TABLE t (x INTEGER)"], limit: 10) { _, outcome in answer = outcome }
        XCTAssertNotNil(try answer?.get())
        await session.closeDriverUnderneath()
        await session.run(["SELECT count(*) FROM t"], limit: 10) { _, outcome in answer = outcome }
        XCTAssertEqual(try answer?.get().rows, [["0"]], "a read is asked once more, on a new connection")
        XCTAssertTrue(session.isOpen)
        XCTAssertFalse(session.lost)

        await session.closeDriverUnderneath()
        await session.run(["INSERT INTO t VALUES (1)"], limit: 10) { _, outcome in answer = outcome }
        guard case .failure(let error)? = answer else { return XCTFail("a write on a lost connection isn't sent again") }
        XCTAssertTrue(error.localizedDescription.hasPrefix(DatabaseSession.lostPrefix), error.localizedDescription)
        XCTAssertTrue(session.lost)
        XCTAssertFalse(session.isOpen)
        await session.reconnect()
        XCTAssertTrue(session.isOpen)
        XCTAssertFalse(session.lost)
        await session.run(["SELECT count(*) FROM t"], limit: 10) { _, outcome in answer = outcome }
        XCTAssertEqual(try answer?.get().rows, [["0"]], "the write never ran")
        await session.close()
    }

    // MARK: DB-U6

    func testDuplicateCarriesEverySecretAndWritesNoneToTheFile() throws {
        let secrets = MemoryDatabaseSecrets()
        let store = DatabaseStore(file: file, secrets: secrets)
        var tunnelled = DatabaseConnection(name: "Prod", kind: .postgres)
        tunnelled.host = "db.internal"
        try store.save(tunnelled, password: "pg-secret", sshSecret: "ssh-key-passphrase")
        var bucket = DatabaseConnection(name: "Assets", kind: .s3)
        bucket.user = "AKIA"
        try store.save(bucket, password: "s3-secret")
        let model = DatabaseModel(store: store)

        let copy = try model.duplicate(tunnelled)
        XCTAssertEqual(copy.name, "Prod copy")
        XCTAssertNotEqual(copy.id, tunnelled.id)
        XCTAssertEqual(secrets.value(.password, for: copy.id), "pg-secret")
        XCTAssertEqual(secrets.value(.ssh, for: copy.id), "ssh-key-passphrase", "the tunnel's secret goes with it")
        let storage = try model.duplicate(bucket)
        XCTAssertEqual(secrets.value(.password, for: storage.id), "s3-secret", "a bucket store is duplicated too")
        XCTAssertEqual(store.connections.map(\.name), ["Prod", "Assets", "Prod copy", "Assets copy"])
        let written = try String(contentsOf: file, encoding: .utf8)
        for secret in ["pg-secret", "ssh-key-passphrase", "s3-secret"] { XCTAssertFalse(written.contains(secret), secret) }

        let actions = DatabaseActions(edit: { _, _ in }, delete: { _ in }, console: { _ in }, run: { _, _ in })
        XCTAssertTrue(
            RowMenuEntry.titles(DatabaseRowMenus.storageConnection(bucket, session: model.storage(bucket), model: model, actions: actions)).contains("Duplicate"),
            "a bucket store's menu has Duplicate")
    }

    // MARK: DB-U10

    func testASavedQuerysClickInsertsAndItsDeleteAsks() {
        let connection = DatabaseConnection(name: "Shop", kind: .postgres)
        let query = DatabaseModel.SavedQuery(connection: connection.id, name: "orders", text: "SELECT * FROM orders")
        let model = DatabaseModel(store: DatabaseStore(file: file, secrets: MemoryDatabaseSecrets()))
        var inserted: String?
        var actions = DatabaseActions(edit: { _, _ in }, delete: { _ in }, console: { _ in }, run: { _, _ in XCTFail("a click never runs it") })
        actions.insert = { _, sql in inserted = sql }
        let entries = DatabaseRowMenus.savedQuery(query, connection: connection, model: model, actions: actions)
        XCTAssertEqual(RowMenuEntry.titles(entries), ["Insert into Console", "Run", "Copy Query", "—", "Rename…", "Delete…"])
        if case .item(_, _, let action) = entries[0] { action() }
        XCTAssertEqual(inserted, "SELECT * FROM orders")
    }

    func testSavingUnderATakenNameSaysWhatItReplaces() {
        let id = UUID()
        let saved = [DatabaseModel.SavedQuery(connection: id, name: "orders", text: "SELECT 1")]
        XCTAssertEqual(SQLConsoleView.replaced("  orders ", among: saved)?.text, "SELECT 1", "trimmed, as save trims")
        XCTAssertNil(SQLConsoleView.replaced("Orders", among: saved), "names are compared as saved")
        XCTAssertNil(SQLConsoleView.replaced("  ", among: saved))
    }

    // MARK: DB-U13

    func testASavesFailureShowsWhatItRan() {
        XCTAssertEqual(EditBar.errorDetail("UNIQUE constraint failed", statements: nil), "UNIQUE constraint failed", "refused before anything ran")
        let detail = EditBar.errorDetail("UNIQUE constraint failed: orders.id", statements: #"INSERT INTO "orders" ("id") VALUES ('1');"#)
        XCTAssertTrue(detail.hasPrefix("UNIQUE constraint failed: orders.id"))
        XCTAssertTrue(detail.contains("none of them were kept"))
        XCTAssertTrue(detail.hasSuffix(#"INSERT INTO "orders" ("id") VALUES ('1');"#))
    }

    // MARK: DB-U5

    func testAServersURLIsSpreadOverTheFields() throws {
        let pg = try XCTUnwrap(ServerURL("postgres://ada:p%40ss@db.example.com:6543/shop?sslmode=verify-full"))
        XCTAssertEqual(pg.kind, .postgres)
        XCTAssertEqual(pg.host, "db.example.com")
        XCTAssertEqual(pg.port, 6543)
        XCTAssertEqual(pg.user, "ada")
        XCTAssertEqual(pg.password, "p@ss", "decoded once")
        XCTAssertEqual(pg.database, "shop")
        XCTAssertEqual(pg.sslMode, .verifyFull)
        XCTAssertEqual(ServerURL("postgresql://localhost/app")?.sslMode, nil, "no TLS word: the form's stays")
        XCTAssertEqual(ServerURL("postgresql://localhost/app")?.port, nil)

        let jdbc = try XCTUnwrap(ServerURL("jdbc:postgresql://pg.internal:5432/orders?user=svc&password=s3cret&ssl=true"))
        XCTAssertEqual(jdbc.user, "svc")
        XCTAssertEqual(jdbc.password, "s3cret")
        XCTAssertEqual(jdbc.sslMode, .require)

        let mysql = try XCTUnwrap(ServerURL("jdbc:mysql://mysql.local:3307/shop?useSSL=false"))
        XCTAssertEqual(mysql.kind, .mysql)
        XCTAssertEqual(mysql.sslMode, .disable)
        XCTAssertEqual(ServerURL("mysql://root@h/db?sslMode=VERIFY_IDENTITY")?.sslMode, .verifyFull)
        XCTAssertEqual(ServerURL("mariadb://root@h/db")?.kind, .mariadb)
        XCTAssertEqual(ServerURL("jdbc:redshift://cluster.redshift.amazonaws.com:5439/dev")?.kind, .redshift)

        let clickhouse = try XCTUnwrap(ServerURL("clickhouse://default@ch.local:9000/logs?secure=true"))
        XCTAssertEqual(clickhouse.port, 8123, "the native port is HTTP's")
        XCTAssertNotNil(clickhouse.note)
        XCTAssertEqual(clickhouse.sslMode, .verifyFull)

        XCTAssertNil(ServerURL("redis://localhost:6379"), "Redis's form has its own")
        XCTAssertNil(ServerURL("postgres:///nohost"))
        XCTAssertNil(ServerURL("not a url"))
    }

    // MARK: DB-U4

    func testNewConnectionsKindsAreGroupedAndTheEmptyPanelCountsThem() {
        let grouped = DatabaseKind.families.flatMap(\.kinds)
        XCTAssertEqual(Set(grouped), Set(DatabaseKind.allCases), "every kind is in a family")
        XCTAssertEqual(grouped.count, DatabaseKind.allCases.count, "and in one only")
        XCTAssertEqual(DatabaseKind.families.first?.family, .sql)
        XCTAssertEqual(DatabaseKind.families.last?.kinds, [.s3, .gcs])
        let sentence = DatabaseKind.emptySentence
        let more = DatabaseKind.allCases.filter { !$0.isStorage }.count - DatabaseKind.featured.count
        XCTAssertTrue(sentence.contains("and \(more) more kinds"), sentence)
        XCTAssertTrue(sentence.contains("Google Cloud Storage"), sentence)
        XCTAssertTrue(sentence.hasSuffix("Passwords and keys stay in your keychain."))
    }

    // MARK: DB-U12

    func testACellsChangeIsSaidBeyondItsTint() {
        XCTAssertNil(GridCell.word(.none))
        for marking in [GridCell.Marking.edited, .deleted, .added, .addedDefault] { XCTAssertNotNil(GridCell.word(marking)) }
        let cell = GridCell(identifier: NSUserInterfaceItemIdentifier("cell"))
        cell.show(.text("x"), marking: .deleted)
        XCTAssertEqual(cell.textField?.accessibilityLabel(), "Deleted on Save")
        cell.show(.text("x"), marking: .none)
        XCTAssertNotEqual(cell.textField?.accessibilityLabel(), "Deleted on Save", "a reused cell drops the last one's word")
    }

    // MARK: DB-U8

    func testInsertsAreQuotedByTheKindAndNumberedByTheColumnsType() {
        var result = QueryResult()
        result.columns = ["id", "zip code", "note"]
        result.types = ["int4", "text", "varchar"]
        result.rows = [["7", "007", "it's"], [nil, "1", nil]]
        XCTAssertEqual(
            SQLConsoleView.fileText(result, format: .insert, table: "shop.orders", kind: .postgres),
            """
            INSERT INTO "shop"."orders" ("id", "zip code", "note") VALUES (7, '007', 'it''s');
            INSERT INTO "shop"."orders" ("id", "zip code", "note") VALUES (NULL, '1', NULL);
            """)
        XCTAssertTrue(SQLConsoleView.fileText(result, format: .insert, table: "orders", kind: .mysql).hasPrefix("INSERT INTO `orders` (`id`, `zip code`, `note`)"))
        for numeric in ["INTEGER", "bigint", "Nullable(Int64)", "Decimal(18, 4)", "NUMERIC(10,2)", "FLOAT64", "double precision", "int unsigned"] {
            XCTAssertTrue(ResultExport.isNumeric(numeric), numeric)
        }
        for text in ["text", "VARCHAR(20)", "uuid", "", "date", "Nullable(String)"] { XCTAssertFalse(ResultExport.isNumeric(text), text) }
    }

    func testACutResultsSaveSaysItIsTheFirstRows() {
        var result = QueryResult()
        result.columns = ["n"]
        result.rows = [["1"], ["2"]]
        XCTAssertEqual(SQLConsoleView.saveTitle(.csv, result: result), "Save as CSV…")
        result.truncated = true
        XCTAssertEqual(SQLConsoleView.saveTitle(.csv, result: result), "Save the First 2 Rows as CSV…")
    }

    func testSaveAllRowsReadsPastTheGridsLimitAndNeverRunsAWriteAgain() async throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        var connection = DatabaseConnection(name: "All", kind: .sqlite)
        connection.filePath = file.deletingLastPathComponent().appendingPathComponent("all.sqlite").path
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        try store.save(connection)
        let model = DatabaseModel(store: store)
        let consoleFile = file.deletingLastPathComponent().appendingPathComponent("all.sql")
        model.attach(consoleFile, to: connection.id)
        defer { model.attach(consoleFile, to: nil) }
        let console = SQLConsole(file: consoleFile, model: model)
        let session = try XCTUnwrap(console.session)
        await session.run(["CREATE TABLE n (x INTEGER)", "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 300) INSERT INTO n SELECT x FROM c"], limit: 10) { _, _ in }
        let all = try await console.allRows(of: "SELECT x FROM n")
        XCTAssertEqual(all.rows.count, 300)
        XCTAssertFalse(all.truncated)
        do {
            _ = try await console.allRows(of: "DELETE FROM n")
            XCTFail("a write is never run again")
        } catch {}
        let count = try await console.allRows(of: "SELECT count(*) FROM n")
        XCTAssertEqual(count.rows, [["300"]])
        await session.close()
    }

    // MARK: DB-U11

    func testTheFilterMatchesConnectionsAndSavedQueriesAndReadsNothing() throws {
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        let shop = DatabaseConnection(name: "Shop", kind: .postgres)
        let logs = DatabaseConnection(name: "Logs", kind: .postgres)
        try store.save(shop, password: nil)
        try store.save(logs, password: nil)
        let model = DatabaseModel(store: store)
        for query in model.saved { model.remove(query) }
        defer { for query in model.saved { model.remove(query) } }
        model.save("weekly revenue", text: "SELECT 1", on: shop.id)
        model.save("orders", text: "SELECT 2", on: shop.id)

        model.filter = "revenue"
        XCTAssertTrue(model.shows(shop), "a saved query's name shows its connection")
        XCTAssertFalse(model.shows(logs))
        XCTAssertTrue(model.isOpen(shop.id.uuidString) && model.isOpen("\(shop.id.uuidString)/saved"), "opened to show it")
        XCTAssertEqual(model.shownSaved(shop).map(\.name), ["weekly revenue"])
        XCTAssertEqual(model.keyRows().map(\.key).last, DatabaseModel.savedQueryKey(model.saved(for: shop.id).first { $0.name == "weekly revenue" }!))
        XCTAssertTrue(model.sessions.isEmpty, "no connection was opened to search it")

        model.filter = "logs"
        XCTAssertTrue(model.shows(logs) && !model.shows(shop))
        model.filter = "shop"
        XCTAssertEqual(model.shownSaved(shop).count, 2, "its own name matching: all its queries")
        model.filter = ""
        XCTAssertTrue(model.revealed.isEmpty)
        XCTAssertTrue(model.shows(shop) && model.shows(logs))
        XCTAssertEqual(DatabaseModel.folderName("a/b/"), "b")
    }

    // MARK: DB-U14

    func testATransferRunsUntilItIsDoneFailedOrCancelled() {
        var transfer = StorageSession.Transfer(name: "a.csv", direction: .down, file: URL(fileURLWithPath: "/tmp/a.csv"))
        XCTAssertTrue(transfer.running)
        transfer.cancelled = true
        XCTAssertFalse(transfer.running, "cancelled")
        transfer.cancelled = false
        transfer.error = "403"
        XCTAssertFalse(transfer.running, "failed")
        transfer.error = nil
        transfer.done = true
        XCTAssertFalse(transfer.running, "done")
    }

    func testACancelledTransfersTaskCancelsItsURLSessionTask() async throws {
        let box = StorageTaskBox()
        box.cancel()
        let task = URLSession.shared.dataTask(with: URL(string: "http://127.0.0.1:9/never")!)
        box.hold(task, observing: nil)
        XCTAssertTrue([.canceling, .completed].contains(task.state), "cancelled before it was held: cancelled as it is")
        box.done()
    }

    // MARK: DB-U9

    func testTheHistoryIsKeptAConnectionAtATimeAndSearched() {
        let busy = UUID()
        let quiet = UUID()
        var items = [DatabaseModel.HistoryItem(connection: quiet, sql: "SELECT 'quiet'", date: Date(), rows: 1, error: nil)]
        items =
            (0..<(DatabaseModel.historyPerConnection + 20)).map {
                DatabaseModel.HistoryItem(connection: busy, sql: "SELECT \($0)", date: Date(), rows: 1, error: nil)
            } + items
        let kept = DatabaseModel.capped(items)
        XCTAssertEqual(kept.filter { $0.connection == busy }.count, DatabaseModel.historyPerConnection)
        XCTAssertEqual(kept.filter { $0.connection == quiet }.count, 1, "a busy connection never pushes out another's")
        XCTAssertEqual(kept.first?.sql, "SELECT 0", "the newest kept")

        let item = DatabaseModel.HistoryItem(connection: busy, sql: "DELETE FROM t", date: Date(), rows: nil, error: "permission denied", agent: "Claude Code in “api”")
        XCTAssertEqual(DatabaseHistoryText.outcome(item), "Failed: permission denied")
        XCTAssertEqual(DatabaseHistoryText.who(item), "Claude Code in “api”")
        XCTAssertEqual(DatabaseHistoryText.who(items[0]), "You")
        XCTAssertEqual(DatabaseHistoryText.outcome(items[0]), "1 row")
        let now = Date()
        XCTAssertEqual(DatabaseHistoryText.when(now.addingTimeInterval(-20), now: now), "just now")
        XCTAssertEqual(DatabaseHistoryText.when(now.addingTimeInterval(-600), now: now), "10 min ago")
        XCTAssertEqual(DatabaseHistoryText.when(now.addingTimeInterval(-7300), now: now), "2 h ago")
    }

    func testAHistorySearchMatchesEveryWord() throws {
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        let connection = DatabaseConnection(name: "H", kind: .sqlite)
        try store.save(connection)
        let model = DatabaseModel(store: store)
        model.record("SELECT * FROM orders WHERE id = 1", on: connection.id, rows: 1, error: nil)
        model.record("DELETE FROM orders", on: connection.id, rows: nil, error: "readonly database", by: "Codex in “shop”")
        XCTAssertEqual(model.history(for: connection.id, matching: "orders readonly").map(\.sql), ["DELETE FROM orders"], "every word, its error too")
        XCTAssertEqual(model.history(for: connection.id, matching: "codex").first?.agent, "Codex in “shop”", "who ran it is searched")
        XCTAssertEqual(model.history(for: connection.id).count, 2)
        XCTAssertTrue(model.history(for: UUID()).isEmpty)
    }

    func testTheConsolesCommandsAreBindableAndUnbound() {
        for id in ["database.runAll", "database.nextResult", "database.previousResult", "database.focusResults"] {
            let command = KeyCommands.byID[id]
            XCTAssertEqual(command?.editor, true, id)
            XCTAssertNil(command?.defaultKey, "\(id) is bound by the person, never by default")
        }
    }
}
