import SwiftUI

/// What the detail's Terminal tab does, the page's (`DockerPageModel`):
/// the right-hand pane's detail has none, and shows no Terminal tab.
package struct ContainerShellParts {
    package let terminals: DockerTerminals
    package let open: () -> Void
    package let close: () -> Void
    package let move: () -> Void

    package init(terminals: DockerTerminals, open: @escaping () -> Void, close: @escaping () -> Void, move: @escaping () -> Void) {
        self.terminals = terminals
        self.open = open
        self.close = close
        self.move = move
    }
}

/// The Terminal tab: the container's live shell, or the way to open one.
package struct DockerTerminalPane: View {
    package let container: ContainerSummary
    @ObservedObject package var terminals: DockerTerminals
    package let parts: ContainerShellParts
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        if let entry = terminals.terminal(for: container.Id) {
            DockerTerminalLive(entry: entry, focus: terminals.focus, running: container.state == .running, parts: parts, theme: theme)
        } else {
            ResourceStateView(
                symbol: "terminal", title: "No shell open",
                detail: container.state == .running
                    ? "A shell in the container, here in its detail: it stays open while you look at other containers, and Move to a Tab puts it in the strip."
                    : "It isn't running.",
                actions: container.state == .running ? [ResourceStateAction("Open a Shell", help: "A shell in the container, in this tab", isDefault: true, perform: parts.open)] : [],
                identifier: "docker.terminal.empty", theme: theme)
        }
    }
}

/// A shell open: its line — what runs, Move to a Tab, × — over the surface.
private struct DockerTerminalLive: View {
    @ObservedObject var entry: DockerTerminal
    let focus: Int
    let running: Bool
    let parts: ContainerShellParts
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: entry.ended ? "stop.circle" : "terminal").foregroundStyle(theme.text3)
                Text(verbatim: entry.ended ? "The shell in “\(entry.name)” ended." : "A shell in “\(entry.name)”")
                    .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 6)
                if entry.ended {
                    Button("Open Again", action: parts.open)
                        .disabled(!running)
                        .help(running ? "A new shell in the container, here" : "It isn't running.")
                        .accessibilityIdentifier("docker.terminal.open")
                } else {
                    Button("Move to a Tab", action: parts.move)
                        .help("This shell, still running, in a terminal tab of its own")
                        .accessibilityIdentifier("docker.terminal.move")
                }
                Button(action: parts.close) {
                    Image(systemName: "xmark")
                }
                .buttonStyle(.borderless)
                .help(entry.ended ? "Close this tab's shell" : "Close this shell — it ends inside the container; asked first")
                .accessibilityLabel("Close Shell")
                .accessibilityIdentifier("docker.terminal.close")
            }
            .controlSize(.small)
            .padding(.horizontal, 12)
            .frame(height: ChromeMetrics.row(28))
            Rectangle().fill(theme.border).frame(height: 1)
            DockerTerminalHost(terminal: entry.terminal, focus: focus)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("docker.terminal.pane")
    }
}
