import SwiftUI

/// "2.0.3 is installed · Relaunch" in the strip: a newer Overterm took this
/// one's place on disk, and this one runs until it is relaunched.
package struct InstalledUpdateChip: View {
    @ObservedObject package var updates: UpdateChecker
    @ObservedObject package var theme: ChromeTheme
    @State private var showing = false

    package init(updates: UpdateChecker, theme: ChromeTheme) {
        self.updates = updates
        self.theme = theme
    }

    package var body: some View {
        if let installed = updates.installed {
            Button {
                showing.toggle()
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "arrow.clockwise.circle.fill")
                    Text(verbatim: "\(installed) is installed · Relaunch").lineLimit(1)
                }
                .font(.system(size: ChromeMetrics.text(11), weight: .medium))
                .padding(.horizontal, 8)
                .frame(height: ChromeMetrics.row(22))
                .background(Capsule().fill(theme.attnBg))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.orangeText)
            .help("This Overterm runs until it is relaunched")
            .accessibilityIdentifier("strip.installed")
            .popover(isPresented: $showing, arrowEdge: .bottom) {
                InstalledUpdateCard(installed: installed, theme: theme) { showing = false }
            }
        }
    }
}

/// The chip's card: now, or once the agents' turns end.
package struct InstalledUpdateCard: View {
    package let installed: String
    @ObservedObject package var theme: ChromeTheme
    package let close: () -> Void

    package init(installed: String, theme: ChromeTheme, close: @escaping () -> Void) {
        self.installed = installed
        self.theme = theme
        self.close = close
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: "\(installed) is installed").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text)
            Text("This Overterm is the one from before. Relaunching brings the tabs back; agents resume their conversation, other programs end.")
                .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 8) {
                Spacer()
                Button("Relaunch Now…") {
                    close()
                    QuitWait.shared.quitNow(.relaunch)
                }
                Button("Relaunch When Agents Finish") {
                    close()
                    QuitWait.shared.quitWhenDone(.relaunch)
                }
            }
            .controlSize(.small)
        }
        .padding(12)
        .frame(width: 360)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }
}
