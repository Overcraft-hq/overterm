import SwiftUI

/// All Pinned's list (K8S-G9): the kind shown in every pinned context, a
/// Context column first — production's in red —, a line saying what each
/// context gave. It stands in for the page's list (the page's first table,
/// the one its keys reach); no verb acts on a row — ↩ shows it in its context.
package struct KubeAllPinnedView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var read: KubeAllPinnedSession
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        let rows = page.allPinnedRows
        let columns = page.allPinnedColumns
        return VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "pin").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                ForEach(read.sources) { source in
                    Text(verbatim: source.said)
                        .foregroundStyle(source.production ? KubernetesPageView.production : sourceFailed(source) ? TabStatusStyle.failed : theme.text3)
                        .lineLimit(1).truncationMode(.tail)
                        .help(source.said)
                }
                Spacer(minLength: 0)
                Text(verbatim: "↩ shows a row in its context").foregroundStyle(theme.text3)
            }
            .font(.system(size: ChromeMetrics.text(11)))
            .padding(.horizontal, 20)
            .frame(height: 24)
            .accessibilityIdentifier("kubernetes.allPinned.sources")
            ZStack(alignment: .topLeading) {
                ResourceTable(
                    rows: rows, selection: $page.allPinnedSelection, columns: columns.map(Self.column), sort: $page.allPinnedSort,
                    cell: { row, column in cell(row, column) },
                    verbs: { page.allPinnedVerbs(for: $0) },
                    copy: {
                        let picked = rows.filter { page.allPinnedSelection.contains($0.id) }.map { "\($0.context)\t\($0.row.id.description)" }
                        if !picked.isEmpty { page.actions?.copy(picked.joined(separator: "\n")) }
                    }, accessibilityIdentifier: KubernetesPageModel.allPinnedTable,
                    accessibilityLabel: { row in "\(row.context) \(row.row.id.description)" })
                if rows.isEmpty {
                    Text(verbatim: emptyNote).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                        .padding(.horizontal, 20).padding(.top, 34)
                        .allowsHitTesting(false)
                }
            }
        }
        .accessibilityIdentifier("kubernetes.allPinned")
    }

    private var emptyNote: String {
        if read.sources.contains(where: { $0.state == .waiting }) { return "Reading the pinned contexts…" }
        return page.filter.isEmpty ? "None in the pinned contexts." : "Nothing matches “\(page.filter)”."
    }

    private func sourceFailed(_ source: KubeAllPinned.Source) -> Bool {
        if case .notRead = source.state { return true }
        return false
    }

    private static func column(_ column: KubeColumn) -> ResourceColumn {
        switch column.name {
        case KubeAllPinned.contextColumn: ResourceColumn(id: column.name, title: "Context", width: 150)
        case KubeAllPinned.namespaceColumn: ResourceColumn(id: column.name, title: "Namespace", width: 130)
        default:
            ResourceColumn(
                id: column.name, title: column.name, width: column.format == "name" || column.name.lowercased() == "name" ? 220 : 110,
                help: column.description.isEmpty ? nil : column.description)
        }
    }

    private func cell(_ row: KubeAllPinned.Row, _ column: ResourceColumn?) -> AnyView {
        guard let column else { return AnyView(EmptyView()) }
        let text = row.text(column.id)
        if column.id == KubeAllPinned.contextColumn {
            return AnyView(
                Text(verbatim: text).font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(row.production ? KubernetesPageView.production : theme.text).lineLimit(1).truncationMode(.middle))
        }
        return AnyView(
            Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(column.id == KubeAllPinned.namespaceColumn ? theme.text2 : theme.text)
                .lineLimit(1).truncationMode(.middle))
    }
}

/// The header's count while All Pinned shows: follows the reads as they come.
package struct KubeAllPinnedCount: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var read: KubeAllPinnedSession
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        Text(verbatim: KubeAllPinned.summary(read.sources, shown: page.allPinnedRows.count))
            .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
            .accessibilityIdentifier("kubernetes.allPinned.counts")
    }
}
