import XCTest

@testable import OvertermDatabase

/// A result's way along its foreign keys (DB-N4).
final class ResultRelationsTests: XCTestCase {
    func testAReferenceIsReadAsItsTableAndColumn() {
        XCTAssertEqual(ResultRelations.target("users(id)"), .init(schema: nil, table: "users", column: "id"))
        XCTAssertEqual(ResultRelations.target("billing.\"Odd.Name\"(account_id)"), .init(schema: "billing", table: "Odd.Name", column: "account_id"))
        XCTAssertEqual(ResultRelations.target("users(its primary key)"), .init(schema: nil, table: "users", column: nil), "SQLite's: the other table's key")
        XCTAssertNil(ResultRelations.target("pairs(a, b)"), "a key over two columns isn't followed")
    }

    func testTheReferencedRowAndTheRowsReferencingThisAreReads() {
        let relations = ResultRelations(
            parents: ["user_id": .init(schema: "public", table: "users", column: "id")],
            children: [.init(schema: "public", table: "order_items", column: "order_id", referenced: "id")], dialect: .postgres)
        XCTAssertEqual(relations.referencedRow(column: "user_id", value: "42"), "SELECT * FROM \"public\".\"users\" WHERE \"id\" = '42' LIMIT 1")
        XCTAssertEqual(
            relations.referencedRow(column: "user_id", value: "NULL"), "SELECT * FROM \"public\".\"users\" WHERE \"id\" = 'NULL' LIMIT 1",
            "a cell that says NULL is the string")
        XCTAssertNil(relations.referencedRow(column: "user_id", value: nil), "NULL points nowhere")
        XCTAssertNil(relations.referencedRow(column: "note", value: "x"))
        XCTAssertEqual(
            relations.referencingRows(relations.children[0], value: "o'1"),
            "SELECT * FROM \"public\".\"order_items\" WHERE \"order_id\" = 'o''1' LIMIT 100", "a value that isn't a number is a string literal")
        XCTAssertEqual(relations.children[0].title, "order_items.order_id")
    }

    func testTheTablesPointingAtOneAreRead() {
        let answer = QueryResult(columns: ["schema", "table", "column", "to"], rows: [[nil, "order_items", "order_id", nil], ["s", "payments", "order", "code"]])
        XCTAssertEqual(
            ResultRelations.children(answer, primaryKey: "id"),
            [.init(schema: nil, table: "order_items", column: "order_id", referenced: "id"), .init(schema: "s", table: "payments", column: "order", referenced: "code")])
        XCTAssertNotNil(ResultRelations.childrenQuery(kind: .postgres, schema: "public", table: "orders"))
        XCTAssertTrue(ResultRelations.childrenQuery(kind: .mysql, schema: "shop", table: "orders")?.contains("REFERENCED_TABLE_NAME = 'orders'") == true)
        XCTAssertNil(ResultRelations.childrenQuery(kind: .redis, schema: "db0", table: "x"))
    }
}
