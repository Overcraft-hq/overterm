import XCTest

@testable import OvertermDatabase

/// A checkout's migrations against what its database applied (DB-N6).
final class MigrationsTests: XCTestCase {
    nonisolated(unsafe) private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("migrations-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private func write(_ path: String, _ text: String = "") throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
    }

    func testEachToolIsKnownByItsFiles() throws {
        try write("prisma/migrations/20240101_init/migration.sql")
        try write("prisma/migrations/20240201_users/migration.sql")
        try write("prisma/migrations/migration_lock.toml")
        try write("db/migrate/20240102030405_add_users.rb")
        try write("migrations/0002_orders.up.sql")
        try write("migrations/0001_init.up.sql")
        try write("migrations/0001_init.down.sql")
        try write("db/migration/V1_2__users.sql")
        try write("db/migration/V1_10__orders.sql")
        try write("db/migration/R__views.sql")
        try write("manage.py")
        try write("shop/migrations/0001_initial.py")
        try write("shop/migrations/__init__.py")
        try write("alembic.ini", "[alembic]\nscript_location = %(here)s/alembic\n")
        try write("alembic/versions/a1.py", "revision = 'a1'\ndown_revision = None\n")
        try write("alembic/versions/b2.py", "revision: str = \"b2\"\ndown_revision: Union[str, None] = 'a1'\n")
        let sets = Dictionary(uniqueKeysWithValues: Migrations.scan(root).map { ($0.tool, $0) })
        XCTAssertEqual(sets[.prisma]?.ids, ["20240101_init", "20240201_users"])
        XCTAssertEqual(sets[.rails]?.ids, ["20240102030405"])
        XCTAssertEqual(sets[.golangMigrate]?.ids, ["0001", "0002"])
        XCTAssertEqual(sets[.flyway]?.ids, ["1.2", "1.10"], "1.10 after 1.2; a repeatable one has no version")
        XCTAssertEqual(sets[.django]?.ids, ["shop.0001_initial"])
        XCTAssertEqual(sets[.alembic]?.parents["b2"], ["a1"])
    }

    func testWhatIsPendingIsWhatTheTableLacks() {
        let prisma = MigrationSet(tool: .prisma, folder: "prisma/migrations", ids: ["a", "b", "c"])
        let status = Migrations.status(prisma, applied: [["a"], ["z"]])
        XCTAssertEqual(status.applied, ["a"])
        XCTAssertEqual(status.pending, ["b", "c"])
        XCTAssertEqual(status.unknown, ["z"], "another branch's")
        let golang = MigrationSet(tool: .golangMigrate, folder: "migrations", ids: ["1", "2", "10"])
        let at = Migrations.status(golang, applied: [["2", "true"]])
        XCTAssertEqual(at.pending, ["10"])
        XCTAssertTrue(at.dirty)
        let alembic = MigrationSet(tool: .alembic, folder: "alembic/versions", ids: ["a1", "b2", "c3"], parents: ["a1": [], "b2": ["a1"], "c3": ["b2"]])
        XCTAssertEqual(Migrations.status(alembic, applied: [["b2"]]).pending, ["c3"])
        let django = MigrationSet(tool: .django, folder: ".", ids: ["shop.0001_initial", "shop.0002_more"])
        XCTAssertEqual(Migrations.status(django, applied: [["shop", "0001_initial"]]).pending, ["shop.0002_more"])
        XCTAssertEqual(Migrations.summary(MigrationStatus(applied: ["a"], pending: [])), "1 applied · none pending")
    }

    func testRunInATabTypesTheToolsOwnCommand() {
        XCTAssertEqual(MigrationTool.golangMigrate.command(folder: "db/migrations"), "migrate -path db/migrations -database \"$DATABASE_URL\" up")
        XCTAssertEqual(MigrationTool.prisma.command(folder: "prisma/migrations"), "npx prisma migrate deploy")
        XCTAssertEqual(MigrationTool.word("my dir"), "'my dir'")
        XCTAssertEqual(Migrations.flywayVersion("V2__x.sql"), "2")
        XCTAssertNil(Migrations.alembicRevision("print('hi')"))
    }

    func testAMissingTableIsToldFromAnotherError() {
        XCTAssertTrue(Migrations.isMissingTable(#"relation "_prisma_migrations" does not exist"#))
        XCTAssertTrue(Migrations.isMissingTable("Table 'shop.schema_migrations' doesn't exist"))
        XCTAssertTrue(Migrations.isMissingTable("no such table: django_migrations"))
        XCTAssertFalse(Migrations.isMissingTable("permission denied for table schema_migrations"))
        XCTAssertEqual(
            Migrations.summary(MigrationStatus(error: "permission denied for table schema_migrations")),
            "Its table couldn't be read — permission denied for table schema_migrations")
    }

    func testATabsDatabaseURLNamesTheConnectionWithoutItsPassword() {
        var connection = DatabaseConnection(name: "Local", kind: .postgres)
        connection.host = "127.0.0.1"
        connection.port = 55432
        connection.user = "app@x"
        connection.database = "shop"
        XCTAssertEqual(Migrations.databaseURL(connection), "postgresql://app%40x@127.0.0.1:55432/shop")
        connection.port = nil
        XCTAssertEqual(Migrations.databaseURL(connection), "postgresql://app%40x@127.0.0.1:5432/shop", "the kind's default port")
        XCTAssertTrue(Migrations.reaches(connection).contains("127.0.0.1:5432/shop"))
        connection.kind = .sqlite
        XCTAssertNil(Migrations.databaseURL(connection))
    }
}
