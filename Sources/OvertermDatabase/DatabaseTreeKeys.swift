import AppKit

/// A row of the Database panel as the keyboard walks it (DB-U1): its tree
/// key — what `DatabaseModel.expanded` holds for a folder —, the row above
/// it in the tree, and what it is. Redis's keys and the observability
/// kinds' names stay rows of the mouse: their connection and saved queries
/// are walked, what is under them is not.
package struct DatabaseTreeRow {
    package enum Role {
        case connection
        /// A connection's Saved folder.
        case saved
        case savedQuery(DatabaseModel.SavedQuery)
        case schema(String)
        case table(CatalogTable)
        case column(CatalogColumn)
        /// A bucket (prefix "") or a folder of one.
        case folder(bucket: String, prefix: String)
        case object(bucket: String, object: StorageObject, parent: String)
        /// A part that couldn't be read, its row the reason and Retry.
        case unread(DatabaseUnread)
        /// Found Here's: a database running beside the saved ones.
        case found(FoundDatabase)
    }

    package let key: String
    package let parent: String?
    package let connection: DatabaseConnection
    package let role: Role
    package let expandable: Bool
}

extension DatabaseModel {
    /// The rows the panel shows, top to bottom, as far as each is open and
    /// read — never a read of its own: a closed connection is one row.
    package func keyRows() -> [DatabaseTreeRow] {
        var rows: [DatabaseTreeRow] = []
        // In the panel's order: its groups, a collapsed one's left out (DB-G13).
        for connection in DatabaseConnectionGroups.shown(panelSections(), collapsed: collapsedGroups) {
            let key = connection.id.uuidString
            guard shows(connection) else { continue }
            rows.append(DatabaseTreeRow(key: key, parent: nil, connection: connection, role: .connection, expandable: true))
            guard isOpen(key) else { continue }
            func unread(_ part: DatabaseUnread.Part) { if let row = unreadRow(part, of: connection) { rows.append(row) } }
            if connection.kind.isStorage {
                unread(.connection)
                guard let storage = storageSessions[connection.id], storage.isOpen else { continue }
                unread(.buckets)
                for bucket in storage.buckets {
                    appendFolder(&rows, connection: connection, storage: storage, bucket: bucket.name, prefix: "", key: "\(key)/\(bucket.name)", parent: key)
                }
                continue
            }
            let queries = shownSaved(connection)
            if !queries.isEmpty {
                let savedKey = "\(key)/saved"
                rows.append(DatabaseTreeRow(key: savedKey, parent: key, connection: connection, role: .saved, expandable: true))
                if isOpen(savedKey) {
                    for query in queries {
                        rows.append(
                            DatabaseTreeRow(
                                key: Self.savedQueryKey(query), parent: savedKey, connection: connection, role: .savedQuery(query), expandable: false))
                    }
                }
            }
            unread(.connection)
            guard let session = sessions[connection.id], session.isOpen else { continue }
            unread(.schemas)
            // Redis's keys and the observability kinds' names are the
            // mouse's; what couldn't be read of them is walked.
            if connection.kind.isRedis {
                for schema in session.schemas where isOpen("\(key)/\(schema)") { unread(.redisKeys(RedisDriver.database(schema))) }
                continue
            }
            if connection.kind.isObservability {
                guard isOpen("\(key)/names") else { continue }
                unread(.names)
                for name in session.observabilityCatalog().names where isOpen("\(key)/names/\(name)") { unread(.values(name)) }
                continue
            }
            for schema in session.schemas {
                let schemaKey = "\(key)/\(schema)"
                rows.append(DatabaseTreeRow(key: schemaKey, parent: key, connection: connection, role: .schema(schema), expandable: true))
                guard isOpen(schemaKey) else { continue }
                unread(.tables(schema))
                guard let tables = session.tables[schema] else { continue }
                for table in shownTables(tables, session: session) {
                    let tableKey = "\(key)/\(table.schema)/\(table.name)"
                    rows.append(DatabaseTreeRow(key: tableKey, parent: schemaKey, connection: connection, role: .table(table), expandable: true))
                    guard isOpen(tableKey) else { continue }
                    unread(.columns(table))
                    for column in session.columns(of: table.name, in: table.schema) {
                        rows.append(
                            DatabaseTreeRow(key: Self.columnKey(tableKey, column), parent: tableKey, connection: connection, role: .column(column), expandable: false))
                    }
                    unread(.structure(table))
                }
            }
        }
        if !collapsedGroups.contains(DatabaseDiscovery.sectionTitle) {
            for found in listedFound() {
                rows.append(
                    DatabaseTreeRow(
                        key: found.key, parent: nil, connection: found.address ?? DatabaseConnection(name: found.name, kind: found.kind), role: .found(found),
                        expandable: false))
            }
        }
        return rows
    }

