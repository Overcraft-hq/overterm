import AppKit
import SwiftUI

/// A connection's history (DB-U9): searched; each statement with when it
/// ran, its rows or its error, and who ran it — you, or which agent; one
/// into the console at the caret, or kept as a saved query. Its passwords
/// were masked as it was kept (DB-G1).
struct HistoryPopover: View {
    @ObservedObject var model: DatabaseModel
    let connection: DatabaseConnection
    @ObservedObject var theme: ChromeTheme
    let insert: (String) -> Void
    @State private var search = ""
    @State private var who = DatabaseModel.HistoryWho.all
    @State private var naming: DatabaseModel.HistoryItem?
    @State private var name = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let naming {
                nameForm(naming)
            } else {
                list
            }
        }
        .padding(12)
        .frame(width: 480)
    }

    @ViewBuilder private var list: some View {
        let items = model.history(for: connection.id, matching: search, who: who)
        HStack {
            Text(verbatim: "History — \(connection.name)").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
            Spacer()
            Text(verbatim: DatabaseHistoryText.count(items.count)).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
        }
        HStack(spacing: 8) {
            // Whose, and what agents tried here (DB-N9).
            Picker("", selection: $who) {
                ForEach(DatabaseModel.HistoryWho.allCases) { Text(verbatim: $0.title).tag($0) }
            }
            .pickerStyle(.segmented).labelsHidden().controlSize(.small).fixedSize()
            .accessibilityLabel("Whose statements")
            .accessibilityIdentifier("consoleHistoryWho")
            TextField("Search statements, errors, agents", text: $search).textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("consoleHistorySearch")
        }
        if let agents = DatabaseHistoryText.agentSummary(model.history(for: connection.id, who: .agents)) {
            Text(verbatim: agents).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                .accessibilityIdentifier("consoleHistoryAgents")
        }
        if items.isEmpty {
            Text(verbatim: search.isEmpty ? "Nothing run on this connection yet." : "Nothing matches “\(search)”.")
                .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3)
                .frame(maxWidth: .infinity, minHeight: 60, alignment: .center)
        } else {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 2) {
                    ForEach(items) { item in row(item) }
                }
            }
            .frame(height: 320)
        }
        Text(verbatim: "Click one to put it in the console. The last \(DatabaseModel.historyPerConnection) are kept for each connection.")
            .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
    }

    private func row(_ item: DatabaseModel.HistoryItem) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: item.sql).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text).lineLimit(3)
            HStack(spacing: 6) {
                Text(verbatim: DatabaseHistoryText.when(item.date, now: Date()))
                Text(verbatim: DatabaseHistoryText.outcome(item)).foregroundStyle(item.error == nil ? theme.text3 : DiffColors.removed).lineLimit(1)
                Spacer(minLength: 0)
                Text(verbatim: DatabaseHistoryText.who(item)).lineLimit(1).truncationMode(.middle)
            }
            .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
        }
        .padding(.horizontal, 6).padding(.vertical, 4)
        .background(RoundedRectangle(cornerRadius: 5).fill(theme.rowHover.opacity(0.4)))
        .contentShape(Rectangle())
        .onTapGesture { insert(item.sql) }
        .contextMenu {
            Button("Insert into Console") { insert(item.sql) }
            Button("Save as Query…") {
                name = connection.kind.subject(of: item.sql) ?? ""
                naming = item
            }
            Button("Copy") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(item.sql, forType: .string)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAction(named: Text("Save as Query…")) {
            name = connection.kind.subject(of: item.sql) ?? ""
            naming = item
        }
    }

    /// Save as Query…: the name, said when it replaces one.
    @ViewBuilder private func nameForm(_ item: DatabaseModel.HistoryItem) -> some View {
        let replaced = SQLConsoleView.replaced(name, among: model.saved(for: connection.id))
        Text("Save as Query").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
        TextField("Name", text: $name).textFieldStyle(.roundedBorder).onSubmit { keep(item) }
        Text(verbatim: item.sql).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3).lineLimit(4)
        if let replaced {
            Text(verbatim: "Replaces the one saved as “\(replaced.name)”.").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
        }
        HStack {
            Spacer()
            Button("Cancel") { naming = nil }
            Button(replaced == nil ? "Save" : "Replace") { keep(item) }.keyboardShortcut(.defaultAction)
                .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
        }
    }

    private func keep(_ item: DatabaseModel.HistoryItem) {
        guard !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        model.save(name, text: item.sql, on: connection.id)
        model.expanded.insert(connection.id.uuidString)
        model.expanded.insert("\(connection.id.uuidString)/saved")
        naming = nil
    }
}

/// A history row's words. Pure.
package enum DatabaseHistoryText {
    package static func count(_ count: Int) -> String { count == 1 ? "1 statement" : "\(count) statements" }

    /// When it ran: "just now", "5 min ago", "3 h ago", else the day and time.
    package static func when(_ date: Date, now: Date) -> String {
        let seconds = now.timeIntervalSince(date)
        if seconds < 60 { return "just now" }
        if seconds < 3600 { return "\(Int(seconds / 60)) min ago" }
        if seconds < 86_400 { return "\(Int(seconds / 3600)) h ago" }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd HH:mm"
        return formatter.string(from: date)
    }

    /// Its rows, or its error.
    package static func outcome(_ item: DatabaseModel.HistoryItem) -> String {
        if item.refused == true { return "Not run: " + (item.error ?? "refused").replacingOccurrences(of: "\n", with: " ") }
        if let error = item.error { return "Failed: " + error.replacingOccurrences(of: "\n", with: " ") }
        guard let rows = item.rows else { return "Done" }
        return rows == 1 ? "1 row" : "\(rows) rows"
    }

    /// Who ran it: you, or the agent's call as MCPAsker named it.
    package static func who(_ item: DatabaseModel.HistoryItem) -> String { item.agent ?? "You" }

    /// What agents did on the connection (DB-N9): "Agents: 12 run, 3 refused
    /// or declined"; nil when no agent has asked here.
    package static func agentSummary(_ agents: [DatabaseModel.HistoryItem]) -> String? {
        guard !agents.isEmpty else { return nil }
        let refused = agents.filter { $0.refused == true }.count
        let ran = agents.count - refused
        return "Agents: \(ran) run" + (refused > 0 ? ", \(refused) refused or declined" : "")
    }
}
