import SwiftUI

/// Compare Namespace with…'s sheet over the page (K8S-N6): each kind's
/// objects as the same, differs, only here or only there — differences
/// first, the rest on "Show the same too" —, a ConfigMap's keys that
/// differ, Secrets by name only; a workload's, Service's or HPA's row
/// opens its masked diff. Esc closes it.
package struct KubeNamespaceCompareView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var theme: ChromeTheme

    package static let identifier = "kubernetes.namespaceCompare"

    package var body: some View {
        if let session = page.namespaceCompare {
            ZStack(alignment: .top) {
                Color.black.opacity(0.001).onTapGesture { page.closeNamespaceCompare() }
                Card(page: page, session: session, theme: theme)
            }
        }
    }

    private struct Card: View {
        @ObservedObject var page: KubernetesPageModel
        @ObservedObject var session: KubeNamespaceCompareSession
        @ObservedObject var theme: ChromeTheme

        var body: some View {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Text(verbatim: "Compare Namespace").font(.system(size: ChromeMetrics.text(14), weight: .semibold)).foregroundStyle(theme.text)
                    Text(verbatim: session.title).font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                        .foregroundStyle(session.here.production || session.there.production ? KubernetesPageView.production : theme.text2)
                        .lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 8)
                    Toggle("Show the same too", isOn: Binding(get: { !session.differencesOnly }, set: { session.differencesOnly = !$0 }))
                        .toggleStyle(.checkbox).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).fixedSize()
                    Button("Close") { page.closeNamespaceCompare() }.keyboardShortcut(.cancelAction)
                }
                Text(verbatim: session.reading ? "Reading…" : KubeNamespaceCompare.summary(session.sections))
                    .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3)
                    .accessibilityIdentifier("kubernetes.namespaceCompare.summary")
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        ForEach(session.sections) { section in sectionView(section) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 460)
                Text(verbatim: "Workloads, Services and HPAs compared as Compare with… does, without what each cluster assigns; ConfigMaps by their keys, Secrets by name — no value is read for this.")
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            }
            .padding(16)
            .frame(width: 640)
            .background(RoundedRectangle(cornerRadius: 12).fill(theme.strip))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(theme.border))
            .shadow(radius: 18)
            .accessibilityIdentifier(KubeNamespaceCompareView.identifier)
        }

        private func sectionView(_ section: KubeNamespaceCompare.Section) -> some View {
            let items = session.differencesOnly ? section.items.filter { $0.verdict != .same && $0.verdict != .bothNamed } : section.items
            return VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: "\(section.kind.title) · \(section.differences) differ of \(section.items.count)")
                    .font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
                ForEach(section.notes, id: \.self) { note in
                    Text(verbatim: note).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
                ForEach(items) { item in row(item) }
            }
        }

        private func row(_ item: KubeNamespaceCompare.Item) -> some View {
            Button {
                page.openNamespaceItem(item)
            } label: {
                HStack(spacing: 8) {
                    Text(verbatim: item.verdict.rawValue).font(.system(size: ChromeMetrics.text(11), weight: .medium)).foregroundStyle(color(item.verdict))
                        .frame(width: 120, alignment: .leading)
                    Text(verbatim: item.name).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.text).lineLimit(1)
                        .truncationMode(.middle)
                    if let detail = item.detail {
                        Text(verbatim: detail).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text2).lineLimit(1)
                            .truncationMode(.tail)
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(!item.opensDiff)
            .help(item.opensDiff ? "Open its masked diff in the changes pane" : item.how == .name ? "Secrets are compared by name only" : "Compared by keys only")
            .accessibilityIdentifier("kubernetes.namespaceCompare.\(item.id)")
        }

        private func color(_ verdict: KubeNamespaceCompare.Verdict) -> Color {
            switch verdict {
            case .differs: TabStatusStyle.waiting
            case .onlyHere, .onlyThere: TabStatusStyle.failed
            case .same, .bothNamed: theme.text3
            }
        }
    }
}
