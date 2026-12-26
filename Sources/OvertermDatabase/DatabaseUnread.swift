import SwiftUI

/// A part of the tree that couldn't be read: what the server said, and the
/// verb that reads it again.
package struct DatabaseUnread: Equatable {
    package enum Part: Hashable {
        /// The connection itself: it didn't open, or went.
        case connection
        case schemas
        case tables(String)
        case columns(CatalogTable)
        case structure(CatalogTable)
        case redisKeys(Int)
        /// Prometheus's metrics, Loki's labels, Tempo's tags; one's labels or values.
        case names
        case values(String)
        case buckets
        case folder(bucket: String, prefix: String, treeKey: String)
    }

    package let part: Part
    package let text: String
    /// The read was stopped, not refused: said quietly.
    package var stopped = false
    package var verb = "Retry"
    /// What can be done about it from here, beside the verb.
    package var steps: [DatabaseOriginStep] = []
}

extension DatabaseModel {
    /// Where a connection is, for its row: at its origin's address as it
    /// was last opened there, or as its container is listed now; else as saved.
    package func whereabouts(_ connection: DatabaseConnection) -> String { located(connection).summary }

    package func located(_ connection: DatabaseConnection) -> DatabaseConnection {
        guard connection.origin?.place != nil else { return connection }
        if let session = sessions[connection.id], session.connection == connection, session.isOpen { return session.address }
        if let storage = storageSessions[connection.id], storage.connection == connection, storage.isOpen { return storage.address }
        guard let address = found(of: connection)?.address else { return connection }
        var there = connection
        there.host = address.host
        there.port = address.port
        return there
    }

    /// The database found that a connection came from.
    package func found(of connection: DatabaseConnection) -> FoundDatabase? {
        found.first { $0.kind == connection.kind && connection.origin?.isSame(as: $0.origin) == true }
    }

    /// A row's tooltip: where it is, where it came from, and why it can't be reached.
    package func help(_ connection: DatabaseConnection) -> String {
        ["\(connection.name) — \(whereabouts(connection))", came(connection)].compactMap { $0 }.joined(separator: "\n")
    }

    /// "From shop db", and what stops it from being reached there.
    package func came(_ connection: DatabaseConnection) -> String? {
        guard let origin = connection.origin else { return nil }
        let from = "From \(origin.said)"
        if case .failed(let words)? = connection.kind.isStorage ? storageSessions[connection.id].map({ Self.state($0) }) : sessions[connection.id]?.state {
            return "\(from) — not connected: \(words)"
        }
        if let found = found(of: connection), found.state != .running { return "\(from) — \(found.state.word)" }
        return from
    }

    private static func state(_ session: StorageSession) -> DatabaseSession.State {
        if case .failed(let words) = session.state { .failed(words) } else { .closed }
    }

    /// The row of a part that couldn't be read, under what it belongs to;
    /// nil when it was read, or is being. The panel draws it and the
    /// keyboard walks it from here alone.
    package func unreadRow(_ part: DatabaseUnread.Part, of connection: DatabaseConnection) -> DatabaseTreeRow? {
        let key = connection.id.uuidString
        let session = sessions[connection.id]
        func row(_ parent: String, _ unread: DatabaseUnread?, name: String = "unread") -> DatabaseTreeRow? {
            // `!`: no column's or file's key after the `#`.
            unread.map { DatabaseTreeRow(key: "\(parent)#!\(name)", parent: parent, connection: connection, role: .unread($0), expandable: false) }
        }
        func gap(_ gap: CatalogGap?) -> DatabaseUnread? {
            gap.map { DatabaseUnread(part: part, text: "Not read: \($0.said)", stopped: $0.words == nil) }
        }
        func words(_ words: String?) -> DatabaseUnread? { words.map { DatabaseUnread(part: part, text: "Not read: \($0)") } }
        switch part {
        case .connection:
            var said: String?
            if case .failed(let message)? = session?.state { said = message }
            if case .failed(let message)? = storageSessions[connection.id]?.state { said = message }
            let steps = (connection.kind.isStorage ? storageSessions[connection.id]?.steps : session?.steps) ?? []
            return row(key, said.map { DatabaseUnread(part: part, text: $0, verb: session?.lost == true ? "Reconnect" : "Retry", steps: steps) })
        case .schemas: return row(key, gap(session?.gaps[.schemas]))
        case .tables(let schema): return row("\(key)/\(schema)", gap(session?.gaps[.tables(schema)]))
        case .columns(let table): return row("\(key)/\(table.schema)/\(table.name)", gap(session?.gaps[.columns(table.schema)]))
        case .structure(let table):
            let failure = session?.structures[DatabaseSession.structureKey(table.name, in: table.schema)]?.failure
            return row("\(key)/\(table.schema)/\(table.name)", failure.map { DatabaseUnread(part: part, text: "Keys and indexes: \($0)") }, name: "structure")
        case .redisKeys(let db): return row(key, words(session?.browser(db).error), name: "db\(db)")
        case .names: return row(key, words(session?.observabilityCatalog().error), name: "names")
        case .values(let name): return row(key, words(session?.observabilityCatalog().failed[name]), name: "names/\(name)")
        case .buckets: return row(key, gap(storageSessions[connection.id]?.bucketsGap))
        case .folder(let bucket, let prefix, let treeKey):
            return row(treeKey, gap(storageSessions[connection.id]?.gaps[StorageSession.key(bucket, prefix)]))
        }
    }

