import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// Where a server says a statement failed, as UTF-16 offsets of what was
/// sent, then of what is written, then of the console's text.
final class SQLErrorPlaceTests: XCTestCase {
    private func text(_ range: NSRange?, in sql: String) -> String? { range.map { (sql as NSString).substring(with: $0) } }
    private func at(_ range: NSRange?) -> Int? { range?.location }

    // MARK: PostgreSQL

    func testPostgresCountsCharacters() {
        XCTAssertEqual(text(SQLErrorPlace.postgres(position: "8", in: "SELECT nope FROM t"), in: "SELECT nope FROM t"), "nope")
        // An emoji is one character to PostgreSQL, two UTF-16 units; é one of each.
        let sql = "SELECT 'é👩‍🚀', nope FROM t"
        let position = sql.unicodeScalars.distance(from: sql.unicodeScalars.startIndex, to: sql.range(of: "nope")!.lowerBound) + 1
        XCTAssertEqual(text(SQLErrorPlace.postgres(position: "\(position)", in: sql), in: sql), "nope")
        // CRLF is two characters, though one of Swift's.
        let windows = "SELECT 1,\r\n\r\n  nope"
        XCTAssertEqual(text(SQLErrorPlace.postgres(position: "16", in: windows), in: windows), "nope")
    }

    func testPostgresAtTheEndMarksTheLastWord() {
        let sql = "SELECT * FROM \n"
        XCTAssertEqual(text(SQLErrorPlace.postgres(position: "\(sql.count + 1)", in: sql), in: sql), "FROM")
        XCTAssertEqual(text(SQLErrorPlace.postgres(position: "10", in: "SELECT (1"), in: "SELECT (1"), "1")
    }

    func testPostgresSaysNothingOrNonsense() {
        for position in [nil, "", "0", "-3", "x", "99"] { XCTAssertNil(SQLErrorPlace.postgres(position: position, in: "SELECT 1"), position ?? "nil") }
        XCTAssertNil(SQLErrorPlace.postgres(position: "1", in: "  \n"))
    }

