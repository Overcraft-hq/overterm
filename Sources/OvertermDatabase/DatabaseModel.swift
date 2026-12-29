import Combine
import Foundation

/// One connection, open: its driver, what it is doing, and its catalog as
/// far as it has been read — schemas at once, a schema's tables and columns
/// when the tree or completion first asks for them.
@MainActor
package final class DatabaseSession: ObservableObject, Identifiable {
    package enum State: Equatable {
        case closed, connecting, open
        case failed(String)
    }

    package let connection: DatabaseConnection
    /// The connection at the address it was last opened at: its origin's
    /// then, the saved one without one.
    @Published package private(set) var address: DatabaseConnection
    /// What can be done where its origin gave no address, beside Retry.
    @Published package private(set) var steps: [DatabaseOriginStep] = []
    package nonisolated var id: UUID { connection.id }
    private(set) var driver: (any DatabaseDriver)?
    private var tunnel: SSHTunnel?
    /// The store's; a connection of this run only has the run's until it is saved.
    var secrets: DatabaseSecrets
    /// Of this run only: said where a saved one would be edited.
    var unsaved = false
    /// The tests' driver, opened in place of the kind's own.
    private let standIn: (any DatabaseDriver)?

    @Published package private(set) var state = State.closed
    @Published package internal(set) var schemas: [String] = []
    @Published package internal(set) var tables: [String: [CatalogTable]] = [:]
    @Published package internal(set) var columns: [String: [CatalogColumn]] = [:]
    /// The schema completion and unqualified names are about.
    @Published package var schema: String?
    @Published package private(set) var isRunning = false
    /// The window Prometheus's, Loki's and Tempo's queries look at — every
    /// console of the connection's.
    @Published package var range = TimeRange.h1
    /// What couldn't be read, by part — never kept as an empty list: the
    /// tree says it beside the schema with Retry, and a part here is still
    /// unread. Cleared by a read that answers and by a new connection.
    @Published package internal(set) var gaps: [CatalogPart: CatalogGap] = [:]
    /// The parts being read now: a second asker waits for the first's.
    var loads: [CatalogPart: Task<Void, Never>] = [:]
    /// A Redis connection's key browsers, by database.
    private var browsers: [Int: RedisBrowser] = [:]
    private var catalog: ObservabilityCatalog?
    private var opening: Task<Void, Never>?
    private var openingByPerson = false
    private var running: Task<Void, Never>?

    // MARK: The catalog after a statement changed it

    /// Whether the panel shows a schema's tables (`schema`), a table's
    /// columns (`schema`, `table`), or, both nil, the connection's schemas
    /// — set by the model, which knows the tree and whether a window shows it.
    package var shownInPanel: (_ schema: String?, _ table: String?) -> Bool = { _, _ in false }
    /// Moved by every drop: a read that began before one isn't kept.
    var catalogGeneration = 0
    /// The schemas listed before a statement made or dropped one: read
    /// again when the connection's row shows.
    package internal(set) var schemasStale = false
    /// The read again of what the panel shows, once statements stop coming.
    var rereading: Task<Void, Never>?
    /// The catalog's reads asked of the driver — the tests count them.
    package internal(set) var catalogReads = 0
    /// How long the catalog waits after a change for the next one before it
    /// reads what the panel shows: a migration's 200 statements, read once.
    package static var rereadDelay: Duration = .milliseconds(300)

    package init(_ connection: DatabaseConnection, secrets: DatabaseSecrets, driver standIn: (any DatabaseDriver)? = nil) {
        self.connection = connection
        address = connection
        self.secrets = secrets
        self.standIn = standIn
    }

    package var isOpen: Bool { state == .open }

    /// The driver as Redis: the browser, a key's page and the server's
    /// speak commands, not statements.
    package var redis: RedisDriver? { driver as? RedisDriver }

    /// The driver as Prometheus, Loki or Tempo: the tree's labels and tags,
    /// a trace, the live tail.
    package var observability: ObservabilityDriver? { driver as? ObservabilityDriver }

    /// The driver as Kafka: a TAIL's tab reads on a sibling of it.
    package var kafka: KafkaDriver? { driver as? KafkaDriver }

    /// The Server page's reads — the driver's own connection, nothing else.
    package var monitoring: (any DatabaseMonitoring)? {
        connection.kind.features.contains(.monitoring) ? driver as? any DatabaseMonitoring : nil
    }

    /// A result's rows edited — never on a read-only connection.
    package var editing: (any DatabaseTableEditing)? {
        !connection.readOnly && connection.kind.features.contains(.editing) ? driver as? any DatabaseTableEditing : nil
    }

    /// The Users page's reads and writes (the writes refused on a read-only connection).
    package var userManagement: (any DatabaseUserManagement)? {
        connection.kind.features.contains(.users) ? driver as? any DatabaseUserManagement : nil
    }

    /// A Prometheus, Loki or Tempo connection's names and values.
    package func observabilityCatalog() -> ObservabilityCatalog {
        if let catalog { return catalog }
        let made = ObservabilityCatalog(session: self)
        catalog = made
        return made
    }

    package func browser(_ db: Int) -> RedisBrowser {
        if let browser = browsers[db] { return browser }
        let browser = RedisBrowser(db: db, session: self)
        browsers[db] = browser
        return browser
    }

    /// Opens it — or, while it is opening, waits for that: a statement run
    /// the moment a console picked the connection was dropped silently.
    /// `byPerson`: the person's own connect, the only one that starts a
    /// port-forward again (`DatabaseOrigin`).
    package func open(byPerson: Bool = false) async {
        while let current = opening {
            let wasPersons = openingByPerson
            await current.value
            if opening == current { opening = nil }
            // One begun by nobody's press may have been refused what the person's isn't.
            guard byPerson, !wasPersons, connection.origin != nil, case .failed = state else { return }
        }
        guard state != .open else {
            // Its row opened again: a schema made or dropped since is listed.
            if schemasStale { await readSchemas() }
            return
        }
        let task = Task { await connect(byPerson: byPerson) }
        opening = task
        openingByPerson = byPerson
        await task.value
        if opening == task { opening = nil }
    }

    /// Asks whether a derived connection may connect with the password of
    /// the saved one it came from (`DatabaseCheckouts.reuseQuestion`), set
    /// by the shell; nil: never lent.
    package static var askToLend: ((DatabaseConnection) async -> Bool)?
    /// Derived connections whose saved password was lent this session.
    package static var lent: Set<UUID> = []

    /// A failure to connect, as it can be acted on. A server that wants a
    /// password nobody gave says only `authMechanismRequiresPassword`; why
    /// there was none — none saved, or the keychain wouldn't hand it over —
    /// is ours to say.
    /// `unsaved`: a connection of this run only.
    package static func explain(_ error: Error, passwordGiven: Bool, readProblem: String?, unsaved: Bool = false) -> String {
        let said = error.localizedDescription
        let asksForOne = String(describing: error).contains("authMechanismRequiresPassword") || said.contains("authMechanismRequiresPassword")
        guard asksForOne, !passwordGiven else { return said }
        if let readProblem { return "The server asks for a password, and the saved one couldn't be read. \(readProblem)" }
        if unsaved { return "The server asks for a password, and none was found for it — Save… in the row's menu to enter it." }
        return "The server asks for a password, and none is saved for this connection — Edit Connection… to enter it."
    }

    private func connect(byPerson: Bool) async {
        state = .connecting
        steps = []
        do {
            address = try await DatabaseOrigin.resolved(connection, byPerson: byPerson)
        } catch {
            steps = (error as? DatabaseOriginRefusal)?.steps ?? []
            state = .failed(Self.said(error))
            return
        }
        let connection = address
        let driver: any DatabaseDriver
        let password = secrets.value(.password, for: connection.secretsOwner)
        let derived = connection.derivedFrom != nil
        // Another connection's password, lent to a moved port (DB-N5):
        // asked once, naming where it goes.
        if derived, password != nil, !Self.lent.contains(connection.id) {
            guard let ask = Self.askToLend, await ask(connection) else {
                state = .failed("Not connected: the saved connection's password wasn't sent to \(connection.host):\(connection.port.map(String.init) ?? "?").")
                return
            }
            Self.lent.insert(connection.id)
        }
        do {
            let opened: (driver: any DatabaseDriver, tunnel: SSHTunnel?)
            if let standIn {
                opened = (standIn, nil)
            } else {
                opened = try await DatabaseDrivers.open(
                    connection, password: password,
                    serviceAccount: derived ? nil : secrets.value(.serviceAccount, for: connection.secretsOwner),
                    sshSecret: derived ? nil : secrets.value(.ssh, for: connection.secretsOwner),
                    secrets: Self.otherSecrets(connection, secrets))
            }
            driver = opened.driver
            tunnel = opened.tunnel
        } catch {
            state = .failed(Self.said(error))
            return
        }
        do {
            try await driver.connect()
        } catch {
            await driver.close()
            tunnel?.close()
            tunnel = nil
            state = .failed(
                DatabaseAgentBrief.masked(
                    Self.explain(error, passwordGiven: password != nil, readProblem: secrets.readProblem(.password, for: connection.secretsOwner), unsaved: unsaved)))
            return
        }
        self.driver = driver
        lost = false
        gaps = [:]
        schemasStale = true
        state = .open
        await readSchemas()
        // What a lost connection left unread, now that there is one again.
        for browser in browsers.values where browser.error != nil { Task { await browser.retry() } }
        if let catalog { Task { await catalog.retryFailed() } }
        Task { await rereadShown() }
    }

    /// A connection's secrets beyond its password, key and tunnel's: those its kind reads.
    package static func otherSecrets(_ connection: DatabaseConnection, _ secrets: DatabaseSecrets) -> [DatabaseSecretKind: String] {
        // A derived connection (DB-N5) borrows its saved one's password only.
        guard connection.kind == .kafka, connection.derivedFrom == nil else { return [:] }
        var out: [DatabaseSecretKind: String] = [:]
        for kind in [DatabaseSecretKind.registry, .clientKey, .clientPassphrase] { out[kind] = secrets.value(kind, for: connection.secretsOwner) }
        return out
    }

    /// The schema a connection starts on: public, its database, else the first.
    package static func startingSchema(_ connection: DatabaseConnection, schemas: [String]) -> String? {
        if connection.kind.isRedis { return "db\(RedisDriver.database(connection.database))" }
        if let preferred = connection.kind.defaultSchema, schemas.contains(preferred) { return preferred }
        if !connection.database.isEmpty, schemas.contains(connection.database) { return connection.database }
        if connection.kind == .sqlite { return "main" }
        return schemas.first
    }

    package func close() async {
        running?.cancel()
        // Let go first: a read it ends isn't taken for a connection lost.
        let gone = driver
        driver = nil
        await gone?.close()
        transactionOpen = false
        autocommitTouched = false
        tunnel?.close()
        tunnel = nil
        lost = false
        state = .closed
        browsers = [:]
        catalog = nil
        schemas = []
        tables = [:]
        columns = [:]
        structures = [:]
        gaps = [:]
        loads = [:]
        catalogGeneration += 1
        rereading?.cancel()
        rereading = nil
        schemasStale = false
    }

    /// The panel's Refresh: everything read dropped, the schemas read now,
    /// and what the panel shows read again at once.
    package func reloadCatalog() async {
        guard driver != nil else { return }
        dropCatalog(.all)
        await readSchemas()
        await rereadShown()
    }

    package func columns(of table: String, in schema: String) -> [CatalogColumn] {
        columns[schema]?.filter { $0.table.caseInsensitiveCompare(table) == .orderedSame } ?? []
    }

    /// Tables' keys, indexes and definitions (DB-G4), by `schema.table`:
    /// read only when one opens, Copy DDL asks, or an agent names it.
    @Published package internal(set) var structures: [String: TableStructure] = [:]
    private var loadingStructures: Set<String> = []

    package static func structureKey(_ table: String, in schema: String) -> String { "\(schema).\(table)" }

    /// A table's structure, once — plain reads on the open driver, kept
    /// out of the history; a failure kept with what the server said.
    @discardableResult
    package func loadStructure(_ table: String, in schema: String, isView: Bool = false) async -> TableStructure? {
        let key = Self.structureKey(table, in: schema)
        // One that failed is read again when asked for.
        if let known = structures[key], known.failure == nil { return known }
        guard let queries = TableStructure.queries(kind: connection.kind, schema: schema, table: table, isView: isView) else { return nil }
        if state != .open { await open() }
        guard let driver, !loadingStructures.contains(key) else { return structures[key] }
        loadingStructures.insert(key)
        defer { loadingStructures.remove(key) }
        let generation = catalogGeneration
        var results: [QueryResult] = []
        do {
            for query in queries { results.append(try await driver.execute(query, limit: 10_000)) }
        } catch {
            guard let words = await gap(for: error, from: driver)?.words else { return nil }
            let failed = TableStructure(failure: words)
            if generation == catalogGeneration { structures[key] = failed }
            return failed
        }
        let structure = TableStructure.parse(kind: connection.kind, schema: schema, table: table, isView: isView, results: results)
        // The table changed while it was read: what was read is not kept.
        if generation == catalogGeneration { structures[key] = structure }
        return structure
    }

    // MARK: Running

    /// What a Stop did on the server (DB-U3).
    package enum StopOutcome: Equatable {
        /// The server was asked and said it stopped the statement.
        case stopped
        /// Nothing was sent: the server ends it with its connection, closed by the stop.
        case endedWithConnection
        /// It was asked and refused, or couldn't be reached: its words.
        case notStopped(String)
        /// This kind has no way to stop a statement: it may still run.
        case unsupported
    }

    /// Asks the server to stop the statement running now, where the kind
    /// can (`DatabaseCancelling`); the waiting is the caller's to stop.
    package func cancelOnServer() async -> StopOutcome {
        guard let driver = driver as? any DatabaseCancelling else { return .unsupported }
        if type(of: driver).stopsWhenClosed { return .endedWithConnection }
        do {
            try await driver.cancelRunning()
            return .stopped
        } catch {
            return .notStopped(error.localizedDescription)
        }
    }

    /// The words a stopped run's tab says. Pure.
    package static func stopped(_ outcome: StopOutcome) -> String {
        switch outcome {
        case .stopped: "Stopped on the server."
        case .endedWithConnection: "Stopped: the server ends the query when its connection closes."
        case .notStopped(let why): "Stopped waiting, but it may still be running on the server — the server didn't stop it: \(why)"
        case .unsupported: "Stopped waiting, but it may still be running on the server: this kind of connection can't stop a statement."
        }
    }

    /// The statements in order — each one's result, or where it stopped.
    /// A read-only connection refuses a write before it is sent.
    package func run(
        _ statements: [String], limit: Int, byPerson: Bool = false, onResult: @escaping (Int, Result<QueryResult, Error>) -> Void
    ) async {
        await checkStillThere()
        if state != .open { await open(byPerson: byPerson) }
        guard driver != nil, state == .open else {
            if case .failed(let message) = state { onResult(0, .failure(DatabaseError.failed(message))) }
            return
        }
        isRunning = true
        defer { isRunning = false }
        var succeeded: [String] = []
        // Whatever stops the run, what ran is told to the catalog.
        defer { schemaChanged(after: succeeded) }
        for (index, sql) in statements.enumerated() {
            if Task.isCancelled { break }
            if connection.readOnly, !connection.kind.onlyReads(sql) {
                onResult(index, .failure(DatabaseError.readOnly(connection.kind.verb(of: sql))))
                break
            }
            do {
                let result = try await execute(sql, limit: limit, byPerson: byPerson)
                succeeded.append(sql)
                onResult(index, .success(result))
            } catch {
                onResult(index, .failure(error))
                break
            }
        }
    }

    // MARK: A transaction open (DB-G8)

    /// Whether the console's statements left a transaction open on this
    /// connection — the server's word where it says it (`SQLTransactions`).
    @Published package private(set) var transactionOpen = false
    /// Whether the console ran a statement naming autocommit (MySQL,
    /// MariaDB), whatever it set: a transaction may be open whatever ran
    /// since, so nothing here starts one of its own until the connection opens again.
    package private(set) var autocommitTouched = false

    /// Read again after a console's run: SQLite and PostgreSQL asked, the
    /// rest from the statements that ran — `statements`, those that
    /// answered, and `uncertain`, the one that failed; what came after it
    /// never ran, so it says nothing.
    package func noteTransaction(after statements: [String], uncertain: String? = nil) async {
        let kind = connection.kind
        guard SQLTransactions.kinds.contains(kind), let driver else { return }
        if let sqlite = driver as? SQLiteDriver {
            transactionOpen = await sqlite.inTransaction()
            return
        }
        let state = SQLTransactions.after(
            ran: statements, uncertain: uncertain, from: .init(open: transactionOpen, autocommitTouched: autocommitTouched), kind: kind)
        autocommitTouched = state.autocommitTouched
        let tracked = state.open
        if kind == .postgres {
            // An aborted transaction refuses the question: it is still open.
            if let result = try? await driver.execute(SQLTransactions.postgresProbe, limit: 1), let open = SQLTransactions.postgresAnswer(result) {
                transactionOpen = open
            } else {
                transactionOpen = tracked || transactionOpen
            }
            return
        }
        transactionOpen = tracked
    }

    // MARK: A connection lost (DB-U7)

    /// The connection went while it was open — the server closed it, the
    /// tunnel ended: its driver is closed, the state says so, and the next
    /// run, Reconnect or a click opens it again.
    @Published package private(set) var lost = false

    /// What the state and a result say first when the connection went.
    package nonisolated static let lostPrefix = "Connection lost"

    /// One statement on the open driver. A read that finds the connection
    /// gone is asked once more on a new one; a write never is — whether
    /// the server ran it before the connection went can't be known.
    private func execute(_ sql: String, limit: Int, byPerson: Bool) async throws -> QueryResult {
        guard let driver else { throw DatabaseError.notConnected }
        do {
            return try await driver.execute(sql, limit: limit, range: range)
        } catch let error where Self.isConnectionLost(error) {
            await markLost(error)
            let words = DatabaseError.failed(Self.lostWords(error))
            guard connection.kind.onlyReads(sql), !Task.isCancelled else { throw words }
            await open(byPerson: byPerson)
            guard state == .open, let again = self.driver else { throw words }
            return try await again.execute(sql, limit: limit, range: range)
        }
    }

    /// Whether an error says the connection itself went, not the statement:
    /// the drivers' words for a closed socket or channel. Pure.
    package static func isConnectionLost(_ error: Error) -> Bool {
        if case .notConnected? = error as? DatabaseError { return true }
        let text = (error.localizedDescription + " " + String(describing: error)).lowercased()
        let signs = [
            "serverclosedconnection", "clientclosedconnection", "uncleanshutdown", "connection closed.", "closed the connection",
            "ioonclosedchannel", "alreadyclosed", "connection reset by peer", "broken pipe", "socket is not connected",
            "terminating connection due to", "server has gone away", "lost connection to", "the network connection was lost",
        ]
        return signs.contains { text.contains($0) }
    }

    /// A lost connection, as a result's tab says it. Pure.
    package static func lostWords(_ error: Error) -> String {
        "\(lostPrefix): \(said(error)) Reconnect to open it again; a read run again reconnects."
    }

    /// A ClickHouse is asked over HTTP, a request at a time: nothing says
    /// its container went, and the next request would go to whatever took
    /// its port. Its origin is looked up before a run, and one that moved
    /// or went is lost, as a closed connection is.
    private func checkStillThere() async {
        guard state == .open, connection.kind == .clickhouse, connection.origin?.place != nil else { return }
        do {
            let now = try await DatabaseOrigin.resolved(connection, byPerson: false)
            guard now != address, state == .open else { return }
            await markLost(DatabaseError.failed("\(connection.origin?.said ?? "Its database") moved to port \(now.port ?? 0)."))
        } catch {
            guard state == .open else { return }
            await markLost(error)
        }
    }

    /// The driver and its tunnel closed, the state failed with why.
    func markLost(_ error: Error) async {
        let gone = driver
        driver = nil
        // A connection gone takes its transaction with it.
        transactionOpen = false
        autocommitTouched = false
        loads = [:]
        await gone?.close()
        tunnel?.close()
        tunnel = nil
        lost = true
        state = .failed(Self.lostWords(error))
    }

    /// Reconnect: the connection opened again, its catalog read again.
    package func reconnect(byPerson: Bool = false) async {
        guard state != .open else { return }
        dropCatalog(.all)
        await open(byPerson: byPerson)
    }

    #if E2E
    /// The driver closed under the session, as a server that hangs up
    /// leaves it — the tests' way to lose a connection.
    package func closeDriverUnderneath() async {
        await driver?.close()
    }
    #endif
}

