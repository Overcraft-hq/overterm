import Foundation

// What a driver does beyond statements and the catalog — a server's page
// (monitoring), a result's rows edited, users and roles — each a protocol a
// driver conforms to, as far as its engine supports it. The UI asks the
// driver's type (`DatabaseDrivers.features`); a kind whose driver doesn't
// conform doesn't show the item. docs/architecture.md, Database: Server
// page, Editing rows, Users and roles.

/// What a kind's driver does beyond statements.
package struct DatabaseFeatures: OptionSet, Sendable {
    package let rawValue: Int
    package init(rawValue: Int) { self.rawValue = rawValue }
    /// The Server page: sessions, slow queries, locks, sizes, headline numbers.
    package static let monitoring = DatabaseFeatures(rawValue: 1)
    /// A one-table result's rows edited in the grid.
    package static let editing = DatabaseFeatures(rawValue: 2)
    /// The Users page.
    package static let users = DatabaseFeatures(rawValue: 4)
}

extension DatabaseDrivers {
    /// The driver type a kind is made with — what `features` asks.
    package static func driverType(of kind: DatabaseKind) -> any DatabaseDriver.Type {
        switch kind {
        case .sqlite: SQLiteDriver.self
        case .postgres, .redshift: PostgresDriver.self
        case .mysql, .mariadb: MySQLDriver.self
        case .clickhouse: ClickHouseDriver.self
        case .bigquery: BigQueryDriver.self
        case .redis: RedisDriver.self
        case .prometheus, .loki, .tempo: ObservabilityDriver.self
        case .s3, .gcs: NoSQLDriver.self
        case .mongodb, .documentdb: MongoDriver.self
        case .elasticsearch, .opensearch: SearchDriver.self
        case .dynamodb: DynamoDBDriver.self
        case .influxdb: InfluxDBDriver.self
        case .neo4j: Neo4jDriver.self
        case .rabbitmq: RabbitMQDriver.self
        case .oracle: OracleDriver.self
        case .duckdb: DuckDBDriver.self
        case .kafka: KafkaDriver.self
        case .kafkaConnect: KafkaConnectDriver.self
        case .ksqldb: KsqlDBDriver.self
        }
    }

    /// What a kind's driver does, by what its type conforms to and says of
    /// the kind (one driver serves PostgreSQL and Redshift).
    package static func features(of kind: DatabaseKind) -> DatabaseFeatures {
        let type = driverType(of: kind)
        var features: DatabaseFeatures = []
        if let monitoring = type as? any DatabaseMonitoring.Type, !monitoring.monitorParts(for: kind).isEmpty { features.insert(.monitoring) }
        if let editing = type as? any DatabaseTableEditing.Type, editing.editsRows(kind) { features.insert(.editing) }
        if let users = type as? any DatabaseUserManagement.Type, users.managesUsers(kind) { features.insert(.users) }
        return features
    }
}

extension DatabaseKind {
    package var features: DatabaseFeatures { DatabaseDrivers.features(of: self) }
}

/// Why the engine has nothing to give for a part — said, with the line
/// that turns it on, never an empty table without a reason.
package struct MonitorGap: Equatable, Sendable, Error {
    package var reason: String
    /// The setting or statement that turns it on, when there is one.
    package var fix: String?
}

/// A read that may find its source missing (an extension, a schema, a privilege).
package enum Monitored<Value: Equatable & Sendable>: Equatable, Sendable {
    case value(Value)
    case unavailable(MonitorGap)

    package var value: Value? {
        if case .value(let value) = self { return value }
        return nil
    }

    package var gap: MonitorGap? {
        if case .unavailable(let gap) = self { return gap }
        return nil
    }
}

// MARK: Monitoring

/// The Server page's tabs — a driver says which its engine has.
package enum MonitorPart: String, CaseIterable, Sendable {
    case overview = "Overview"
    case activity = "Activity"
    case slowQueries = "Slow Queries"
    case locks = "Locks"
    case sizes = "Sizes"
}

/// One headline number: version, uptime, connections of max…
package struct ServerFact: Equatable, Sendable {
    package var title: String
    package var value: String
    package var detail: String?
}

package struct ServerOverview: Equatable, Sendable {
    package var facts: [ServerFact] = []
    /// What the engine wants said beside them (a privilege missing…).
    package var notes: [String] = []
    /// The numbers the page draws over time while it shows (DB-N2).
    package var measures: [ServerMeasure] = []
}

