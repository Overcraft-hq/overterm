import AppKit
import SwiftUI

/// What the Database panel asks the window to do.
package struct DatabaseActions {
    /// New Connection… (a kind preset), Edit Connection… (nil: new).
    package var edit: (DatabaseConnection?, DatabaseKind?) -> Void
    package var delete: (DatabaseConnection) -> Void
    /// The connection's console in the editor.
    package var console: (DatabaseConnection) -> Void
    /// A query in the connection's console, run.
    package var run: (DatabaseConnection, String) -> Void
    /// A stored file in the right-hand pane.
    package var openObject: (StorageSession, String, StorageObject) -> Void = { _, _, _ in }
    /// Asks for a name (title, what it is for), then does it.
    package var prompt: (_ title: String, _ detail: String, _ done: @escaping (String) -> Void) -> Void = { _, _, _ in }
    /// Asks before deleting these keys, then deletes them.
    package var deleteObjects: (StorageSession, String, [String], _ refreshing: String) -> Void = { _, _, _, _ in }
    /// Files picked in an open panel, uploaded to bucket/prefix.
    package var upload: (StorageSession, String, String) -> Void = { _, _, _ in }
    package var download: (StorageSession, String, StorageObject) -> Void = { _, _, _ in }
    package var copyLink: (StorageSession, String, String) -> Void = { _, _, _ in }
    /// A presigned link good for so long (DB-G11).
    package var copyLinkValid: (StorageSession, String, String, TimeInterval) -> Void = { _, _, _, _ in }
    /// A Redis key's page in the right-hand pane.
    package var openRedisKey: (DatabaseSession, Int, String) -> Void = { _, _, _ in }
    /// The new-key page, for a database.
    package var newRedisKey: (DatabaseSession, Int) -> Void = { _, _ in }
    /// The server's page.
    package var redisServer: (DatabaseSession) -> Void = { _ in }
    /// A SQL connection's Server page (monitoring), and its Users page.
    package var server: (DatabaseConnection) -> Void = { _ in }
    package var users: (DatabaseConnection) -> Void = { _ in }
    /// Asks, then deletes the key.
    package var deleteRedisKey: (DatabaseSession, Int, String) -> Void = { _, _, _ in }
    /// Asks for a new name (title, the current one), then gives it.
    package var rename: (_ title: String, _ current: String, _ done: @escaping (String) -> Void) -> Void = { _, _, _ in }
    /// Says what went wrong, in the window (a Duplicate the keychain refused).
    package var report: (Error) -> Void = { _ in }
    /// Import CSV… on a table: the file picked, matched, asked, run (DB-G9).
    package var importCSV: (DatabaseConnection, CatalogTable) -> Void = { _, _ in }
    /// Asked on the window's sheet; `then` on its button (a Disconnect over an open transaction).
    package var confirm: (WriteConfirmation, @escaping () -> Void) -> Void = { _, _ in }
    /// A query into the connection's console at the caret, not run (a saved query's click).
    package var insert: (DatabaseConnection, String) -> Void = { _, _ in }
    /// Asks, then deletes the saved query.
    package var deleteSaved: (DatabaseModel.SavedQuery) -> Void = { _ in }
    /// Compare Schema With… (DB-N3): the window's sheet.
    package var compareSchemas: (DatabaseConnection) -> Void = { _ in }
    /// Migrations… (DB-N6): the checkout's migrations against the connection, in a sheet.
    package var migrations: (DatabaseConnection, _ checkout: String) -> Void = { _, _ in }
    /// A command typed into a new tab in a folder, never run (DB-N6).
    package var typeInTab: (_ command: String, _ folder: String) -> Void = { _, _ in }

    /// Found Here's: the form filled in; connected to without being saved;
    /// its container on Docker's page.
    package var openFound: (FoundDatabase) -> Void = { _ in }
    package var connectFound: (FoundDatabase) -> Void = { _ in }
    package var showFound: (FoundDatabase) -> Void = { _ in }
    /// A connection of this run only: the form that saves it; asked, then let go.
    package var saveUnsaved: (DatabaseConnection) -> Void = { _ in }
    package var forget: (DatabaseConnection) -> Void = { _ in }
    /// The panel's checkout, as it shows or changes: the app's model takes the front window's.
    package var showCheckout: @MainActor (String?) -> Void = { checkout in
        if DatabaseModel.shared.checkout != checkout { DatabaseModel.shared.checkout = checkout }
    }

    package init(
        edit: @escaping (DatabaseConnection?, DatabaseKind?) -> Void, delete: @escaping (DatabaseConnection) -> Void, console: @escaping (DatabaseConnection) -> Void,
        run: @escaping (DatabaseConnection, String) -> Void, openObject: @escaping (StorageSession, String, StorageObject) -> Void = { _, _, _ in },
        prompt: @escaping (_ title: String, _ detail: String, _ done: @escaping (String) -> Void) -> Void = { _, _, _ in },
        deleteObjects: @escaping (StorageSession, String, [String], _ refreshing: String) -> Void = { _, _, _, _ in }, upload: @escaping (StorageSession, String, String) -> Void = { _, _, _ in },
        download: @escaping (StorageSession, String, StorageObject) -> Void = { _, _, _ in }, copyLink: @escaping (StorageSession, String, String) -> Void = { _, _, _ in },
        openRedisKey: @escaping (DatabaseSession, Int, String) -> Void = { _, _, _ in }, newRedisKey: @escaping (DatabaseSession, Int) -> Void = { _, _ in },
        redisServer: @escaping (DatabaseSession) -> Void = { _ in }, server: @escaping (DatabaseConnection) -> Void = { _ in }, users: @escaping (DatabaseConnection) -> Void = { _ in },
        deleteRedisKey: @escaping (DatabaseSession, Int, String) -> Void = { _, _, _ in },
        rename: @escaping (_ title: String, _ current: String, _ done: @escaping (String) -> Void) -> Void = { _, _, _ in }
    ) {
        self.edit = edit
        self.delete = delete
        self.console = console
        self.run = run
        self.openObject = openObject
        self.prompt = prompt
        self.deleteObjects = deleteObjects
        self.upload = upload
        self.download = download
        self.copyLink = copyLink
        self.openRedisKey = openRedisKey
        self.newRedisKey = newRedisKey
        self.redisServer = redisServer
        self.server = server
        self.users = users
        self.deleteRedisKey = deleteRedisKey
        self.rename = rename
    }
}

