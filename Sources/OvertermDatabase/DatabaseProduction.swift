import SwiftUI

/// A connection's production class as the person set it in its form
/// (issue #20, DB-G2). Automatic is what its names suggest (`ProductionNames`);
/// the other two win over them, both ways — the owner's decision, which
/// replaced D-3's "only raised by hand". Kept in connections.json.
package enum DatabaseProductionClass: String, Codable, CaseIterable, Identifiable, Sendable {
    case automatic
    case production
    case notProduction

    package var id: String { rawValue }

    package var title: String {
        switch self {
        case .automatic: "Automatic"
        case .production: "Production"
        case .notProduction: "Not production"
        }
    }
}

/// A connection's production class: suggested by its names through the
/// shared rule (`ProductionNames`), or set by hand either way
/// (`DatabaseConnection.productionClass`), labelled wherever the connection
/// shows — every kind, a bucket store's and Prometheus' too —, and asked
/// about with its name typed before a statement that destroys, a row save,
/// a file replaced or uploaded, or a session's end. Nothing is locked: a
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

    /// Production: set so by hand, or left Automatic and its names say so.
    /// Set Not production by hand, never — whatever its names say.
    package var isProduction: Bool {
        switch productionClass {
        case .production: true
        case .notProduction: false
        case .automatic: suggestedProduction != nil
        }
    }

    /// Why it is production, for a label's tooltip; nil when it isn't.
    package var productionReason: String? {
        switch productionClass {
        case .production: "Production: set so in its settings."
        case .notProduction: nil
        case .automatic: suggestedProduction.map { "Production: its \($0) says so." }
        }
    }

    /// The form's Automatic, with what it comes to now: "Automatic —
    /// production, because its name orders-prod says so".
    package var automaticProductionTitle: String {
        guard let suggested = suggestedProduction else { return "Automatic — not production: no name of its says so" }
        return "Automatic — production, because its \(suggested) says so"
    }

    /// Set Not production by hand over names that say production.
    package var isLoweredByHand: Bool { productionClass == .notProduction && suggestedProduction != nil }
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

    /// What saving `connection` asks first when it lowers one its names make
    /// production to Not production — once: nil when it was saved lowered
    /// already (`saved`, the connection as the form opened it), when it
    /// isn't lowered, and for any raise. Return is Cancel's.
    package static func loweringQuestion(_ connection: DatabaseConnection, saved: DatabaseConnection?) -> WriteConfirmation? {
        guard connection.isLoweredByHand, saved?.isLoweredByHand != true, let suggested = connection.suggestedProduction else { return nil }
        let name = connection.name.trimmingCharacters(in: .whitespaces)
        return WriteConfirmation(
            title: "Treat \(name) as not production?", scope: WriteConfirmation.productionMark + name, production: true,
            detail: "Its \(suggested) says production. Destructive statements will no longer ask for its name, "
                + "and it loses its Production label"
                + (connection.agentAccess == nil ? ", and agents get what a connection that isn't production gets." : "; its Agents setting, set by hand, stays."),
            button: "Treat as Not Production", destroys: true)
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
