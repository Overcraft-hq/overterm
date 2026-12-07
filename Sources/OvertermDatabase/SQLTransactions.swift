import Foundation

/// Whether a console's connection has a transaction open (DB-G8): the
/// server's word where it says it — SQLite's `sqlite3_get_autocommit`,
/// PostgreSQL's `now()` (the transaction's start) against
/// `statement_timestamp()` — else read from the statements run here:
/// BEGIN or START TRANSACTION opens one; COMMIT, END, ROLLBACK (not to a
/// savepoint) ends it, and on MySQL and MariaDB so does a statement that
/// commits by itself (CREATE, ALTER, DROP, TRUNCATE, RENAME, GRANT…).
/// Oracle isn't watched: `OracleDriver` runs every statement with
/// autocommit, so nothing it runs stays open. Pure.
package enum SQLTransactions {
    /// The kinds whose consoles are watched.
    package static let kinds: Set<DatabaseKind> = [.postgres, .redshift, .mysql, .mariadb, .sqlite, .duckdb]

    /// PostgreSQL's question: inside a transaction, now() stays at its start.
    package static let postgresProbe = "SELECT (now() <> statement_timestamp())::text"

    /// What the statements run here say of the connection: a transaction
    /// open, and — MySQL and MariaDB — whether any statement named
    /// autocommit, in any form or value. Its value isn't read: once named,
    /// a transaction may be open after any statement, so each one but a
    /// transaction's end leaves one open, and nothing here starts one of
    /// its own (the count) until the connection is opened again.
    package struct State: Equatable, Sendable {
        package var open: Bool
        package var autocommitTouched = false

        package init(open: Bool, autocommitTouched: Bool = false) {
            self.open = open
            self.autocommitTouched = autocommitTouched
        }
    }

    /// The state after `statements`, from `open` before them.
    package static func after(_ statements: [String], open: Bool, kind: DatabaseKind) -> Bool {
        after(statements, from: State(open: open), kind: kind).open
    }

    /// The state after `statements`, from `state` before them.
    package static func after(_ statements: [String], from state: State, kind: DatabaseKind) -> State {
        // Oracle's driver commits each statement as it runs (autocommit).
        if kind == .oracle { return State(open: false) }
        let mysql = [.mysql, .mariadb].contains(kind)
        var state = state
        for statement in statements {
            let text = SQLText.stripped(statement).uppercased()
            if mysql, namesAutocommit(text) { state.autocommitTouched = true }
            let words = text.split(whereSeparator: \.isWhitespace).map(String.init)
            guard let first = words.first?.trimmingCharacters(in: CharacterSet(charactersIn: ";")) else { continue }
            let second = words.dropFirst().first?.trimmingCharacters(in: CharacterSet(charactersIn: ";"))
            switch first {
            case "BEGIN": state.open = true
            case "START" where second == "TRANSACTION": state.open = true
            case "COMMIT", "END": state.open = false
            case "ROLLBACK", "ABORT":
                // ROLLBACK TO [SAVEPOINT] x keeps the transaction.
                if second != "TO" { state.open = false }
            case "CREATE", "ALTER", "DROP", "TRUNCATE", "RENAME", "GRANT", "REVOKE", "LOCK":
                // MySQL's and MariaDB's commit by themselves.
                if mysql { state.open = false }
            default:
                // Autocommit named, a SET of it too: this may have opened
                // one. A SET never closes one.
                if mysql, state.autocommitTouched { state.open = true }
            }
        }
        return state
    }

    /// Whether a statement names autocommit anywhere outside its strings
    /// and comments. `text` is stripped and upper-cased. Pure.
    package static func namesAutocommit(_ text: String) -> Bool {
        text.range(of: #"(^|[^A-Z0-9_$])AUTOCOMMIT([^A-Z0-9_$]|$)"#, options: .regularExpression) != nil
    }

    /// The state after a run that stopped partway: `ran`, the statements
    /// that answered, and `uncertain`, the one that failed — perhaps
    /// partly done — whose effect is taken only where it keeps a
    /// transaction open or autocommit named; what came after it never ran.
    package static func after(ran: [String], uncertain: String?, from state: State, kind: DatabaseKind) -> State {
        let done = after(ran, from: state, kind: kind)
        guard let uncertain else { return done }
        let maybe = after(ran + [uncertain], from: state, kind: kind)
        return State(open: done.open || maybe.open, autocommitTouched: done.autocommitTouched || maybe.autocommitTouched)
    }

    /// PostgreSQL's answer to `postgresProbe`; nil when it said nothing usable.
    package static func postgresAnswer(_ result: QueryResult) -> Bool? {
        guard let value = result.rows.first?.first ?? nil else { return nil }
        return value == "true" || value == "t"
    }
}
