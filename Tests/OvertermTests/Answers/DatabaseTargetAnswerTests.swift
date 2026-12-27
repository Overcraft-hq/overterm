import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// F12 in a console — the table a name in a statement stands for — for the
/// Rust side (`SharedAnswers`, docs/rust-answers.md). `‸` marks the caret.
final class DatabaseTargetAnswerTests: XCTestCase {
    static let catalogs: [String: SQLCompletion.Catalog] = [
        "main": SQLCompletion.Catalog(
            schemas: ["public", "billing", "Odd", "unread"], defaultSchema: "public",
            tables: [
                "public": [
                    CatalogTable(schema: "public", name: "orders"), CatalogTable(schema: "public", name: "order_items", isView: true),
                    CatalogTable(schema: "public", name: "Users"), CatalogTable(schema: "public", name: "invoices"),
                ],
                "billing": [CatalogTable(schema: "billing", name: "invoices"), CatalogTable(schema: "billing", name: "payments")],
                "Odd": [CatalogTable(schema: "Odd", name: "Thing")],
            ],
            columns: [
                "public": [
                    CatalogColumn(table: "orders", name: "id", type: "int4"), CatalogColumn(table: "orders", name: "total", type: "numeric"),
                    CatalogColumn(table: "order_items", name: "order_id", type: "int4"), CatalogColumn(table: "order_items", name: "id", type: "int4"),
                    CatalogColumn(table: "Users", name: "Name", type: "text"),
                ],
                "billing": [CatalogColumn(table: "payments", name: "amount", type: "numeric")],
            ]),
        "oracle": SQLCompletion.Catalog(
            schemas: ["HR", "hr"], defaultSchema: "HR",
            tables: ["HR": [CatalogTable(schema: "HR", name: "EMPLOYEES"), CatalogTable(schema: "HR", name: "Mixed")], "hr": [CatalogTable(schema: "hr", name: "x")]],
            columns: ["HR": [CatalogColumn(table: "EMPLOYEES", name: "SALARY", type: "NUMBER")]]),
        "mysql": SQLCompletion.Catalog(
            schemas: ["shop", "Shop"], defaultSchema: "shop",
            tables: ["shop": [CatalogTable(schema: "shop", name: "Orders"), CatalogTable(schema: "shop", name: "orders")], "Shop": []],
            columns: [:]),
        "bigquery": SQLCompletion.Catalog(
            schemas: ["dataset"], defaultSchema: nil, tables: ["dataset": [CatalogTable(schema: "dataset", name: "events")]], columns: [:]),
        "empty": SQLCompletion.Catalog(schemas: [], defaultSchema: nil, tables: [:], columns: [:]),
        "unread": SQLCompletion.Catalog(schemas: ["public"], defaultSchema: "public", tables: [:], columns: [:]),
    ]

