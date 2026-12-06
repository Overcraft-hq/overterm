import SwiftUI

/// Whether a connection reaches production (D-3, DB-G2): Kubernetes' and
/// Terraform's model. Suggested from what the connection names — its name,
/// host, database or bucket, project — and raised by hand
/// (`DatabaseConnection.markedProduction`), never lowered: a name that looks
/// production is production whatever the switch says. Nothing is locked;
/// production's writes are asked with the connection's name typed.
package enum DatabaseClassifier {
    /// `prod`, `prd`, `production` or `live`, a digit run allowed after it
    /// (`prod2`), as a word split on `-`, `_`, `/`, `.`, `:` or `@` — so
    /// `orders-prod`, `db.prd1.example.com` and `admin@live` match and
    /// `product-api`, `delivery` or `liveness` don't. Terraform's default.
    package static let productionPattern = #"(^|[-_/.:@])(prod|prd|production|live)\d*([-_/.:@]|$)"#

    private static let production = try! NSRegularExpression(pattern: productionPattern, options: [.caseInsensitive])

    package static func looksProduction(_ text: String) -> Bool {
        !text.isEmpty && production.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)) != nil
    }

    /// What suggests production, said for the form and the tooltip: the
    /// first of the name, the host, the database (a bucket), the project;
    /// nil when none does. Pure.
    package static func suggestion(for connection: DatabaseConnection) -> String? {
        if looksProduction(connection.name) { return "its name" }
        if connection.kind.usesServer || connection.kind == .s3, looksProduction(connection.host) { return "its host" }
        if looksProduction(connection.database) { return connection.kind.isStorage ? "its bucket" : "its database" }
        if looksProduction(connection.project) { return "its project" }
        return nil
    }
}

extension DatabaseConnection {
    /// Production: marked by hand, or suggested by what it names (D-3).
    package var isProduction: Bool { markedProduction || DatabaseClassifier.suggestion(for: self) != nil }
}

/// Production's asks: every confirmation a write on a production
/// connection goes through is made here, so the console, a row save, a
/// session stopped, the Users page and an agent's write say it alike.
@MainActor
package enum DatabaseProduction {
    /// The chip's word, beside the connection wherever it is named.
    package nonisolated static let label = "PRODUCTION"

    /// `confirmation` as production asks it: the scope "PRODUCTION · name"
    /// in red, the critical style, and the connection's name to type —
    /// unless the write already asks another name (a topic's, a user's),
    /// which is typed instead. Unchanged off production. Pure.
    package static func guarded(_ confirmation: WriteConfirmation, on connection: DatabaseConnection) -> WriteConfirmation {
        guard connection.isProduction else { return confirmation }
        var guarded = confirmation
        guarded.production = true
        guarded.critical = true
        let rest = confirmation.scope.flatMap { $0 == connection.name ? nil : $0 }
        guarded.scope = WriteConfirmation.productionMark + connection.name + (rest.map { " · \($0)" } ?? "")
        if guarded.typedName == nil {
            guarded.typedName = connection.name
            guarded.detail += (guarded.detail.isEmpty ? "" : "\n\n") + "“\(connection.name)” is a production connection: type its name to go on."
        }
        return guarded
    }

    /// Whether an answer goes ahead: nil was a cancel; where a name was
    /// asked, it was typed (trimmed, as `DestructiveKeys` arms Return). Pure.
    package static func accepts(_ typed: String?, for confirmation: WriteConfirmation) -> Bool {
        guard let typed else { return false }
        guard let name = confirmation.typedName else { return true }
        return typed.trimmingCharacters(in: .whitespacesAndNewlines) == name
    }
}

/// The red chip beside a production connection's name: the panel's row,
/// the console's bar, its result tabs.
package struct ProductionChip: View {
    package var compact = false

    package init(compact: Bool = false) { self.compact = compact }

    package var body: some View {
        Text(verbatim: compact ? "PROD" : DatabaseProduction.label)
            .font(.system(size: ChromeMetrics.text(compact ? 8.5 : 9), weight: .bold))
            .foregroundStyle(.white)
            .padding(.horizontal, 4)
            .padding(.vertical, 1)
            .background(RoundedRectangle(cornerRadius: 3).fill(Color(nsColor: WriteConfirmation.productionRed)))
            .fixedSize()
            .help("A production connection: its writes are asked with its name typed")
            .accessibilityLabel("Production")
            .accessibilityIdentifier("databaseProduction")
    }
}

extension DatabaseServerModel {
    /// A Server page's ask, as its connection's class asks it (D-3).
    package func guarded(_ confirmation: WriteConfirmation) -> WriteConfirmation {
        session.map { DatabaseProduction.guarded(confirmation, on: $0.connection) } ?? confirmation
    }
}

extension DatabaseUsersModel {
    /// A Users page's ask, as its connection's class asks it (D-3).
    package func guarded(_ confirmation: WriteConfirmation) -> WriteConfirmation {
        session.map { DatabaseProduction.guarded(confirmation, on: $0.connection) } ?? confirmation
    }
}