/// One of the Overview's numbers as a number (DB-N2): connections, a rate,
/// a hit ratio, a lag — what `ServerTrend` keeps while the page shows.
package struct ServerMeasure: Equatable, Sendable {
    package enum Unit: Equatable, Sendable { case count, ratio, seconds, perSecond }

    package var name: String
    package var value: Double
    package var unit: Unit
    /// Its ceiling, drawn as a line: max_connections, maxclients.
    package var limit: Double?
    /// A counter since the server started: drawn as its rate a second.
    package var cumulative = false

    package init(_ name: String, _ value: Double, unit: Unit = .count, limit: Double? = nil, cumulative: Bool = false) {
        self.name = name
        self.value = value
        self.unit = unit
        self.limit = limit
        self.cumulative = cumulative
    }

    /// A value as the chart's headline says it.
    package static func format(_ value: Double, unit: Unit) -> String {
        guard value.isFinite else { return "—" }
        // Past what an Int holds exactly, a whole number is said in
        // exponent form — never `Int(_:)` of a value it can't hold, a trap.
        let whole: (Double) -> String = { $0.magnitude < 1e15 ? String(Int($0.rounded())) : String(format: "%.3g", $0) }
        switch unit {
        case .count: return value.rounded() == value ? whole(value) : String(format: "%.1f", value)
        case .ratio: return OpsText.percent(value)
        case .seconds: return OpsText.duration(value)
        case .perSecond: return value >= 100 ? whole(value) + "/s" : String(format: "%.1f/s", value)
        }
    }
}

/// The Overview's numbers over time (DB-N2): a reading every few seconds
/// while the Server page shows it, the last `keep` of each — about half an
/// hour — in memory only; a counter's readings kept as their rate. Nothing
/// is read for it: it keeps what the page read anyway. Pure.
package struct ServerTrend: Equatable, Sendable {
    package struct Sample: Equatable, Sendable {
        package var time: Date
        package var value: Double
        /// Its stretch of line: a new one after a gap in the readings (the
        /// page hidden, a read failed), never a line drawn across it.
        package var segment = 0
    }

    /// The page's reading interval, and the gap past which a line breaks
    /// and a counter's first rate isn't drawn: over it, an average.
    package static let interval: TimeInterval = 5
    package static let maxGap: TimeInterval = interval * 2.5

    package struct Series: Equatable, Sendable, Identifiable {
        package var name: String
        package var unit: ServerMeasure.Unit
        package var limit: Double?
        package var samples: [Sample] = []
        package var id: String { name }
    }

    /// Readings kept a series: 360 at the page's 5 s, half an hour.
    package static let keep = 360

    package private(set) var series: [Series] = []
    /// A counter's last reading, its rate's start.
    private var counters: [String: Sample] = [:]

    package init() {}

    package mutating func add(_ overview: ServerOverview, at time: Date) {
        for measure in overview.measures where measure.value.isFinite {
            var value = measure.value
            var unit = measure.unit
            if measure.cumulative {
                let last = counters[measure.name]
                counters[measure.name] = Sample(time: time, value: measure.value)
                // The first reading, a counter that went back (a restart), or
                // one after a gap — a rate over it would be an average: no rate yet.
                guard let last, measure.value >= last.value, time.timeIntervalSince(last.time) > 0, time.timeIntervalSince(last.time) <= Self.maxGap
                else { continue }
                value = (measure.value - last.value) / time.timeIntervalSince(last.time)
                unit = .perSecond
            }
            if let at = series.firstIndex(where: { $0.name == measure.name }) {
                let previous = series[at].samples.last
                let segment = (previous?.segment ?? 0) + ((previous.map { time.timeIntervalSince($0.time) > Self.maxGap } ?? false) ? 1 : 0)
                series[at].samples.append(Sample(time: time, value: value, segment: segment))
                series[at].limit = measure.limit
                if series[at].samples.count > Self.keep { series[at].samples.removeFirst(series[at].samples.count - Self.keep) }
            } else {
                series.append(Series(name: measure.name, unit: unit, limit: measure.limit, samples: [Sample(time: time, value: value)]))
            }
        }
    }

    /// The series with enough readings to draw a line.
    package var drawable: [Series] { series.filter { $0.samples.count >= 2 } }
}

