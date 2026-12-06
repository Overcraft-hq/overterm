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
        for connection in store.connections {
            let key = connection.id.uuidString
            rows.append(DatabaseTreeRow(key: key, parent: nil, connection: connection, role: .connection, expandable: true))
            guard expanded.contains(key) else { continue }
            if connection.kind.isStorage {
                guard let storage = storageSessions[connection.id], storage.isOpen else { continue }
                for bucket in storage.buckets {
                    appendFolder(&rows, connection: connection, storage: storage, bucket: bucket.name, prefix: "", key: "\(key)/\(bucket.name)", parent: key)
                }
                continue
            }
            let queries = saved(for: connection.id)
            if !queries.isEmpty {
                let savedKey = "\(key)/saved"
                rows.append(DatabaseTreeRow(key: savedKey, parent: key, connection: connection, role: .saved, expandable: true))
                if expanded.contains(savedKey) {
                    for query in queries {
                        rows.append(
                            DatabaseTreeRow(
                                key: Self.savedQueryKey(query), parent: savedKey, connection: connection, role: .savedQuery(query), expandable: false))
                    }
                }
            }
            guard let session = sessions[connection.id], session.isOpen, !connection.kind.isRedis, !connection.kind.isObservability else { continue }
            for schema in session.schemas {
                let schemaKey = "\(key)/\(schema)"
                rows.append(DatabaseTreeRow(key: schemaKey, parent: key, connection: connection, role: .schema(schema), expandable: true))
                guard expanded.contains(schemaKey), let tables = session.tables[schema] else { continue }
                for table in shownTables(tables) {
                    let tableKey = "\(key)/\(table.schema)/\(table.name)"
                    rows.append(DatabaseTreeRow(key: tableKey, parent: schemaKey, connection: connection, role: .table(table), expandable: true))
                    guard expanded.contains(tableKey) else { continue }
                    for column in session.columns(of: table.name, in: table.schema) {
                        rows.append(
                            DatabaseTreeRow(key: Self.columnKey(tableKey, column), parent: tableKey, connection: connection, role: .column(column), expandable: false))
                    }
                }
            }
        }
        return rows
    }

    private func appendFolder(
        _ rows: inout [DatabaseTreeRow], connection: DatabaseConnection, storage: StorageSession, bucket: String, prefix: String, key: String, parent: String
    ) {
        rows.append(DatabaseTreeRow(key: key, parent: parent, connection: connection, role: .folder(bucket: bucket, prefix: prefix), expandable: true))
        guard expanded.contains(key), let listing = storage.listing(bucket, prefix) else { return }
        for folder in listing.folders {
            appendFolder(&rows, connection: connection, storage: storage, bucket: bucket, prefix: folder, key: key + "/" + folder, parent: key)
        }
        for object in listing.objects {
            rows.append(
                DatabaseTreeRow(
                    key: Self.objectKey(key, object), parent: key, connection: connection, role: .object(bucket: bucket, object: object, parent: prefix),
                    expandable: false))
        }
    }

    /// The tables a schema shows under the filter.
    package func shownTables(_ tables: [CatalogTable]) -> [CatalogTable] {
        filter.isEmpty ? tables : tables.filter { $0.name.localizedCaseInsensitiveContains(filter) }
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
        if !expanded.contains(row.key) {
            setOpen(row, true)
        } else if let child = keyRows().first(where: { $0.parent == row.key }) {
            keyRow = child.key
        }
    }

    /// ←: an open folder closed, else the row above it in the tree.
    package func collapseKey() {
        guard let row = keyedRow else { return }
        if row.expandable, expanded.contains(row.key) {
            setOpen(row, false)
        } else if let parent = row.parent {
            keyRow = parent
        }
    }

    /// A folder opened — read as a click reads it — or closed.
    package func setOpen(_ row: DatabaseTreeRow, _ open: Bool) {
        guard open else {
            expanded.remove(row.key)
            return
        }
        expanded.insert(row.key)
        let connection = row.connection
        switch row.role {
        case .connection:
            if connection.kind.isStorage {
                let storage = self.storage(connection)
                Task { await storage.open() }
            } else {
                let session = self.session(connection)
                Task { await session.open() }
            }
        case .schema(let schema):
            let session = self.session(connection)
            Task {
                await session.loadTables(schema)
                await session.loadColumns(schema)
            }
        case .table(let table):
            let session = self.session(connection)
            Task { await session.loadColumns(table.schema) }
        case .folder(let bucket, let prefix):
            let storage = self.storage(connection)
            Task { await storage.load(bucket, prefix) }
        case .saved, .savedQuery, .column, .object:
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