    func testAQuotedNameIsMarkedWhole() {
        let sql = #"SELECT * FROM "no such" WHERE 1"#
        XCTAssertEqual(text(SQLErrorPlace.postgres(position: "15", in: sql), in: sql), #""no such""#)
    }

    // MARK: SQLite

    func testSQLiteCountsBytes() {
        let sql = "SELECT 'ığ👍', nope FROM t"
        let offset = sql.utf8.distance(from: sql.utf8.startIndex, to: sql.range(of: "nope")!.lowerBound)
        XCTAssertEqual(text(SQLErrorPlace.sqlite(offset: offset, message: "no such column: nope", in: sql), in: sql), "nope")
        XCTAssertNil(SQLErrorPlace.sqlite(offset: -1, message: "incomplete input", in: sql), "it can't say")
        XCTAssertNil(SQLErrorPlace.sqlite(offset: 9, message: "x", in: sql), "inside a letter")
        XCTAssertNil(SQLErrorPlace.sqlite(offset: 7, message: "no such column: elsewhere", in: "SELECT total FROM v"), "a view's own text's offset")
    }

    /// The library itself, each error through the driver.
    func testSQLiteSaysWhere() async throws {
        var connection = DatabaseConnection(name: "m", kind: .sqlite)
        connection.filePath = ":memory:"
        let driver = SQLiteDriver(connection)
        try await driver.connect()
        _ = try await driver.execute("CREATE TABLE orders (id INTEGER, note TEXT)", limit: 1)
        for (sql, word) in [
            ("SELECT id,\r\n 'şğ👍', nope\r\nFROM orders", "nope"),
            ("SELECT * FORM orders", "FORM"),
            ("SELECT 'ı' FROM orders o WHERE o.nope = 1", "o"),
            ("SELECT nofunc(id) FROM orders", "nofunc"),
        ] {
            let place = await place(of: sql, on: driver)
            XCTAssertEqual(text(place, in: sql), word, sql)
        }
        // A view whose table went: its text isn't this statement.
        _ = try await driver.execute("CREATE VIEW v AS SELECT id AS total, note FROM orders", limit: 1)
        _ = try await driver.execute("ALTER TABLE orders RENAME TO gone", limit: 1)
        _ = try? await driver.execute("DROP VIEW v", limit: 1)
        await driver.close()
    }

    private func place(of sql: String, on driver: any DatabaseDriver) async -> NSRange? {
        do {
            _ = try await driver.execute(sql, limit: 10)
            XCTFail("it ran: \(sql)")
        } catch DatabaseError.failed(let message, let at) {
            print("said:", message.debugDescription, at.map(NSStringFromRange) ?? "-")
            return at
        } catch {
            XCTFail("\(error)")
        }
        return nil
    }

    // MARK: MySQL

    private func mysql(_ near: String, _ line: Int) -> String {
        "You have an error in your SQL syntax; check the manual that corresponds to your MySQL server version for the right syntax to use near '\(near)' at line \(line)"
    }

    func testMySQLsRestOfTheStatement() {
        let sql = "SELECT 'it''s é👍',\n  id\nFORM orders WHERE note = 'x'"
        XCTAssertEqual(text(SQLErrorPlace.mysql(message: mysql("orders WHERE note = 'x'", 3), in: sql), in: sql), "orders")
        XCTAssertEqual(text(SQLErrorPlace.mysql(message: mysql("", 3), in: sql), in: sql), "'", "nothing left: the end")
        let windows = sql.replacingOccurrences(of: "\n", with: "\r\n")
        XCTAssertEqual(text(SQLErrorPlace.mysql(message: mysql("orders WHERE note = 'x'", 3), in: windows), in: windows), "orders")
    }

    func testMySQLCutAt80() {
        let tail = "orders WHERE " + (0..<20).map { "id = \($0)" }.joined(separator: " OR ")
        let sql = "SELECT id\nFORM \(tail)"
        XCTAssertEqual(text(SQLErrorPlace.mysql(message: mysql(String(tail.prefix(80)), 2), in: sql), in: sql), "orders")
        // The same text twice on the line: only the line is certain.
        let twice = "SELECT 1\nx y, x y, z"
        XCTAssertEqual(text(SQLErrorPlace.mysql(message: mysql("x y", 2), in: twice), in: twice), "x y, x y, z")
        // Not in the statement at all: the line alone.
        XCTAssertEqual(text(SQLErrorPlace.mysql(message: mysql("other", 2), in: twice), in: twice), "x y, x y, z")
        XCTAssertNil(SQLErrorPlace.mysql(message: mysql("other", 9), in: twice), "no such line")
    }

    func testMySQLWithNoPlace() {
        XCTAssertNil(SQLErrorPlace.mysql(message: "Unknown column 'nope' in 'field list'", in: "SELECT nope"))
        XCTAssertNil(SQLErrorPlace.mysql(message: "Table 'shop.nope' doesn't exist", in: "SELECT * FROM nope"))
    }

    // MARK: ClickHouse, BigQuery

    func testClickHouse() {
        let sql = "SELECT 'é', 1 FORM t"
        let byte = sql.utf8.distance(from: sql.utf8.startIndex, to: sql.range(of: "FORM")!.lowerBound) + 1
        let said = "Syntax error: failed at position \(byte) ('FORM') (line 1, col \(byte)): FORM t. Expected one of: token, Comma, FROM"
        XCTAssertEqual(text(SQLErrorPlace.clickhouse(message: said, in: sql), in: sql), "FORM")
        XCTAssertEqual(text(SQLErrorPlace.clickhouse(message: "Syntax error: failed at position \(byte): FORM t.", in: sql), in: sql), "FORM")
        XCTAssertNil(SQLErrorPlace.clickhouse(message: said.replacingOccurrences(of: "'FORM'", with: "'WHERE'"), in: sql), "another text's place")
        XCTAssertEqual(text(SQLErrorPlace.clickhouse(message: "Syntax error: failed at position 9 (end of query): .", in: "SELECT  "), in: "SELECT  "), "SELECT")
        XCTAssertNil(SQLErrorPlace.clickhouse(message: "Unknown expression identifier `nope` in scope SELECT nope", in: "SELECT nope"))
    }

    func testBigQuery() {
        let sql = "SELECT '👍é',\n\tnope\nFROM t"
        XCTAssertEqual(text(SQLErrorPlace.bigquery(message: "Unrecognized name: nope at [2:9]", in: sql), in: sql), "nope")
        XCTAssertEqual(text(SQLErrorPlace.bigquery(message: "Syntax error: Unexpected string at [1:8]", in: sql), in: sql), "'👍é'")
        XCTAssertNil(SQLErrorPlace.bigquery(message: "Unrecognized name: nope at [2:3]", in: sql), "inside a tab")
        XCTAssertNil(SQLErrorPlace.bigquery(message: "Unrecognized name: nope at [7:1]", in: sql))
        XCTAssertNil(SQLErrorPlace.bigquery(message: "Invalid view v: Unrecognized name: nope at [1:8]", in: sql), "the view's own text")
        XCTAssertNil(SQLErrorPlace.bigquery(message: "Table \"t\" must be qualified with a dataset", in: sql))
    }

    // MARK: DuckDB

    func testDuckDBSaysWhere() async throws {
        var connection = DatabaseConnection(name: "m", kind: .duckdb)
        connection.filePath = DuckDBDriver.memory
        let driver = DuckDBDriver(connection)
        try await driver.connect()
        _ = try await driver.execute("CREATE TABLE orders (id INTEGER, note TEXT)", limit: 1)
        _ = try await driver.execute("INSERT INTO orders VALUES (1, 'abc')", limit: 1)
        let long = "SELECT " + (0..<60).map { "id + \($0) AS c\($0)" }.joined(separator: ", ") + ", nope, " + (60..<90).map { "id + \($0) AS c\($0)" }.joined(separator: ", ") + " FROM orders"
        for (sql, word) in [
            ("SELECT id,\n  nope\nFROM orders", "nope"),
            ("SELECT id,\r\n  nope\r\nFROM orders", "nope"),
            ("SELECT * FORM orders", "orders"),
            (long, "nope"),
            // After a letter that isn't ASCII only the line is certain.
            ("SELECT 1,\n  'é👍', nope\nFROM orders", "'é👍', nope"),
            // Fails as it runs, inside the wrapper the rows are read through.
            ("  SELECT id,\n  CAST(note AS INTEGER) FROM orders;", "CAST"),
        ] {
            let place = await place(of: sql, on: driver)
            XCTAssertEqual(text(place, in: sql), word, sql)
        }
        await driver.close()
    }

    func testDuckDBsWrapperIsTakenOff() {
        let statement = "\n SELECT nope;"
        let wrapped = DuckDBOps.asText(statement, limit: 5)
        let place = (wrapped as NSString).range(of: "nope")
        XCTAssertEqual(text(DuckDBOps.unwrapped(place, statement: statement), in: statement), "nope")
        XCTAssertNil(DuckDBOps.unwrapped(NSRange(location: 0, length: 6), statement: statement), "the wrapper's own SELECT")
        XCTAssertNil(DuckDBOps.unwrapped((wrapped as NSString).range(of: "LIMIT"), statement: statement))
    }

    // MARK: Parameters

    func testAPlaceIsMappedBackOverParameters() throws {
        let written = "SELECT :first, ':no', :second::int, nope, :first"
        let values = ["first": "it's 👍", "second": "NULL"]
        let sent = try XCTUnwrap(SQLParameters.filled([written], values: values, kind: .postgres)?.first)
        func back(_ word: String) -> String? {
            text(SQLErrorPlace.written((sent as NSString).range(of: word), statement: written, values: values, dialect: .postgres, sent: sent), in: written)
        }
        XCTAssertEqual(back("nope"), "nope")
        XCTAssertEqual(back("'it''s 👍'"), ":first", "a value's place is its :name")
        XCTAssertEqual(back("s 👍"), ":first", "and so is one inside it")
        XCTAssertEqual(back("NULL"), ":second")
        XCTAssertEqual(back("int"), "int")
        let last = (sent as NSString).range(of: "'it''s 👍'", options: .backwards)
        XCTAssertEqual(
            SQLErrorPlace.written(last, statement: written, values: values, dialect: .postgres, sent: sent)?.location, (written as NSString).range(of: ":first", options: .backwards).location)
        XCTAssertNil(SQLErrorPlace.written(last, statement: written, values: ["first": "x", "second": "1"], dialect: .postgres, sent: sent), "other values than were sent")
        XCTAssertNil(SQLErrorPlace.written(last, statement: written, values: [:], dialect: .postgres, sent: sent))
    }

    // MARK: The text it is in

    func testMarksMoveWithTheTextAndGoWithTheirStatement() {
        let first = "SELECT 1;"
        let second = "SELECT nope;"
        var places = ConsolePlaces()
        let (a, b) = (UUID(), UUID())
        places.add(a, at: 0, text: first)
        places.add(b, at: 10, text: second)
        places.fail(b, at: NSRange(location: 7, length: 4), message: "no such column: nope")
        XCTAssertEqual(places.errors.map(\.range), [NSRange(location: 17, length: 4)])
        // Three characters in the first: it goes, the second moves.
        places.edited(at: 7, oldLength: 1, newLength: 4)
        XCTAssertNil(places.places[a])
        XCTAssertEqual(places.errors.map(\.range), [NSRange(location: 20, length: 4)])
        // After it, and past its semicolon: nothing changes.
        places.edited(at: 25, oldLength: 0, newLength: 9)
        XCTAssertEqual(places.errors.map(\.range), [NSRange(location: 20, length: 4)])
        // Anywhere in it, even off the marked word: gone.
        places.edited(at: 14, oldLength: 0, newLength: 1)
        XCTAssertTrue(places.errors.isEmpty)
    }

    func testWhatIsWrittenAgainstAStatementIsPartOfIt() {
        for (at, stays) in [(3, false), (7, false), (8, true)] {
            var places = ConsolePlaces()
            let id = UUID()
            places.add(id, at: 3, text: "nope")
            places.fail(id, at: NSRange(location: 0, length: 4), message: "x")
            places.edited(at: at, oldLength: 0, newLength: 1)
            XCTAssertEqual(!places.errors.isEmpty, stays, "typed at \(at)")
        }
        // The line before deleted: the statement is as it was.
        var places = ConsolePlaces()
        let id = UUID()
        places.add(id, at: 3, text: "nope")
        places.fail(id, at: NSRange(location: 0, length: 4), message: "x")
        places.edited(at: 0, oldLength: 3, newLength: 0)
        XCTAssertEqual(places.errors.first?.range.location, 0)
    }

    func testAStatementRunAgainLosesItsMark() {
        var places = ConsolePlaces()
        let id = UUID()
        places.add(id, at: 5, text: "nope")
        places.fail(id, at: NSRange(location: 0, length: 4), message: "x")
        places.add(UUID(), at: 5, text: "nope")
        XCTAssertTrue(places.errors.isEmpty)
        // A place past the statement is no place.
        let other = UUID()
        places.add(other, at: 20, text: "abc")
        places.fail(other, at: NSRange(location: 2, length: 4), message: "x")
        XCTAssertNil(places.places[other])
    }
}

/// The console carries it: its runs, their places, what makes one go.
@MainActor
final class SQLConsoleErrorTests: XCTestCase {
    private func console(_ kind: DatabaseKind = .sqlite) async throws -> SQLConsole {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        let store = DatabaseStore(file: folder.appendingPathComponent("connections.json"), secrets: MemoryDatabaseSecrets())
        var connection = DatabaseConnection(name: "Shop", kind: kind)
        connection.filePath = ":memory:"
        try store.save(connection)
        let console = SQLConsole(file: folder.appendingPathComponent("a.sql"), model: DatabaseModel(store: store))
        console.use(connection)
        await console.session?.open()
        return console
    }

