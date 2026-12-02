import AppKit
import SwiftUI

/// A pod's or a Service's Network tab (K8S-N9): what may reach it and
/// where it may reach by the namespace's standard NetworkPolicies, each
/// line naming the policy that allows it or saying none does — and, above
/// all of it, that only standard NetworkPolicy was read.
package struct KubeNetworkView: View {
    @ObservedObject package var session: KubeNetworkSession
    @ObservedObject package var theme: ChromeTheme
    package let refresh: () -> Void

    package init(session: KubeNetworkSession, theme: ChromeTheme, refresh: @escaping () -> Void) {
        self.session = session
        self.theme = theme
        self.refresh = refresh
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Text("Reachability").font(.system(size: ChromeMetrics.text(12.5), weight: .semibold)).foregroundStyle(theme.text)
                if !session.policies.isEmpty {
                    Text(verbatim: "\(session.policies.count) NetworkPolic\(session.policies.count == 1 ? "y" : "ies")")
                        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
                Spacer(minLength: 0)
                Button("Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(session.lines.joined(separator: "\n"), forType: .string)
                }
                .disabled(session.lines.isEmpty)
                Button("Refresh", action: refresh).disabled(session.state == .loading)
            }
            .buttonStyle(.link)
            .font(.system(size: ChromeMetrics.text(11.5)))
            switch session.state {
            case .idle, .loading:
                Text(verbatim: KubeReachability.scope).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                    .fixedSize(horizontal: false, vertical: true)
                ProgressView().controlSize(.small)
            case .failed(let why):
                Text(verbatim: KubeReachability.scope).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                    .fixedSize(horizontal: false, vertical: true)
                Text(verbatim: why).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(TabStatusStyle.failed).fixedSize(horizontal: false, vertical: true)
            case .loaded:
                ScrollView {
                    VStack(alignment: .leading, spacing: 3) {
                        ForEach(Array(session.lines.enumerated()), id: \.offset) { index, line in
                            Text(verbatim: line.isEmpty ? " " : line)
                                .font(.system(size: ChromeMetrics.text(index == 0 ? 11 : 12), weight: line.hasSuffix(":") && !line.hasPrefix(" ") ? .semibold : .regular))
                                .foregroundStyle(index == 0 ? theme.text2 : theme.text)
                                .fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .textSelection(.enabled)
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .accessibilityIdentifier("kubernetes.detail.network")
    }
}