/// The sidebar's Database panel: the saved connections, and under each one
/// its schemas, their tables and views, their columns — read as each opens.
package struct DatabasePanelView: View {
    @ObservedObject package var model: DatabaseModel
    @ObservedObject package var store: DatabaseStore
    @ObservedObject package var theme: ChromeTheme
    package let actions: DatabaseActions
    /// The window's checkout: its connections first (DB-N5).
    package var checkout: String?

    package init(model: DatabaseModel, store: DatabaseStore, theme: ChromeTheme, actions: DatabaseActions, checkout: String? = nil) {
        self._model = ObservedObject(wrappedValue: model)
        self._store = ObservedObject(wrappedValue: store)
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
        self.checkout = checkout
    }

    package var body: some View {
        VStack(spacing: 0) {
            header
            if let note = DatabaseStore.unreadNote(store.unreadCount) { fileNote(note).accessibilityIdentifier("databaseUnreadNote") }
            ForEach([store.fileNote].compactMap { $0 } + model.fileNotes, id: \.self) { note in
                fileNote(note).accessibilityIdentifier("databaseFileNote")
            }
            if !model.hasConnections {
                empty
            } else {
                filterField
                if !model.filter.isEmpty {
                    // What it searches, said while it does (DB-U11).
                    Text(verbatim: DatabaseModel.filterNote).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                        .fixedSize(horizontal: false, vertical: true).padding(.horizontal, 12).padding(.bottom, 4)
                        .accessibilityIdentifier("databaseFilterNote")
                }
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            // Its groups, each folded by its header (DB-G13). One
                            // list, not one a group: a connection marked production
                            // moves to another group, and a row moved between two
                            // ForEaches kept drawing the connection as it was.
                            ForEach(DatabaseConnectionGroups.rows(model.panelSections(for: checkout), collapsed: model.collapsedGroups, shows: model.shows)) { row in
                                switch row {
                                case .header(let title, let count, let production): groupHeader(title, count: count, production: production)
                                case .connection(let connection):
                                    if connection.kind.isStorage {
                                        StorageTree(
                                            connection: connection, session: model.storage(connection), model: model, theme: theme, actions: actions)
                                    } else {
                                        ConnectionTree(
                                            connection: connection, session: model.session(connection), model: model, theme: theme, actions: actions)
                                    }
                                }
                            }
                            foundRows
                        }
                        .padding(.vertical, 4)
                    }
                    // The row the keyboard picks is brought into view.
                    .onChange(of: model.keyRow) { _, picked in
                        guard let picked else { return }
                        proxy.scrollTo(picked)
                    }
                }
                TransfersFooter(model: model, theme: theme)
            }
        }
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
        .clipped()
        // The window's checkout's connections first (DB-N5); the model's is the front window's.
        .onAppear { actions.showCheckout(checkout) }
        .onChange(of: checkout) { _, now in actions.showCheckout(now) }
    }

    /// What a file of the panel's lost or couldn't say, above the list.
    private func fileNote(_ note: String) -> some View {
        Text(verbatim: note).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            .fixedSize(horizontal: false, vertical: true).padding(.horizontal, 12).padding(.bottom, 6)
    }

    private var header: some View {
        PanelHeader(title: "Database", group: nil, theme: theme) {
            Menu {
                foundMenu
                kindMenu
            } label: {
                Image(systemName: "plus").font(.system(size: ChromeMetrics.text(11))).frame(width: 22, height: 22)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("New Connection")
            .accessibilityLabel("New Connection")
            .accessibilityIdentifier("databaseNew")
            PanelHeaderButton(
                symbol: "arrow.clockwise", help: "Read the catalogs and buckets again",
                action: {
                    for session in model.sessions.values where session.isOpen { Task { await session.reloadCatalog() } }
                    for storage in model.storageSessions.values where storage.isOpen { Task { await storage.refresh() } }
                }, theme: theme
            )
            .accessibilityLabel("Refresh")
        }
    }

    private var filterField: some View {
        HStack(spacing: 4) {
            Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            TextField("Filter", text: $model.filter).textFieldStyle(.plain).font(.system(size: ChromeMetrics.text(12)))
        }
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(24))
        .quietGround(theme)
        .padding(.horizontal, 8)
        .padding(.bottom, 4)
    }

    /// Nothing saved: what was found running first, then a new one by hand.
    private var empty: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                Text("No connections yet").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                    .padding(.horizontal, 12).padding(.top, 8)
                Text(verbatim: "Passwords and keys stay in your keychain.")
                    .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 12).padding(.top, 4).padding(.bottom, 8)
                foundRows
                VStack(alignment: .leading, spacing: 12) {
                    emptyVerb("New Connection…", symbol: "plus") { actions.edit(nil, nil) }.accessibilityIdentifier("databaseEmptyNew")
                    emptyVerb("Import URLs…", symbol: "square.and.arrow.down", action: importURLs).accessibilityIdentifier("databaseEmptyImport")
                }
                .padding(.horizontal, 12).padding(.vertical, 8)
            }
        }
    }

    private func emptyVerb(_ title: String, symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { Label(title, systemImage: symbol).font(.system(size: ChromeMetrics.text(12))) }
            .buttonStyle(.plain)
            .foregroundStyle(theme.accentText)
    }

    /// The databases running beside the saved ones, under their own header.
    @ViewBuilder private var foundRows: some View {
        let found = model.listedFound(for: checkout)
        if !found.isEmpty {
            groupHeader(DatabaseDiscovery.sectionTitle, count: found.count, production: false)
            if !model.collapsedGroups.contains(DatabaseDiscovery.sectionTitle) {
                ForEach(found) { one in FoundRow(found: one, model: model, theme: theme, actions: actions) }
            }
        }
    }

    /// The "+" menu's first: what was found, each to its form.
    @ViewBuilder private var foundMenu: some View {
        let found = model.listedFound(for: checkout)
        if !found.isEmpty {
            Section(DatabaseDiscovery.sectionTitle) {
                ForEach(found) { one in
                    Button {
                        actions.openFound(one)
                    } label: {
                        Text(verbatim: "\(one.name) — \(one.detail)")
                    }
                }
            }
        }
    }

    /// New Connection's kinds, a section a family.
    @ViewBuilder private var kindMenu: some View {
        ForEach(DatabaseKind.families) { entry in
            Section(entry.family.title) {
                ForEach(entry.kinds) { kind in
                    Button(kind.title) { actions.edit(nil, kind) }
                }
            }
        }
        Divider()
        // Plain text only: URLs pasted, never another client's files (DB-G13).
        Button("Import Connection URLs…") { importURLs() }
    }

    /// A group's header: its name and count, a click folding it; red over
    /// connections marked production.
    private func groupHeader(_ title: String, count: Int, production: Bool) -> some View {
        let folded = model.collapsedGroups.contains(title)
        return HStack(spacing: 4) {
            Image(systemName: folded ? "chevron.right" : "chevron.down").font(.system(size: ChromeMetrics.text(8), weight: .semibold)).frame(width: 10)
            Text(verbatim: title.uppercased()).font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                .foregroundStyle(production ? Color(nsColor: WriteConfirmation.productionRed) : theme.text3)
            Text(verbatim: "\(count)").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 10)
        .padding(.top, 6)
        .padding(.bottom, 2)
        .contentShape(Rectangle())
        .onTapGesture {
            if folded { model.collapsedGroups.remove(title) } else { model.collapsedGroups.insert(title) }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("databaseGroup-\(title)")
    }

    private func importURLs() {
        actions.prompt(
            "Import Connection URLs", "Paste postgres://, mysql://, mariadb://, redshift:// or clickhouse:// URLs — any number, separated by spaces or commas. A password in one goes to the keychain."
        ) { text in
            DatabasePanelView.importConnections(text, store: store, report: actions.report)
        }
    }

    /// The URLs' connections saved, each password to the keychain; what
    /// couldn't be read said by count, never echoed.
    package static func importConnections(_ text: String, store: DatabaseStore, report: (Error) -> Void) {
        let (found, skipped) = DatabaseURLImport.parse(text, existing: store.connections.map(\.name))
        for item in found {
            do {
                try store.save(item.connection, password: item.password)
            } catch {
                report(error)
            }
        }
        if !skipped.isEmpty {
            report(
                DatabaseError.failed(
                    "\(found.count) connection\(found.count == 1 ? "" : "s") added; \(skipped.count) not read — Overterm reads postgres://, mysql://, mariadb://, redshift:// and clickhouse:// URLs."))
        }
    }
}

