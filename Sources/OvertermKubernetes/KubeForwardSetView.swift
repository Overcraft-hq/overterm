import SwiftUI

/// The rail's forward set (K8S-N2): the bound checkout's named set, its
/// entries as they run now, Start and Stop with one press, Save as Set
/// from the forwards running here, and each running one's address offered
/// to the API environment or the Database form.
package struct KubeForwardSetSection: View {
    @ObservedObject package var panel: KubernetesPanelModel
    @ObservedObject package var forwards: KubeForwards
    @ObservedObject package var sets: KubeForwardSets
    @ObservedObject package var theme: ChromeTheme
    package let binding: KubeBinding
    /// Whether forwards run here that the set doesn't start: Save as Set offered.
    package let unsaved: Bool
    @State private var renaming: String?

    package var body: some View {
        let set = sets.set(for: binding.checkout)
        let mine = sets.forwards(of: binding.checkout, in: forwards)
        VStack(alignment: .leading, spacing: 3) {
            if let set {
                header(set, mine: mine)
                ForEach(set.entries, id: \.self) { entry in entryRow(entry, forward: mine.first { entry.matches($0.spec) }, mine: mine) }
                ForEach(sets.notes[binding.checkout] ?? [], id: \.self) { note in
                    Text(verbatim: note).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
                }
            }
            HStack(spacing: 10) {
                if unsaved || (set == nil && !mine.isEmpty) {
                    Button(set == nil ? "Save as Set" : "Save Running as Set") { panel.saveForwardSet() }
                        .help("Keep the forwards running here as this checkout's set, in Overterm's support folder — never the repository")
                        .accessibilityIdentifier("kubernetes.panel.forwardSet.save")
                }
                if set != nil {
                    Button("Rename") { renaming = set?.name }
                    Button("Forget") { panel.forgetForwardSet() }
                        .help("Stop its forwards and forget the set")
                        .accessibilityIdentifier("kubernetes.panel.forwardSet.forget")
                }
            }
            .buttonStyle(.link)
            .font(.system(size: ChromeMetrics.text(11)))
            if let problem = panel.forwardSetProblem {
                Text(verbatim: problem).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 2)
    }

    private func header(_ set: KubeForwardSet, mine: [KubeForward]) -> some View {
        let up = set.entries.filter { entry in mine.contains { entry.matches($0.spec) && !$0.state.isStopped } }.count
        return VStack(alignment: .leading, spacing: 3) {
            if let name = renaming {
                TextField(
                    "Name",
                    text: Binding(get: { name }, set: { renaming = $0 }),
                    onCommit: {
                        panel.renameForwardSet(renaming ?? "")
                        renaming = nil
                    }
                )
                .textFieldStyle(.roundedBorder)
                .font(.system(size: ChromeMetrics.text(11.5)))
            } else {
                HStack(spacing: 6) {
                    Text(verbatim: set.name).font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text).lineLimit(1)
                    Text(verbatim: "\(up)/\(set.entries.count)").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                    Spacer(minLength: 0)
                    if up < set.entries.count {
                        Button("Start") { panel.startForwardSet() }
                            .help("Forward every one of the set: a local port another worktree holds opens on a free one")
                            .accessibilityIdentifier("kubernetes.panel.forwardSet.start")
                    }
                    if !mine.isEmpty {
                        Button("Stop") { panel.stopForwardSet() }
                            .accessibilityIdentifier("kubernetes.panel.forwardSet.stop")
                    }
                }
                .buttonStyle(.link)
                .font(.system(size: ChromeMetrics.text(11)))
            }
        }
        .accessibilityIdentifier("kubernetes.panel.forwardSet")
    }

    private func entryRow(_ entry: KubeForwardSet.Entry, forward: KubeForward?, mine: [KubeForward]) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "arrow.left.arrow.right").font(.system(size: ChromeMetrics.text(10)))
                .foregroundStyle(forward?.isForwarding == true ? TabStatusStyle.done : theme.text3).frame(width: 10)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: ":\(forward?.spec.localPort ?? entry.localPort) → \(entry.said)").font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(forward.map { $0.state.isStopped ? theme.text3 : theme.text } ?? theme.text3).lineLimit(1).truncationMode(.middle)
                if let forward, !forward.isForwarding {
                    Text(verbatim: forward.state.text).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(2)
                }
            }
            Spacer(minLength: 0)
            if let forward, forward.isForwarding {
                ForEach(KubeForwardSetOffer.offers(for: forward, among: mine), id: \.title) { offer in
                    Button {
                        panel.offer(offer)
                    } label: {
                        Image(systemName: offer.symbol).font(.system(size: ChromeMetrics.text(10.5)))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.accentText)
                    .help(offer.title)
                    .accessibilityLabel(offer.title)
                }
            }
        }
        .frame(minHeight: 22)
        .help(entry.context + " · " + entry.namespace)
    }
}
