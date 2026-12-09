import AppKit
import SwiftUI

/// A container's name as a link (Settings ▸ Docker ▸ Domains), opened as a
/// port pill is (`BrowserLinks`: the browser column by default). Nothing
/// while the proxy doesn't serve it. Its own observer of the domains, so a
/// row that has none draws nothing again for them.
package struct DockerDomainLink: View {
    @ObservedObject private var domains = DockerDomains.shared
    package let container: ContainerSummary
    @ObservedObject package var theme: ChromeTheme
    package let open: (URL) -> Void
    /// The rail's narrow row: the name in place of the image's line, else
    /// the image.
    package var subtitle = false

    package init(container: ContainerSummary, theme: ChromeTheme, open: @escaping (URL) -> Void, subtitle: Bool = false) {
        self.container = container
        self._theme = ObservedObject(wrappedValue: theme)
        self.open = open
        self.subtitle = subtitle
    }

    package var body: some View {
        if let url = domains.url(for: container) {
            link(url)
        } else if subtitle {
            Text(verbatim: container.Image).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.middle)
        }
    }

    /// `web.feature-x.localhost`, its port in the help: the name is what
    /// stays the same from one Up to the next.
    private func link(_ url: URL) -> some View {
        HStack(spacing: 3) {
            Image(systemName: url.scheme == "https" ? "lock.fill" : "globe").font(.system(size: ChromeMetrics.text(8.5)))
            Text(verbatim: url.host ?? url.absoluteString).lineLimit(1).truncationMode(.middle)
        }
        .font(.system(size: ChromeMetrics.text(10.5), design: subtitle ? .default : .monospaced))
        .foregroundStyle(theme.accent)
        .padding(.horizontal, subtitle ? 0 : 5)
        .frame(height: subtitle ? nil : 17)
        .background(RoundedRectangle(cornerRadius: 4).fill(subtitle ? Color.clear : theme.rowHover))
        .contentShape(Rectangle())
        .onTapGesture { open(url) }
        .help(("Open \(url.absoluteString)" as String) + (subtitle ? " — \(container.Image)" : ""))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "Open \(url.absoluteString)"))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(.default) { open(url) }
        .accessibilityIdentifier("docker.domain.\(container.name)")
    }
}

/// The page's card for the names while they are on: where they are
/// served, and the authority's state with its verbs — Trust…, Remove CA.
package struct DockerDomainsCard: View {
    @ObservedObject private var domains = DockerDomains.shared
    @ObservedObject package var theme: ChromeTheme
    package let settings: () -> Void

    package init(theme: ChromeTheme, settings: @escaping () -> Void) {
        self._theme = ObservedObject(wrappedValue: theme)
        self.settings = settings
    }

    package var body: some View {
        if domains.status != .off {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    DockerStatusDot(dot, idle: theme.text3)
                    Text("Domains").font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text)
                    Spacer(minLength: 0)
                    Menu {
                        if domains.hasAuthority {
                            if domains.trusted != true { Button("Trust Certificate Authority…") { Task { await domains.askToTrust(on: NSApp.keyWindow) } } }
                            Button("Show Certificate in Finder") {
                                if let file = domains.exportCertificate() { NSWorkspace.shared.activateFileViewerSelecting([file]) }
                            }
                            Divider()
                            Button("Remove Certificate Authority…") { Task { await domains.askToRemove(on: NSApp.keyWindow) } }
                            Divider()
                        }
                        Button("Domains Settings…", action: settings)
                    } label: {
                        Image(systemName: "ellipsis").font(.system(size: ChromeMetrics.text(11))).frame(width: 20, height: 18)
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .accessibilityLabel("Domains Actions")
                    .accessibilityIdentifier("docker.domains.menu")
                }
                Text(verbatim: detail).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(3)
                    .fixedSize(horizontal: false, vertical: true)
                if domains.hasAuthority, domains.trusted == false, domains.config.https {
                    Button("Trust…") { Task { await domains.askToTrust(on: NSApp.keyWindow) } }
                        .buttonStyle(.borderless).font(.system(size: ChromeMetrics.text(11)))
                        .help("Browsers warn about every name until the authority is trusted; asked first, then macOS asks your password")
                        .accessibilityIdentifier("docker.domains.trust")
                }
                if let problem = domains.problem {
                    Text(verbatim: problem).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(TabStatusStyle.failed).lineLimit(3)
                }
            }
            .padding(10)
            .background(RoundedRectangle(cornerRadius: 8).fill(theme.rowHover.opacity(0.6)))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("docker.domains")
        }
    }

    private var dot: (kind: StatusDotKind, word: String) {
        switch domains.status {
        case .listening(_, _, let warning): warning == nil ? (.good, "Serving names") : (.pending, "Serving names, with a warning")
        case .idle: (.idle, "Nothing to serve")
        case .failed: (.failed, "Not serving")
        case .off: (.idle, "Off")
        }
    }

    private var detail: String {
        switch domains.status {
        case .listening(let scheme, let port, let warning):
            var text = "\(domains.routes.count) on \(scheme.rawValue)://…localhost:\(port)"
            if scheme == .https {
                text += domains.trusted == true ? " · CA trusted" : domains.trusted == false ? " · CA not trusted yet" : ""
            }
            if let warning { text += "\n" + warning }
            return text
        case .idle(let why): return why
        case .failed(let why): return why
        case .off: return "Off"
        }
    }
}