/// A session or connection, as the engine lists it: who, from where, doing what.
package struct DatabaseActivity: Equatable, Sendable, Identifiable {
    /// What cancelling it names: a backend's pid, a thread's id.
    package var id: String
    package var user: String?
    /// A session may have no database (a document store's, a replication one).
    package var database: String?
    package var client: String?
    package var application: String?
    /// active, idle, idle in transaction, Sleep, Query…
    package var state: String?
    package var statement: String?
    /// How long the statement has run — or, idle, how long it has been idle.
    package var seconds: Double?
    /// What it waits on (a lock, IO, a client).
    package var waiting: String?
    /// This connection's own session: never cancelled from here.
    package var isOwn = false

    package init(
        id: String, user: String? = nil, database: String? = nil, client: String? = nil, application: String? = nil, state: String? = nil, statement: String? = nil, seconds: Double? = nil,
        waiting: String? = nil, isOwn: Bool = false
    ) {
        self.id = id
        self.user = user
        self.database = database
        self.client = client
        self.application = application
        self.state = state
        self.statement = statement
        self.seconds = seconds
        self.waiting = waiting
        self.isOwn = isOwn
    }

    /// Whether it is doing something now, not sitting idle.
    package var isActive: Bool {
        guard let state = state?.lowercased() else { return statement?.isEmpty == false }
        return !["idle", "sleep", "daemon"].contains(state)
    }
}

/// A statement as the engine's own record of statements sums it up.
package struct SlowQuery: Equatable, Sendable, Identifiable {
    package var id: String
    package var statement: String
    package var calls: Int
    /// Seconds, all calls together.
    package var total: Double
    /// Seconds, a call.
    package var mean: Double
    package var rows: Int?
    package var database: String?
    package var user: String?
    /// What else the engine's record says of it (BigQuery's bytes processed
    /// and slot time, Oracle's CPU and buffer gets).
    package var detail: String? = nil
}

/// A session waiting on another.
package struct LockWait: Equatable, Sendable, Identifiable {
    package var waiting: String
    package var waitingUser: String?
    package var waitingStatement: String?
    package var blocking: String
    package var blockingUser: String?
    package var blockingStatement: String?
    /// The lock: its mode and what it is on.
    package var lock: String?
    package var seconds: Double?
    package var id: String { "\(waiting)>\(blocking)" }
}

package struct SizeEntry: Equatable, Sendable, Identifiable {
    /// A database, a table, an index (its table in `detail`).
    package var name: String
    package var schema: String?
    package var bytes: Int64
    /// What else the engine says: rows (estimated), the index's table.
    package var detail: String?
    /// What `bytes` counts when it isn't bytes — "nodes", "messages" — for
    /// an engine that says how many, not how big.
    package var unit: String?
    package var id: String { "\(schema ?? "")\u{1}\(name)" }

    /// As the page and the agents say it.
    package var size: String { unit.map { "\(bytes) \($0)" } ?? OpsText.bytes(bytes) }
}

package struct DatabaseSizes: Equatable, Sendable {
    package var databases: [SizeEntry] = []
    package var tables: [SizeEntry] = []
    package var indexes: [SizeEntry] = []
    /// What couldn't be read, and why.
    package var notes: [String] = []
}

/// A driver whose engine says what it is doing. Every read goes through the
/// driver's own connection; nothing is read unless asked (the page asks only
/// while it shows).
package protocol DatabaseMonitoring: DatabaseDriver {
    /// The Server page's tabs for a kind; empty, no page.
    static func monitorParts(for kind: DatabaseKind) -> [MonitorPart]
    func overview() async throws -> ServerOverview
    func activity() async throws -> Monitored<[DatabaseActivity]>
    func slowQueries() async throws -> Monitored<[SlowQuery]>
    func locks() async throws -> Monitored<[LockWait]>
    func sizes() async throws -> Monitored<DatabaseSizes>
    /// Stops a session's statement — or, `terminate`, ends the session.
    /// Refused on a read-only connection and on the connection's own session.
    func cancel(session: String, terminate: Bool) async throws
    /// The engine's own consistency check, run on request (SQLite's
    /// `integrity_check`); nil where it has none.
    func integrityCheck() async throws -> String?
    /// How a session is stopped on this kind, as the menu and the
    /// confirmation say it — MongoDB's killOp, a search task's cancel; empty:
    /// none offered; nil: the SQL engines' two (`SessionStop.sql`).
    static func sessionStops(for session: DatabaseActivity, kind: DatabaseKind) -> [SessionStop]?
}