    private func appendFolder(
        _ rows: inout [DatabaseTreeRow], connection: DatabaseConnection, storage: StorageSession, bucket: String, prefix: String, key: String, parent: String
    ) {
        rows.append(DatabaseTreeRow(key: key, parent: parent, connection: connection, role: .folder(bucket: bucket, prefix: prefix), expandable: true))
        guard isOpen(key) else { return }
        defer { if let row = unreadRow(.folder(bucket: bucket, prefix: prefix, treeKey: key), of: connection) { rows.append(row) } }
        guard let listing = storage.listing(bucket, prefix) else { return }
        for folder in shownFolders(listing, bucket: bucket, key: key) {
            appendFolder(&rows, connection: connection, storage: storage, bucket: bucket, prefix: folder, key: key + "/" + folder, parent: key)
        }
        for object in shownObjects(listing) {
            rows.append(
                DatabaseTreeRow(
                    key: Self.objectKey(key, object), parent: key, connection: connection, role: .object(bucket: bucket, object: object, parent: prefix),
                    expandable: false))
        }
    }

    // MARK: The filter (DB-U11)

    /// Whether a name matches the filter; every name does with none.
    package func matches(_ name: String) -> Bool { filter.isEmpty || name.localizedCaseInsensitiveContains(filter) }

    /// Open in the tree: by hand, or to show a match of the filter.
    package func isOpen(_ key: String) -> Bool { expanded.contains(key) || revealed.contains(key) }

    /// Closed by hand: neither open nor held open by the filter.
    package func collapse(_ key: String) {
        expanded.remove(key)
        revealed.remove(key)
    }

    /// A connection shows when its name matches, or something already read under it does.
    package func shows(_ connection: DatabaseConnection) -> Bool {
        matches(connection.name) || revealed.contains(connection.id.uuidString)
    }

    /// A connection's saved queries under the filter: all of them when its
    /// own name matches, else those whose names do.
    package func shownSaved(_ connection: DatabaseConnection) -> [SavedQuery] {
        let queries = saved(for: connection.id)
        return filter.isEmpty || connection.name.localizedCaseInsensitiveContains(filter) ? queries : queries.filter { matches($0.name) }
    }

    /// A schema's tables under the filter: by name, or by a column already read.
    package func shownTables(_ tables: [CatalogTable], session: DatabaseSession? = nil) -> [CatalogTable] {
        guard !filter.isEmpty else { return tables }
        return tables.filter { table in
            matches(table.name) || (session?.columns(of: table.name, in: table.schema).contains { matches($0.name) } ?? false)
        }
    }

    /// A folder's subfolders under the filter: by name, or held open to show a match.
    package func shownFolders(_ listing: StorageListing, bucket: String, key: String) -> [String] {
        guard !filter.isEmpty else { return listing.folders }
        return listing.folders.filter { matches(Self.folderName($0)) || revealed.contains(key + "/" + $0) }
    }

    /// A folder's own name: `b` of `a/b/`.
    package static func folderName(_ prefix: String) -> String { prefix.split(separator: "/").last.map(String.init) ?? prefix }

    /// A folder's listed files under the filter — only those listed: a page not read isn't searched.
    package func shownObjects(_ listing: StorageListing) -> [StorageObject] {
        guard !filter.isEmpty else { return listing.objects }
        return listing.objects.filter { matches($0.name) }
    }

    /// What the filter can't see, said under it while it filters.
    package static let filterNote = "Matches connection and saved query names, and what is already read: tables, columns and listed files."

