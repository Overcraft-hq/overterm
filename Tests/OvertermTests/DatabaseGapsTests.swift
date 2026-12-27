import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// The database client's gaps (Overcraft-hq/issue-tracker#105), each held
/// by a check. Pure: no server is reached.
@MainActor
final class DatabaseGapsTests: XCTestCase {
    // MARK: DB-G3

    func testAgentAccessDefaultsByClass() {
        let local = DatabaseConnection(name: "orders-local", kind: .postgres)
        XCTAssertEqual(local.effectiveAgentAccess, .read)
        var production = DatabaseConnection(name: "orders-prod", kind: .postgres)
        production.isProduction = true
        XCTAssertEqual(production.effectiveAgentAccess, .ask, "production asks unless set")
        var set = production
        set.agentAccess = .schema
        XCTAssertEqual(set.effectiveAgentAccess, .schema)
        XCTAssertEqual(DatabaseAgentAccess.read.gate(reading: "a query", on: "x"), .allowed)
        XCTAssertEqual(DatabaseAgentAccess.ask.gate(reading: "a query", on: "x"), .asked)
        guard case .refused(let words) = DatabaseAgentAccess.schema.gate(reading: "a query", on: "x") else {
            return XCTFail("schema only refuses rows")
        }
        XCTAssertTrue(words.contains("schema only"), words)
    }

    func testAgentsNeitherListNorNameAClosedConnection() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("db-gaps-\(UUID().uuidString)/connections.json")
        defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        var closed = DatabaseConnection(name: "Payroll", kind: .postgres)
        closed.agentAccess = .off
        var schema = DatabaseConnection(name: "Orders", kind: .postgres)
        schema.agentAccess = .schema
        try store.save(closed)
        try store.save(schema)
        let model = DatabaseModel(store: store)
        let listed = try await DatabaseMCP.call("db_connections", [:], model: model)
        let text = ((listed["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        XCTAssertFalse(text.contains("Payroll"), text)
        XCTAssertTrue(text.contains("Orders") && text.contains("schema only"), text)
        do {
            _ = try await DatabaseMCP.call("db_query", ["connection": "Payroll", "sql": "SELECT 1"], model: model)
            XCTFail("a closed connection is refused")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("closed to agents"), error.message)
        }
        do {
            _ = try await DatabaseMCP.call("db_query", ["connection": "Orders", "sql": "SELECT 1"], model: model)
            XCTFail("schema only refuses a query")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("schema only"), error.message)
        }
    }

    func testSecretColumnsAreMaskedAndTheGuessIsSaid() {
        let result = QueryResult(columns: ["id", "password_hash"], rows: [["1", "$2b$12$abcdefghijkl"]])
        let masked = DatabaseMCP.report(result)
        XCTAssertFalse(masked.contains("abcdefghijkl"), masked)
        XCTAssertTrue(masked.contains("A guess"), masked)
        let shown = DatabaseMCP.report(result, revealSecrets: true)
        XCTAssertTrue(shown.contains("abcdefghijkl"), "the connection allows it")
        XCTAssertFalse(shown.contains("A guess"), shown)
    }

    // MARK: DB-G5