/// A database found: its name, and beneath it what it is and whether it can
/// be reached — wrapped, so a narrow panel still says the whole state.
private struct FoundRow: View {
    let found: FoundDatabase
    @ObservedObject var model: DatabaseModel
    @ObservedObject var theme: ChromeTheme
    let actions: DatabaseActions
    @State private var hovering = false

    var body: some View {
        let keyed = model.keyRow == found.key
        HStack(spacing: 4) {
            Color.clear.frame(width: 10, height: 1)
            Image(systemName: found.kind.symbol).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).frame(width: 14)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: found.name).font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(found.state == .running ? theme.text : theme.text2).lineLimit(1).truncationMode(.middle)
                Text(verbatim: found.detail).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .frame(minHeight: ChromeMetrics.row(36))
        .background(
            RoundedRectangle(cornerRadius: ChromeRadius.control)
                .fill(hovering ? theme.rowHover : .clear)
                .overlay(RoundedRectangle(cornerRadius: ChromeRadius.control).strokeBorder(theme.accentText.opacity(keyed ? 0.8 : 0), lineWidth: 1.5))
                .padding(.horizontal, 4)
        )
        .background { if keyed { RowMenuAnchor(model.keyAnchor) } }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture {
            model.press(found.key)
            actions.openFound(found)
        }
        .help("\(found.name) — \(found.detail). Click for its connection, filled in." as String)
        .id(found.key)
        .contextMenu { RowMenuEntries(DatabaseRowMenus.found(found, actions: actions)) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("databaseFound-\(found.name)")
    }
}

