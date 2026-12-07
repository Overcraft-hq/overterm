import XCTest

@testable import OvertermDatabase

/// Two connections' schemas side by side (DB-N3).
final class SchemaCompareTests: XCTestCase {
    private typealias C = SchemaCompare.Column

    func testTablesColumnsIndexesAndKeysAreCompared() {
        let left = SchemaCompare.Snapshot(
            label: "local · public",
            tables: [
                "users": .init(
                    columns: ["id": C(type: "integer", nullable: false), "email": C(type: "text", nullable: true)], order: ["id", "email"],
                    indexes: ["users_pkey": "(id) primary"], references: [:]),
                "orders": .init(columns: ["id": C(type: "int8", nullable: false)], order: ["id"], indexes: [:], references: [:]),
                "old": .init(),
            ])
        let right = SchemaCompare.Snapshot(
            label: "staging · public",
            tables: [
                "users": .init(
                    columns: ["id": C(type: "int4", nullable: false), "email": C(type: "text", nullable: false), "name": C(type: "text", nullable: true)],
                    order: ["id", "email", "name"], indexes: ["users_pkey": "(id) primary", "users_email": "(email) unique"], references: [:]),
                "orders": .init(
                    columns: ["id": C(type: "int8", nullable: false), "user_id": C(type: "int8", nullable: true)], order: ["id", "user_id"], indexes: [:],
                    references: ["user_id": "users(id)"]),
                "new": .init(),
            ])
        let diff = SchemaCompare.compare(left, right)
        XCTAssertEqual(diff.onlyLeft, ["old"])
        XCTAssertEqual(diff.onlyRight, ["new"])
        let users = diff.changed.first { $0.table == "users" }?.changes
        XCTAssertEqual(
            users,
            [
                .init(kind: .column, name: "email", left: "text", right: "text NOT NULL"),
                .init(kind: .column, name: "name", left: nil, right: "text"),
                .init(kind: .index, name: "users_email", left: nil, right: "(email) unique"),
            ], "integer and int4 are one type")
        let orders = diff.changed.first { $0.table == "orders" }?.changes
        XCTAssertEqual(orders?.map(\.kind), [.column, .key])
        XCTAssertTrue(SchemaCompare.text(diff, left: left.label, right: right.label).contains("Column email: text → text NOT NULL"))
    }

    func testTheSameSchemaSaysSo() {
        let snapshot = SchemaCompare.Snapshot(label: "a", tables: ["t": .init(columns: ["a": C(type: "TEXT", nullable: true)], order: ["a"])])
        let diff = SchemaCompare.compare(snapshot, snapshot)
        XCTAssertTrue(diff.isEmpty)
        XCTAssertEqual(diff.same, 1)
        XCTAssertEqual(SchemaCompare.normalized("character varying(20)"), "varchar(20)")
    }
}
