import AppKit
import SwiftUI

/// The pieces a list's cells are made of (docs/design-system.md, Lists and
/// charts), the same in every one of Kubernetes' lists.
package enum KubeListCells {
    /// A row's height; `ChromeMetrics.row` scales it by the settings.
    package static var rowHeight: CGFloat { ResourceListMetrics.rowHeight }

    /// What a cell with no number says.
    package static let missing = ResourceListMetrics.missing

    /// Whether a server's column holds numbers: by its type, else by a name
    /// kubectl's own kinds use — not a custom resource's, whose Ready is
    /// True. Pure.
    package static func isNumeric(_ column: KubeColumn, of kind: KubeResourceKind) -> Bool {
        if column.type == "integer" || column.type == "number" { return true }
        let name = column.name.lowercased()
        if ["age", "created at", "duration", "last schedule", "last seen"].contains(name) { return true }
        guard ["", "apps", "batch", "autoscaling", "policy"].contains(kind.group) else { return false }
        return [
            "ready", "restarts", "up-to-date", "available", "desired", "current", "completions", "capacity", "data", "min available", "max unavailable",
            "allowed disruptions",
        ].contains(name)
    }
}

/// How a status is said in a row: coloured words only for what is wrong or
/// waits, a dot and grey words for the rest, so the failing one stands out.
package enum KubeStatusTone: Equatable, Sendable {
    case good, failed, waiting, done

    package var kind: StatusDotKind {
        switch self {
        case .good: .good
        case .failed: .failed
        case .waiting: .pending
        case .done: .idle
        }
    }

    @MainActor package func dot(_ theme: ChromeTheme) -> Color {
        switch self {
        case .good: TabStatusStyle.done
        case .failed: TabStatusStyle.failed
        case .waiting: TabStatusStyle.waiting
        case .done: theme.text3
        }
    }

    @MainActor package func words(_ theme: ChromeTheme) -> Color {
        switch self {
        case .failed: TabStatusStyle.failed
        case .waiting: theme.orangeText
        case .good, .done: theme.text2
        }
    }

    package init(_ summary: KubePodSummary) {
        self = summary.isFailing ? .failed : summary.isReady ? .good : summary.isCompleted ? .done : .waiting
    }

    package init(_ hint: KubeDeploymentHint) {
        self = hint.isBad ? .failed : hint == .available ? .good : hint.isDone ? .done : .waiting
    }

    /// A Helm release's.
    package init(helm status: String) {
        self =
            switch status {
            case "deployed": .good
            case "failed": .failed
            case "superseded", "uninstalled": .done
            default: .waiting
            }
    }

    /// A Status cell nobody summarises: a node's, a Job's, a claim's. Nil
    /// for a word of a kind Overterm doesn't know, which gets no dot. Pure.
    package init?(status: String, of kind: KubeResourceKind) {
        switch (kind.fullName, status) {
        case ("nodes", _):
            let words = status.split(separator: ",")
            guard let first = words.first else { return nil }
            self = first != "Ready" ? .failed : words.count > 1 ? .waiting : .good
        case ("jobs.batch", "Complete"): self = .done
        case ("jobs.batch", "Failed"): self = .failed
        case ("jobs.batch", "Running"): self = .good
        case ("jobs.batch", "Suspended"): self = .waiting
        case ("namespaces", "Active"), ("persistentvolumeclaims", "Bound"), ("persistentvolumes", "Bound"), ("persistentvolumes", "Available"): self = .good
        case ("persistentvolumes", "Released"): self = .done
        case ("persistentvolumeclaims", "Lost"), ("persistentvolumes", "Failed"): self = .failed
        case ("persistentvolumeclaims", "Pending"), ("persistentvolumes", "Pending"), ("namespaces", "Terminating"), ("persistentvolumeclaims", "Terminating"),
            ("persistentvolumes", "Terminating"):
            self = .waiting
        default: return nil
        }
    }
}

/// A status in a row: its dot, its words, what a page puts after them.
package struct KubeStatusCell: View {
    package let tone: KubeStatusTone
    package let text: String
    @ObservedObject package var theme: ChromeTheme

    package init(_ tone: KubeStatusTone, _ text: String, theme: ChromeTheme) {
        self.tone = tone
        self.text = text
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        HStack(spacing: ChromeSpace.small) {
            StatusDot(tone.kind, color: tone.dot(theme), label: text).accessibilityHidden(true)
            Text(verbatim: text).font(ChromeText.body.font(tone == .failed ? .medium : .regular)).foregroundStyle(tone.words(theme)).lineLimit(1)
        }
        .help(text)
    }
}