    static let cases: [(String, String, String)] = [
        ("SELECT * FROM ord‸ers", "postgres", "main"), ("SELECT * FROM public.orders‸", "postgres", "main"), ("SELECT * FROM ‸public.orders", "postgres", "main"),
        ("SELECT o.total FROM orders o WHERE o‸.id = 1", "postgres", "main"), ("SELECT o.tot‸al FROM orders o", "postgres", "main"),
        ("SELECT orders.to‸tal FROM orders", "postgres", "main"), ("SELECT public.orders.t‸otal FROM public.orders", "postgres", "main"),
        ("SELECT tot‸al FROM orders", "postgres", "main"), ("SELECT i‸d FROM orders JOIN order_items ON true", "postgres", "main"),
        ("SELECT order_i‸d FROM orders JOIN order_items ON true", "postgres", "main"), ("SELECT nope‸ FROM orders", "postgres", "main"),
        ("SELECT * FROM invoi‸ces", "postgres", "main"), ("SELECT * FROM billing.paym‸ents", "postgres", "main"), ("SELECT * FROM nothere.x‸", "postgres", "main"),
        ("SELECT * FROM \"Odd\".Th‸ing", "postgres", "main"), ("SELECT * FROM Odd.Th‸ing", "postgres", "main"), ("SELECT * FROM Odd.Th‸ing", "mysql", "main"),
        ("SELECT * FROM unread.x‸", "postgres", "main"), ("SELECT * FROM us‸ers", "postgres", "main"), ("SELECT * FROM \"Users\"‸", "postgres", "main"),
        ("SELECT * FROM us‸ers", "mysql", "main"), ("SELECT * FROM nowhere‸", "postgres", "main"), ("SELECT * FROM nowhere‸", "postgres", "unread"),
        ("SELECT * FROM nowhere‸", "postgres", "empty"), ("WITH t AS (SELECT 1) SELECT * FROM t‸", "postgres", "main"), ("WITH t‸ AS (SELECT 1) SELECT * FROM t", "postgres", "main"),
        ("WITH t AS (SELECT 1) SELECT x‸ FROM t", "postgres", "main"), ("SELECT s.x FROM (SELECT 1 x) s‸", "postgres", "main"), ("SELECT s‸.x FROM (SELECT 1 x) s", "postgres", "main"),
        ("SELECT * FROM generate_series(1, 3) g‸", "postgres", "main"), ("SELECT co‸unt(*) FROM orders", "postgres", "main"), ("SELECT * FR‸OM orders", "postgres", "main"),
        ("SELECT 1 ‸", "postgres", "main"), ("INSERT INTO ord‸ers VALUES (1)", "postgres", "main"), ("UPDATE orders SET to‸tal = 1", "postgres", "main"),
        ("DELETE FROM orders WHERE i‸d = 1", "postgres", "main"), ("SELECT * FROM orders a, order_items b WHERE b‸.id = 1", "postgres", "main"),
        ("SELECT * FROM orders o JOIN orders p ON o.id = p.id WHERE to‸tal > 1", "postgres", "main"), ("SELECT extract(year FROM o‸rders) ", "postgres", "main"),
        ("SELECT a FROM x UNION SELECT b FROM ord‸ers", "postgres", "main"), ("SELECT (SELECT to‸tal FROM orders) FROM invoices", "postgres", "main"),
        ("SELECT * FROM employ‸ees", "oracle", "oracle"), ("SELECT * FROM \"EMPLOYEES\"‸", "oracle", "oracle"), ("SELECT * FROM mixed‸", "oracle", "oracle"),
        ("SELECT * FROM hr.employ‸ees", "oracle", "oracle"), ("SELECT sal‸ary FROM employees", "oracle", "oracle"), ("SELECT * FROM ord‸ers", "mysql", "mysql"),
        ("SELECT * FROM ORD‸ERS", "mysql", "mysql"), ("SELECT * FROM Shop.ord‸ers", "mysql", "mysql"), ("SELECT * FROM `project.dataset.events`‸", "bigquery", "bigquery"),
        ("SELECT * FROM dataset.even‸ts", "bigquery", "bigquery"), ("CREATE INDEX i ON ord‸ers (id)", "postgres", "main"), ("SELECT 'unterminated‸", "postgres", "main"),
        ("SELECT * FROM orders WHERE id = (SELECT order_id FROM order_items WHERE i‸d = 1)", "postgres", "main"),
        ("SELECT * FROM orders AS o‸", "postgres", "main"), ("SELECT o.id FROM orders o JOIN invoices i ON true WHERE amo‸unt = 1", "postgres", "main"),
        ("SELECT * FROM a.b.c.d‸", "postgres", "main"), ("SELECT * -- orders\nFROM orders‸", "duckdb", "main"),
    ]

    private func answer(_ answer: SQLTarget.Answer) -> Any {
        switch answer {
        case .tables(let tables): ["tables": tables.map { [$0.schema, $0.name] }]
        case .read(let schema): ["read": schema]
        case .nothing(let why): ["nothing": why]
        }
    }

    func testTargets() {
        let dialects = Dictionary(uniqueKeysWithValues: DatabaseScannerAnswerTests.dialects)
        SharedAnswers.check(
            "database", "sql-targets",
            Self.cases.map { marked, dialect, catalog in
                let caret = (marked as NSString).range(of: "‸").location
                let statement = marked.replacingOccurrences(of: "‸", with: "")
                let found = SQLTarget.find(at: caret, in: statement, dialect: dialects[dialect]!, catalog: Self.catalogs[catalog]!)
                return SharedAnswers.Case(["statement": statement, "caret": caret, "dialect": dialect, "catalog": catalog], answer(found))
            })
        SharedAnswers.check(
            "database", "sql-target-catalogs",
            Self.catalogs.keys.sorted().map { SharedAnswers.Case(["name": $0], DatabaseCompletionAnswerTests.catalogJSON(Self.catalogs[$0]!)) })
    }
}
