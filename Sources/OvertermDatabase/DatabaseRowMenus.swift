import AppKit

/// The Database panel's row menus: one list a row, drawn by SwiftUI for
/// the right click and by AppKit for the keyboard's `m` (docs/vocabulary.md,
/// rule 16) — DB-U1. A verb a read-only connection refuses is listed greyed.
@MainActor
package enum DatabaseRowMenus {
    /// The menu of a row the keyboard walks; empty when it has none.
    package static func entries(_ row: DatabaseTreeRow, model: DatabaseModel, actions: DatabaseActions) -> [RowMenuEntry] {
        let connection = row.connection
        switch row.role {
        case .connection:
            return connection.kind.isStorage
                ? storageConnection(connection, session: model.storage(connection), model: model, actions: actions)
                : self.connection(connection, session: model.session(connection), model: model, actions: actions)
        case .saved: return []
        case .savedQuery(let query): return savedQuery(query, connection: connection, model: model, actions: actions)
        case .schema(let schema): return self.schema(schema, connection: connection, session: model.session(connection), actions: actions)
        case .table(let table): return self.table(table, connection: connection, actions: actions)
        case .column(let column): return self.column(column)
        case .unread(let unread): return self.unread(row, unread, model: model)
        case .found(let found): return self.found(found, actions: actions)
        case .folder(let bucket, let prefix):
            return folder(bucket: bucket, prefix: prefix, treeKey: row.key, session: model.storage(connection), model: model, actions: actions)
        case .object(let bucket, let object, let parent):
            return self.object(object, bucket: bucket, parent: parent, session: model.storage(connection), actions: actions)
        }
    }

    /// A part that couldn't be read: read again, or its words copied.
    package static func unread(_ row: DatabaseTreeRow, _ unread: DatabaseUnread, model: DatabaseModel) -> [RowMenuEntry] {
        [.item(unread.verb) { model.retry(row) }] + unread.steps.map { step in .item(step.title) { model.take(step, on: row) } }
            + [.item("Copy Error") { copy(unread.text) }]
    }

    /// A database found, not connected to: the form filled in, or
    /// connected to for this run alone.
    package static func found(_ found: FoundDatabase, actions: DatabaseActions) -> [RowMenuEntry] {
        [
            .item("New Connection…") { actions.openFound(found) },
            .item("Connect Without Saving") { actions.connectFound(found) },
            .divider,
            .item("Show in Docker") { actions.showFound(found) },
            .item("Copy Name") { copy(found.name) },
        ]
    }

    /// A connection of this run only: kept, or let go.
    private static func unsaved(_ connection: DatabaseConnection, actions: DatabaseActions) -> [RowMenuEntry] {
        [
            .divider,
            .item("Save…") { actions.saveUnsaved(connection) },
            .item("Forget…", destructive: true) { actions.forget(connection) },
        ]
    }

    // MARK: Databases

    package static func connection(_ connection: DatabaseConnection, session: DatabaseSession, model: DatabaseModel, actions: DatabaseActions) -> [RowMenuEntry] {
        var entries: [RowMenuEntry] = [.item("New Console") { actions.console(connection) }]
        if connection.kind.isRedis { entries.append(.item("Server Info") { actions.redisServer(session) }) }
        // Redis's own page is its Server Info: the shared one's reads are its agents'.
        if connection.kind.features.contains(.monitoring), !connection.kind.isRedis { entries.append(.item("Server") { actions.server(connection) }) }
        if connection.kind.features.contains(.users) { entries.append(.item("Users & Roles") { actions.users(connection) }) }
        if session.isOpen, session.transactionOpen {
            // The open transaction is rolled back with its connection (DB-G8).
            entries.append(
                .item("Disconnect…") {
                    actions.confirm(
                        DatabaseProduction.guarded(
                            WriteConfirmation(
                                title: "Disconnect “\(connection.name)”?", scope: connection.name,
                                detail: "A transaction the console opened is still open: disconnecting rolls it back — what it changed is lost.",
                                button: "Disconnect", destroys: true), on: connection)
                    ) { model.disconnect(connection) }
                })
        } else if session.isOpen {
            entries.append(.item("Disconnect") { model.disconnect(connection) })
        } else {
            entries.append(
                .item(session.lost ? "Reconnect" : "Connect") {
                    model.expanded.insert(connection.id.uuidString)
                    Task { await session.reconnect(byPerson: true) }
                })
        }
        // The checkout's migrations against it (DB-N6): a connection of the window's checkout.
        if let checkout = model.checkout, SQLParameters.dialect(connection.kind) != nil,
            connection.derivedFrom != nil || model.isHere(connection, checkout: checkout)
        {
            entries.append(.item("Migrations…") { actions.migrations(connection, checkout) })
        }
        if model.isUnsaved(connection.id) { return entries + from(connection) + unsaved(connection, actions: actions) }
        // Derived for a checkout's moved port (DB-N5): the saved one is edited, not this.
        if let from = connection.derivedFrom {
            let original = model.store.connection(from)
            return entries + [
                .divider,
                .unavailable(
                    "On this checkout's port \(model.located(connection).port.map(String.init) ?? "?"), from “\(original?.name ?? "a saved connection")”"),
            ] + (original.map { saved in [.item("Edit “\(saved.name)”…") { actions.edit(saved, nil) }] } ?? [])
        }
        // Two schemas side by side (DB-N3).
        if SQLParameters.dialect(connection.kind) != nil { entries.append(.item("Compare Schema With…") { actions.compareSchemas(connection) }) }
        // Bound to the window's checkout: listed first there, and first to its agents.
        if let checkout = model.checkout {
            let bound = model.isBound(connection, to: checkout)
            entries += [
                .divider,
                .item(bound ? "Unbind from This Checkout" : "Bind to This Checkout") { model.bind(connection, to: checkout, !bound) },
            ]
        }
        entries += from(connection)
        entries +=
            [
                .divider,
                .item("Edit Connection…") { actions.edit(connection, nil) },
                .item("Duplicate") { duplicate(connection, model: model, actions: actions) },
            ] + moves(connection, model: model, actions: actions) + [
                .item("Delete Connection…", destructive: true) { actions.delete(connection) }
            ]
        return entries
    }

    /// Where it came from, said.
    private static func from(_ connection: DatabaseConnection) -> [RowMenuEntry] {
        connection.origin.map { [.divider, .unavailable("From \($0.said)")] } ?? []
    }

    /// Move Up and Move Down among its group's (DB-G13); one that can't, left out.
    private static func moves(_ connection: DatabaseConnection, model: DatabaseModel, actions: DatabaseActions) -> [RowMenuEntry] {
        var entries: [RowMenuEntry] = []
        for (step, title) in [(-1, "Move Up"), (1, "Move Down")] where DatabaseConnectionGroups.moved(connection, by: step, in: model.store.connections) != nil {
            entries.append(
                .item(title) {
                    do {
                        try model.store.move(connection, by: step)
                    } catch {
                        actions.report(error)
                    }
                })
        }
        return entries
    }

    /// Duplicate: a copy with every secret of the connection's; a copy the
    /// store or the keychain refused is said, never dropped (DB-U6).
    package static func duplicate(_ connection: DatabaseConnection, model: DatabaseModel, actions: DatabaseActions) {
        do {
            try model.duplicate(connection)
        } catch {
            actions.report(error)
        }
    }

    package static func schema(_ schema: String, connection: DatabaseConnection, session: DatabaseSession, actions: DatabaseActions) -> [RowMenuEntry] {
        var entries: [RowMenuEntry] = []
        if connection.kind == .kafka {
            if schema == KafkaText.topicsSchema {
                // A write: asked in the console as any is; refused on a read-only connection.
                entries.append(
                    connection.readOnly
                        ? .unavailable("Create Topic…")
                        : .item("Create Topic…") {
                            actions.prompt("Create Topic", KafkaText.createPromptDetail) { name in
                                actions.run(connection, KafkaText.statement(.createTopic(KafkaWire.NewTopic(name: name))))
                            }
                        })
            }
            entries.append(.item("New Console") { actions.console(connection) })
        } else if connection.kind == .kafkaConnect {
            entries += [
                .item("List Connectors") { actions.run(connection, ConnectText.statement(.connectors)) },
                .item("Worker Info") { actions.run(connection, ConnectText.statement(.info)) },
                .item("New Console") { actions.console(connection) },
            ]
        } else if connection.kind == .ksqldb {
            if let show = KsqlText.show(schema) { entries.append(.item("Show \(schema.capitalized)") { actions.run(connection, show) }) }
            entries.append(.item("New Console") { actions.console(connection) })
        } else {
            entries.append(.item("Use as Default Schema") { session.schema = schema })
        }
        entries.append(.item("Copy Name") { copy(schema) })
        return entries
    }

    /// A write the connection may refuse: greyed on a read-only one.
    private static func write(_ title: String, _ connection: DatabaseConnection, destructive: Bool = false, _ action: @escaping @MainActor () -> Void)
        -> RowMenuEntry
    {
        connection.readOnly ? .unavailable(title) : .item(title, destructive: destructive, action: action)
    }

    package static func table(_ table: CatalogTable, connection: DatabaseConnection, actions: DatabaseActions, session: DatabaseSession? = nil) -> [RowMenuEntry] {
        let run = { (sql: String) in actions.run(connection, sql) }
        if connection.kind == .kafka, table.schema == KafkaText.topicsSchema {
            return [
                .item("Peek Newest 100") { run(select(table, limit: 100, on: connection)) },
                // Its new records as they come, as no group (KAFKA-7).
                .item("Follow New Messages") { run(KafkaText.statement(.tail(topic: table.name, partition: nil, from: .latest))) },
                .item("Show Configs") { run(KafkaText.statement(.configs(table.name))) },
                .item("New Console") { actions.console(connection) },
                .divider,
                // Its name typed in the question the console asks (`KafkaText.typedName`).
                write("Delete Topic…", connection, destructive: true) { run(KafkaText.statement(.deleteTopic(table.name))) },
                .divider,
                .item("Copy Name") { copy(table.name) },
            ]
        }
        if connection.kind == .kafka, table.schema == KafkaText.groupsSchema {
            return [
                .item("Show Lag") { run(select(table, limit: 100, on: connection)) },
                .item("New Console") { actions.console(connection) },
                .divider,
                // Each asked with its old → new first (`KafkaText.preview`), and only while the group is empty.
                write("Reset Offsets to Earliest…", connection) {
                    run(KafkaText.statement(.resetOffsets(group: table.name, topic: nil, to: .earliest, execute: true)))
                },
                write("Reset Offsets to Latest…", connection) {
                    run(KafkaText.statement(.resetOffsets(group: table.name, topic: nil, to: .latest, execute: true)))
                },
                .divider,
                .item("Copy Name") { copy(table.name) },
            ]
        }
        if connection.kind == .kafkaConnect, table.schema == ConnectText.connectorsSchema {
            let name = table.name
            return [
                .item("Status") { run(ConnectText.statement(.status(name))) },
                .item("Config") { run(ConnectText.statement(.config(name))) },
                .item("New Console") { actions.console(connection) },
                // Writes: run in the console as typed ones are; refused on a read-only connection.
                .divider,
                write("Pause", connection) { run(ConnectText.statement(.pause(name))) },
                write("Resume", connection) { run(ConnectText.statement(.resume(name))) },
                write("Restart", connection) { run(ConnectText.statement(.restart(name, task: nil, onlyFailed: false))) },
                write("Restart Failed Tasks", connection) { run(ConnectText.statement(.restart(name, task: nil, onlyFailed: true))) },
                .divider,
                // Its name typed in the question the console asks (`ConnectText.typedName`).
                write("Delete Connector…", connection, destructive: true) { run(ConnectText.statement(.delete(name))) },
                .divider,
                .item("Copy Name") { copy(name) },
            ]
        }
        if connection.kind == .ksqldb {
            var entries: [RowMenuEntry] = []
            if let browse = KsqlText.browse(table, limit: 100) { entries.append(.item(KsqlText.browseTitle(table)) { run(browse) }) }
            if table.schema == KsqlText.streamsSchema || table.schema == KsqlText.tablesSchema {
                entries.append(.item("Describe") { run("DESCRIBE \(KsqlText.identifier(table.name));") })
            }
            entries.append(.item("New Console") { actions.console(connection) })
            if table.schema == KsqlText.queriesSchema {
                // A write: asked as a destructive statement is; refused on a read-only connection.
                entries += [.divider, write("Terminate…", connection, destructive: true) { run("TERMINATE \(table.name);") }]
            }
            return entries + [.divider, .item("Copy Name") { copy(table.name) }]
        }
        if connection.kind == .kafkaConnect { return [.item("Copy Class") { copy(table.name) }] }
        if connection.kind.isMongo {
            return [
                .item("Find First 100") { run(select(table, limit: 100, on: connection)) },
                .item("New Console") { actions.console(connection) },
                .divider,
                .item("Copy Name") { copy(table.name) },
                .item("Copy Namespace") { copy("\(table.schema).\(table.name)") },
                .item("Copy find()") { copy(select(table, limit: 100, on: connection)) },
            ]
        }
        return [
            .item("Select Top 100") { run(select(table, limit: 100, on: connection)) },
            .item("New Console") { actions.console(connection) },
            .divider,
            .item("Copy Name") { copy(table.name) },
            .item("Copy Qualified Name") { copy(qualified(table, on: connection)) },
            .item("Copy SELECT") { copy(select(table, limit: 100, on: connection)) },
        ] + templateEntries(table, connection: connection, session: session, actions: actions)
            + ddlEntry(table, connection: connection, session: session, actions: actions)
            + importEntry(table, connection: connection, actions: actions)
    }

    /// Copy Statement (DB-N10): SELECT with every column named, and INSERT,
    /// UPDATE and DELETE written with the table's real columns — its key
    /// in the WHERE where the catalog says it. Its columns read when asked.
    private static func templateEntries(_ table: CatalogTable, connection: DatabaseConnection, session: DatabaseSession?, actions: DatabaseActions)
        -> [RowMenuEntry]
    {
        guard let session, SQLParameters.dialect(connection.kind) != nil else { return [] }
        let statements: [SQLTemplates.Statement] = table.isView ? [.select] : SQLTemplates.Statement.allCases
        return [
            .submenu(
                "Copy Statement",
                statements.map { statement in
                    .item(statement.title) {
                        Task { @MainActor in
                            let text = await template(statement, table: table, connection: connection, session: session)
                            // Its columns not read: no statement without them.
                            if let gap = session.gaps[.columns(table.schema)] {
                                return actions.report(DatabaseError.failed("\(table.name)'s columns weren't read: \(gap.said)"))
                            }
                            copy(text)
                        }
                    }
                })
        ]
    }

    /// A table's statement, its columns and key read first.
    package static func template(_ statement: SQLTemplates.Statement, table: CatalogTable, connection: DatabaseConnection, session: DatabaseSession) async -> String {
        await session.loadColumns(table.schema)
        let columns = session.columns(of: table.name, in: table.schema).map(\.name)
        var key: [String] = []
        if statement == .update || statement == .delete, TableStructure.kinds.contains(connection.kind),
            let structure = await session.loadStructure(table.name, in: table.schema, isView: table.isView)
        {
            key = columns.filter { structure.columns[$0]?.primary == true }
        }
        return SQLTemplates.make(statement, table: qualified(table, on: connection), columns: columns, key: key) { quote($0, on: connection) }
    }

    /// Import CSV… (DB-G9): a table's, where rows are added — never a view's, nor on a read-only connection.
    private static func importEntry(_ table: CatalogTable, connection: DatabaseConnection, actions: DatabaseActions) -> [RowMenuEntry] {
        guard CSVImport.kinds.contains(connection.kind), !table.isView, !connection.readOnly else { return [] }
        return [.divider, .item("Import CSV…") { actions.importCSV(connection, table) }]
    }

    /// Copy DDL (DB-G4): the table's definition, read when asked.
    private static func ddlEntry(_ table: CatalogTable, connection: DatabaseConnection, session: DatabaseSession?, actions: DatabaseActions) -> [RowMenuEntry] {
        guard let session, TableStructure.kinds.contains(connection.kind) else { return [] }
        return [
            .item("Copy DDL") {
                Task { @MainActor in
                    let structure = await session.loadStructure(table.name, in: table.schema, isView: table.isView)
                    if let ddl = structure?.ddl {
                        copy(ddl)
                    } else {
                        actions.report(DatabaseError.failed("\(table.name)'s definition wasn't read" + (structure?.failure.map { ": \($0)" } ?? ".")))
                    }
                }
            }
        ]
    }

    package static func column(_ column: CatalogColumn) -> [RowMenuEntry] {
        [.item("Copy Name") { copy(column.name) }]
    }

    /// A saved query: into the console (its click), Run, its text copied,
    /// renamed, deleted — asked first (DB-U10).
    package static func savedQuery(_ query: DatabaseModel.SavedQuery, connection: DatabaseConnection, model: DatabaseModel, actions: DatabaseActions)
        -> [RowMenuEntry]
    {
        [
            .item("Insert into Console") { actions.insert(connection, query.text) },
            .item("Run") { actions.run(connection, query.text) },
            .item("Copy Query") { copy(query.text) },
            .divider,
            .item("Rename…") { actions.rename("Rename Query", query.name) { model.rename(query, to: $0) } },
            .item("Delete…", destructive: true) { actions.deleteSaved(query) },
        ]
    }

    package static func qualified(_ table: CatalogTable, on connection: DatabaseConnection) -> String {
        switch connection.kind {
        case .elasticsearch, .opensearch: return table.name
        case .sqlite: return quote(table.name, on: connection)
        case .bigquery: return SQLDialect.bigquery.identifier("\(connection.project).\(table.schema).\(table.name)")
        default: return "\(quote(table.schema, on: connection)).\(quote(table.name, on: connection))"
        }
    }

    /// A name quoted only when it has to be.
    package static func quote(_ name: String, on connection: DatabaseConnection) -> String {
        let plain = name.range(of: #"^[a-z_][a-z0-9_]*$"#, options: .regularExpression) != nil
        if plain { return name }
        return switch connection.kind {
        case .mysql, .mariadb: SQLDialect.mysql.identifier(name)
        case .clickhouse: SQLDialect.clickhouse.identifier(name)
        default: SQLDialect.postgres.identifier(name)
        }
    }

    /// The statement its row's first verb shows a table's rows with; nil
    /// for what has none (a connector's plugin).
    package static func rows(of table: CatalogTable, on connection: DatabaseConnection) -> String? {
        switch connection.kind {
        case .ksqldb: KsqlText.browse(table, limit: 100)
        case .kafkaConnect: table.schema == ConnectText.connectorsSchema ? ConnectText.statement(.status(table.name)) : nil
        default: connection.kind.isRedis || connection.kind.isObservability || connection.kind.isStorage ? nil : select(table, limit: 100, on: connection)
        }
    }

    package static func select(_ table: CatalogTable, limit: Int, on connection: DatabaseConnection) -> String {
        if connection.kind.isMongo { return MongoText.find(table.name, in: table.schema, limit: limit) }
        // An index's documents, as Kibana's Dev Tools asks for them — with
        // their versions, which an edit of them is made on.
        if connection.kind.isSearch { return "GET /\(table.name)/_search\n{\n  \"size\": \(limit),\n  \"seq_no_primary_term\": true\n}" }
        return DatabaseKind.browseStatement(connection, table: table, limit: limit) ?? "SELECT * FROM \(qualified(table, on: connection)) LIMIT \(limit);"
    }

    // MARK: Storage

    package static func storageConnection(_ connection: DatabaseConnection, session: StorageSession, model: DatabaseModel, actions: DatabaseActions)
        -> [RowMenuEntry]
    {
        var entries: [RowMenuEntry] = [.item("Refresh") { Task { await session.refresh() } }]
        if !connection.readOnly {
            entries.append(
                .item("New Bucket…") { actions.prompt("New Bucket", "In \(connection.name)") { name in Task { await session.newBucket(name) } } })
        }
        entries.append(.divider)
        if session.isOpen { entries.append(.item("Disconnect") { model.disconnect(connection) }) }
        if connection.origin != nil { entries += from(connection).dropFirst() + [.divider] }
        if model.isUnsaved(connection.id) { return entries + unsaved(connection, actions: actions).dropFirst() }
        entries +=
            [
                .item("Edit Connection…") { actions.edit(connection, nil) },
                .item("Duplicate") { duplicate(connection, model: model, actions: actions) },
            ] + moves(connection, model: model, actions: actions) + [
                .item("Delete Connection…", destructive: true) { actions.delete(connection) }
            ]
        return entries
    }

    package static func folder(bucket: String, prefix: String, treeKey: String, session: StorageSession, model: DatabaseModel, actions: DatabaseActions)
        -> [RowMenuEntry]
    {
        let readOnly = session.connection.readOnly
        var entries: [RowMenuEntry] = []
        if !readOnly {
            entries += [
                .item("Upload Files…") { actions.upload(session, bucket, prefix) },
                .item("New Folder…") {
                    actions.prompt("New Folder", "In \(session.client.path(bucket: bucket, key: prefix))") { name in
                        model.expanded.insert(treeKey)
                        Task { await session.newFolder(name, in: bucket, prefix: prefix) }
                    }
                },
            ]
        }
        entries += [
            .item("Refresh") { Task { await session.refresh(bucket, prefix) } },
            .divider,
            .item("Copy Path") { copy(session.client.path(bucket: bucket, key: prefix)) },
        ]
        if !prefix.isEmpty, !readOnly {
            entries += [
                .divider,
                .item("Delete Folder…", destructive: true) {
                    Task {
                        guard let keys = await session.keys(for: prefix, in: bucket) else { return }
                        let parent = String(prefix.dropLast().split(separator: "/").dropLast().joined(separator: "/"))
                        actions.deleteObjects(session, bucket, keys.isEmpty ? [prefix] : keys + [prefix], parent.isEmpty ? "" : parent + "/")
                    }
                },
            ]
        }
        return entries
    }

    package static func object(_ object: StorageObject, bucket: String, parent: String, session: StorageSession, actions: DatabaseActions) -> [RowMenuEntry] {
        var entries: [RowMenuEntry] = [
            .item("Open") { actions.openObject(session, bucket, object) },
            .item("Download…") { actions.download(session, bucket, object) },
            .divider,
            .item("Copy Path") { copy(session.client.path(bucket: bucket, key: object.key)) },
        ]
        // S3's link is presigned: how long it stays good is picked (DB-G11).
        if session.connection.kind == .s3 {
            entries.append(
                .submenu(
                    "Copy Link",
                    StorageCopy.linkLifetimes.map { lifetime in
                        .item(lifetime.title) { actions.copyLinkValid(session, bucket, object.key, lifetime.seconds) }
                    }))
        } else {
            entries.append(.item("Copy Link") { actions.copyLink(session, bucket, object.key) })
        }
        if !session.connection.readOnly {
            // Copied on the server; Rename and Move delete the old key once
            // the copy is there. Asked first over a file already at the
            // target, and always on production (`StorageCopy.question`).
            let key = object.key
            entries += [
                .divider,
                .item("Rename…") {
                    actions.rename("Rename \(StorageCopy.name(of: key))", StorageCopy.name(of: key)) { name in
                        guard let renamed = StorageCopy.renamed(key, to: name) else { return }
                        copyObject(key, to: renamed, move: true, bucket: bucket, parent: parent, session: session, actions: actions)
                    }
                },
                .item("Move…") {
                    actions.rename("Move \(StorageCopy.name(of: key)) — its whole key", key) { typed in
                        guard let moved = StorageCopy.moved(to: typed) else { return }
                        copyObject(key, to: moved, move: true, bucket: bucket, parent: parent, session: session, actions: actions)
                    }
                },
                .item("Copy…") {
                    actions.rename("Copy \(StorageCopy.name(of: key)) to", StorageCopy.copyName(key)) { typed in
                        guard let target = StorageCopy.moved(to: typed) else { return }
                        copyObject(key, to: target, move: false, bucket: bucket, parent: parent, session: session, actions: actions)
                    }
                },
                .divider,
                .item("Delete…", destructive: true) { actions.deleteObjects(session, bucket, [object.key], parent) },
            ]
        }
        return entries
    }

    /// A Rename, Move or Copy of a stored file: whether the target is
    /// taken read first, then asked where `StorageCopy.question` says.
    private static func copyObject(
        _ key: String, to target: String, move: Bool, bucket: String, parent: String, session: StorageSession, actions: DatabaseActions
    ) {
        guard key != target else { return }
        Task { @MainActor in
            let exists = await session.exists(target, in: bucket)
            let path = session.client.path(bucket: bucket, key: target)
            guard let question = StorageCopy.question(key, to: target, move: move, exists: exists, path: path, on: session.connection) else {
                await session.copy(key, in: bucket, to: target, move: move, refreshing: parent)
                return
            }
            actions.confirm(question) {
                Task { await session.copy(key, in: bucket, to: target, move: move, refreshing: parent) }
            }
        }
    }

    package static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}