    private func settle(_ console: SQLConsole) async {
        for _ in 0..<500 where console.isRunning || console.runs.contains(where: \.running) { try? await Task.sleep(for: .milliseconds(10)) }
    }

    func testAFailedStatementIsMarkedWhereItIsInTheText() async throws {
        let console = try await console()
        var told = 0
        console.placesChanged = { told += 1 }
        let text = "SELECT 1;\r\nSELECT 'ş', nope;\nSELECT 2;"
        let ranges = SQLText.statements(in: text)
        console.run(ranges.map { (text as NSString).substring(with: $0) }, at: ranges.map(\.location))
        await settle(console)
        let run = try XCTUnwrap(console.current)
        XCTAssertNotNil(run.error)
        XCTAssertEqual(console.errorRange(of: run).map { (text as NSString).substring(with: $0) }, "nope")
        XCTAssertEqual(console.places.places.count, 1, "only what failed is followed")
        XCTAssertEqual(told, 1)
        // Run again as it was: marked again, once.
        console.run([(text as NSString).substring(with: ranges[1])], at: [ranges[1].location])
        await settle(console)
        XCTAssertEqual(console.places.errors.count, 1)
        // Its tab closed: the mark with it.
        console.close(try XCTUnwrap(console.current))
        XCTAssertTrue(console.places.errors.isEmpty)
    }