/// The client's state for the app: the saved connections (DatabaseStore),
/// the ones open, and the history of what was run.
@MainActor
package final class DatabaseModel: ObservableObject {
    package static let shared = DatabaseModel()

    package let store: DatabaseStore
    // Not published: a session is made the first time the panel draws its row.
    package internal(set) var sessions: [UUID: DatabaseSession] = [:]
    /// Storage connections' sessions, as `sessions` for the databases.
    package var storageSessions: [UUID: StorageSession] = [:]
    /// Open folders of the tree: connection ids, `id/schema`, `id/schema/table`.
    @Published package var expanded: Set<String> = []
    /// The panel's groups folded (DB-G13), by title.
    @Published package var collapsedGroups: Set<String> = []
    /// The panel's filter (DB-U11): connections and saved queries by name,
    /// and what is already read — tables, columns, listed files — opened
    /// to show a match; nothing read for it.
    @Published package var filter = "" {
        didSet { revealed = reveals(filter) }
    }
    /// The folders open to show a match of the filter, beside `expanded`.
    @Published package internal(set) var revealed: Set<String> = []
    /// The row the keyboard stands on (DB-U1), by its tree key: ↑↓ move
    /// it, → ← open and close, ↩ does the row's click, `m` its menu.
    @Published package var keyRow: String?
    /// The view behind the row the keyboard stands on: where `m` opens its menu.
    package let keyAnchor = RowMenuAnchor.Holder()
    /// The rows of parts being read again (`retry`), by their keys.
    @Published package internal(set) var retrying: Set<String> = []
    /// The front window's: the keyboard to the sidebar, so a click on a row
    /// is followed by its keys.
    package var takeKeyboard: () -> Void = {}
    @Published package private(set) var history: [HistoryItem] = []
    /// Queries kept by name, a connection's under it in the panel.
    @Published package private(set) var saved: [SavedQuery] = []

    package struct SavedQuery: Codable, Equatable, Identifiable {
        package var id = UUID()
        package var connection: UUID
        package var name: String
        package var text: String
        package var date = Date()
    }

    package struct HistoryItem: Codable, Equatable, Identifiable {
        package var id = UUID()
        package var connection: UUID
        package var sql: String
        package var date: Date
        package var rows: Int?
        package var error: String?
        /// Who ran it, when an agent did: MCPAsker's line (DB-U9); nil — you.
        package var agent: String?
        /// An agent's statement that was refused or declined, never sent
        /// (DB-N9); nil in one that ran, and in an older file's.
        package var refused: Bool?
    }

    /// Whose statements a connection's history shows (DB-N9).
    package enum HistoryWho: String, CaseIterable, Identifiable, Sendable {
        case all, you, agents

        package var id: String { rawValue }
        package var title: String {
            switch self {
            case .all: "All"
            case .you: "You"
            case .agents: "Agents"
            }
        }

        package func includes(_ item: HistoryItem) -> Bool {
            switch self {
            case .all: true
            case .you: item.agent == nil
            case .agents: item.agent != nil
            }
        }
    }

    /// The front window's checkout: its connections listed first, and
    /// those derived for its compose stack's moved ports (DB-N5).
    @Published package var checkout: String?
    /// Connections bound to checkouts (DB-N5), kept in the support folder.
    @Published package internal(set) var bindings: [UUID: [String]] = [:]
    /// The panel's own files beside `connections.json`: what of each
    /// couldn't be read is kept, and said (`fileNotes`).
    @Published var bindingsFile = DatabaseKeptFile(DatabaseCheckouts.file, one: "connection's checkouts", many: "connections' checkouts")
    @Published var savedFile = DatabaseKeptFile(DatabaseModel.supportFile("saved.json"), one: "saved query", many: "saved queries")
    @Published var historyFile = DatabaseKeptFile(DatabaseModel.supportFile("history.json"), one: "query of the history", many: "queries of the history")
    /// `DatabaseCheckouts.key` of each checkout asked about (`checkoutKey`).
    var checkoutKeys: [String: String] = [:]
    /// The checkout each derived connection seen was derived for (`anyConnection`).
    var derivedCheckouts: [UUID: String] = [:]
    /// The stack found there, for one derived of it (`DatabaseOrigin`).
    var derivedStacks: [UUID: FoundDatabase] = [:]

    // MARK: Found, and not saved (DatabaseDiscovery, DatabaseUnsaved)

    /// The databases found, all of them: `listedFound` is what the panel lists.
    @Published package internal(set) var found: [FoundDatabase] = []
    var discovering: AnyCancellable?
    /// What decides a checkout's section elsewhere, followed while the panel shows.
    var following: Set<AnyCancellable> = []
    /// The tests' in place of `discoveryStorage`, and of the setting.
    var discovery: Discovery?
    var discovers: @MainActor () -> Bool = { Settings.shared.databaseDiscover }
    /// Connections of this run only.
    @Published package internal(set) var unsaved: [DatabaseConnection] = []
    /// Which found database each is of.
    var unsavedOrigins: [UUID: String] = [:]
    /// Every id that is or was one and wasn't saved: nothing of it is written.
    var runOnly: Set<UUID> = []
    let runSecrets = MemoryDatabaseSecrets()
    /// The files run on one, by path: never in the defaults.
    var runAttachments: [String: UUID] = [:]

    package init(store: DatabaseStore? = nil) {
        self.store = store ?? DatabaseStore.shared
        bindings = bindingsFile.map(of: [String].self)
        saved = savedFile.list(of: SavedQuery.self)
        loadHistory()
    }

    package func session(_ connection: DatabaseConnection) -> DatabaseSession {
        if let session = sessions[connection.id], session.connection == connection { return session }
        // A connection edited since: the old session goes.
        if let stale = sessions[connection.id] { Task { await stale.close() } }
        let session = DatabaseSession(connection, secrets: secrets(for: connection.id))
        let id = connection.id
        session.unsaved = isUnsaved(id)
        session.shownInPanel = { [weak self] schema, table in self?.shows(id, schema: schema, table: table) ?? false }
        sessions[connection.id] = session
        return session
    }

    // MARK: On screen

    /// The windows whose sidebar shows the panel now.
    private var showing: Set<ObjectIdentifier> = []

    /// Whether any window shows the panel.
    package var panelVisible: Bool { !showing.isEmpty }

    /// Said by each window as its sidebar shows the panel or stops: shown
    /// again, what changed while nobody looked is read.
    package func setPanelVisible(_ visible: Bool, for owner: AnyObject) {
        let was = panelVisible
        if visible { showing.insert(ObjectIdentifier(owner)) } else { showing.remove(ObjectIdentifier(owner)) }
        if panelVisible != was {
            updateDiscovery()
            updateFollowing()
        }
        guard panelVisible, !was else { return }
        for session in sessions.values where session.isOpen { Task { await session.rereadShown() } }
    }

    /// Whether the panel shows a connection's schemas (both nil), a
    /// schema's tables, or a table's columns — its folders open, in a
    /// window that shows it.
    package func shows(_ connection: UUID, schema: String?, table: String?) -> Bool {
        let key = connection.uuidString
        guard panelVisible, isOpen(key) else { return false }
        guard let schema else { return true }
        guard isOpen("\(key)/\(schema)") else { return false }
        guard let table else { return true }
        return isOpen("\(key)/\(schema)/\(table)")
    }

    package func session(id: UUID?) -> DatabaseSession? {
        (id.flatMap(anyConnection)).map(session)
    }

    package func disconnect(_ connection: DatabaseConnection) {
        if let storage = storageSessions.removeValue(forKey: connection.id) { storage.close() }
        expanded = expanded.filter { !$0.hasPrefix(connection.id.uuidString) }
        guard let session = sessions[connection.id] else { return }
        Task { await session.close() }
        expanded = expanded.filter { !$0.hasPrefix(connection.id.uuidString) }
    }

    /// A copy of the connection, named "<name> copy", with every secret
    /// it has — its password or key, its tunnel's, its kind's others —
    /// from the keychain to the keychain, never through a file.
    @discardableResult
    package func duplicate(_ connection: DatabaseConnection) throws -> DatabaseConnection {
        var copy = connection
        copy.id = UUID()
        copy.name += " copy"
        let secrets = store.secrets
        try store.save(
            copy, password: secrets.value(.password, for: connection.id), serviceAccount: secrets.value(.serviceAccount, for: connection.id),
            sshSecret: secrets.value(.ssh, for: connection.id), secrets: DatabaseSession.otherSecrets(connection, secrets))
        return copy
    }

    package func delete(_ connection: DatabaseConnection) throws {
        disconnect(connection)
        sessions[connection.id] = nil
        try store.delete(connection)
        // Its saved queries go with it: nothing else can run them.
        if saved.contains(where: { $0.connection == connection.id }) {
            saved.removeAll { $0.connection == connection.id }
            writeSaved()
        }
    }

    // MARK: History

    private static func supportFile(_ name: String) -> URL {
        AppEnvironment.supportDirectory.appendingPathComponent("Database", isDirectory: true).appendingPathComponent(name)
    }

    /// The history as kept — one an earlier version wrote, its passwords
    /// masked now and the file written again.
    private func loadHistory() {
        let items = historyFile.list(of: HistoryItem.self)
        let masked = items.map { item in
            var item = item
            item.sql = OpsText.maskSecrets(item.sql)
            return item
        }
        history = masked
        if masked.map(\.sql) != items.map(\.sql) { historyFile.write(masked) }
    }

    /// What ran, kept — its password literals masked first, whoever ran
    /// it (the console, a saved edit, an agent): a database secret is never
    /// written to disk, the history included (DB-G1). The file is the
    /// user's alone.
    /// `by`: an agent's call, in MCPAsker's words; nil for the person.
    /// `refused`: an agent's statement refused or declined, kept as one (DB-N9).
    package func record(_ sql: String, on connection: UUID, rows: Int?, error: String?, by agent: String? = nil, refused: Bool = false) {
        // One forgotten while its statement ran leaves nothing.
        if runOnly.contains(connection), !isUnsaved(connection) { return }
        history.insert(
            HistoryItem(
                connection: connection, sql: OpsText.maskSecrets(sql), date: Date(), rows: rows, error: error, agent: agent, refused: refused ? true : nil),
            at: 0)
        history = Self.capped(history)
        if !runOnly.contains(connection) { historyFile.write(keptHistory) }
    }

    /// What the history's file has: a connection's of this run only is in
    /// memory alone.
    var keptHistory: [HistoryItem] { runOnly.isEmpty ? history : history.filter { !runOnly.contains($0.connection) } }

    /// A connection of this run let go: what it ran and its queries, from memory.
    func dropRunRecords(of connection: UUID) {
        history.removeAll { $0.connection == connection }
        saved.removeAll { $0.connection == connection }
    }

    /// Statements kept a connection (DB-U9): a busy one never pushes out
    /// another's.
    package static let historyPerConnection = 500

    /// The history with each connection's oldest past its cap gone,
    /// newest first kept. Pure.
    package static func capped(_ items: [HistoryItem]) -> [HistoryItem] {
        var seen: [UUID: Int] = [:]
        return items.filter { item in
            seen[item.connection, default: 0] += 1
            return seen[item.connection, default: 0] <= historyPerConnection
        }
    }

    /// A connection's history, newest first, its statement or its error
    /// matching `search` — every word, case ignored. Pure over `history`.
    package func history(for connection: UUID, matching search: String = "", who: HistoryWho = .all) -> [HistoryItem] {
        Self.history(history, for: connection, matching: search, who: who)
    }

    /// `items`' of a connection matching `search` and `who`. Pure.
    package static func history(_ items: [HistoryItem], for connection: UUID, matching search: String, who: HistoryWho) -> [HistoryItem] {
        let words = search.split(whereSeparator: \.isWhitespace).map(String.init)
        return items.filter { item in
            item.connection == connection && who.includes(item)
                && words.allSatisfy { word in
                    item.sql.localizedCaseInsensitiveContains(word) || item.error?.localizedCaseInsensitiveContains(word) == true
                        || item.agent?.localizedCaseInsensitiveContains(word) == true
                }
        }
    }

    // MARK: Saved queries

    /// Those of a connection of this run only stay in memory.
    func writeSaved() { savedFile.write(saved.filter { !runOnly.contains($0.connection) }) }

    /// A connection's, by name.
    package func saved(for connection: UUID) -> [SavedQuery] {
        saved.filter { $0.connection == connection }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Kept under the name; one of the same name on the connection is replaced.
    @discardableResult
    package func save(_ name: String, text: String, on connection: UUID) -> SavedQuery {
        let name = name.trimmingCharacters(in: .whitespaces)
        if let at = saved.firstIndex(where: { $0.connection == connection && $0.name == name }) {
            saved[at].text = text
            saved[at].date = Date()
            writeSaved()
            return saved[at]
        }
        let query = SavedQuery(connection: connection, name: name, text: text)
        saved.append(query)
        writeSaved()
        return query
    }

    package func rename(_ query: SavedQuery, to name: String) {
        guard let at = saved.firstIndex(where: { $0.id == query.id }) else { return }
        saved[at].name = name.trimmingCharacters(in: .whitespaces)
        writeSaved()
    }

    package func remove(_ query: SavedQuery) {
        saved.removeAll { $0.id == query.id }
        writeSaved()
    }

    // MARK: Consoles

    /// A connection's console: a `.sql` file of its own in Overterm's folder,
    /// opened in the editor and kept between launches, as DataGrip's are.
    /// One of this run only has it in the run's own folder.
    package func console(for connection: DatabaseConnection) -> URL {
        let ofRun = isUnsaved(connection.id)
        let folder = ofRun ? AppEnvironment.runConsolesDirectory : Self.consolesDirectory
        let url = consoleFile(for: connection, in: folder)
        if !FileManager.default.fileExists(atPath: url.path) {
            try? FileManager.default.createDirectory(
                at: folder, withIntermediateDirectories: true, attributes: ofRun ? [.posixPermissions: 0o700] : nil)
            try? Data((connection.kind.consoleText?.help ?? "").utf8).write(to: url)
        }
        attach(url, to: connection.id)
        return url
    }

    static var consolesDirectory: URL { AppEnvironment.supportDirectory.appendingPathComponent("Database/Consoles", isDirectory: true) }

    func consoleFile(for connection: DatabaseConnection, in folder: URL) -> URL {
        let safe = connection.name.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-")
        return folder.appendingPathComponent("\(safe) — \(connection.id.uuidString.prefix(8)).sql")
    }

    /// Which connection a `.sql` file runs on: remembered by its path.
    private static let attachmentsKey = "databaseFileConnections"

    package func attach(_ file: URL, to connection: UUID?) {
        let path = file.standardizedFileURL.path
        // One of this run only: what the file ran on before is back at the next.
        if let connection, runOnly.contains(connection) {
            runAttachments[path] = connection
            objectWillChange.send()
            return
        }
        runAttachments[path] = nil
        var map = AppEnvironment.defaults.dictionary(forKey: Self.attachmentsKey) as? [String: String] ?? [:]
        map[path] = connection?.uuidString
        AppEnvironment.defaults.set(map, forKey: Self.attachmentsKey)
        objectWillChange.send()
    }

    package func connection(for file: URL) -> DatabaseConnection? {
        if let id = runAttachments[file.standardizedFileURL.path] { return anyConnection(id) }
        let map = AppEnvironment.defaults.dictionary(forKey: Self.attachmentsKey) as? [String: String] ?? [:]
        return map[file.standardizedFileURL.path].flatMap(UUID.init(uuidString:)).flatMap(anyConnection)
    }
}