/// A connection and what is under it, as far as it is open.
private struct ConnectionTree: View {
    let connection: DatabaseConnection
    @ObservedObject var session: DatabaseSession
    @ObservedObject var model: DatabaseModel
    @ObservedObject var theme: ChromeTheme
    let actions: DatabaseActions

    private var key: String { connection.id.uuidString }

    var body: some View {
        TreeRow(
            depth: 0, open: model.isOpen(key), symbol: connection.kind.symbol, title: connection.name, detail: model.whereabouts(connection),
            help: model.help(connection), dot: dot, theme: theme, keyed: model.keyRow == key, anchor: model.keyAnchor, production: connection.isProduction
        ) {
            model.press(key)
            toggle(key) { await session.open(byPerson: true) }
        }
        .id(key)
        .contextMenu { RowMenuEntries(DatabaseRowMenus.connection(connection, session: session, model: model, actions: actions)) }
        .accessibilityIdentifier("connection-\(connection.name)")
        if model.isOpen(key) {
            SavedQueriesTree(connection: connection, model: model, theme: theme, actions: actions)
            switch session.state {
            case .connecting:
                note("Connecting…", depth: 1)
            case .failed:
                // One that went while open (DB-U7) is reconnected here too.
                unread(.connection, depth: 1)
            case .open:
                unread(.schemas, depth: 1)
                if session.schemas.isEmpty, session.gaps[.schemas] == nil {
                    note(session.schemasStale ? "Reading…" : "No \(connection.kind.schemaNoun)s", depth: 1)
                }
                if connection.kind.isObservability {
                    ObservabilityTree(
                        connection: connection, session: session, catalog: session.observabilityCatalog(), model: model, theme: theme,
                        actions: actions)
                } else if connection.kind.isRedis {
                    ForEach(session.schemas, id: \.self) { schema in
                        RedisDatabaseTree(
                            treeKey: "\(key)/\(schema)", db: RedisDriver.database(schema), session: session,
                            browser: session.browser(RedisDriver.database(schema)), model: model, theme: theme, actions: actions)
                    }
                } else {
                    ForEach(session.schemas, id: \.self) { schema in schemaTree(schema) }
                }
            case .closed:
                EmptyView()
            }
        }
    }

    private var dot: StatusDot? {
        DatabaseStatusDot.dot(session.state, theme: theme)
    }

    @ViewBuilder private func schemaTree(_ schema: String) -> some View {
        let key = "\(self.key)/\(schema)"
        TreeRow(
            depth: 1, open: model.isOpen(key), symbol: "folder", title: schema,
            detail: session.schema == schema ? "default" : nil, dot: nil, theme: theme, keyed: model.keyRow == key, anchor: model.keyAnchor
        ) {
            model.press(key)
            toggle(key) { await session.loadSchema(schema) }
        }
        .id(key)
        .contextMenu { RowMenuEntries(DatabaseRowMenus.schema(schema, connection: connection, session: session, actions: actions)) }
        if model.isOpen(key) {
            if let tables = session.tables[schema] {
                let shown = model.shownTables(tables, session: session)
                if shown.isEmpty { note(tables.isEmpty ? "No tables" : "Nothing matches", depth: 2) }
                ForEach(shown, id: \.self) { table in tableTree(table) }
            } else if session.gaps[.tables(schema)] != nil {
                unread(.tables(schema), depth: 2)
            } else {
                note("Reading…", depth: 2)
            }
        }
    }