/// One way a session is stopped: Neo4j's TERMINATE TRANSACTION, Redis's
/// CLIENT KILL, RabbitMQ's connection closed.
package struct SessionStop: Equatable, Sendable {
    /// What `cancel(session:terminate:)` is called with.
    package var terminate: Bool
    /// The menu item: "Terminate Transaction…".
    package var menu: String
    /// The confirmation's question.
    package var title: String
    /// What is sent, as the confirmation shows it.
    package var command: String
    /// What it does.
    package var effect: String
    package var button: String
}

extension SessionStop {
    /// Who a session is and what it runs, as a confirmation says it.
    package static func said(_ session: DatabaseActivity) -> String {
        [session.user, session.database, session.client].compactMap { $0 }.joined(separator: " · ") + "\n"
            + OpsText.statement(session.statement, limit: 400)
    }

    /// The SQL engines' two: cancel the statement, terminate the session.
    package static func sql(for session: DatabaseActivity, kind: DatabaseKind) -> [SessionStop] {
        let mysql = kind == .mysql || kind == .mariadb
        return [
            SessionStop(
                terminate: false, menu: "Cancel Statement…", title: "Cancel session \(session.id)'s statement?",
                command: mysql ? "KILL QUERY \(session.id)" : "pg_cancel_backend(\(session.id))",
                effect: said(session) + "\n\nThe statement stops; the session stays.", button: "Cancel Statement"),
            SessionStop(
                terminate: true, menu: "Terminate Session…", title: "End session \(session.id)?",
                command: mysql ? "KILL \(session.id)" : "pg_terminate_backend(\(session.id))",
                effect: said(session) + "\n\nIts connection is closed; what it hadn't committed is rolled back.", button: "Terminate"),
        ]
    }
}

extension DatabaseMonitoring {
    package func activity() async throws -> Monitored<[DatabaseActivity]> { .unavailable(MonitorGap(reason: "This engine doesn't list its sessions.")) }
    package func slowQueries() async throws -> Monitored<[SlowQuery]> { .unavailable(MonitorGap(reason: "This engine keeps no record of slow queries.")) }
    package func locks() async throws -> Monitored<[LockWait]> { .unavailable(MonitorGap(reason: "This engine doesn't say who waits on whom.")) }
    package func sizes() async throws -> Monitored<DatabaseSizes> { .unavailable(MonitorGap(reason: "This engine doesn't say its sizes.")) }
    package func cancel(session: String, terminate: Bool) async throws { throw DatabaseError.failed("Sessions can't be cancelled here.") }
    package func integrityCheck() async throws -> String? { nil }
    package static func sessionStops(for session: DatabaseActivity, kind: DatabaseKind) -> [SessionStop]? { nil }
}

// MARK: Editing rows

/// A table as a result names it: its schema when written, else nil — the
/// driver resolves it as an unqualified name would be.
package struct TableName: Equatable, Hashable, Sendable {
    package var schema: String?
    package var name: String
}

/// How a table's rows are found again.
package struct TableKey: Equatable, Sendable {
    package enum Kind: Equatable, Sendable {
        case primary
        /// A unique key over columns that can't be NULL: its name.
        case unique(String)
        /// SQLite's rowid, for a rowid table without a primary key.
        case rowid
        /// A row's own identity, not a SQL table's key, said as the engine
        /// says it: a node's `elementId`, a document's `_id`, a search hit's
        /// `_index` and `_id`, a DynamoDB item's partition and sort key.
        case identity(String)
    }

    /// The table, resolved: its schema as the database names it.
    package var table: TableName
    package var kind: Kind
    package var columns: [String]
    /// Columns a cell of the grid can't be written back into: generated ones,
    /// and those whose text isn't their value (a SQLite BLOB's "<n bytes>").
    package var readOnlyColumns: Set<String> = []
    /// Columns a new row sets but an existing row's UPDATE can't change
    /// (ClickHouse's sorting and partition keys).
    package var fixedColumns: Set<String> = []
    /// A word or two the edit bar shows beside the pencil when a kind's Save
    /// isn't the usual one ("mutations", "key not enforced", "by ROWID").
    package var label: String?
    /// What the edit bar's help says of it beside the key.
    package var note: String?

    /// What the status bar says the rows are found by.
    package var summary: String {
        let names = columns.joined(separator: ", ")
        switch kind {
        case .primary: return "primary key \(names)"
        case .unique(let index): return "unique key \(index) (\(names))"
        case .rowid: return "rowid"
        case .identity(let what): return what
        }
    }
}

