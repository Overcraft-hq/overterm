import SwiftUI

/// A namespace's History tab (K8S-N5): its changes as one feed, newest
/// first — rollouts, restarts, rollbacks, scaling, containers that ended,
/// Helm revisions, what its Argo CD and Flux objects said, its warnings —
/// over the last hour, six or a day; each row opens its object.
package struct KubeNamespaceChangesView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var changes: KubeNamespaceChangesSession
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
                Spacer(minLength: 4)
                Picker("", selection: Binding(get: { changes.window }, set: { changes.show(window: $0) })) {
                    ForEach(KubeNamespaceChanges.windows, id: \.self) { Text(verbatim: KubeNamespaceChanges.windowSaid($0)).tag($0) }
                }
                .pickerStyle(.segmented).labelsHidden().controlSize(.small).fixedSize()
                .help("How far back the feed looks")
                .accessibilityIdentifier("kubernetes.namespaceChanges.window")
                Button("Refresh") { page.detail?.showHistory(again: true) }.font(.system(size: ChromeMetrics.text(11.5))).disabled(changes.state == .loading)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            Rectangle().fill(theme.border).frame(height: 1)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 10) {
                    switch changes.state {
                    case .idle, .loading: ProgressView().controlSize(.small).frame(maxWidth: .infinity)
                    case .failed(let reason): Text(verbatim: reason).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(TabStatusStyle.failed)
                    case .loaded:
                        ForEach(changes.notes, id: \.self) { note in
                            Text(verbatim: note).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(TabStatusStyle.waiting).fixedSize(horizontal: false, vertical: true)
                        }
                        if changes.changes.isEmpty {
                            Text(verbatim: "Nothing changed here in the last \(KubeNamespaceChanges.windowSaid(changes.window)) that the cluster still keeps.")
                                .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                        }
                        ForEach(changes.changes) { change in row(change) }
                    }
                }
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .onAppear { page.detail?.showHistory() }
        .accessibilityIdentifier("kubernetes.namespaceChanges")
    }

    private var note: String {
        guard changes.state == .loaded else { return "What changed in \(changes.ref.name), newest first" }
        let count = changes.changes.count
        return "\(count) change\(count == 1 ? "" : "s") in the last \(KubeNamespaceChanges.windowSaid(changes.window)), newest first"
    }

    private func row(_ change: KubeNamespaceChange) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: symbol(change.kind)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(color(change.kind)).frame(width: 14)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    if change.objectKind != nil {
                        Button(change.subject) { page.openNamespaceChange(change, in: changes.ref) }
                            .buttonStyle(.link).font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                            .help("Open it")
                    } else {
                        Text(verbatim: change.subject).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                    }
                    Text(verbatim: change.title).font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(change.kind == .warning || change.kind == .oomKill ? TabStatusStyle.waiting : theme.text)
                    if change.count > 1 { Text(verbatim: "×\(change.count)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3) }
                    Spacer(minLength: 0)
                    if let time = change.time {
                        TimelineView(.periodic(from: .now, by: 1)) { context in
                            Text(verbatim: (change.approximate ? "after " : "") + KubeAge.format(context.date.timeIntervalSince(time)) + " ago")
                                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                                .help(time.formatted(date: .abbreviated, time: .standard))
                        }
                    }
                }
                if let detail = change.detail {
                    Text(verbatim: detail).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).textSelection(.enabled)
                        .lineLimit(4).fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .accessibilityIdentifier("kubernetes.namespaceChanges.entry")
    }

    private func symbol(_ kind: KubeNamespaceChange.Kind) -> String {
        switch kind {
        case .rollout: "square.stack.3d.up"
        case .restart: "arrow.clockwise"
        case .rollback: "arrow.uturn.backward"
        case .scale: "arrow.up.and.down"
        case .podRestart: "arrow.counterclockwise.circle"
        case .oomKill: "memorychip"
        case .helm: "helm"
        case .gitOps: "arrow.triangle.branch"
        case .warning: "exclamationmark.triangle.fill"
        }
    }

    private func color(_ kind: KubeNamespaceChange.Kind) -> Color {
        switch kind {
        case .warning, .oomKill: TabStatusStyle.waiting
        case .rollback: TabStatusStyle.failed
        default: theme.text3
        }
    }
}

extension KubernetesPageModel {
    /// A feed's row pressed: its object's detail — its Kind looked up in
    /// the context's discovery (an Argo CD or Flux object's too), a core
    /// one known without it. Back returns to the namespace.
    package func openNamespaceChange(_ change: KubeNamespaceChange, in namespace: KubeObjectRef) {
        guard let kindName = change.objectKind, let name = change.objectName else { return }
        let known: [String: KubeResourceKind] = [
            "Pod": .pods, "Deployment": .deployments, "StatefulSet": .statefulSets, "DaemonSet": .daemonSets, "ReplicaSet": .replicaSets,
        ]
        guard let kind = model.knownDiscovery(of: namespace.context)?.kind(kindName) ?? known[kindName] else {
            commandProblem = "\(kindName) isn't a kind \(namespace.context) serves: it can't be opened."
            return
        }
        open(KubeObjectRef(context: namespace.context, kind: kind, namespace: namespace.name, name: name), from: .link)
    }
}