    @ViewBuilder private func tableTree(_ table: CatalogTable) -> some View {
        let key = "\(self.key)/\(table.schema)/\(table.name)"
        TreeRow(
            depth: 2, open: model.isOpen(key), symbol: table.isView ? "eye" : "tablecells", title: table.name, detail: table.detail,
            dot: nil, theme: theme, keyed: model.keyRow == key, anchor: model.keyAnchor
        ) {
            model.press(key)
            toggle(key) { await session.loadColumns(table.schema) }
        }
        .id(key)
        .contextMenu { RowMenuEntries(DatabaseRowMenus.table(table, connection: connection, actions: actions, session: session)) }
        if model.isOpen(key) {
            let columns = session.columns(of: table.name, in: table.schema)
            // Keys, defaults and indexes, read as the table opens (DB-G4).
            let structure = session.structures[DatabaseSession.structureKey(table.name, in: table.schema)]
            if session.columns[table.schema] == nil {
                if session.gaps[.columns(table.schema)] != nil { unread(.columns(table), depth: 3) } else { note("Reading…", depth: 3) }
            }
            ForEach(columns, id: \.self) { column in
                let columnKey = DatabaseModel.columnKey(key, column)
                let facts = structure?.columns[column.name]
                TreeRow(
                    depth: 3, open: nil, symbol: facts?.primary == true ? "key.fill" : facts?.references != nil ? "link" : "line.3.horizontal",
                    title: column.name, detail: [column.type, facts?.marks].compactMap { $0 }.joined(separator: " · "), dot: nil, theme: theme,
                    keyed: model.keyRow == columnKey, anchor: model.keyAnchor
                ) { model.press(columnKey) }
                .id(columnKey)
                .help(Self.columnHelp(column, facts))
                .contextMenu { RowMenuEntries(DatabaseRowMenus.column(column)) }
            }
            if let structure, !structure.indexes.isEmpty {
                let indexesKey = "\(key)/:indexes"
                TreeRow(
                    depth: 3, open: model.isOpen(indexesKey), symbol: "list.bullet.indent", title: "Indexes", detail: "\(structure.indexes.count)",
                    dot: nil, theme: theme
                ) { toggle(indexesKey) {} }
                if model.isOpen(indexesKey) {
                    ForEach(structure.indexes, id: \.name) { index in
                        TreeRow(
                            depth: 4, open: nil, symbol: index.primary ? "key.fill" : "arrow.up.arrow.down", title: index.name,
                            detail: "(\(index.columns))" + (index.primary ? " primary" : index.unique ? " unique" : ""), dot: nil, theme: theme
                        ) {}
                    }
                }
            }
            unread(.structure(table), depth: 3)
            Color.clear.frame(height: 0)
                .task(id: key) {
                    // One that failed waits for Retry, not for the row to scroll by.
                    guard TableStructure.kinds.contains(connection.kind), structure == nil else { return }
                    await session.loadStructure(table.name, in: table.schema, isView: table.isView)
                }
        }
    }

    /// A column's tooltip: its type, whether it may be NULL, its keys and default.
    static func columnHelp(_ column: CatalogColumn, _ facts: TableStructure.Column?) -> String {
        var parts = ["\(column.name) — \(column.type)\(column.nullable ? "" : ", NOT NULL")"]
        if let marks = facts?.marks { parts.append(marks) }
        if let value = facts?.defaultValue { parts.append("default \(value)") }
        return parts.joined(separator: "\n")
    }

    private func toggle(_ key: String, load: @escaping () async -> Void) {
        if model.isOpen(key) {
            model.collapse(key)
        } else {
            open(key, load: load)
        }
    }

    private func open(_ key: String, load: (() async -> Void)? = nil) {
        model.expanded.insert(key)
        Task { await (load ?? { await session.open(byPerson: true) })() }
    }

    @ViewBuilder private func unread(_ part: DatabaseUnread.Part, depth: Int) -> some View {
        if let row = model.unreadRow(part, of: connection) { DatabaseUnreadView(row: row, depth: depth, model: model, theme: theme) }
    }

    private func note(_ text: String, depth: Int) -> some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            .lineLimit(4).textSelection(.enabled)
            .padding(.leading, 28 + CGFloat(depth) * 14).padding(.trailing, 8).padding(.vertical, 3)
    }
}

