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
    /// open, and — MySQL and MariaDB — autocommit turned off
    /// (`SET autocommit = 0`), after which every statement but one that
    /// ends a transaction leaves one open.
    package struct State: Equatable, Sendable {
        package var open: Bool
        package var autocommitOff = false

        package init(open: Bool, autocommitOff: Bool = false) {
            self.open = open
            self.autocommitOff = autocommitOff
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
            case "SET" where mysql && autocommitValue(in: text) != nil:
                // autocommit = 1 commits what is open; = 0 leaves it, and
                // makes every statement after it open one.
                if autocommitValue(in: text) == true {
                    state.autocommitOff = false
                    state.open = false
                } else {
                    state.autocommitOff = true
                }
            default:
                // With autocommit off, any other statement — a read too — opens one.
                if mysql, state.autocommitOff { state.open = true }
            }
        }
        return state
    }

    /// A MySQL `SET`'s autocommit: true for on (1, ON, TRUE), false for
    /// anything else it names — off, or a value not read here (a string,
    /// a variable) taken as off —, nil when it doesn't set autocommit.
    /// `text` is stripped and upper-cased. Pure.
    package static func autocommitValue(in text: String) -> Bool? {
        guard let match = text.range(of: #"(^|[\s,.@])AUTOCOMMIT\s*:?=\s*[^\s,;]*"#, options: .regularExpression) else { return nil }
        let value = text[match].split(separator: "=").last.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
        return ["1", "ON", "TRUE"].contains(value)
    }

    /// PostgreSQL's answer to `postgresProbe`; nil when it said nothing usable.
    package static func postgresAnswer(_ result: QueryResult) -> Bool? {
        guard let value = result.rows.first?.first ?? nil else { return nil }
        return value == "true" || value == "t"
    }
}
