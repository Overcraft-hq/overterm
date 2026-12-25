import SwiftUI

/// Production is what the person marked so in a connection's form
/// (`DatabaseConnection.isProduction`), and nothing else: its name, host
/// or database says nothing of it. A marked one is labelled wherever it
/// shows — every kind, a bucket store's and Prometheus' too —, listed
/// under Production, and asked about with its name typed before a
/// statement that destroys, a row save, a file replaced or uploaded, or a
/// session's end. Nothing is locked: it is written to as any other, once
/// the name is typed.
extension DatabaseConnection {
    /// The label's tooltip, and what an agent refused a write reads.
    package static let productionReason = "Production: marked so in its settings."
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
    package var compact = false

    package init(compact: Bool = false) { self.compact = compact }

    package static let red = Color(nsColor: WriteConfirmation.productionRed)

    package var body: some View {
        Text(verbatim: compact ? "PROD" : "PRODUCTION")
            .font(.system(size: ChromeMetrics.text(compact ? 8.5 : 9.5), weight: .bold)).foregroundStyle(Color.white)
            .padding(.horizontal, compact ? 3 : 5).frame(height: compact ? 13 : 16)
            .background(RoundedRectangle(cornerRadius: compact ? 3 : 4).fill(Self.red))
            .fixedSize()
            .help(DatabaseConnection.productionReason)
            .accessibilityLabel("Production")
    }
}
