import Foundation

/// Whether a console's connection has a transaction open (DB-G8): the
/// server's word where it says it — SQLite's `sqlite3_get_autocommit`,
/// PostgreSQL's `now()` (the transaction's start) against
/// `statement_timestamp()` — else read from the statements run here:
/// BEGIN or START TRANSACTION opens one; COMMIT, END, ROLLBACK (not to a
/// savepoint) ends it, and on MySQL and MariaDB so does a statement that
/// commits by itself (CREATE, ALTER, DROP, TRUNCATE, RENAME, GRANT…). Pure.
package enum SQLTransactions {
    /// The kinds whose consoles are watched.
    package static let kinds: Set<DatabaseKind> = [.postgres, .redshift, .mysql, .mariadb, .sqlite, .duckdb, .oracle]

    /// PostgreSQL's question: inside a transaction, now() stays at its start.
    package static let postgresProbe = "SELECT (now() <> statement_timestamp())::text"

    /// The state after `statements`, from `open` before them.
    package static func after(_ statements: [String], open: Bool, kind: DatabaseKind) -> Bool {
        var open = open
        for statement in statements {
            let words = SQLText.stripped(statement).uppercased().split(whereSeparator: \.isWhitespace).map(String.init)
            guard let first = words.first?.trimmingCharacters(in: CharacterSet(charactersIn: ";")) else { continue }
            let second = words.dropFirst().first?.trimmingCharacters(in: CharacterSet(charactersIn: ";"))
            switch first {
            case "BEGIN" where kind != .oracle: open = true
            case "START" where second == "TRANSACTION": open = true
            case "COMMIT", "END": open = false
            case "ROLLBACK", "ABORT":
                // ROLLBACK TO [SAVEPOINT] x keeps the transaction.
                if second != "TO" { open = false }
            case "CREATE", "ALTER", "DROP", "TRUNCATE", "RENAME", "GRANT", "REVOKE", "LOCK":
                // MySQL's and MariaDB's commit by themselves; Oracle's DDL too.
                if [.mysql, .mariadb, .oracle].contains(kind) { open = false }
            case "INSERT", "UPDATE", "DELETE", "MERGE":
                // Oracle opens a transaction with its first change.
                if kind == .oracle { open = true }
            default: break
            }
        }
        return open
    }

    /// PostgreSQL's answer to `postgresProbe`; nil when it said nothing usable.
    package static func postgresAnswer(_ result: QueryResult) -> Bool? {
        guard let value = result.rows.first?.first ?? nil else { return nil }
        return value == "true" || value == "t"
    }
}