    func testExplainsStatementByKind() throws {
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1;  ", kind: .postgres, analyze: false), "EXPLAIN SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .postgres, analyze: true), "EXPLAIN (ANALYZE, BUFFERS) SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .mysql, analyze: false), "EXPLAIN FORMAT=TREE SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .mariadb, analyze: true), "ANALYZE SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .sqlite, analyze: false), "EXPLAIN QUERY PLAN SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .clickhouse, analyze: false), "EXPLAIN SELECT 1")
        XCTAssertThrowsError(try QueryPlan.statement(for: "SELECT 1", kind: .sqlite, analyze: true), "SQLite has no Analyze")
        XCTAssertThrowsError(try QueryPlan.statement(for: "explain SELECT 1", kind: .postgres, analyze: false), "not twice")
        XCTAssertThrowsError(try QueryPlan.statement(for: "GET k", kind: .redis, analyze: false), "not a SQL kind of these")
        XCTAssertThrowsError(try QueryPlan.statement(for: "SELECT 1; DELETE FROM orders", kind: .postgres, analyze: false), "two statements are never sent")
        XCTAssertThrowsError(try QueryPlan.statement(for: "SELECT 1 # 2; DELETE FROM orders", kind: .postgres, analyze: true), "# is no comment in PostgreSQL")
        XCTAssertThrowsError(try QueryPlan.statement(for: "SELECT 1;\nDROP TABLE t;", kind: .mysql, analyze: false))
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT ';' AS s;", kind: .postgres, analyze: false), "EXPLAIN SELECT ';' AS s", "a ; in a string ends nothing")
        XCTAssertEqual(QueryPlan.statementCount("SELECT 1 # x; y", kind: .mysql), 1, "MySQL's # comments the rest of the line")
        XCTAssertTrue(QueryPlan.fromSlowQuery("SELECT * FROM t WHERE id = $1").contains("$1 or ?"))
    }

    func testAPlanIsReadAsATree() {
        // SQLite: by parent.
        let sqlite = QueryResult(
            columns: ["id", "parent", "notused", "detail"],
            rows: [["2", "0", "0", "SCAN orders"], ["4", "2", "0", "SEARCH items USING INDEX i (id=?)"], ["7", "0", "0", "USE TEMP B-TREE FOR ORDER BY"]])
        XCTAssertEqual(QueryPlan.parse(sqlite, analyzed: false).nodes.map(\.depth), [0, 1, 0])
        // PostgreSQL: by indentation, `->` dropped.
        let postgres = QueryResult(
            columns: ["QUERY PLAN"],
            rows: [["Sort  (cost=1.05..1.06 rows=3)"], ["  Sort Key: total"], ["  ->  Seq Scan on orders  (cost=0.00..1.04 rows=3)"], ["        Filter: (total > 5)"]])
        let plan = QueryPlan.parse(postgres, analyzed: true)
        XCTAssertEqual(plan.nodes.map(\.depth), [0, 1, 1, 2])
        XCTAssertEqual(plan.nodes[2].text, "Seq Scan on orders  (cost=0.00..1.04 rows=3)")
        XCTAssertTrue(plan.analyzed)
        // MySQL's tree: one row, lines in it.
        let mysql = QueryResult(columns: ["EXPLAIN"], rows: [["-> Filter: (t.a > 1)\n    -> Table scan on t"]])
        XCTAssertEqual(QueryPlan.parse(mysql, analyzed: false).text, "Filter: (t.a > 1)\n  Table scan on t")
        // MariaDB's table: a row a line.
        let mariadb = QueryResult(columns: ["id", "table", "type"], rows: [["1", "t", "ALL"]])
        XCTAssertEqual(QueryPlan.parse(mariadb, analyzed: false).nodes.first?.text, "id: 1 · table: t · type: ALL")
    }

    func testExplainAnalyzeIsAskedAndAWriteSaysSo() {
        let connection = DatabaseConnection(name: "shop", kind: .postgres)
        let read = QueryPlan.analyzeQuestion("SELECT 1", writes: false, on: connection)
        XCTAssertFalse(read.destroys)
        let write = QueryPlan.analyzeQuestion("DELETE FROM t", writes: true, on: connection)
        XCTAssertTrue(write.destroys)
        XCTAssertTrue(write.detail.contains("it writes"), write.detail)
    }

    // MARK: DB-G4

    func testAConstraintsColumnsAreRead() {
        XCTAssertEqual(TableStructure.columnList(in: #"PRIMARY KEY (id, "Odd ""name""")"#), ["id", #"Odd "name""#])
        XCTAssertEqual(TableStructure.columnList(in: "CREATE INDEX i ON public.t USING btree (lower(email))"), ["lower(email)"])
        XCTAssertEqual(TableStructure.columnList(in: "CHECK"), [])
    }

    func testPostgresStructureIsReadAndItsDDLBuilt() {
        let results = [
            QueryResult(columns: ["attname", "type", "notnull", "default"], rows: [["id", "integer", "true", nil], ["customer_id", "integer", "false", "0"]]),
            QueryResult(
                columns: ["conname", "contype", "def"],
                rows: [
                    ["orders_customer_fk", "f", "FOREIGN KEY (customer_id) REFERENCES customers(id) ON DELETE CASCADE"],
                    ["orders_pkey", "p", "PRIMARY KEY (id)"],
                ]),
            QueryResult(
                columns: ["indexname", "indexdef"],
                rows: [
                    ["orders_by_customer", "CREATE INDEX orders_by_customer ON public.orders USING btree (customer_id)"],
                    ["orders_pkey", "CREATE UNIQUE INDEX orders_pkey ON public.orders USING btree (id)"],
                ]),
        ]
        let structure = TableStructure.parse(kind: .postgres, schema: "public", table: "orders", isView: false, results: results)
        XCTAssertEqual(structure.columns["id"]?.primary, true)
        XCTAssertEqual(structure.columns["customer_id"]?.references, "customers(id)", "ON DELETE left out")
        XCTAssertEqual(structure.columns["customer_id"]?.defaultValue, "0")
        XCTAssertEqual(structure.columns["customer_id"]?.marks, "FK → customers(id)")
        XCTAssertEqual(structure.indexes.map(\.name), ["orders_by_customer", "orders_pkey"])
        XCTAssertEqual(structure.indexes.last?.primary, true)
        let ddl = structure.ddl ?? ""
        XCTAssertTrue(ddl.contains(#"CREATE TABLE "public"."orders" ("#), ddl)
        XCTAssertTrue(ddl.contains(#""id" integer NOT NULL"#), ddl)
        XCTAssertTrue(ddl.contains(#"CONSTRAINT "orders_pkey" PRIMARY KEY (id)"#), ddl)
        XCTAssertTrue(ddl.contains("CREATE INDEX orders_by_customer"), "an index of its own after the table")
        XCTAssertFalse(ddl.contains("CREATE UNIQUE INDEX orders_pkey"), "a constraint's index is the constraint")
    }

    func testMySQLStructureIsRead() {
        let results = [
            QueryResult(columns: ["c", "k", "d", "e"], rows: [["id", "PRI", nil, "auto_increment"], ["email", "UNI", nil, ""], ["customer_id", "MUL", "0", ""]]),
            QueryResult(columns: ["c", "t", "r"], rows: [["customer_id", "customers", "id"]]),
            QueryResult(columns: ["n", "u", "c"], rows: [["PRIMARY", "0", "id"], ["email", "0", "email"]]),
            QueryResult(columns: ["Table", "Create Table"], rows: [["orders", "CREATE TABLE `orders` (…)"]]),
        ]
        let structure = TableStructure.parse(kind: .mysql, schema: "shop", table: "orders", isView: false, results: results)
        XCTAssertEqual(structure.columns["id"]?.defaultValue, "auto_increment")
        XCTAssertEqual(structure.columns["email"]?.unique, true)
        XCTAssertEqual(structure.columns["customer_id"]?.references, "customers(id)")
        XCTAssertEqual(structure.indexes.first?.primary, true)
        XCTAssertEqual(structure.ddl, "CREATE TABLE `orders` (…);")
        let text = structure.agentText(columns: [CatalogColumn(table: "orders", name: "id", type: "int", nullable: false)])
        XCTAssertTrue(text.contains("- id int NOT NULL [PK] DEFAULT auto_increment"), text)
        XCTAssertTrue(text.contains("Indexes:\n- PRIMARY (id) primary"), text)
    }

    func testTheCatalogQueriesQuoteTheirNames() throws {
        let postgres = try XCTUnwrap(TableStructure.queries(kind: .postgres, schema: "public", table: "it's", isView: false))
        XCTAssertTrue(postgres[0].contains(#"'"public"."it''s"'::regclass"#), postgres[0])
        let mysql = try XCTUnwrap(TableStructure.queries(kind: .mysql, schema: "shop", table: #"a\b"#, isView: false))
        XCTAssertTrue(mysql[0].contains(#"TABLE_NAME = 'a\\b'"#), mysql[0])
        XCTAssertNil(TableStructure.queries(kind: .redis, schema: "db0", table: "k", isView: false))
    }

    // MARK: DB-G7

    func testPlaceholdersAreFoundOutsideStringsCommentsAndCasts() {
        func names(_ text: String) -> [String] { SQLText.placeholders(in: text).map(\.name) }
        XCTAssertEqual(names("SELECT * FROM t WHERE id = :id AND kind = :kind"), ["id", "kind"])
        XCTAssertEqual(names("SELECT ':nope', \":nope\" -- :nope\n/* :nope */ FROM t"), [], "strings, names and comments")
        XCTAssertEqual(names("SELECT created::date, a::text FROM t"), [], "a cast")
        XCTAssertEqual(names("SET @x := 1"), [], "MySQL's assignment")
        XCTAssertEqual(names("SELECT arr[1:n], arr[lo:hi] FROM t"), [], "an array's slice")
        XCTAssertEqual(names("CREATE FUNCTION f() RETURNS int AS $$ SELECT $1 + :x $$ LANGUAGE sql"), [], "a $$ body")
        XCTAssertEqual(names("SELECT * FROM t WHERE id = $1 OR id = ?"), [], "$1 and ? aren't asked for")
        XCTAssertEqual(names("SELECT :a::int"), ["a"], "a placeholder cast")
    }

    func testValuesAreWrittenAsTheDialectWritesThem() {
        XCTAssertEqual(SQLParameters.value("42", dialect: .postgres), "42")
        XCTAssertEqual(SQLParameters.value("-1.5", dialect: .postgres), "-1.5")
        XCTAssertEqual(SQLParameters.value("007", dialect: .postgres), "'007'", "a leading zero is text")
        XCTAssertEqual(SQLParameters.value("null", dialect: .postgres), "NULL")
        XCTAssertEqual(SQLParameters.value("it's; DROP TABLE t", dialect: .postgres), "'it''s; DROP TABLE t'")
        XCTAssertEqual(SQLParameters.value(#"a\b"#, dialect: .mysql), #"'a\\b'"#)
        let filled = SQLParameters.filled(["SELECT :id, ':id', :name"], values: ["id": "1", "name": "Ada"], kind: .sqlite)
        XCTAssertEqual(filled, ["SELECT 1, ':id', 'Ada'"])
        XCTAssertNil(SQLParameters.filled(["SELECT :id"], values: [:], kind: .sqlite), "a value missing")
        XCTAssertEqual(SQLParameters.names(in: ["GET :x"], kind: .redis), [], "only SQL consoles")
    }

    // MARK: DB-G13

    func testConnectionsAreGroupedProductionFirstOfAll() {
        var a = DatabaseConnection(name: "a", kind: .postgres)
        var b = DatabaseConnection(name: "orders-prod", kind: .postgres)
        b.isProduction = true
        var c = DatabaseConnection(name: "c", kind: .mysql)
        c.group = "Analytics"
        var d = DatabaseConnection(name: "d", kind: .sqlite)
        b.group = ""
        a.group = " "
        d.group = "Analytics"
        let sections = DatabaseConnectionGroups.sections([b, c, a, d])
        XCTAssertEqual(sections.map(\.title), [nil, "Production", "Analytics"], "ungrouped first, then where each group begins")
        XCTAssertEqual(sections.last?.connections.map(\.name), ["c", "d"])
        XCTAssertEqual(DatabaseConnectionGroups.shown([b, c, a, d], collapsed: ["Analytics"]).map(\.name), ["a", "orders-prod"])
        // Moved among its group's only.
        XCTAssertEqual(DatabaseConnectionGroups.moved(d, by: -1, in: [c, a, d])?.map(\.name), ["d", "a", "c"])
        XCTAssertNil(DatabaseConnectionGroups.moved(c, by: -1, in: [c, a, d]), "first of its group")
        XCTAssertNil(DatabaseConnectionGroups.moved(a, by: 1, in: [c, a, d]), "alone in no group")
    }

    func testPastedURLsBecomeConnectionsTheirPasswordsApart() {
        let (found, skipped) = DatabaseURLImport.parse(
            "postgres://app:s3cret@db.example.test:5433/shop?sslmode=require\nmysql://root@localhost/shop, not-a-url jdbc:mariadb://m:3307/x",
            existing: ["shop on localhost"])
        XCTAssertEqual(found.map(\.connection.name), ["shop on db.example.test", "shop on localhost 2", "x on m"])
        XCTAssertEqual(found.first?.connection.port, 5433)
        XCTAssertEqual(found.first?.connection.sslMode, .require)
        XCTAssertEqual(found.first?.password, "s3cret", "for the keychain")
        XCTAssertEqual(found[1].connection.kind, .mysql)
        XCTAssertEqual(found[2].connection.kind, .mariadb)
        XCTAssertEqual(skipped.count, 1)
        let encoded = String(decoding: (try? JSONEncoder().encode(found.map(\.connection))) ?? Data(), as: UTF8.self)
        XCTAssertFalse(encoded.contains("s3cret"), "a connection never holds its password")
    }

    // MARK: DB-G12

    func testACustomWindowIsFromOneTimeToAnother() {
        let start = Date(timeIntervalSince1970: 1_800_000_000)
        let range = TimeRange.between(start.addingTimeInterval(3600), start)
        XCTAssertEqual(range, .custom(start: start, end: start.addingTimeInterval(3600)), "the earlier first")
        XCTAssertTrue(range.isCustom)
        XCTAssertEqual(range.window(now: Date()).start, start, "it doesn't move with now")
        XCTAssertEqual(range.seconds, 3600)
        XCTAssertEqual(range.step, 12)
        XCTAssertEqual(TimeRange.between(start, start).seconds, 1, "a second at least")
        let utc = TimeZone(identifier: "UTC")!
        XCTAssertEqual(TimeRange.span(start, start.addingTimeInterval(5400), zone: utc), "2027-01-15 08:00 – 09:30")
        XCTAssertEqual(TimeRange.span(start, start.addingTimeInterval(86400), zone: utc), "2027-01-15 08:00 – 2027-01-16 08:00")
        XCTAssertEqual(TimeRange.h1.phrase, "last hour")
        XCTAssertFalse(TimeRange.allCases.contains { $0.isCustom })
        XCTAssertEqual(ObservabilityRefresh.off.seconds, nil)
        XCTAssertEqual(ObservabilityRefresh.m1.seconds, 60)
    }

    // MARK: DB-G10

    func testAnAWSCLIExportIsRead() {
        let json = #"{"Version": 1, "AccessKeyId": "ASIAEXAMPLE", "SecretAccessKey": "s3cr3t", "SessionToken": "tok", "Expiration": "2027-01-15T08:00:00Z"}"#
        let parsed = AWSProfile.parseExport(json, region: "eu-west-1")
        XCTAssertEqual(parsed?.0, AWSProfile.Credentials(accessKey: "ASIAEXAMPLE", secretKey: "s3cr3t", sessionToken: "tok", region: "eu-west-1"))
        XCTAssertEqual(parsed?.1, Date(timeIntervalSince1970: 1_800_000_000))
        XCTAssertNil(AWSProfile.parseExport(#"{"Version": 1}"#, region: nil), "no key")
        XCTAssertNil(AWSProfile.parseExport("not json", region: nil))
    }

    func testSSOProfilesAreListedFromTheConfig() throws {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent("ot-aws-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: home) }
        try FileManager.default.createDirectory(at: home.appendingPathComponent(".aws"), withIntermediateDirectories: true)
        try "[keys]\naws_access_key_id = A\naws_secret_access_key = B\n".write(to: home.appendingPathComponent(".aws/credentials"), atomically: true, encoding: .utf8)
        try "[default]\nregion = us-east-1\n[profile sso-dev]\nsso_session = corp\n[sso-session corp]\nsso_region = eu-west-1\n".write(
            to: home.appendingPathComponent(".aws/config"), atomically: true, encoding: .utf8)
        XCTAssertEqual(AWSProfile.names(home: home), ["default", "keys", "sso-dev"], "an sso-session isn't a profile")
        XCTAssertNil(AWSProfile.load("sso-dev", home: home), "no key in the file, nothing exported yet")
    }

    func testATestRunNeverAsksTheAWSCLI() async {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent("ot-no-aws-\(UUID().uuidString)", isDirectory: true)
        do {
            try await AWSProfile.prepare("ot-no-such-profile-\(UUID().uuidString)", home: home)
            XCTFail("a missing profile is said")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("test run"), error.localizedDescription)
        }
    }

    func testAPrivateCAIsNamedForVerifyFull() throws {
        XCTAssertNil(DatabaseTLSFiles.path("  "))
        XCTAssertEqual(DatabaseTLSFiles.path("~/ca.pem"), (("~/ca.pem") as NSString).expandingTildeInPath)
        XCTAssertThrowsError(try DatabaseTLSFiles.verifying(caFile: "/nonexistent/ot-ca.pem"), "an unreadable bundle is said")
        XCTAssertNoThrow(try DatabaseTLSFiles.verifying(caFile: ""), "none: the system's roots")
    }

    // MARK: DB-G11

    func testAFilesNewKeys() {
        XCTAssertEqual(StorageCopy.folder(of: "logs/2026/app.log"), "logs/2026/")
        XCTAssertEqual(StorageCopy.folder(of: "top.txt"), "")
        XCTAssertEqual(StorageCopy.renamed("logs/app.log", to: " new.log "), "logs/new.log")
        XCTAssertNil(StorageCopy.renamed("logs/app.log", to: "a/b"), "a rename stays in its folder")
        XCTAssertEqual(StorageCopy.moved(to: "/archive/app.log"), "archive/app.log")
        XCTAssertNil(StorageCopy.moved(to: "archive/"), "a folder isn't a file's key")
        XCTAssertEqual(StorageCopy.copyName("logs/report.csv"), "logs/report copy.csv")
        XCTAssertEqual(StorageCopy.copyName("README"), "README copy")
        XCTAssertEqual(S3Client.copySource(bucket: "b", key: "a dir/ü.txt"), "/b/a%20dir/%C3%BC.txt", "each segment escaped, slashes kept")
        XCTAssertEqual(StorageCopy.linkLifetimes.last?.seconds, 604_800, "SigV4's longest")
    }

    func testARenameMoveOrCopyAsksBeforeReplacingAFile() throws {
        let media = DatabaseConnection(name: "media", kind: .s3)
        XCTAssertNil(StorageCopy.question("a/x.txt", to: "a/y.txt", move: true, exists: false, path: "s3://b/a/y.txt", on: media), "a free key asks nothing")
        let replace = try XCTUnwrap(StorageCopy.question("a/x.txt", to: "a/y.txt", move: true, exists: true, path: "s3://b/a/y.txt", on: media))
        XCTAssertEqual(replace.button, "Replace")
        XCTAssertTrue(replace.destroys, "Return is Cancel's")
        XCTAssertTrue(replace.detail.contains("deleted once the copy is there"), replace.detail)
        XCTAssertNil(replace.typedName, "no name typed off production")
        XCTAssertNotNil(
            StorageCopy.question("a/x.txt", to: "b/x.txt", move: false, exists: nil, path: "s3://b/b/x.txt", on: media), "unreadable is asked as taken")
        var production = media
        production.isProduction = true
        let moved = try XCTUnwrap(
            StorageCopy.question("a/x.txt", to: "b/x.txt", move: true, exists: false, path: "s3://b/b/x.txt", on: production), "production always asks")
        XCTAssertEqual(moved.button, "Move")
        XCTAssertEqual(moved.typedName, "media", "production's name typed")
        XCTAssertTrue(moved.production)
    }

    /// An upload replaces a file under the same key: off production it asks
    /// nothing, as before; on production — a bucket store set so by hand
    /// too — the connection's name is typed.
    func testAnUploadOnProductionIsTyped() throws {
        var media = DatabaseConnection(name: "S3 - Prod", kind: .s3)
        XCTAssertNil(StorageCopy.uploadQuestion(["a.csv"], to: "s3://b/in/", on: media), "not production: no question")
        media.isProduction = true
        let one = try XCTUnwrap(StorageCopy.uploadQuestion(["a.csv"], to: "s3://b/in/", on: media))
        XCTAssertEqual(one.title, "Upload “a.csv”?")
        XCTAssertEqual(one.typedName, "S3 - Prod")
        XCTAssertTrue(one.production && one.destroys)
        XCTAssertEqual(one.scope, WriteConfirmation.productionMark + "s3://b/in/")
        XCTAssertFalse(DatabaseProduction.accepts("", for: one))
        XCTAssertTrue(DatabaseProduction.accepts("S3 - Prod", for: one))
        let many = try XCTUnwrap(StorageCopy.uploadQuestion(["a", "b", "c", "d", "e", "f"], to: "s3://b/", on: media))
        XCTAssertEqual(many.title, "Upload 6 items?")
        XCTAssertTrue(many.detail.contains("…"), many.detail)
        XCTAssertNil(StorageCopy.uploadQuestion([], to: "s3://b/", on: media))
    }

    func testAnS3CopyWhose200HoldsAnErrorFails() {
        let failed = Data("<?xml version=\"1.0\"?><Error><Code>InternalError</Code><Message>Try again.</Message></Error>".utf8)
        XCTAssertEqual(S3Client.copyError(failed), DatabaseError.failed("InternalError: Try again."))
        let copied = Data("<CopyObjectResult><ETag>\"e\"</ETag></CopyObjectResult>".utf8)
        XCTAssertNil(S3Client.copyError(copied))
        XCTAssertNil(S3Client.copyError(Data()), "an empty body is the copy")
    }

    // MARK: DB-G8

    func testATransactionIsReadFromTheStatements() {
        XCTAssertTrue(SQLTransactions.after(["BEGIN"], open: false, kind: .mysql))
        XCTAssertTrue(SQLTransactions.after(["start transaction read only"], open: false, kind: .mariadb))
        XCTAssertFalse(SQLTransactions.after(["BEGIN", "UPDATE t SET a = 1", "COMMIT"], open: false, kind: .mysql))
        XCTAssertTrue(SQLTransactions.after(["ROLLBACK TO SAVEPOINT s"], open: true, kind: .postgres), "a savepoint's rollback keeps it")
        XCTAssertFalse(SQLTransactions.after(["ROLLBACK;"], open: true, kind: .postgres))
        XCTAssertFalse(SQLTransactions.after(["CREATE TABLE x (a int)"], open: true, kind: .mysql), "MySQL's DDL commits")
        XCTAssertTrue(SQLTransactions.after(["CREATE TABLE x (a int)"], open: true, kind: .postgres), "PostgreSQL's doesn't")
        XCTAssertFalse(SQLTransactions.after(["UPDATE t SET a = 1"], open: false, kind: .oracle), "Oracle's driver autocommits each change")
        XCTAssertFalse(SQLTransactions.after(["MERGE INTO t USING s ON (1 = 1) WHEN MATCHED THEN UPDATE SET a = 1"], open: true, kind: .oracle))
        XCTAssertFalse(SQLTransactions.after(["BEGIN NULL; END;"], open: false, kind: .oracle), "a PL/SQL block isn't one")
        XCTAssertFalse(SQLTransactions.kinds.contains(.oracle), "nothing stays open on Oracle, so its console isn't watched")
        XCTAssertFalse(SQLTransactions.after(["SELECT 'BEGIN'"], open: false, kind: .mysql), "a word in a string")
        XCTAssertEqual(SQLTransactions.postgresAnswer(QueryResult(columns: ["?column?"], rows: [["true"]])), true)
        XCTAssertEqual(SQLTransactions.postgresAnswer(QueryResult(columns: ["?column?"], rows: [["false"]])), false)
        XCTAssertNil(SQLTransactions.postgresAnswer(QueryResult()))
    }

    func testAutocommitNamedKeepsATransactionOpen() {
        let touched = SQLTransactions.after(["SET autocommit=0", "INSERT INTO t VALUES (1)"], from: .init(open: false), kind: .mysql)
        XCTAssertEqual(touched, .init(open: true, autocommitTouched: true), "the INSERT may wait for a COMMIT")
        for statement in [
            "SET autocommit = 1", "SET SESSION autocommit = OFF", "set @@session.autocommit := 'x'", "SET @autocommit = 0",
            "SET GLOBAL autocommit = 0", "SET @@GLOBAL.autocommit = 0", "SET autocommit = 1 - 1", "SELECT @@autocommit",
        ] {
            XCTAssertTrue(
                SQLTransactions.after([statement], from: .init(open: false), kind: .mariadb).autocommitTouched, "any form or value: \(statement)")
        }
        XCTAssertEqual(SQLTransactions.after(["COMMIT"], from: touched, kind: .mysql), .init(open: false, autocommitTouched: true), "never cleared")
        XCTAssertTrue(SQLTransactions.after(["COMMIT", "SELECT 1"], from: touched, kind: .mysql).open, "a read may open one too")
        XCTAssertTrue(SQLTransactions.after(["SET autocommit = 1"], from: touched, kind: .mysql).open, "a SET never closes one")
        XCTAssertEqual(
            SQLTransactions.after(["BEGIN", "INSERT INTO t VALUES (1)", "SET autocommit = 1"], from: .init(open: false), kind: .mysql),
            .init(open: true, autocommitTouched: true))
        XCTAssertEqual(
            SQLTransactions.after(["SET autocommit=0", "INSERT INTO t VALUES (1)"], from: .init(open: false), kind: .postgres), .init(open: false),
            "only MySQL's and MariaDB's")
        XCTAssertFalse(SQLTransactions.namesAutocommit("SET NAMES UTF8MB4"))
        XCTAssertFalse(SQLTransactions.namesAutocommit("SELECT AUTOCOMMIT_LOG FROM T"), "a longer name")
        XCTAssertFalse(SQLTransactions.after(["SELECT 'autocommit'"], from: .init(open: false), kind: .mysql).autocommitTouched, "a word in a string")
    }

    func testOnlyWhatRanIsTracked() {
        let before = SQLTransactions.State(open: false)
        // BEGIN; INSERT; bad sql — the SET after it never ran.
        let state = SQLTransactions.after(ran: ["BEGIN", "INSERT INTO t VALUES (1)"], uncertain: "bad sql", from: before, kind: .mysql)
        XCTAssertEqual(state, .init(open: true))
        let failedCommit = SQLTransactions.after(ran: ["BEGIN"], uncertain: "COMMIT", from: before, kind: .postgres)
        XCTAssertTrue(failedCommit.open, "a COMMIT that failed may not have ended it")
        let failedBegin = SQLTransactions.after(ran: [], uncertain: "BEGIN", from: before, kind: .mysql)
        XCTAssertTrue(failedBegin.open, "a BEGIN whose answer was lost may have opened one")
        XCTAssertEqual(SQLTransactions.after(ran: ["BEGIN", "COMMIT"], uncertain: nil, from: before, kind: .mysql), before)
    }

    // MARK: DB-G9

    func testACSVIsPlannedAsInsertsByName() throws {
        let read = FilePreview.delimited("ID,Note,extra\n1,it's,x\n2,,y\n", separator: ",", limit: 100)
        let plan = try XCTUnwrap(CSVImport.plan(read, into: ["id", "total", "note"]))
        XCTAssertEqual(plan.pairs, [CSVImport.Pair(table: "id", file: 0), CSVImport.Pair(table: "note", file: 1)])
        XCTAssertEqual(plan.skipped, ["extra"])
        let statements = plan.statements(into: TableName(schema: nil, name: "orders"), dialect: .sqlite)
        XCTAssertEqual(statements.count, 1)
        XCTAssertEqual(statements[0].sql, "INSERT INTO \"orders\" (\"id\", \"note\") VALUES\n('1', 'it''s'),\n('2', NULL)")
        XCTAssertEqual(statements[0].expectedRows, 2)
        XCTAssertNil(CSVImport.plan(read, into: ["other"]), "no column matches")
        let many = CSVImport(pairs: [.init(table: "a", file: 0)], skipped: [], rows: Array(repeating: ["1"], count: CSVImport.batch + 1))
        XCTAssertEqual(many.statements(into: TableName(schema: "s", name: "t"), dialect: .postgres).map(\.expectedRows), [CSVImport.batch, 1])
        XCTAssertTrue(plan.summary(table: "orders", statements: statements).contains("2 rows into orders, in one transaction"))
    }

    // MARK: DB-G6

    func testFetchedRowsAreSearchedByEveryWord() {
        let rows: [[String?]] = [["1", "Ada Quokka", nil], ["2", "Grace", "admin"], ["3", "ada", "admin"]]
        XCTAssertEqual(ResultSearch.matching(rows, ""), [0, 1, 2])
        XCTAssertEqual(ResultSearch.matching(rows, "ADA"), [0, 2])
        XCTAssertEqual(ResultSearch.matching(rows, "ada admin"), [2], "every word, in any of the row's cells")
        XCTAssertEqual(ResultSearch.matching(rows, "nobody"), [])
    }

    func testASelectionIsCountedAndItsNumbersSummed() {
        let columns = ["id", "total", "note"]
        let rows: [[String?]] = [["1", "9.5", "a"], ["2", "20", nil], ["3", nil, "c"]]
        XCTAssertNil(ResultSelection(columns: columns, rows: [], column: 1).summary)
        XCTAssertEqual(ResultSelection(columns: columns, rows: [rows[0]], column: 1).summary, "1 row selected")
        XCTAssertEqual(ResultSelection(columns: columns, rows: rows, column: 1).summary, "3 rows selected · total: Σ 29.5 · mean 14.75", "NULL left out")
        XCTAssertEqual(ResultSelection(columns: columns, rows: rows, column: 2).summary, "3 rows selected", "text isn't summed")
        XCTAssertEqual(ResultSelection.number(1234567), "1234567", "no locale's separators")
        XCTAssertEqual(ResultSelection.number(1.0 / 3.0), "0.3333")
    }

    func testAValueIsInspectedWhole() {
        let laid = ValueInspector.pretty(#"{"b":1,"a":[1,2]}"#)
        XCTAssertTrue(laid.contains("\n") && laid.contains("\"a\""), laid)
        XCTAssertLessThan(laid.range(of: "\"a\"")!.lowerBound, laid.range(of: "\"b\"")!.lowerBound, "keys sorted")
        XCTAssertEqual(ValueInspector.pretty("plain text"), "plain text")
        XCTAssertEqual(ValueInspector.pretty("{not json"), "{not json")
        XCTAssertTrue(ValueInspector.isJSON("[1]"))
    }

    func testACutReadIsRunAgainForAnotherLimitsWorth() {
        XCTAssertEqual(SQLConsole.nextLimit(after: nil, step: 500), 1000)
        XCTAssertEqual(SQLConsole.nextLimit(after: 1000, step: 500), 1500)
        XCTAssertEqual(SQLConsole.nextLimit(after: SQLConsole.allRowsCap, step: 500), SQLConsole.allRowsCap)
    }
}
