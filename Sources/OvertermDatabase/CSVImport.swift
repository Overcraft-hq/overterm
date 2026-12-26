import AppKit
import UniformTypeIdentifiers

/// A CSV file into a table (DB-G9): its header matched to the table's
/// columns by name, case ignored — a column the file hasn't is left to its
/// default, a file's column the table hasn't is said and skipped —, its rows
/// written as multi-row INSERTs in the table's own SQL, every value a
/// literal (an empty field NULL), all of them in one transaction through
/// the driver's `apply`, each INSERT checked to add its rows. Asked first,
/// the mapping and the first statements shown; on production, the name
/// typed. The plan is pure; `CSVImportFlow` asks and runs it.
package struct CSVImport: Equatable, Sendable {
    /// A table column written, and the file's column (its index) it takes.
    package struct Pair: Equatable, Sendable {
        package var table: String
        package var file: Int
    }

    package var pairs: [Pair]
    /// The file's columns no table column takes.
    package var skipped: [String]
    package var rows: [[String?]]

    /// The kinds a table's rows are imported into.
    package static let kinds: Set<DatabaseKind> = [.postgres, .mysql, .mariadb, .sqlite]
    /// The largest file read: an import that size belongs to the server's own tool.
    package static let largestFile = 50 << 20
    package static let largestRows = 100_000
    /// Rows an INSERT carries.
    package static let batch = 200

    /// The plan for `result` (the file read by `FilePreview.delimited`)
    /// into a table of `columns`; nil when no column matches.
    package static func plan(_ result: QueryResult, into columns: [String]) -> CSVImport? {
        var pairs: [Pair] = []
        var used: Set<Int> = []
        for column in columns {
            if let index = result.columns.firstIndex(where: { $0.trimmingCharacters(in: .whitespaces).caseInsensitiveCompare(column) == .orderedSame }) {
                pairs.append(Pair(table: column, file: index))
                used.insert(index)
            }
        }
        guard !pairs.isEmpty else { return nil }
        let skipped = result.columns.enumerated().filter { !used.contains($0.offset) }.map(\.element)
        return CSVImport(pairs: pairs, skipped: skipped, rows: result.rows)
    }

    /// The INSERTs, `batch` rows each.
    package func statements(into table: TableName, dialect: SQLDialect) -> [EditStatement] {
        let names = pairs.map { dialect.identifier($0.table) }.joined(separator: ", ")
        let head = "INSERT INTO \(dialect.qualified(table)) (\(names)) VALUES"
        return stride(from: 0, to: rows.count, by: Self.batch).map { start in
            let slice = rows[start..<min(start + Self.batch, rows.count)]
            let values = slice.map { row in
                "(" + pairs.map { pair in (row[safe: pair.file] ?? nil).flatMap { $0.isEmpty ? nil : dialect.literal($0) } ?? "NULL" }.joined(separator: ", ") + ")"
            }
            return EditStatement(sql: head + "\n" + values.joined(separator: ",\n"), expectedRows: slice.count)
        }
    }

    /// The confirmation's words: how many rows, what goes where, what is
    /// skipped, then the first statement (its first rows).
    package func summary(table: String, statements: [EditStatement]) -> String {
        var lines = ["\(rows.count) row\(rows.count == 1 ? "" : "s") into \(table), in one transaction — \(statements.count) INSERT\(statements.count == 1 ? "" : "s"):"]
        lines += pairs.map { "  \($0.table) ← column \($0.file + 1)" }
        if !skipped.isEmpty { lines.append("Skipped — no column of that name: " + skipped.joined(separator: ", ")) }
        lines.append("An empty field is NULL; a column the file hasn't takes its default.")
        if let first = statements.first {
            let shown = first.sql.split(separator: "\n").prefix(4).joined(separator: "\n")
            lines.append("\n" + shown + (first.sql.split(separator: "\n").count > 4 ? "\n…" : ""))
        }
        return lines.joined(separator: "\n")
    }
}

/// Import CSV…: the file picked, read, matched, asked, run (DB-G9).
@MainActor
package enum CSVImportFlow {
    package static func run(_ table: CatalogTable, connection: DatabaseConnection, model: DatabaseModel, window: NSWindow) {
        let session = model.session(connection)
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.commaSeparatedText, .tabSeparatedText, .plainText]
        panel.message = "A CSV with a header row: its columns are matched to \(table.name)'s by name."
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { @MainActor in
            do {
                let confirmation = try await prepare(url, table: table, session: session)
                confirmation.question.present(on: window) { typed in
                    guard DatabaseProduction.accepts(typed, for: confirmation.question) else { return }
                    Task { @MainActor in
                        do {
                            try await confirmation.run()
                            await session.reloadCatalog()
                        } catch {
                            NSAlert(error: error).beginSheetModal(for: window, completionHandler: nil)
                        }
                    }
                }
            } catch {
                NSAlert(error: error).beginSheetModal(for: window, completionHandler: nil)
            }
        }
    }

    package struct Prepared {
        package var question: WriteConfirmation
        package var run: () async throws -> Void
    }

    /// The file read and matched, the question made; throws, in the
    /// user's words, when it can't be imported.
    package static func prepare(_ url: URL, table: CatalogTable, session: DatabaseSession) async throws -> Prepared {
        if !session.isOpen { await session.open(byPerson: true) }
        guard let editing = session.editing else {
            throw DatabaseError.failed(session.connection.readOnly ? "“\(session.connection.name)” is read-only." : "This connection can't add rows here.")
        }
        guard !session.transactionOpen else { throw DatabaseError.failed(SQLConsole.transactionRefusal) }
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        guard size <= CSVImport.largestFile else { throw DatabaseError.failed("Over 50 MB: the server's own tool imports a file that size (COPY, LOAD DATA, .import).") }
        let data = try Data(contentsOf: url)
        let text = String(decoding: data, as: UTF8.self)
        let separator: Character = url.pathExtension.lowercased() == "tsv" ? "\t" : ","
        let read = FilePreview.delimited(text, separator: separator, limit: CSVImport.largestRows)
        guard !read.truncated else { throw DatabaseError.failed("Over \(CSVImport.largestRows) rows: the server's own tool imports a file that size.") }
        await session.loadColumns(table.schema)
        if let gap = session.gaps[.columns(table.schema)] { throw DatabaseError.failed("\(table.name)'s columns weren't read: \(gap.said)") }
        let columns = session.columns(of: table.name, in: table.schema).map(\.name)
        guard let plan = CSVImport.plan(read, into: columns) else {
            throw DatabaseError.failed("None of the file's columns (\(read.columns.joined(separator: ", "))) is a column of \(table.name).")
        }
        guard !plan.rows.isEmpty else { throw DatabaseError.failed("The file has a header and no rows.") }
        let dialect = await editing.editDialect()
        let name = TableName(schema: session.connection.kind == .sqlite && table.schema == "main" ? nil : table.schema, name: table.name)
        let statements = plan.statements(into: name, dialect: dialect)
        let question = DatabaseProduction.guarded(
            WriteConfirmation(
                title: "Import \(url.lastPathComponent) into \(table.name)?", scope: session.connection.name,
                detail: plan.summary(table: table.name, statements: statements), button: "Import"), on: session.connection)
        return Prepared(question: question) {
            try await editing.apply(statements)
            for statement in statements {
                DatabaseModel.shared.record(statement.sql, on: session.connection.id, rows: statement.expectedRows, error: nil)
            }
        }
    }
}
