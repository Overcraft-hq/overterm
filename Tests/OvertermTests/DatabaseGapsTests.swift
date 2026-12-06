import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// The database client's gaps (Overcraft-hq/issue-tracker#105), each held
/// by a check. Pure: no server is reached.
@MainActor
final class DatabaseGapsTests: XCTestCase {
    // MARK: DB-G2

    func testProductionIsSuggestedByWhatAConnectionNames() {
        for name in ["orders-prod", "orders_prd", "prod", "db.prod2.example.com", "admin@live", "Orders-Production"] {
            XCTAssertTrue(DatabaseClassifier.looksProduction(name), name)
        }
        for name in ["product-api", "delivery", "liveness", "orders-local", "", "reproduce"] {
            XCTAssertFalse(DatabaseClassifier.looksProduction(name), name)
        }
        var local = DatabaseConnection(name: "orders-local", kind: .postgres)
        XCTAssertFalse(local.isProduction)
        local.host = "orders.prod.internal"
        XCTAssertEqual(DatabaseClassifier.suggestion(for: local), "its host")
        XCTAssertTrue(local.isProduction)
        var bucket = DatabaseConnection(name: "assets", kind: .s3)
        bucket.database = "assets-prod"
        XCTAssertEqual(DatabaseClassifier.suggestion(for: bucket), "its bucket")
    }

    func testProductionIsOnlyRaisedByHand() {
        var connection = DatabaseConnection(name: "orders", kind: .mysql)
        XCTAssertFalse(connection.isProduction)
        connection.markedProduction = true
        XCTAssertTrue(connection.isProduction, "raised by hand")
        var named = DatabaseConnection(name: "orders-prod", kind: .mysql)
        named.markedProduction = false
        XCTAssertTrue(named.isProduction, "a production name isn't lowered by the switch")
    }

    func testAnOlderFileOpensAndTheMarkIsKept() throws {
        let old = #"{"id":"\#(UUID().uuidString)","name":"orders","kind":"postgres"}"#
        let decoded = try JSONDecoder().decode(DatabaseConnection.self, from: Data(old.utf8))
        XCTAssertFalse(decoded.markedProduction)
        var marked = decoded
        marked.markedProduction = true
        let again = try JSONDecoder().decode(DatabaseConnection.self, from: JSONEncoder().encode(marked))
        XCTAssertTrue(again.markedProduction)
    }

    func testAProductionWriteIsAskedWithItsNameTyped() {
        var connection = DatabaseConnection(name: "orders", kind: .postgres)
        let plain = SQLConsole.destructiveQuestion("DROP TABLE t", why: "Drops it.", on: connection)
        XCTAssertNil(plain.typedName)
        XCTAssertFalse(plain.production)
        XCTAssertTrue(DatabaseProduction.accepts("", for: plain))
        XCTAssertFalse(DatabaseProduction.accepts(nil, for: plain), "a cancel")

        connection.markedProduction = true
        let asked = SQLConsole.destructiveQuestion("DROP TABLE t", why: "Drops it.", on: connection)
        XCTAssertEqual(asked.typedName, "orders")
        XCTAssertTrue(asked.production)
        XCTAssertTrue(asked.destroys)
        XCTAssertTrue(asked.scope?.hasPrefix(WriteConfirmation.productionMark + "orders") == true, asked.scope ?? "")
        XCTAssertFalse(DatabaseProduction.accepts("", for: asked))
        XCTAssertFalse(DatabaseProduction.accepts("order", for: asked))
        XCTAssertTrue(DatabaseProduction.accepts(" orders ", for: asked))

        // A write that already asks a name keeps that one.
        let named = SQLConsole.namedQuestion("DELETE TOPIC t", name: "t", why: nil, on: connection)
        XCTAssertEqual(named.typedName, "t")
        XCTAssertTrue(named.production)
    }
}