/// One row of the tree: its chevron (nil: a leaf), glyph, name, a detail.
package struct TreeRow: View {
    package let depth: Int
    package let open: Bool?
    package let symbol: String
    package let title: String
    package let detail: String?
    /// Its tooltip, where it says more than the row.
    package var help: String? = nil
    package let dot: StatusDot?
    @ObservedObject package var theme: ChromeTheme
    /// Files from Finder held over it.
    package var targeted = false
    /// The keyboard stands on it (DB-U1): outlined, and where `m` opens its menu.
    package var keyed = false
    package var anchor: RowMenuAnchor.Holder? = nil
    /// A production connection's row: its label after the name (DB-G2).
    package var production = false
    package let action: () -> Void
    @State private var hovering = false

    package var body: some View {
        HStack(spacing: 4) {
            Image(systemName: open == true ? "chevron.down" : "chevron.right")
                .font(.system(size: ChromeMetrics.text(8), weight: .semibold)).frame(width: 10).opacity(open == nil ? 0 : 1)
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(10.5))).frame(width: 14)
            Text(verbatim: title).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                .layoutPriority(1)
            if production { DatabaseProductionLabel(compact: true) }
            if let dot { dot }
            if let detail {
                // A short one whole — "3…es" said nothing about 34 bytes; a long
                // one (a column's type) gives way to the name, and any does to
                // a name shorter than it: "INTEGER · PK" left nothing of `id`.
                Text(verbatim: detail).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.middle)
                    .fixedSize(horizontal: detail.count <= 12 && title.count >= detail.count, vertical: false)
            }
            Spacer(minLength: 0)
        }
        .foregroundStyle(theme.text2)
        .padding(.leading, 8 + CGFloat(depth) * 14)
        .padding(.trailing, 8)
        .frame(height: ChromeMetrics.row(24))
        .background(
            RoundedRectangle(cornerRadius: 5)
                .fill(targeted ? theme.accentText.opacity(0.22) : (hovering ? theme.rowHover : .clear))
                .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(targeted ? theme.accentText : .clear, lineWidth: 1))
                .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(theme.accentText.opacity(keyed ? 0.8 : 0), lineWidth: 1.5))
                .padding(.horizontal, 4)
        )
        .background {
            if keyed, let anchor { RowMenuAnchor(anchor) }
        }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: action)
        .help(help ?? detail.map { "\(title) — \($0)" } ?? title)
    }
}

// MARK: Storage

/// A bucket store: its buckets, their folders and files — each folder read
/// as it opens, a page at a time; files dropped on a bucket or a folder
/// uploaded there.
private struct StorageTree: View {
    let connection: DatabaseConnection
    @ObservedObject var session: StorageSession
    @ObservedObject var model: DatabaseModel
    @ObservedObject var theme: ChromeTheme
    let actions: DatabaseActions

    private var key: String { connection.id.uuidString }

    var body: some View {
        TreeRow(
            depth: 0, open: model.isOpen(key), symbol: connection.kind == .gcs ? "cloud" : "externaldrive.connected.to.line.below",
            title: connection.name, detail: model.whereabouts(connection), help: model.help(connection), dot: dot, theme: theme, keyed: model.keyRow == key, anchor: model.keyAnchor,
            production: connection.isProduction
        ) {
            model.press(key)
            if model.isOpen(key) {
                model.collapse(key)
            } else {
                model.expanded.insert(key)
                Task { await session.open(byPerson: true) }
            }
        }
        .id(key)
        .contextMenu { RowMenuEntries(DatabaseRowMenus.storageConnection(connection, session: session, model: model, actions: actions)) }
        .accessibilityIdentifier("connection-\(connection.name)")
        if model.isOpen(key) {
            switch session.state {
            case .connecting: note("Connecting…", depth: 1)
            case .failed:
                if let row = model.unreadRow(.connection, of: connection) { DatabaseUnreadView(row: row, depth: 1, model: model, theme: theme) }
            case .open:
                if let error = session.lastError {
                    HStack {
                        note(error, depth: 1, error: true)
                        Button("OK") { session.lastError = nil }.buttonStyle(.plain).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.accentText)
                    }
                }
                if let row = model.unreadRow(.buckets, of: connection) {
                    DatabaseUnreadView(row: row, depth: 1, model: model, theme: theme)
                } else if session.buckets.isEmpty {
                    note("No buckets", depth: 1)
                }
                ForEach(session.buckets, id: \.self) { bucket in
                    StorageFolder(
                        bucket: bucket.name, prefix: "", depth: 1, session: session, model: model, theme: theme, actions: actions,
                        treeKey: "\(key)/\(bucket.name)")
                }
            case .closed: EmptyView()
            }
        }
    }

    private var dot: StatusDot? {
        DatabaseStatusDot.dot(session.state, theme: theme)
    }

    private func note(_ text: String, depth: Int, error: Bool = false) -> some View {
        StorageNote(text: text, depth: depth, error: error, theme: theme)
    }
}

/// A bucket (prefix "") or a folder, and — open — what is in it.
private struct StorageFolder: View {
    let bucket: String
    let prefix: String
    let depth: Int
    @ObservedObject var session: StorageSession
    @ObservedObject var model: DatabaseModel
    @ObservedObject var theme: ChromeTheme
    let actions: DatabaseActions
    let treeKey: String
    @State private var targeted = false

    private var title: String { prefix.isEmpty ? bucket : String(prefix.dropLast().split(separator: "/").last ?? "") }

