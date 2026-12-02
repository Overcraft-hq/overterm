import Foundation

/// What VoiceOver says of a Kubernetes list's row (A11Y-G3): name, kind,
/// namespace, status — why it fails, where it does —, readiness,
/// restarts, age; of a GitOps row its state, kind, name, where it deploys
/// and why. Only the row's own cells are read; the table puts the words
/// through the secrets filter (`ResourceRowLabel.masked`). Pure.
package enum KubeRowLabel {
    /// A list's row. `kind` is the kind listed (`Pod`); `age`, the seconds
    /// since it was made where the page knows them, else the Age cell.
    package static func said(_ row: KubeListRow, kind: String, columns: [KubeColumn], age: TimeInterval? = nil) -> String {
        let cells = row.row
        let status: String? =
            if let reason = row.summary?.exitReason {
                "failing: \(reason)"
            } else if let text = cells.cell("Status", in: columns)?.text, !text.isEmpty {
                text
            } else {
                row.hint?.text
            }
        let restarts: String? = row.summary?.restarts.flatMap { count in
            guard count > 0 else { return nil }
            let words = count == 1 ? "1 restart" : "\(count) restarts"
            return row.summary?.lastRestart.map { "\(words), last \($0)" } ?? words
        }
        let ageText = age.map(KubeAge.format) ?? cells.cell("Age", in: columns)?.text
        return ResourceRowLabel.said([
            cells.id.name, kind,
            cells.id.namespace.map { "in namespace \($0)" },
            status,
            ResourceRowLabel.ready(cells.cell("Ready", in: columns)?.text),
            restarts,
            ageText.map { "age \($0)" },
        ])
    }

    /// A row of the GitOps section: a group's, or one object's.
    package static func said(_ row: KubeGitOpsListRow) -> String {
        switch row {
        case .group(let group, let folded):
            return ResourceRowLabel.said([group.title, "group", group.said, folded ? "folded" : nil])
        case .object(let row):
            return ResourceRowLabel.said([
                row.ref.name, kindWord(row.role),
                row.ref.namespace.map { "in namespace \($0)" },
                row.marked?.word ?? row.state.word,
                row.into.isEmpty ? nil : "into \(row.into)",
                row.why,
            ])
        }
    }

    /// The Kind column's short word, said whole.
    package static func kindWord(_ role: KubeGitOpsObject.Role) -> String {
        switch role {
        case .application: "Application"
        case .applicationSet: "ApplicationSet"
        case .kustomization: "Kustomization"
        case .helmRelease: "HelmRelease"
        case .source(let kind): kind
        case .markedApp: "Argo CD app from marks"
        }
    }
}
