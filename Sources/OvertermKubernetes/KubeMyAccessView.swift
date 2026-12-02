import SwiftUI

/// My Access over the Kubernetes page (`KubeMyAccessSession`, K8S-G7):
/// a row a kind, a column a namespace shown — `all`, `read`, `read,
/// write, delete`, `—` — the cluster's own kinds apart; and who holds
/// which role, filtered by a role's, a binding's or a subject's name.
/// Esc or Done closes it; Refresh reads again.
package struct KubeMyAccessView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var theme: ChromeTheme

    package static let identifier = "kubernetes.myAccess"

    package var body: some View {
        if let session = page.myAccess {
            ZStack(alignment: .top) {
                Color.black.opacity(0.001).onTapGesture { page.closeMyAccess() }
                Card(page: page, session: session, theme: theme)
            }
        }
    }

    private struct Card: View {
        @ObservedObject var page: KubernetesPageModel
        @ObservedObject var session: KubeMyAccessSession
        @ObservedObject var theme: ChromeTheme

        var body: some View {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("My Access").font(.system(size: ChromeMetrics.text(14), weight: .semibold)).foregroundStyle(theme.text)
                    Spacer()
                    Picker("", selection: $session.tab) {
                        ForEach(KubeMyAccessSession.Tab.allCases, id: \.self) { Text($0.title).tag($0) }
                    }
                    .pickerStyle(.segmented).labelsHidden().fixedSize()
                    .accessibilityIdentifier("kubernetes.myAccess.tab")
                }
                Text(verbatim: subtitle).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced)).foregroundStyle(theme.text2)
                    .lineLimit(2).truncationMode(.middle).textSelection(.enabled)
                    .accessibilityIdentifier("kubernetes.myAccess.who")
                switch session.tab {
                case .access: access
                case .holders: holders
                }
                HStack {
                    Text(verbatim: footnote).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer()
                    Button("Refresh") { session.load(again: true) }.disabled(session.state == .loading)
                        .accessibilityIdentifier("kubernetes.myAccess.refresh")
                    Button("Done") { page.closeMyAccess() }.keyboardShortcut(.cancelAction)
                }
            }
            .padding(16)
            .frame(width: 780)
            .background(RoundedRectangle(cornerRadius: 12).fill(theme.menu).shadow(radius: 20))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(session.context.isProduction ? KubernetesPageView.production : theme.menuEdge))
            .environment(\.colorScheme, theme.isDark ? .dark : .light)
            .accessibilityIdentifier(KubeMyAccessView.identifier)
        }

        private var subtitle: String {
            (session.context.isProduction ? KubeWriteConfirmation.productionMark : "") + session.context.name
                + (session.whoAmI.map { " · signed in as \($0)" } ?? "")
        }

        private var footnote: String {
            session.tab == .access
                ? "From the cluster's RBAC rules (SelfSubjectRulesReview): a guide — each change is still reviewed verb by verb before it is sent."
                : "From one page of ClusterRoleBindings and of RoleBindings \(session.allNamespaces ? "across the cluster" : "in the namespaces shown"), read once."
        }

        // MARK: What I may do

        private var access: some View {
            VStack(alignment: .leading, spacing: 6) {
                if session.allNamespaces {
                    note("Every namespace is shown on the page: this is \(session.namespaces.first ?? "default"), the context's own. Pick namespaces (n) to see theirs.")
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        headerRow(["Kind"] + session.namespaces)
                        ForEach(session.namespacedRows) { row(row: $0) }
                        if !session.clusterRows.isEmpty {
                            headerRow(["Cluster-wide kinds", ""]).padding(.top, 8)
                            ForEach(session.clusterRows) { row(row: $0) }
                        }
                    }
                }
                .frame(maxHeight: 420)
                ForEach(session.notes, id: \.self) { text in
                    note(text).accessibilityIdentifier("kubernetes.myAccess.note")
                }
            }
        }

        private func note(_ text: String) -> some View {
            Text(verbatim: text).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
        }

        private func headerRow(_ titles: [String]) -> some View {
            HStack(spacing: 8) {
                ForEach(Array(titles.enumerated()), id: \.offset) { index, title in
                    Text(verbatim: title).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
                        .lineLimit(1).truncationMode(.middle)
                        .frame(width: index == 0 ? 190 : 120, alignment: .leading)
                }
                Spacer(minLength: 0)
            }
            .padding(.vertical, 4)
        }

        private func row(row: KubeMyAccess.Row) -> some View {
            HStack(spacing: 8) {
                Text(verbatim: KubeMyAccessView.title(row.kind)).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text)
                    .lineLimit(1).truncationMode(.middle).frame(width: 190, alignment: .leading)
                ForEach(Array(row.cells.enumerated()), id: \.offset) { _, cell in
                    Group {
                        if let cell {
                            Text(verbatim: cell.said).foregroundStyle(color(cell.level)).help(cell.exact)
                        } else {
                            Text(verbatim: session.state == .loading ? "…" : "?").foregroundStyle(theme.text3)
                        }
                    }
                    .font(.system(size: ChromeMetrics.text(11.5))).lineLimit(1).frame(width: 120, alignment: .leading)
                }
                Spacer(minLength: 0)
            }
            .padding(.vertical, 2)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("kubernetes.myAccess.row.\(row.kind.fullName)")
        }

        private func color(_ level: KubeAccessCell.Level) -> Color {
            switch level {
            case .none: theme.text3
            case .named, .read: theme.text2
            case .write: TabStatusStyle.waiting
            case .all: TabStatusStyle.failed
            }
        }

        // MARK: Who holds which role

        private var holders: some View {
            VStack(alignment: .leading, spacing: 6) {
                TextField("A role, binding or subject's name", text: $session.filter)
                    .textFieldStyle(.roundedBorder).font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .accessibilityIdentifier("kubernetes.myAccess.filter")
                let shown = session.holdings
                ScrollView {
                    VStack(alignment: .leading, spacing: 8) {
                        if session.holdersState == .loading {
                            ProgressView().controlSize(.small)
                        } else if shown.holdings.isEmpty {
                            note(session.filter.isEmpty ? "No binding was read." : "No role, binding or subject by that name.")
                        }
                        ForEach(shown.holdings) { holding in
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: holding.role.said).font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text)
                                ForEach(holding.bindings) { binding in
                                    Text(verbatim: KubeMyAccessView.line(binding)).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                                        .foregroundStyle(theme.text2).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                                }
                            }
                            .accessibilityElement(children: .combine)
                            .accessibilityIdentifier("kubernetes.myAccess.role")
                        }
                        if shown.cut > 0 { note("\(shown.cut) more roles: type a name to find one.") }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 420)
                ForEach(session.holderNotes, id: \.self) { note($0) }
            }
        }
    }

    /// A kind's row title: `Deployments` (apps).
    package static func title(_ kind: KubeResourceKind) -> String {
        let name = kind.kind.isEmpty ? kind.resource : kind.kind
        return kind.group.isEmpty ? name : "\(name) (\(kind.group))"
    }

    /// `RoleBinding shop/web-readers → User alice, ServiceAccount shop/web`.
    package static func line(_ binding: KubeRoleBinding) -> String {
        let subjects = binding.subjects.isEmpty ? "nobody" : binding.subjects.map(\.said).joined(separator: ", ")
        return "\(binding.kind) \(binding.namespace.map { "\($0)/" } ?? "")\(binding.name) → \(subjects)"
    }
}