    var body: some View {
        TreeRow(
            depth: depth, open: model.isOpen(treeKey), symbol: prefix.isEmpty ? "archivebox" : "folder", title: title,
            detail: nil, dot: nil, theme: theme, targeted: targeted, keyed: model.keyRow == treeKey, anchor: model.keyAnchor
        ) {
            model.press(treeKey)
            if model.isOpen(treeKey) {
                model.collapse(treeKey)
            } else {
                model.expanded.insert(treeKey)
                Task { await session.load(bucket, prefix) }
            }
        }
        .onDrop(of: [.fileURL], isTargeted: $targeted) { providers in
            guard !session.connection.readOnly else { return false }
            FileTreeDrag.urls(providers) { urls in
                let upload = {
                    model.expanded.insert(treeKey)
                    Task { await session.upload(urls, to: bucket, prefix: prefix) }
                }
                // On production, asked with its name typed first.
                let path = session.client.path(bucket: bucket, key: prefix)
                if let question = StorageCopy.uploadQuestion(urls.map(\.lastPathComponent), to: path, on: session.connection) {
                    actions.confirm(question) { upload() }
                } else {
                    upload()
                }
            }
            return true
        }
        .id(treeKey)
        .contextMenu {
            RowMenuEntries(DatabaseRowMenus.folder(bucket: bucket, prefix: prefix, treeKey: treeKey, session: session, model: model, actions: actions))
        }
        .help(session.client.path(bucket: bucket, key: prefix) + (session.connection.readOnly ? "" : " — drop files here to upload"))
        if model.isOpen(treeKey) {
            let unread = model.unreadRow(.folder(bucket: bucket, prefix: prefix, treeKey: treeKey), of: session.connection)
            if let listing = session.listing(bucket, prefix) {
                if listing.folders.isEmpty, listing.objects.isEmpty { StorageNote(text: "Empty", depth: depth + 1, theme: theme) }
                ForEach(model.shownFolders(listing, bucket: bucket, key: treeKey), id: \.self) { folder in
                    StorageFolder(
                        bucket: bucket, prefix: folder, depth: depth + 1, session: session, model: model, theme: theme, actions: actions,
                        treeKey: treeKey + "/" + folder)
                }
                ForEach(model.shownObjects(listing), id: \.key) { object in
                    StorageFile(
                        bucket: bucket, object: object, depth: depth + 1, session: session, model: model, theme: theme, actions: actions, parent: prefix,
                        treeKey: DatabaseModel.objectKey(treeKey, object))
                }
                if listing.next != nil, unread == nil {
                    Button("Load more…") { Task { await session.load(bucket, prefix, more: true) } }
                        .buttonStyle(.plain).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.accentText)
                        .padding(.leading, 36 + CGFloat(depth) * 14).padding(.vertical, 3)
                }
            } else if unread == nil {
                // Refreshed while it is open: read again.
                StorageNote(text: "Reading…", depth: depth + 1, theme: theme)
                    .onAppear { Task { await session.load(bucket, prefix) } }
            }
            if let unread { DatabaseUnreadView(row: unread, depth: depth + 1, model: model, theme: theme) }
        }
    }

}

private struct StorageFile: View {
    let bucket: String
    let object: StorageObject
    let depth: Int
    @ObservedObject var session: StorageSession
    @ObservedObject var model: DatabaseModel
    @ObservedObject var theme: ChromeTheme
    let actions: DatabaseActions
    let parent: String
    let treeKey: String

    private var symbol: String {
        switch FilePreview.kind(of: object.name) {
        case .table: "tablecells"
        case .json, .text: "doc.text"
        case .image: "photo"
        case .pdf: "doc.richtext"
        case .model: "cube"
        case .other: "doc"
        }
    }

    var body: some View {
        TreeRow(
            depth: depth, open: nil, symbol: symbol, title: object.name, detail: FilePreview.size(object.size), dot: nil, theme: theme,
            keyed: model.keyRow == treeKey, anchor: model.keyAnchor
        ) {
            model.press(treeKey)
            actions.openObject(session, bucket, object)
        }
        .id(treeKey)
        .contextMenu { RowMenuEntries(DatabaseRowMenus.object(object, bucket: bucket, parent: parent, session: session, actions: actions)) }
        .accessibilityIdentifier("object-\(object.key)")
    }
}

private struct StorageNote: View {
    let text: String
    let depth: Int
    var error = false
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(error ? DiffColors.removed : theme.text3)
            .lineLimit(4).textSelection(.enabled)
            .padding(.leading, 28 + CGFloat(depth) * 14).padding(.trailing, 8).padding(.vertical, 3)
    }
}

/// Uploads and downloads, at the panel's foot — each session's drawn by
/// its own view, which follows its transfers as they come.
private struct TransfersFooter: View {
    @ObservedObject var model: DatabaseModel
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(model.storageSessions.values), id: \.connection.id) { session in
                SessionTransfers(session: session, theme: theme)
            }
        }
    }
}

