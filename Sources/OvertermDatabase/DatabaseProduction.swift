import SwiftUI

/// A connection's production class (issue #20, DB-G2; decision D-3's
/// option b, Kubernetes' model): suggested by its names through the shared
/// rule (`ProductionNames`), raised by hand (`DatabaseConnection.production`,
/// kept in connections.json) and never lowered by it, labelled wherever the
/// connection shows, and asked about with its name typed before a statement
/// that destroys, a row save or a session's end. Nothing is locked: a
/// production connection is written to as any other, once the name is typed.
extension DatabaseConnection {
    /// The names its class is read from, each with what it is.
    package var productionNames: [(label: String, value: String)] {
        var names: [(label: String, value: String)] = [("name", name)]
        switch kind {
        case .sqlite, .duckdb:
            names.append(("file", (filePath as NSString).lastPathComponent))
        case .bigquery, .gcs:
            names.append(("project", project))
        case .s3:
            names += [("endpoint", host), ("bucket", database)]
        default:
            names += [("host", host), ("database", database)]
            if usesTunnel { names.append(("SSH host", sshHost)) }
        }
        if !awsProfile.isEmpty { names.append(("AWS profile", awsProfile)) }
        return names
    }

    /// The name that suggests production ("host orders-prod.internal");
    /// nil when none does.
    package var suggestedProduction: String? { ProductionNames.signal(productionNames) }

    /// Production: its names say so, or it was set so by hand.
    package var isProduction: Bool { production || suggestedProduction != nil }

    /// Why it is production, for a label's tooltip; nil when it isn't.
    package var productionReason: String? {
        if let suggested = suggestedProduction { return "Production: its \(suggested) says so." }
        return production ? "Production: set so in its settings." : nil
    }
}

/// The questions a production connection's writes are asked with. Pure.
@MainActor
package enum DatabaseProduction {
    /// A question as production asks it: its scope begins with
    /// `PRODUCTION · ` and is drawn red, Return is Cancel's, and the
    /// connection's name is typed — unless the question already has a name
    /// to type (a Kafka topic's delete), which stays. Unchanged elsewhere:
    /// no extra question, no extra field.
    package static func guarded(_ question: WriteConfirmation, on connection: DatabaseConnection) -> WriteConfirmation {
        guard connection.isProduction else { return question }
        var guarded = question
        guarded.production = true
        guarded.critical = true
        guarded.destroys = true
        guarded.scope = WriteConfirmation.productionMark + (question.scope ?? connection.name)
        if guarded.typedName == nil {
            guarded.typedName = connection.name
            guarded.detail += "\n\n“\(connection.name)” is production: type its name to go on."
        }
        return guarded
    }

    /// Whether what came back from `question` lets it go: an answer, and
    /// where a name was asked, that name (trimmed, as the sheet arms it).
    package static func accepts(_ typed: String?, for question: WriteConfirmation) -> Bool {
        guard let typed else { return false }
        guard let name = question.typedName else { return true }
        return typed.trimmingCharacters(in: .whitespacesAndNewlines) == name
    }
}

/// Production's label: white on red, as Kubernetes' and Terraform's are.
/// `compact` is the panel row's and a result tab's "PROD".
package struct DatabaseProductionLabel: View {
    package let connection: DatabaseConnection
    package var compact = false

    package init(_ connection: DatabaseConnection, compact: Bool = false) {
        self.connection = connection
        self.compact = compact
    }

    package static let red = Color(nsColor: WriteConfirmation.productionRed)

    package var body: some View {
        Text(verbatim: compact ? "PROD" : "PRODUCTION")
            .font(.system(size: ChromeMetrics.text(compact ? 8.5 : 9.5), weight: .bold)).foregroundStyle(Color.white)
            .padding(.horizontal, compact ? 3 : 5).frame(height: compact ? 13 : 16)
            .background(RoundedRectangle(cornerRadius: compact ? 3 : 4).fill(Self.red))
            .fixedSize()
            .help(connection.productionReason ?? "Production")
            .accessibilityLabel("Production")
    }
}