/// One statement of a Save, and what it must do: an UPDATE or DELETE of
/// exactly one row (its key), an INSERT of one.
package struct EditStatement: Equatable, Sendable {
    package var sql: String
    /// Rows it must change: 1, else the whole Save is rolled back.
    package var expectedRows = 1
    /// A count of the rows the key finds — for MySQL, whose UPDATE counts
    /// only the rows it actually changed (0 when the value was the same).
    package var countSQL: String?
    /// What the Save's confirmation says of it beside the statement (a
    /// node's relationships deleted with it).
    package var note: String?
    /// What ends it in a listing: `;`, or a blank line after a request
    /// whose body is JSON (Elasticsearch's).
    package var terminator = ";"

    /// Statements as the preview and the confirmation list them.
    package static func listing(_ statements: [EditStatement]) -> String {
        statements.map { $0.sql + $0.terminator }.joined(separator: "\n")
    }
}

/// A driver whose results can be edited: it finds a table's key, and
/// applies a Save's statements together, in one transaction.
package protocol DatabaseTableEditing: DatabaseDriver {
    /// Whether a kind's rows are edited (Redshift's keys aren't enforced, so
    /// its rows aren't).
    static func editsRows(_ kind: DatabaseKind) -> Bool
    /// How names and values are written in its statements.
    func editDialect() async -> SQLDialect
    /// The table's key — primary, else a unique key over NOT NULL columns
    /// (SQLite: else its rowid); nil when it has none, or no such table.
    func key(of table: TableName) async throws -> TableKey?
    /// The statements in one transaction — each checked to change the rows it
    /// expects; any failure rolls back all of them. Refused on a read-only
    /// connection.
    func apply(_ statements: [EditStatement]) async throws
    /// A kind whose statements aren't SQL (documents, items, hits) finds its
    /// rows itself: the result's key and columns, or why not. nil: the SQL
    /// way — `EditableQuery`, `key(of:)`, the catalog's columns.
    func editableResult(for statement: String, result: QueryResult) async throws -> Result<EditableResult, EditRefusal>?
    /// The statements a Save runs, in its own console language — what the
    /// preview and the confirmation show, and what `apply` runs.
    func editStatements(_ edits: PendingEdits, rows: [[String?]], result: EditableResult) async throws -> [EditStatement]
    /// What the confirmation says of how they run together.
    func editSaveNote() async -> String
}

extension DatabaseTableEditing {
    package static func editsRows(_ kind: DatabaseKind) -> Bool { true }

    package func editableResult(for statement: String, result: QueryResult) async throws -> Result<EditableResult, EditRefusal>? { nil }

    package func editStatements(_ edits: PendingEdits, rows: [[String?]], result: EditableResult) async throws -> [EditStatement] {
        try EditStatements.make(edits, rows: rows, result: result, dialect: await editDialect())
    }

    package func editSaveNote() async -> String { "In one transaction: if any statement fails, none is kept." }
}

// MARK: Users and roles

/// A user or a role, as the engine's catalog says it — never its password
/// or the password's hash.
package struct DatabaseUser: Equatable, Hashable, Sendable, Identifiable {
    package var name: String
    /// MySQL's and MariaDB's: the account's host (`%`, `localhost`).
    package var host: String?
    package var isRole = false
    package var canLogin = true
    package var superuser = false
    /// What else is true of it, in words: "creates databases", "locked"…
    package var attributes: [String] = []
    package var validUntil: String?
    package var connectionLimit: Int?
    /// The roles it is a member of.
    package var memberOf: [String] = []

    package init(
        name: String, host: String? = nil, isRole: Bool = false, canLogin: Bool = true, superuser: Bool = false, attributes: [String] = [], validUntil: String? = nil, connectionLimit: Int? = nil,
        memberOf: [String] = []
    ) {
        self.name = name
        self.host = host
        self.isRole = isRole
        self.canLogin = canLogin
        self.superuser = superuser
        self.attributes = attributes
        self.validUntil = validUntil
        self.connectionLimit = connectionLimit
        self.memberOf = memberOf
    }

    package var id: String { host.map { "\(name)@\($0)" } ?? name }
    package var display: String { host.map { "\(name)@\($0)" } ?? name }
}

