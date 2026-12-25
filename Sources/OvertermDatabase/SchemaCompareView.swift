import AppKit
import SwiftUI

/// Compare Schema With… (DB-N3): two connections' tables, columns, indexes
/// and keys side by side, each read from its catalog when asked.
package struct SchemaCompareView: View {
    @ObservedObject package var model: DatabaseModel
    package let left: DatabaseConnection
    @ObservedObject package var theme: ChromeTheme
    package let close: () -> Void
    @State private var right: DatabaseConnection?
    @State private var diff: SchemaCompare.Diff?
    @State private var labels = ("", "")
    @State private var unread = 0
    @State private var reading = false
    /// A side that couldn't be read: said, never compared as an empty one.
    @State private var failure: String?

    package init(model: DatabaseModel, left: DatabaseConnection, theme: ChromeTheme, close: @escaping () -> Void) {
        self._model = ObservedObject(wrappedValue: model)
        self.left = left
        self._theme = ObservedObject(wrappedValue: theme)
        self.close = close
    }

    /// The others it can be compared with: SQL connections, never a bucket store.
    private var others: [DatabaseConnection] {
        model.panelSections().flatMap(\.connections).filter { $0.id != left.id && SQLParameters.dialect($0.kind) != nil }
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: "Compare “\(left.name)” with…").font(.system(size: ChromeMetrics.text(13), weight: .semibold))
            HStack {
                Picker("", selection: $right) {
                    Text("Choose a connection").tag(DatabaseConnection?.none)
                    ForEach(others) { Text(verbatim: $0.name).tag(Optional($0)) }
                }
                .labelsHidden().frame(width: 280)
                .accessibilityLabel("The connection to compare with")
                Button("Compare") { compare() }.disabled(right == nil || reading)
                if reading { ProgressView().controlSize(.small) }
                Spacer()
            }
            if let failure {
                Text(verbatim: failure).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(DiffColors.removed)
                    .fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                    .accessibilityIdentifier("schemaCompareFailure")
            }
            if let diff { result(diff) }
            HStack {
                Text(verbatim: "Each side's current schema, from its catalog; nothing is changed.").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                Spacer()
                if let diff {
                    Button("Copy") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(SchemaCompare.text(diff, left: labels.0, right: labels.1), forType: .string)
                    }
                }
                Button("Done", action: close).keyboardShortcut(.defaultAction)
            }
        }
        .padding(16)
        .frame(width: 640)
    }

    private func compare() {
        guard let right else { return }
        reading = true
        Task { @MainActor in
            let a = await SchemaCompare.read(model.session(left))
            let b = await SchemaCompare.read(model.session(right))
            labels = (a.label, b.label)
            unread = a.unread + b.unread
            failure = [a.failure, b.failure].compactMap { $0 }.first
            diff = failure == nil ? SchemaCompare.compare(a, b) : nil
            reading = false
        }
    }

    @ViewBuilder private func result(_ diff: SchemaCompare.Diff) -> some View {
        HStack {
            Text(verbatim: labels.0).frame(maxWidth: .infinity, alignment: .leading)
            Text(verbatim: labels.1).frame(maxWidth: .infinity, alignment: .leading)
        }
        .font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 6) {
                if diff.isEmpty {
                    Text(verbatim: "No differences in \(diff.same) table\(diff.same == 1 ? "" : "s").").foregroundStyle(theme.text3)
                }
                ForEach(diff.onlyLeft, id: \.self) { table in pair(table, nil, title: true) }
                ForEach(diff.onlyRight, id: \.self) { table in pair(nil, table, title: true) }
                ForEach(diff.changed) { table in
                    Text(verbatim: table.table).font(.system(size: ChromeMetrics.text(11.5), weight: .semibold)).foregroundStyle(theme.text).padding(.top, 4)
                    ForEach(table.changes) { change in
                        pair(change.left.map { "\(change.kind.rawValue) \(change.name): \($0)" }, change.right.map { "\(change.kind.rawValue) \(change.name): \($0)" })
                    }
                }
                if unread > 0 {
                    Text(verbatim: "\(unread) table\(unread == 1 ? "'s" : "s'") keys and indexes weren't read — columns only.")
                        .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(height: 360)
        .accessibilityIdentifier("schemaCompare")
    }

    private func pair(_ left: String?, _ right: String?, title: Bool = false) -> some View {
        HStack(alignment: .top) {
            cell(left, other: right, title: title)
            cell(right, other: left, title: title)
        }
    }

    private func cell(_ text: String?, other: String?, title: Bool) -> some View {
        Text(verbatim: text ?? "—")
            .font(.system(size: ChromeMetrics.text(11), weight: title ? .semibold : .regular, design: .monospaced))
            .foregroundStyle(text == nil ? theme.text3 : other == nil ? DiffColors.added : theme.orangeText)
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
    }
}
