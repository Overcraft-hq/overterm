import SwiftUI

/// Space's card over the list (K8S-N10): the row's cells, why it fails,
/// a pod's last log lines, the newest events — what `KubeQuickLookSession`
/// read. A click outside, Space or any key closes it; ↑ ↓ move the list
/// and the card follows.
package struct KubeQuickLookView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var session: KubeQuickLookSession
    @ObservedObject package var theme: ChromeTheme

    package init(page: KubernetesPageModel, session: KubeQuickLookSession, theme: ChromeTheme) {
        self._page = ObservedObject(wrappedValue: page)
        self._session = ObservedObject(wrappedValue: session)
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        ZStack(alignment: .top) {
            Color.black.opacity(0.001).onTapGesture { page.closeQuickLook() }
            card.padding(.top, KubernetesPageView.underHeader).padding(.horizontal, 20)
        }
    }

    private var production: Bool { page.model.contexts.context(named: session.ref.context)?.isProduction == true }

    private var card: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(verbatim: session.ref.name).font(.system(size: ChromeMetrics.text(15), weight: .semibold)).foregroundStyle(theme.text)
                    .lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 0)
                Text(verbatim: (production ? "PRODUCTION · " : "") + session.ref.context + (session.ref.namespace.map { " · \($0)" } ?? ""))
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(production ? KubernetesPageView.production : theme.text3).lineLimit(1)
            }
            if !session.facts.isEmpty {
                Text(verbatim: session.facts.map { "\($0.name) \($0.value)" }.joined(separator: "  ·  "))
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(2)
            }
            part("Why", session.reasons, empty: "Nothing in its object says it fails.", mono: false)
            part(session.logTitle.map { "Log — \($0)" } ?? "Log", session.log, empty: "Its log is empty.", mono: true)
            part("Events, newest first", session.events, empty: "No events.", mono: false)
            Text(verbatim: "↑ ↓ the next row · ↩ the detail · any other key closes").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
        }
        .padding(12)
        .frame(maxWidth: 640, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 12).fill(theme.menu).shadow(radius: 20))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(production ? KubernetesPageView.production : theme.menuEdge))
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
        .accessibilityIdentifier("kubernetes.quickLook")
    }

    @ViewBuilder
    private func part(_ title: String, _ part: KubeQuickLook.Part<[KubeQuickLook.Line]>, empty: String, mono: Bool) -> some View {
        if part != .none {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: title).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text3)
                switch part {
                case .none: EmptyView()
                case .loading:
                    HStack(spacing: 6) {
                        ProgressView().controlSize(.mini)
                        Text(verbatim: "Reading…").foregroundStyle(theme.text3)
                    }
                    .font(.system(size: ChromeMetrics.text(11)))
                case .said(let said):
                    Text(verbatim: said).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(3)
                case .loaded(let lines):
                    if lines.isEmpty {
                        Text(verbatim: empty).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                    } else {
                        ForEach(lines) { line in
                            Text(verbatim: line.text)
                                .font(mono ? .system(size: ChromeMetrics.text(11), design: .monospaced) : .system(size: ChromeMetrics.text(11)))
                                .foregroundStyle(line.bad ? TabStatusStyle.failed : theme.text).lineLimit(mono ? 1 : 2).truncationMode(.tail)
                                .textSelection(.enabled)
                        }
                    }
                }
            }
        }
    }
}