/// What a user may do on one object.
package struct DatabaseGrant: Equatable, Hashable, Sendable, Identifiable {
    /// server, database, schema, table, role, owner
    package var kind: String
    /// The object as the engine names it: `shop`, `public.orders`, `*.*`.
    package var object: String
    package var privileges: [String]
    package var grantable = false
    /// What a REVOKE of it names, when the engine said it exactly.
    package var target: GrantTarget? = nil
    package var id: String { "\(kind) \(object)" }
}

/// A driver whose engine has users and roles to list and change.
package protocol DatabaseUserManagement: DatabaseDriver {
    static func managesUsers(_ kind: DatabaseKind) -> Bool
    func userDialect() async -> UserDialect
    /// Every user and role; unavailable where this user may not read them.
    func users() async throws -> Monitored<[DatabaseUser]>
    /// A user's privileges, as far as the engine says.
    func grants(of user: DatabaseUser) async throws -> Monitored<[DatabaseGrant]>
    /// Statements `UserStatements` made, sent once, in order, nothing kept —
    /// not in the history, not in a log. Refused on a read-only connection.
    func run(_ statements: [UserStatement]) async throws
    /// How its statements are made and what the sheets ask; the SQL
    /// engines' from `userDialect()`.
    func userStatements() async -> any UserStatementMaking
}

extension [DatabaseUser] {
    /// Users whose roles couldn't be read: said on each, never shown as having none.
    package func rolesUnread(_ unread: Bool) -> [DatabaseUser] {
        guard unread else { return self }
        return map { user in
            var user = user
            user.attributes.insert("roles not read", at: 0)
            return user
        }
    }
}

extension DatabaseUserManagement {
    package static func managesUsers(_ kind: DatabaseKind) -> Bool { true }
    package func userStatements() async -> any UserStatementMaking { SQLUserStatements(dialect: await userDialect()) }
}

// MARK: Reading the engines' answers

/// A row of a catalog query, read by column name — the engines' answers are
/// text (`QueryResult`), whatever their types.
package struct ResultRow {
    package let columns: [String: Int]
    package let values: [String?]

    package init(_ values: [String?], columns: [String: Int]) {
        self.values = values
        self.columns = columns
    }

    package static func rows(of result: QueryResult) -> [ResultRow] {
        var index: [String: Int] = [:]
        for (at, name) in result.columns.enumerated() where index[name.lowercased()] == nil { index[name.lowercased()] = at }
        return result.rows.map { ResultRow($0, columns: index) }
    }

    package subscript(_ name: String) -> String? {
        guard let at = columns[name.lowercased()], values.indices.contains(at) else { return nil }
        return values[at]
    }

    package func int(_ name: String) -> Int? { self[name].flatMap { Int($0) ?? Double($0).map { Int($0) } } }
    package func int64(_ name: String) -> Int64? { self[name].flatMap { Int64($0) ?? Double($0).map { Int64($0) } } }
    package func double(_ name: String) -> Double? { self[name].flatMap(Double.init) }
    /// t/f, 1/0, YES/NO, true/false.
    package func bool(_ name: String) -> Bool { ["t", "1", "true", "yes", "y", "on"].contains(self[name]?.lowercased() ?? "") }
}

