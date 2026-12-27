import Foundation

/// Is my local database on this branch's schema (DB-N6, a first part): a
/// checkout's migration tool known by its files — Prisma, Rails, Alembic,
/// Flyway, golang-migrate, Django —, the migrations its files hold, and
/// which the bound connection has applied, read from the tool's own table.
/// "Run in a Tab" types the tool's command into a new tab in the checkout
/// and never runs it. Only known folders are listed, each bounded; never a
/// walk of the checkout. Pure but for `scan` and `applied`.
package enum MigrationTool: String, CaseIterable, Sendable {
    case prisma, rails, alembic, flyway, golangMigrate, django

    package var title: String {
        switch self {
        case .prisma: "Prisma"
        case .rails: "Rails"
        case .alembic: "Alembic"
        case .flyway: "Flyway"
        case .golangMigrate: "golang-migrate"
        case .django: "Django"
        }
    }

    /// The table the tool keeps what it applied in.
    package var table: String {
        switch self {
        case .prisma: "_prisma_migrations"
        case .rails, .golangMigrate: "schema_migrations"
        case .alembic: "alembic_version"
        case .flyway: "flyway_schema_history"
        case .django: "django_migrations"
        }
    }

    /// The read of what it applied: a column of ids (Django's app and name).
    package var appliedQuery: String {
        switch self {
        case .prisma: "SELECT migration_name FROM _prisma_migrations WHERE finished_at IS NOT NULL AND rolled_back_at IS NULL"
        case .rails: "SELECT version FROM schema_migrations"
        case .golangMigrate: "SELECT version, dirty FROM schema_migrations"
        case .alembic: "SELECT version_num FROM alembic_version"
        case .flyway: "SELECT version FROM flyway_schema_history WHERE success AND version IS NOT NULL"
        case .django: "SELECT app, name FROM django_migrations"
        }
    }

    /// What "Run in a Tab" types — never run by Overterm.
    package func command(folder: String) -> String {
        switch self {
        case .prisma: "npx prisma migrate deploy"
        case .rails: "bin/rails db:migrate"
        case .alembic: "alembic upgrade head"
        case .flyway: "flyway migrate"
        case .golangMigrate: "migrate -path \(Self.word(folder)) -database \"$DATABASE_URL\" up"
        case .django: "python manage.py migrate"
        }
    }

    /// A word as the shell reads it: plain, else in single quotes.
    package static func word(_ text: String) -> String {
        text.range(of: #"^[A-Za-z0-9_./-]+$"#, options: .regularExpression) != nil ? text : "'" + text.replacingOccurrences(of: "'", with: "'\\''", options: .literal) + "'"
    }
}

/// The migrations a checkout's files hold for one tool.
package struct MigrationSet: Equatable, Sendable, Identifiable {
    package var tool: MigrationTool
    /// The folder they are in, from the checkout's root.
    package var folder: String
    /// Their ids in order: a version, a folder's name, `app.name`, a revision.
    package var ids: [String]
    /// Alembic's: each revision's parents.
    package var parents: [String: [String]] = [:]
    package var id: String { "\(tool.rawValue):\(folder)" }
}

/// Which of a set's migrations the database has.
package struct MigrationStatus: Equatable, Sendable {
    package var applied: [String] = []
    package var pending: [String] = []
    /// Applied in the database, but in no file of this checkout (another branch's).
    package var unknown: [String] = []
    /// golang-migrate's `dirty`: the last one failed half-way.
    package var dirty = false
    /// The tool's table isn't there: nothing applied yet, or another database.
    package var noTable = false
    /// Its table couldn't be read for another reason (rights, a lost
    /// connection, an open transaction): what was said. Nothing pending is
    /// known then.
    package var error: String?
}

package enum Migrations {
    // MARK: Files → ids

    /// Rails' `20240102030405_add_users.rb`, golang-migrate's `0001_init.up.sql`: the leading digits.
    package static func version(_ file: String) -> String? {
        let digits = file.prefix { $0.isNumber }
        return digits.isEmpty ? nil : String(digits)
    }

    /// Flyway's `V1_2__users.sql` → `1.2`; a repeatable `R__` has none.
    package static func flywayVersion(_ file: String) -> String? {
        guard file.hasPrefix("V"), let end = file.range(of: "__"), file.hasSuffix(".sql") else { return nil }
        let version = file[file.index(after: file.startIndex)..<end.lowerBound].replacingOccurrences(of: "_", with: ".")
        return version.isEmpty ? nil : version
    }

    /// Alembic's file: its `revision` and `down_revision` (one, several, or None).
    package static func alembicRevision(_ text: String) -> (revision: String, parents: [String])? {
        func value(_ name: String) -> String? {
            guard let regex = try? NSRegularExpression(pattern: #"(?m)^\#(name)\s*(?::[^=\n]*)?=\s*(.+)$"#),
                let match = regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)), let range = Range(match.range(at: 1), in: text)
            else { return nil }
            return String(text[range])
        }
        func strings(_ line: String) -> [String] {
            guard let regex = try? NSRegularExpression(pattern: #"['"]([^'"]+)['"]"#) else { return [] }
            return regex.matches(in: line, range: NSRange(line.startIndex..., in: line)).compactMap { Range($0.range(at: 1), in: line).map { String(line[$0]) } }
        }
        guard let revision = value("revision").flatMap({ strings($0).first }) else { return nil }
        return (revision, value("down_revision").map(strings) ?? [])
    }

    /// Versions compared as numbers where they are (`1.10` after `1.9`).
    package static func ordered(_ a: String, _ b: String) -> Bool { a.compare(b, options: .numeric) == .orderedAscending }

    // MARK: Status

    /// The set against what the database said it applied.
    package static func status(_ set: MigrationSet, applied rows: [[String?]]) -> MigrationStatus {
        var status = MigrationStatus()
        switch set.tool {
        case .golangMigrate:
            // One row: the version it is at.
            guard let current = rows.first?.first ?? nil else {
                status.pending = set.ids
                return status
            }
            status.dirty = ["t", "true", "1"].contains(((rows.first?[safe: 1] ?? nil) ?? "").lowercased())
            status.applied = set.ids.filter { !ordered(current, $0) }
            status.pending = set.ids.filter { ordered(current, $0) }
            if !set.ids.contains(current) { status.unknown = [current] }
        case .alembic:
            let heads = rows.compactMap { $0.first ?? nil }
            var done: Set<String> = []
            var walk = heads
            while let next = walk.popLast(), done.count < 10_000 {
                guard done.insert(next).inserted else { continue }
                walk += set.parents[next] ?? []
            }
            status.applied = set.ids.filter(done.contains)
            status.pending = set.ids.filter { !done.contains($0) }
            status.unknown = heads.filter { !set.ids.contains($0) }
        default:
            let ids: Set<String>
            if set.tool == .django {
                ids = Set(rows.compactMap { row in (row.first ?? nil).flatMap { app in (row[safe: 1] ?? nil).map { "\(app).\($0)" } } })
            } else {
                ids = Set(rows.compactMap { $0.first ?? nil })
            }
            status.applied = set.ids.filter(ids.contains)
            status.pending = set.ids.filter { !ids.contains($0) }
            status.unknown = ids.subtracting(set.ids).sorted(by: ordered)
        }
        return status
    }

    /// What a status says in a line.
    package static func summary(_ status: MigrationStatus) -> String {
        if let error = status.error { return "Its table couldn't be read — \(error)" }
        if status.noTable { return "Its table isn't in this database: nothing applied here." }
        var parts = ["\(status.applied.count) applied", status.pending.isEmpty ? "none pending" : "\(status.pending.count) pending"]
        if !status.unknown.isEmpty { parts.append("\(status.unknown.count) applied that no file here has (another branch's?)") }
        if status.dirty { parts.append("the last one failed half-way (dirty)") }
        return parts.joined(separator: " · ")
    }

    // MARK: Reading the checkout

    /// The most files a folder is listed for.
    package static let fileCap = 5_000

    private static func list(_ folder: URL) -> [String] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return Array(names.filter { !$0.hasPrefix(".") }.sorted().prefix(fileCap))
    }

    private static func isFolder(_ url: URL) -> Bool {
        var folder: ObjCBool = false
        return FileManager.default.fileExists(atPath: url.path, isDirectory: &folder) && folder.boolValue
    }

    /// The tools a checkout's files show, with their migrations. Blocking:
    /// known folders only, each listed once, bounded.
    package nonisolated static func scan(_ checkout: URL) -> [MigrationSet] {
        var sets: [MigrationSet] = []
        let prisma = checkout.appendingPathComponent("prisma/migrations")
        if isFolder(prisma) {
            let ids = list(prisma).filter { isFolder(prisma.appendingPathComponent($0)) }
            if !ids.isEmpty { sets.append(MigrationSet(tool: .prisma, folder: "prisma/migrations", ids: ids)) }
        }
        let rails = checkout.appendingPathComponent("db/migrate")
        if isFolder(rails) {
            let ids = list(rails).filter { $0.hasSuffix(".rb") }.compactMap(version).sorted(by: ordered)
            if !ids.isEmpty { sets.append(MigrationSet(tool: .rails, folder: "db/migrate", ids: ids)) }
        }
        for folder in ["migrations", "db/migrations", "database/migrations", "sql/migrations"] {
            let url = checkout.appendingPathComponent(folder)
            guard isFolder(url) else { continue }
            let ids = Array(Set(list(url).filter { $0.hasSuffix(".up.sql") }.compactMap(version))).sorted(by: ordered)
            if !ids.isEmpty { sets.append(MigrationSet(tool: .golangMigrate, folder: folder, ids: ids)) }
        }
        for folder in ["db/migration", "src/main/resources/db/migration", "sql"] {
            let url = checkout.appendingPathComponent(folder)
            guard isFolder(url) else { continue }
            let ids = list(url).compactMap(flywayVersion).sorted(by: ordered)
            if !ids.isEmpty { sets.append(MigrationSet(tool: .flyway, folder: folder, ids: ids)) }
        }
        if let alembic = alembicSet(checkout) { sets.append(alembic) }
        if FileManager.default.fileExists(atPath: checkout.appendingPathComponent("manage.py").path) {
            var ids: [String] = []
            for app in list(checkout).prefix(200) {
                let folder = checkout.appendingPathComponent(app).appendingPathComponent("migrations")
                guard isFolder(folder) else { continue }
                ids += list(folder).filter { $0.hasSuffix(".py") && $0.first?.isNumber == true }.map { "\(app).\(($0 as NSString).deletingPathExtension)" }
            }
            if !ids.isEmpty { sets.append(MigrationSet(tool: .django, folder: ".", ids: ids)) }
        }
        return sets
    }

    /// Alembic's versions: its ini's `script_location`, else the usual folders.
    private static func alembicSet(_ checkout: URL) -> MigrationSet? {
        let ini = (try? String(contentsOf: checkout.appendingPathComponent("alembic.ini"), encoding: .utf8)) ?? ""
        var places = ["alembic", "migrations"]
        if let line = ini.split(separator: "\n").first(where: { $0.trimmingCharacters(in: .whitespaces).hasPrefix("script_location") }),
            let value = line.split(separator: "=", maxSplits: 1).last?.trimmingCharacters(in: .whitespaces)
        {
            let place = value.replacingOccurrences(of: "%(here)s/", with: "").replacingOccurrences(of: "%(here)s", with: "")
            // Inside the checkout only: no `..`, no absolute path.
            if !place.isEmpty, !place.hasPrefix("/"), !place.split(separator: "/").contains("..") { places.insert(place, at: 0) }
        }
        guard !ini.isEmpty || FileManager.default.fileExists(atPath: checkout.appendingPathComponent("alembic").path) else { return nil }
        for place in places {
            let versions = checkout.appendingPathComponent(place).appendingPathComponent("versions")
            guard isFolder(versions) else { continue }
            var ids: [String] = []
            var parents: [String: [String]] = [:]
            for file in list(versions) where file.hasSuffix(".py") {
                guard let handle = FileHandle(forReadingAtPath: versions.appendingPathComponent(file).path) else { continue }
                let head = String(decoding: handle.readData(ofLength: 16_384), as: UTF8.self)
                try? handle.close()
                guard let read = alembicRevision(head) else { continue }
                ids.append(read.revision)
                parents[read.revision] = read.parents
            }
            if !ids.isEmpty { return MigrationSet(tool: .alembic, folder: place + "/versions", ids: ids, parents: parents) }
        }
        return nil
    }

    /// Whether an engine's error says a table isn't there: PostgreSQL's
    /// `relation "x" does not exist`, MySQL's `Table 'db.x' doesn't exist`,
    /// SQLite's `no such table`. Pure.
    package static func isMissingTable(_ message: String) -> Bool {
        let lower = message.lowercased()
        return lower.contains("42p01") || (lower.contains("relation") && lower.contains("does not exist"))
            || (lower.contains("table") && lower.contains("doesn't exist")) || lower.contains("no such table") || lower.contains("1146")
    }

    /// What the database applied for a set: the tool's table read on the
    /// connection — a plain read, kept out of the history; never while the
    /// console's transaction is open on that session (a failed read would
    /// end it on PostgreSQL).
    @MainActor
    package static func applied(_ set: MigrationSet, session: DatabaseSession) async -> MigrationStatus {
        if session.transactionOpen {
            return MigrationStatus(error: "a transaction is open in the console: Commit or Roll Back it, then open Migrations… again.")
        }
        var answer: Result<QueryResult, Error>?
        await session.run([set.tool.appliedQuery], limit: 100_000) { _, outcome in answer = outcome }
        switch answer {
        case .success(let result)?:
            return status(set, applied: result.rows)
        case .failure(let error)?:
            let said = error.localizedDescription
            // The table isn't there: nothing applied, the files all pending.
            guard isMissingTable(said) else { return MigrationStatus(error: said) }
            return MigrationStatus(pending: set.ids, noTable: true)
        case nil:
            return MigrationStatus(error: "the read didn't run.")
        }
    }

    /// `DATABASE_URL` for a tool run in a tab: the checked connection's
    /// host, port and database, its user — never its password (the tool
    /// asks, or reads its own settings). Nil for a kind no tool here takes so.
    package static func databaseURL(_ connection: DatabaseConnection) -> String? {
        let scheme: String
        switch connection.kind {
        case .postgres: scheme = "postgresql"
        case .mysql, .mariadb: scheme = "mysql"
        default: return nil
        }
        guard !connection.host.isEmpty else { return nil }
        let user = connection.user.addingPercentEncoding(withAllowedCharacters: .urlUserAllowed) ?? ""
        let host = connection.host.contains(":") ? "[\(connection.host)]" : connection.host
        let port = connection.port ?? connection.kind.defaultPort
        let database = connection.database.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? ""
        return "\(scheme)://" + (user.isEmpty ? "" : user + "@") + host + (port.map { ":\($0)" } ?? "") + "/" + database
    }

    /// What the sheet says a tool run in a tab reaches.
    package static func reaches(_ connection: DatabaseConnection) -> String {
        let port = connection.port ?? connection.kind.defaultPort
        let place = connection.host + (port.map { ":\($0)" } ?? "") + (connection.database.isEmpty ? "" : "/" + connection.database)
        guard databaseURL(connection) != nil else { return "The tool uses its own settings — check they name \(place)." }
        return "The tab's DATABASE_URL names \(place) (no password); a tool reading its own settings instead may reach another."
    }
}
