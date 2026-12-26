import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// F12 on a name in a statement: the table it stands for.
final class SQLTargetTests: XCTestCase {
    private func table(_ schema: String, _ name: String) -> CatalogTable { CatalogTable(schema: schema, name: name) }

    private var catalog: SQLCompletion.Catalog {
        SQLCompletion.Catalog(
            schemas: ["public", "shop", "Odd", "audit"], defaultSchema: "public",
            tables: [
                "public": [table("public", "users"), table("public", "events"), table("public", "Users")],
                "shop": [table("shop", "orders"), table("shop", "events"), table("shop", "items")],
                "Odd": [table("Odd", "My Table")],
            ],
            columns: [
                "public": [CatalogColumn(table: "users", name: "id", type: "int"), CatalogColumn(table: "users", name: "email", type: "text")],
                "shop": [
                    CatalogColumn(table: "orders", name: "id", type: "int"), CatalogColumn(table: "orders", name: "total", type: "int"),
                    CatalogColumn(table: "items", name: "order_id", type: "int"), CatalogColumn(table: "items", name: "id", type: "int"),
                ],
            ])
    }

    /// `|` is the caret.
    private func find(_ marked: String, _ dialect: SQLDialect = .postgres, _ catalog: SQLCompletion.Catalog? = nil) -> SQLTarget.Answer {
        let at = (marked as NSString).range(of: "|").location
        return SQLTarget.find(at: at, in: marked.replacingOccurrences(of: "|", with: ""), dialect: dialect, catalog: catalog ?? self.catalog)
    }

    private func assertNothing(_ marked: String, _ words: String, _ dialect: SQLDialect = .postgres, line: UInt = #line) {
        guard case .nothing(let why) = find(marked, dialect) else { return XCTFail("\(find(marked, dialect))", line: line) }
        XCTAssertTrue(why.contains(words), why, line: line)
    }

    func testATableWrittenOut() {
        XCTAssertEqual(find("SELECT * FROM us|ers"), .tables([table("public", "users")]))
        XCTAssertEqual(find("SELECT * FROM users|"), .tables([table("public", "users")]), "the caret at its end")
        XCTAssertEqual(find("SELECT * FROM shop.or|ders"), .tables([table("shop", "orders")]))
        XCTAssertEqual(find("SELECT * FROM sh|op.orders"), .tables([table("shop", "orders")]), "on its schema")
        XCTAssertEqual(find("SELECT * FROM db.shop.ord|ers"), .tables([table("shop", "orders")]))
        XCTAssertEqual(find("SELECT * FROM users, shop.ord|ers"), .tables([table("shop", "orders")]))
        for statement in [
            "INSERT INTO shop.ord|ers (id) VALUES (1)", "UPDATE shop.ord|ers SET total = 1", "DELETE FROM shop.ord|ers", "TRUNCATE shop.ord|ers",
            "CREATE INDEX i ON shop.ord|ers (id)", "DROP TABLE IF EXISTS shop.ord|ers", "ALTER TABLE shop.ord|ers ADD x int",
        ] {
            XCTAssertEqual(find(statement), .tables([table("shop", "orders")]), statement)
        }
        XCTAssertEqual(find("CREATE INDEX i ON us|ers (id)"), .tables([table("public", "users")]))
    }