    /// The folders to open so that every match already read shows. Pure
    /// over what is in memory: nothing is read for it.
    package func reveals(_ filter: String) -> Set<String> {
        guard !filter.isEmpty else { return [] }
        func hit(_ name: String) -> Bool { name.localizedCaseInsensitiveContains(filter) }
        var keys = Set<String>()
        for connection in store.connections + unsaved {
            let key = connection.id.uuidString
            if saved(for: connection.id).contains(where: { hit($0.name) }) { keys.formUnion([key, "\(key)/saved"]) }
            if let session = sessions[connection.id], session.isOpen, !connection.kind.isRedis, !connection.kind.isObservability {
                for (schema, tables) in session.tables {
                    for table in tables {
                        let columnHit = session.columns(of: table.name, in: schema).contains { hit($0.name) }
                        if hit(table.name) || columnHit { keys.formUnion([key, "\(key)/\(schema)"]) }
                        if columnHit { keys.insert("\(key)/\(schema)/\(table.name)") }
                    }
                }
            }
            if let storage = storageSessions[connection.id], storage.isOpen {
                for (place, listing) in storage.listings where listing.objects.contains(where: { hit($0.name) }) || listing.folders.contains(where: { hit(Self.folderName($0)) }) {
                    guard let slash = place.firstIndex(of: "/") else { continue }
                    let bucket = String(place[..<slash])
                    let prefix = String(place[place.index(after: slash)...])
                    var folderKey = "\(key)/\(bucket)"
                    keys.formUnion([key, folderKey])
                    // Each level down to the listing: `a/`, then `a/b/`.
                    var walked = ""
                    for part in prefix.split(separator: "/") {
                        walked += String(part) + "/"
                        folderKey += "/" + walked
                        keys.insert(folderKey)
                    }
                }
            }
        }
        return keys
    }

    package static func savedQueryKey(_ query: SavedQuery) -> String { "\(query.connection.uuidString)/saved/\(query.id.uuidString)" }
    package static func columnKey(_ tableKey: String, _ column: CatalogColumn) -> String { "\(tableKey)#\(column.name)" }
    package static func objectKey(_ folderKey: String, _ object: StorageObject) -> String { "\(folderKey)#\(object.key)" }

    /// The row the keyboard stands on, while it is shown.
    package var keyedRow: DatabaseTreeRow? {
        guard let keyRow else { return nil }
        return keyRows().first { $0.key == keyRow }
    }

    /// A click on a row: the keyboard stands there, and the sidebar has it.
    package func press(_ key: String) {
        keyRow = key
        takeKeyboard()
    }

    /// ↑↓: the row above or below; the first (or last) when none is picked.
    package func moveKey(by step: Int) {
        keyRow = DatabaseTreeKeys.move(from: keyedRow?.key, by: step, in: keyRows().map(\.key))
    }

    /// →: a closed folder opened, an open one stepped into.
    package func expandKey() {
        guard let row = keyedRow else { return moveKey(by: 1) }
        guard row.expandable else { return }
        if !isOpen(row.key) {
            setOpen(row, true)
        } else if let child = keyRows().first(where: { $0.parent == row.key }) {
            keyRow = child.key
        }
    }

    /// ←: an open folder closed, else the row above it in the tree.
    package func collapseKey() {
        guard let row = keyedRow else { return }
        if row.expandable, isOpen(row.key) {
            setOpen(row, false)
        } else if let parent = row.parent {
            keyRow = parent
        }
    }

    /// A folder opened — read as a click reads it — or closed.
    package func setOpen(_ row: DatabaseTreeRow, _ open: Bool) {
        guard open else {
            collapse(row.key)
            return
        }
        expanded.insert(row.key)
        let connection = row.connection
        switch row.role {
        case .connection:
            if connection.kind.isStorage {
                let storage = self.storage(connection)
                Task { await storage.open(byPerson: true) }
            } else {
                let session = self.session(connection)
                Task { await session.open(byPerson: true) }
            }
        case .schema(let schema):
            let session = self.session(connection)
            Task { await session.loadSchema(schema) }
        case .table(let table):
            let session = self.session(connection)
            Task { await session.loadColumns(table.schema) }
        case .folder(let bucket, let prefix):
            let storage = self.storage(connection)
            Task { await storage.load(bucket, prefix) }
        case .saved, .savedQuery, .column, .object, .unread, .found:
            break
        }
    }
}

/// The panel's keys beyond the sidebar's own. Pure.
package enum DatabaseTreeKeys {
    /// Where the keyboard goes from `current` by `step` over `keys`: the
    /// first (or last) row when it stands on none; it stops at the ends.
    package static func move(from current: String?, by step: Int, in keys: [String]) -> String? {
        guard !keys.isEmpty else { return nil }
        guard let current, let at = keys.firstIndex(of: current) else { return step < 0 ? keys.last : keys.first }
        return keys[min(max(at + step, 0), keys.count - 1)]
    }
}