/// Numbers as the pages and the agents say them.
package enum OpsText {
    package static func bytes(_ count: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: count, countStyle: .binary)
    }

    /// 0.004 → "4 ms", 75 → "1 min 15 s", 90061 → "1 d 1 h".
    package static func duration(_ seconds: Double) -> String {
        // A reading no Int holds — a counter gone wrong — said, never trapped on.
        guard seconds.isFinite, seconds.magnitude < 1e12 else { return seconds.isFinite ? String(format: "%.3g s", seconds) : "—" }
        if seconds < 1 { return "\(Int((seconds * 1000).rounded())) ms" }
        if seconds < 60 { return String(format: "%.1f s", seconds) }
        let whole = Int(seconds)
        if whole < 3600 { return "\(whole / 60) min \(whole % 60) s" }
        if whole < 86400 { return "\(whole / 3600) h \(whole % 3600 / 60) min" }
        return "\(whole / 86400) d \(whole % 86400 / 3600) h"
    }

    /// A statement on one line, cut, its password literals masked: what a
    /// row, the clipboard and an agent's table get.
    package static func statement(_ text: String?, limit: Int = 200) -> String {
        guard let text else { return "" }
        let line = maskSecrets(text).split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: " ")
        return line.count > limit ? String(line.prefix(limit)) + "…" : line
    }

    /// Another session's statement may set a password — `PASSWORD '…'`,
    /// `IDENTIFIED BY '…'`, `IDENTIFIED WITH plugin AS '…'`, `USING '…'`,
    /// MariaDB's `PASSWORD('…')`: the literal is masked wherever a
    /// statement is shown or told to an agent.
    /// Redis's and MongoDB's too, a line at a time (DB-G1): `AUTH [user]
    /// pass`, `HELLO … AUTH user pass`, `MIGRATE … AUTH pass` / `AUTH2 user
    /// pass`, `CONFIG SET requirepass|masterauth …`, `ACL SETUSER`'s `>pass`,
    /// `<pass` and `#hash`, a document's `pwd:`/`password:` and
    /// `db.auth(user, pass)`.
    package static func maskSecrets(_ text: String) -> String {
        maskOtherEngines(maskSQL(text))
    }

    private static func maskOtherEngines(_ text: String) -> String {
        let lines = text.components(separatedBy: "\n").map { line -> String in
            var line = line
            // AUTH alone on its line: its last word is the password.
            line = line.replacingOccurrences(of: #"(?i)^(\s*AUTH\s+(?:\S+\s+)?)\S+\s*$"#, with: "$1••••", options: .regularExpression)
            // HELLO's and MIGRATE's AUTH and AUTH2.
            line = line.replacingOccurrences(of: #"(?i)(\bAUTH2\s+\S+\s+)\S+"#, with: "$1••••", options: .regularExpression)
            if line.range(of: #"(?i)^\s*HELLO\b"#, options: .regularExpression) != nil {
                line = line.replacingOccurrences(of: #"(?i)(\bAUTH\s+\S+\s+)\S+"#, with: "$1••••", options: .regularExpression)
            } else if line.range(of: #"(?i)^\s*MIGRATE\b"#, options: .regularExpression) != nil {
                line = line.replacingOccurrences(of: #"(?i)(\bAUTH\s+)\S+"#, with: "$1••••", options: .regularExpression)
            }
            line = line.replacingOccurrences(of: #"(?i)(\bCONFIG\s+SET\s+(?:requirepass|masterauth|masteruser)\s+)\S+"#, with: "$1••••", options: .regularExpression)
            if line.range(of: #"(?i)^\s*ACL\s+SETUSER\b"#, options: .regularExpression) != nil {
                line = line.replacingOccurrences(of: #"(\s)([<>#])\S+"#, with: "$1$2••••", options: .regularExpression)
            }
            return line
        }
        return lines.joined(separator: "\n")
            // MongoDB: a document's password, quoted or a template.
            .replacingOccurrences(
                of: #"(?i)\b((?:pwd|password|newPassword)\s*["']?\s*:\s*)(?:"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|`[^`]*`)"#, with: "$1\"••••\"",
                options: .regularExpression
            )
            .replacingOccurrences(
                of: #"(?i)(\bdb\s*\.\s*auth\s*\(\s*(?:"[^"]*"|'[^']*')\s*,\s*)(?:"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')"#, with: "$1\"••••\"",
                options: .regularExpression)
    }

    private static func maskSQL(_ text: String) -> String {
        text.replacingOccurrences(
            of: #"(?i)\b(PASSWORD|IDENTIFIED\s+BY|IDENTIFIED\s+WITH\s+\S+\s+(?:BY|AS)|USING)(\s*\(?\s*)(?:E|N)?'(?:[^'\\]|''|\\.)*'"#,
            with: "$1$2'••••'", options: .regularExpression
        )
        // Oracle's: a quoted identifier or a bare word (`IDENTIFIED BY "…"`).
        .replacingOccurrences(of: #"(?i)\b(IDENTIFIED\s+BY\s+)(?:"[^"]*"|[^\s'";]+)"#, with: "$1\"••••\"", options: .regularExpression)
    }

    package static func percent(_ ratio: Double) -> String { String(format: "%.1f%%", ratio * 100) }
}