    /// Reads the row's part again — once, however often it is pressed. The
    /// keyboard on it goes to the row above when it is gone.
    package func retry(_ row: DatabaseTreeRow) {
        guard case .unread(let unread) = row.role, retrying.insert(row.key).inserted else { return }
        let connection = row.connection
        Task {
            await read(unread.part, of: connection)
            retrying.remove(row.key)
            if keyRow == row.key, keyedRow == nil { keyRow = row.parent }
            // The tables are there; their columns follow.
            if case .tables(let schema) = unread.part { await session(connection).loadSchema(schema) }
        }
    }

    /// A step beside the row's Retry, and the connection tried again after
    /// one that may have made it reachable.
    package func take(_ step: DatabaseOriginStep, on row: DatabaseTreeRow) {
        guard !retrying.contains(row.key) else { return }
        step.perform { [weak self] in self?.retry(row) }
    }

    private func read(_ part: DatabaseUnread.Part, of connection: DatabaseConnection) async {
        switch part {
        case .connection:
            if connection.kind.isStorage { await storage(connection).open(byPerson: true) } else { await session(connection).reconnect(byPerson: true) }
        case .schemas: await session(connection).readSchemas()
        case .tables(let schema): await session(connection).loadTables(schema)
        case .columns(let table): await session(connection).loadColumns(table.schema)
        case .structure(let table): await session(connection).loadStructure(table.name, in: table.schema, isView: table.isView)
        case .redisKeys(let db): await session(connection).browser(db).retry()
        case .names: await session(connection).observabilityCatalog().load(force: true)
        case .values(let name): await session(connection).observabilityCatalog().loadValues(name)
        case .buckets:
            let storage = storage(connection)
            try? await storage.locate(byPerson: true)
            await storage.readBuckets()
        case .folder(let bucket, let prefix, _):
            // The first page, or the next one after what is listed.
            let storage = storage(connection)
            try? await storage.locate(byPerson: true)
            await storage.load(bucket, prefix, more: storage.listing(bucket, prefix) != nil)
        }
    }
}

/// The row: the server's words, wrapped, and Retry under them — whatever
/// the panel's width.
package struct DatabaseUnreadView: View {
    package let row: DatabaseTreeRow
    package let depth: Int
    @ObservedObject package var model: DatabaseModel
    @ObservedObject package var theme: ChromeTheme

    private var unread: DatabaseUnread? { if case .unread(let unread) = row.role { unread } else { nil } }
    private var keyed: Bool { model.keyRow == row.key }

    package var body: some View {
        if let unread {
            let reading = model.retrying.contains(row.key)
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Image(systemName: unread.stopped ? "pause.circle" : "exclamationmark.triangle")
                    .font(.system(size: ChromeMetrics.text(11))).frame(width: 14)
                    .foregroundStyle(unread.stopped ? theme.text3 : DiffColors.removed)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: unread.text).font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(unread.stopped ? theme.text3 : theme.text)
                        .lineLimit(6).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                        .help(unread.text)
                    HStack(spacing: 12) {
                        Button(reading ? "Reading…" : unread.verb) {
                            model.press(row.key)
                            model.retry(row)
                        }
                        .accessibilityIdentifier(unread.verb == "Reconnect" ? "reconnect-\(row.connection.name)" : "databaseRetry")
                        if !reading {
                            ForEach(unread.steps, id: \.title) { step in
                                Button(step.title) {
                                    model.press(row.key)
                                    model.take(step, on: row)
                                }
                                .accessibilityIdentifier("databaseStep-\(step.title)")
                            }
                        }
                    }
                    .buttonStyle(.plain).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(reading ? theme.text3 : theme.accentText)
                    .lineLimit(1).disabled(reading)
                }
                Spacer(minLength: 0)
            }
            // Its glyph where a row's chevron is: the words need the width.
            .padding(.leading, 8 + CGFloat(depth) * 14).padding(.trailing, 8).padding(.vertical, 4)
            .background(
                RoundedRectangle(cornerRadius: ChromeRadius.control).strokeBorder(theme.accentText.opacity(keyed ? 0.8 : 0), lineWidth: 1.5).padding(.horizontal, 4)
            )
            .background { if keyed { RowMenuAnchor(model.keyAnchor) } }
            .contentShape(Rectangle())
            .onTapGesture { model.press(row.key) }
            .contextMenu { RowMenuEntries(DatabaseRowMenus.unread(row, unread, model: model)) }
            .id(row.key)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("databaseUnread")
        }
    }
}