    func testNamesFoldAsTheEngineFolds() {
        XCTAssertEqual(find("SELECT * FROM USE|RS"), .tables([table("public", "users")]), "PostgreSQL folds down")
        XCTAssertEqual(find(#"SELECT * FROM "Use|rs""#), .tables([table("public", "Users")]))
        XCTAssertEqual(find(#"SELECT * FROM "Odd"."My Ta|ble""#), .tables([table("Odd", "My Table")]))
        assertNothing("SELECT * FROM Odd.|x", "No schema “Odd”")
        assertNothing(#"SELECT * FROM "USE|RS""#, "No table “USERS”")
        let upper = SQLCompletion.Catalog(schemas: ["SHOP"], defaultSchema: "SHOP", tables: ["SHOP": [table("SHOP", "ORDERS"), table("SHOP", "orders")]], columns: [:])
        XCTAssertEqual(find("SELECT * FROM ord|ers", .oracle, upper), .tables([table("SHOP", "ORDERS")]), "Oracle folds up")
        XCTAssertEqual(find(#"SELECT * FROM "ord|ers""#, .oracle, upper), .tables([table("SHOP", "orders")]))
        XCTAssertEqual(find("SELECT * FROM `ord|ers`", .mysql, upper), .tables([table("SHOP", "orders")]), "MySQL: the exact one first")
        XCTAssertEqual(find("SELECT * FROM shop.ORDERS|", .clickhouse, upper), .nothing("No schema “shop” on this connection."), "ClickHouse folds nothing")
        let lite = SQLCompletion.Catalog(schemas: ["main"], defaultSchema: "main", tables: ["main": [table("main", "Orders")]], columns: [:])
        XCTAssertEqual(find("SELECT * FROM [ord|ers]", .sqlite, lite), .tables([table("main", "Orders")]), "SQLite: quoted or not")
        XCTAssertEqual(find("SELECT * FROM MAIN.ord|ers", .sqlite, lite), .tables([table("main", "Orders")]))
        let big = SQLCompletion.Catalog(schemas: ["shop"], defaultSchema: "shop", tables: ["shop": [table("shop", "orders")]], columns: [:])
        XCTAssertEqual(find("SELECT * FROM `my-project.shop.ord|ers`", .bigquery, big), .tables([table("shop", "orders")]))
    }

    func testAnAliasGoesToItsTable() {
        XCTAssertEqual(find("SELECT o|.total FROM shop.orders o"), .tables([table("shop", "orders")]))
        XCTAssertEqual(find("SELECT o.to|tal FROM shop.orders AS o JOIN users u ON u.id = o.id"), .tables([table("shop", "orders")]))
        XCTAssertEqual(find("SELECT 1 FROM shop.orders AS o JOIN users u ON |u.id = o.id"), .tables([table("public", "users")]))
        XCTAssertEqual(find("SELECT 1 FROM shop.orders |o"), .tables([table("shop", "orders")]), "where it is given")
        XCTAssertEqual(find("SELECT O|.total FROM shop.orders o"), .tables([table("shop", "orders")]))
        XCTAssertEqual(find("SELECT orders.to|tal FROM shop.orders"), .tables([table("shop", "orders")]))
        XCTAssertEqual(find("SELECT shop.orders.to|tal FROM shop.orders"), .tables([table("shop", "orders")]))
        // An alias called as another table is still the alias.
        XCTAssertEqual(find("SELECT us|ers.total FROM shop.orders users"), .tables([table("shop", "orders")]))
    }

    func testTheInnermostAliasWins() {
        let statement = "SELECT x.id FROM users x WHERE EXISTS (SELECT 1 FROM shop.orders x WHERE x.total > 1) AND x.email = ''"
        let ns = statement as NSString
        func go(_ word: String) -> SQLTarget.Answer { SQLTarget.find(at: ns.range(of: word).location, in: statement, dialect: .postgres, catalog: catalog) }
        XCTAssertEqual(go("x.id"), .tables([table("public", "users")]))
        XCTAssertEqual(go("x.total"), .tables([table("shop", "orders")]))
        XCTAssertEqual(go("x.email"), .tables([table("public", "users")]))
        // A correlated one is the outer's; a UNION's sides don't see each other.
        XCTAssertEqual(find("SELECT 1 FROM users u WHERE EXISTS (SELECT 1 FROM shop.orders o WHERE |u.id = o.id)"), .tables([table("public", "users")]))
        XCTAssertEqual(find("SELECT t.id FROM users t UNION SELECT |t.id FROM shop.orders t"), .tables([table("shop", "orders")]))
    }

    func testAWithIsNoTable() {
        assertNothing("WITH recent AS (SELECT * FROM users) SELECT * FROM rec|ent", "this statement's own")
        assertNothing("WITH a AS (SELECT 1), recent (x) AS NOT MATERIALIZED (SELECT 1) SELECT r|.x FROM recent r", "this statement's own")
        XCTAssertEqual(find("WITH recent AS (SELECT * FROM us|ers) SELECT * FROM recent"), .tables([table("public", "users")]))
        // A schema makes it the table again.
        XCTAssertEqual(find("WITH orders AS (SELECT 1) SELECT * FROM shop.ord|ers"), .tables([table("shop", "orders")]))
        assertNothing("SELECT s|.x FROM (SELECT 1 AS x) s", "a subquery")
        assertNothing("SELECT * FROM generate_series(1, 3) |g", "a function's rows")
    }

    func testOneNameInTwoSchemasOffersBoth() {
        XCTAssertEqual(find("SELECT * FROM ev|ents"), .tables([table("public", "events"), table("shop", "events")]), "the default schema's first")
        XCTAssertEqual(find("SELECT * FROM shop.ev|ents"), .tables([table("shop", "events")]))
    }

    func testWhatIsUnknownSaysSo() {
        assertNothing("SELECT * FROM no|pe", "No table “nope” in the schemas read. 1 other schema isn't read yet")
        assertNothing("SELECT * FROM shop.no|pe", "No table “nope” in shop.")
        assertNothing("SELECT * FROM no|where.orders", "No schema “nowhere”")
        assertNothing("SELECT 1 |+ 2", "No table's name")
        assertNothing("SELECT 'us|ers'", "No table's name")
        assertNothing("SELECT 1 -- us|ers", "No table's name")
        assertNothing("SELECT cou|nt(*) FROM users", "isn't a table's or a column's")
        assertNothing("SELECT 'open", "can't be read")
    }

    func testASchemaNotReadIsAskedFor() {
        XCTAssertEqual(find("SELECT * FROM audit.lo|g"), .read(schema: "audit"))
        var unread = catalog
        unread.tables["public"] = nil
        XCTAssertEqual(find("SELECT * FROM us|ers", .postgres, unread), .read(schema: "public"))
        unread = catalog
        unread.columns = [:]
        XCTAssertEqual(find("SELECT em|ail FROM users", .postgres, unread), .read(schema: "public"), "its columns")
    }

    func testAColumnOnlyWhereThereIsNoDoubt() {
        XCTAssertEqual(find("SELECT em|ail FROM users"), .tables([table("public", "users")]))
        XCTAssertEqual(find("SELECT total FROM shop.orders, users WHERE em|ail = ''"), .tables([table("public", "users")]))
        assertNothing("SELECT i|d FROM shop.orders, users", "orders and users")
        XCTAssertEqual(find("SELECT tot|al FROM shop.orders a JOIN shop.orders b ON a.id = b.id"), .tables([table("shop", "orders")]), "one table twice")
        assertNothing("SELECT em|ail FROM users, (SELECT 1 AS email) s", "no telling")
        assertNothing("SELECT no|pe FROM users", "No table or column “nope”")
        XCTAssertEqual(find("SELECT 1 FROM users WHERE id IN (SELECT order_id FROM shop.items WHERE em|ail = '')"), .tables([table("public", "users")]), "the outer's")
        XCTAssertEqual(find("SELECT extract(year FROM em|ail) FROM users"), .tables([table("public", "users")]), "a FROM that names no table")
        XCTAssertEqual(find("UPDATE shop.orders SET tot|al = 1"), .tables([table("shop", "orders")]))
        XCTAssertEqual(find("INSERT INTO shop.orders (id, tot|al) VALUES (1, 2)"), .tables([table("shop", "orders")]))
    }
}