private struct SessionTransfers: View {
    @ObservedObject var session: StorageSession
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        if !session.transfers.isEmpty {
            Rectangle().fill(theme.border).frame(height: 1)
            ForEach(session.transfers) { transfer in
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 4) {
                        Image(systemName: Self.symbol(transfer)).font(.system(size: ChromeMetrics.text(10)))
                            .foregroundStyle(transfer.error != nil ? DiffColors.removed : (transfer.done ? TabStatusStyle.done : theme.text3))
                            .accessibilityLabel(Self.state(transfer))
                        Text(verbatim: transfer.name).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1)
                            .truncationMode(.middle)
                        Spacer(minLength: 0)
                        // Each transfer its own verbs (DB-U14).
                        if transfer.running {
                            link("Cancel") { session.cancel(transfer.id) }.accessibilityIdentifier("transferCancel-\(transfer.name)")
                        } else {
                            if transfer.done, transfer.direction == .down, let file = transfer.file {
                                link("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([file]) }
                            }
                            link(transfer.done ? "Done" : "OK") { session.dismiss(transfer.id) }
                        }
                    }
                    if let error = transfer.error {
                        Text(verbatim: error).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(DiffColors.removed).lineLimit(2)
                    } else if transfer.cancelled {
                        Text("Cancelled").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                    } else if transfer.running {
                        ProgressView(value: transfer.progress).controlSize(.mini)
                    }
                }
                .padding(.horizontal, 12)
            }
            Spacer().frame(height: 2)
        }
    }

    private func link(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action).buttonStyle(.plain).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.accentText)
    }

    /// The row's glyph: its way, or how it ended. Pure.
    static func symbol(_ transfer: StorageSession.Transfer) -> String {
        if transfer.error != nil { return "exclamationmark.triangle.fill" }
        if transfer.done { return "checkmark.circle.fill" }
        if transfer.cancelled { return "xmark.circle" }
        return transfer.direction == .down ? "arrow.down.circle" : "arrow.up.circle"
    }

    /// The glyph's words, for VoiceOver.
    static func state(_ transfer: StorageSession.Transfer) -> String {
        if transfer.error != nil { return "Failed" }
        if transfer.done { return "Done" }
        if transfer.cancelled { return "Cancelled" }
        return transfer.direction == .down ? "Downloading" : "Uploading"
    }
}

/// A connection's saved queries: a click puts one in its console at the caret, not run (DB-U10).
private struct SavedQueriesTree: View {
    let connection: DatabaseConnection
    @ObservedObject var model: DatabaseModel
    @ObservedObject var theme: ChromeTheme
    let actions: DatabaseActions

    var body: some View {
        let queries = model.shownSaved(connection)
        if !queries.isEmpty {
            let key = "\(connection.id.uuidString)/saved"
            TreeRow(
                depth: 1, open: model.isOpen(key), symbol: "bookmark", title: "Saved", detail: "\(queries.count)", dot: nil, theme: theme,
                keyed: model.keyRow == key, anchor: model.keyAnchor
            ) {
                model.press(key)
                if model.isOpen(key) { model.collapse(key) } else { model.expanded.insert(key) }
            }
            .id(key)
            .accessibilityIdentifier("saved-\(connection.name)")
            if model.isOpen(key) {
                ForEach(queries) { query in
                    let queryKey = DatabaseModel.savedQueryKey(query)
                    TreeRow(
                        depth: 2, open: nil, symbol: "doc.text", title: query.name, detail: nil, dot: nil, theme: theme, keyed: model.keyRow == queryKey,
                        anchor: model.keyAnchor
                    ) {
                        model.press(queryKey)
                        actions.insert(connection, query.text)
                    }
                    .id(queryKey)
                    .help(query.text)
                    .contextMenu { RowMenuEntries(DatabaseRowMenus.savedQuery(query, connection: connection, model: model, actions: actions)) }
                    .accessibilityIdentifier("savedQuery-\(query.name)")
                }
            }
        }
    }
}

/// A connection's state as its dot: colour, a shape with Differentiate
/// Without Colour, and the state's name for VoiceOver. None while closed.
package enum DatabaseStatusDot {
    /// The kind and the word, pure.
    package static func status(_ state: DatabaseSession.State) -> (kind: StatusDotKind, word: String)? {
        switch state {
        case .open: (.good, "Connected")
        case .failed(let why): (.failed, why.hasPrefix(DatabaseSession.lostPrefix) ? "Connection lost" : "Connection failed")
        case .connecting: (.pending, "Connecting")
        case .closed: nil
        }
    }

    /// A bucket's connection says the same as a database's.
    package static func same(_ state: StorageSession.State) -> DatabaseSession.State {
        switch state {
        case .closed: .closed
        case .connecting: .connecting
        case .open: .open
        case .failed(let why): .failed(why)
        }
    }

    @MainActor package static func dot(_ state: StorageSession.State, theme: ChromeTheme) -> StatusDot? {
        dot(same(state), theme: theme)
    }

    @MainActor package static func dot(_ state: DatabaseSession.State, theme: ChromeTheme) -> StatusDot? {
        guard let status = status(state) else { return nil }
        let color: Color =
            switch status.kind {
            case .good: TabStatusStyle.done
            case .failed: DiffColors.removed
            case .pending: theme.orangeText
            case .idle: theme.text3
            }
        return StatusDot(status.kind, color: color, label: status.word, size: 6)
    }
}
