import SwiftUI

/// The pull request inbox page: a header — the scope, what awaits you, how
/// many are unread —, a filter, then every pull request in a
/// `ResourceTable`, an unread dot on what changed since you last looked.
/// Presentation only: the rows are `PullRequestInboxModel`'s.
package struct PullRequestInboxView: View {
    @ObservedObject package var model: PullRequestInboxModel
    @ObservedObject package var theme: ChromeTheme
    package var focusList: () -> Void = {}

    package init(model: PullRequestInboxModel, theme: ChromeTheme, focusList: @escaping () -> Void = {}) {
        self.model = model
        self.theme = theme
        self.focusList = focusList
    }

    package var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { context in
            content(now: context.date)
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 10)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("prInbox.page")
    }

    private func content(now: Date) -> some View {
        let rows = model.shownRows()
        return VStack(alignment: .leading, spacing: 10) {
            header
            if rows.isEmpty {
                empty
                Spacer(minLength: 0)
            } else {
                ResourceTable(
                    rows: rows, selection: $model.selection, columns: PullRequestInbox.columns, sort: $model.sort,
                    cell: { row, column in cell(row, column?.id ?? "", now: now) },
                    verbs: { [weak model] ids in model?.verbs(for: ids) ?? [] },
                    copy: { [weak model] in
                        guard let model else { return }
                        let lines = model.rows.filter { model.selection.contains($0.id) }.compactMap { $0.url?.absoluteString }
                        if !lines.isEmpty { model.actions.copy(lines.joined(separator: "\n")) }
                    }, accessibilityIdentifier: "prInbox.list",
                    accessibilityLabel: { [weak model] row in row.said(unread: model?.isUnread(row) ?? false) }
                )
                .clipShape(RoundedRectangle(cornerRadius: ResourceCard.radius, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: ResourceCard.radius, style: .continuous).strokeBorder(theme.border))
            }
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "arrow.triangle.pull").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text2)
                Text(verbatim: "Pull Requests").font(.system(size: ChromeMetrics.text(15), weight: .semibold)).foregroundStyle(theme.text)
                Text(verbatim: "across " + model.scope.said).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).lineLimit(1)
                Spacer(minLength: 8)
                if model.phase == .loading { ProgressView().controlSize(.mini) }
                Text(verbatim: model.summary())
                    .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3).lineLimit(1)
                    .accessibilityIdentifier("prInbox.summary")
                Button("Mark All Read") { model.markAllRead() }.controlSize(.small).disabled(model.unreadCount == 0)
                Button("Refresh") { model.refresh() }.controlSize(.small).disabled(model.phase == .loading)
            }
            HStack(spacing: 8) {
                TextField("Filter: repository, title, author, why", text: $model.filter)
                    .textFieldStyle(.roundedBorder).controlSize(.small).frame(maxWidth: 320)
                    .onSubmit { focusList() }
                    .accessibilityIdentifier("prInbox.filter")
                if case .failed(let message) = model.phase {
                    Text(verbatim: message).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.orangeText).lineLimit(2)
                        .accessibilityIdentifier("prInbox.error")
                } else if !model.truncated.isEmpty {
                    Text(verbatim: "More than \(PullRequestInbox.perSearch) for " + model.truncated.map { $0.said.lowercased() }.joined(separator: ", ") + ": the newest shown")
                        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.orangeText).lineLimit(1)
                }
            }
        }
    }

    private var empty: some View {
        let sentence: String =
            if let reason = model.nothingToAsk {
                reason
            } else if model.phase == .loading || model.phase == .idle {
                "Asking GitHub…"
            } else if case .failed = model.phase {
                "GitHub couldn't be asked."
            } else if !model.filter.isEmpty {
                "No pull request matches the filter."
            } else {
                "Nothing awaits you: no open pull request asks your review, is yours, mentions you or is assigned to you."
            }
        return Text(verbatim: sentence).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
            .frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
            .accessibilityIdentifier("prInbox.empty")
    }

    // MARK: Cells

    private func cell(_ row: PullRequestInboxRow, _ column: String, now: Date) -> AnyView {
        switch column {
        case "unread":
            let unread = model.isUnread(row)
            return AnyView(
                Circle().fill(unread ? TabStatusStyle.signal : Color.clear).frame(width: 7, height: 7)
                    .frame(maxWidth: .infinity)
                    .help(unread ? "Changed since you last looked" : "")
                    .accessibilityLabel(unread ? "Unread" : ""))
        case "title":
            return AnyView(text(row.title, color: model.isUnread(row) ? theme.text : theme.text2, help: row.title, weight: model.isUnread(row) ? .semibold : .regular))
        case "standing":
            let color: Color = row.standing == "Ready to merge" ? TabStatusStyle.done : row.isBlocked ? theme.orangeText : theme.text2
            return AnyView(text(row.standing, color: color, help: nil))
        case "ci":
            let color: Color =
                switch row.ci {
                case .failing: TabStatusStyle.failed
                case .passing: TabStatusStyle.done
                default: theme.text3
                }
            return AnyView(text(row.ci.said, color: color, help: nil))
        case "updated": return AnyView(text(Self.age(row.updated, now: now), color: theme.text3, help: row.updatedAt))
        case "number": return AnyView(text("#\(row.number)", color: theme.text3, help: nil))
        default: return AnyView(text(row.cell(column), color: theme.text2, help: nil))
        }
    }

    private func text(_ string: String, color: Color, help: String?, weight: Font.Weight = .regular) -> some View {
        Text(verbatim: string).font(.system(size: ChromeMetrics.text(12), weight: weight)).foregroundStyle(color).lineLimit(1).truncationMode(.tail)
            .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6)
            .help(help ?? "")
    }

    /// "now", "5m", "3h", "2d" ago. Pure.
    package static func age(_ date: Date, now: Date) -> String {
        guard date != .distantPast else { return "—" }
        let seconds = max(0, now.timeIntervalSince(date))
        if seconds < 60 { return "now" }
        if seconds < 3600 { return "\(Int(seconds / 60))m ago" }
        if seconds < 86_400 { return "\(Int(seconds / 3600))h ago" }
        return "\(Int(seconds / 86_400))d ago"
    }
}