    func testAParameterFilledInDoesntMoveTheMark() async throws {
        let console = try await console()
        console.askParameters = { _, _ in ["name": "a long 'value' 👍"] }
        let statement = "SELECT :name, nope"
        console.run([statement], at: [40])
        for _ in 0..<500 where console.current?.error == nil { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(console.current.flatMap(console.errorRange), NSRange(location: 40 + 14, length: 4))
    }

    func testEditedBeforeTheServerAnsweredItIsNotMarked() async throws {
        let console = try await console()
        console.askParameters = { [weak console] _, _ in
            console?.textEdited(at: 3, oldLength: 0, newLength: 1)
            return ["name": "x"]
        }
        console.run(["SELECT :name, nope"], at: [0])
        for _ in 0..<500 where console.current?.error == nil { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertNil(console.current.flatMap(console.errorRange))
        XCTAssertTrue(console.places.places.isEmpty)
    }

    /// What F12 says at the caret is a line or two wide enough to read.
    func testWhatIsSaidIsShownWhole() throws {
        let words = "No table “nowhere_at_all” in this connection's schemas."
        let popover = EditorHover.popover(text: words, problems: [], theme: EditorTheme(dark: true, background: .black), font: .systemFont(ofSize: 13))
        let needed = (words as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: 12)])
        XCTAssertGreaterThan(popover.contentSize.width, needed.width)
        XCTAssertGreaterThan(popover.contentSize.height, needed.height)
        let text = try XCTUnwrap((popover.contentViewController?.view as? NSScrollView)?.documentView as? NSTextView)
        text.layoutManager?.ensureLayout(for: try XCTUnwrap(text.textContainer))
        print("said:", popover.contentSize, text.frame, text.layoutManager?.usedRect(for: text.textContainer!) ?? .zero)
        XCTAssertLessThan(text.layoutManager?.usedRect(for: text.textContainer!).height ?? 99, 24, "one line")
    }
}
