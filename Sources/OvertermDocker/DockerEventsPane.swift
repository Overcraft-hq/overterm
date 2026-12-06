import SwiftUI

/// A container's or a project's Events tab (DOCK-G10): what the engine
/// said happened, newest first, from the events kept in memory since
/// Overterm reached this engine (`DockerEventLog`).
package struct DockerEventsPane: View {
    package enum Scope: Equatable {
        case container(String)
        case project(String)
    }

    @ObservedObject package var log: DockerEventLog
    package let scope: Scope
    @ObservedObject package var theme: ChromeTheme

    package static let emptyTitle = "No events yet"
    package static let emptyDetail =
        "What the engine says happens to it — started, stopped, died, health changed — is listed here as it comes, while Overterm is connected. Nothing from before is read."

    private var entries: [DockerEventLog.Entry] {
        switch scope {
        case .container(let id): log.of(container: id)
        case .project(let name): log.of(project: name)
        }
    }

    package var body: some View {
        let entries = entries
        Group {
            if entries.isEmpty {
                VStack(spacing: 6) {
                    Text(Self.emptyTitle).font(.system(size: ChromeMetrics.text(13), weight: .medium)).foregroundStyle(theme.text2)
                    Text(Self.emptyDetail).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3).multilineTextAlignment(.center)
                        .frame(maxWidth: 320)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(16)
                .accessibilityIdentifier("docker.events.empty")
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 4) {
                        ForEach(entries) { entry in row(entry) }
                    }
                    .padding(12)
                }
                .accessibilityIdentifier("docker.events")
            }
        }
    }

    private func row(_ entry: DockerEventLog.Entry) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(verbatim: entry.time.formatted(date: .omitted, time: .standard)).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                .foregroundStyle(theme.text3).frame(width: 84, alignment: .leading)
            if case .project = scope {
                Text(verbatim: entry.service ?? entry.name ?? String(entry.container.prefix(12))).font(.system(size: ChromeMetrics.text(11.5), weight: .medium))
                    .foregroundStyle(theme.text2).frame(width: 110, alignment: .leading).lineLimit(1).truncationMode(.middle)
            }
            Text(verbatim: entry.summary).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(Self.failed(entry) ? TabStatusStyle.failed : theme.text)
                .textSelection(.enabled)
            Spacer(minLength: 0)
        }
        .help(entry.time.formatted(date: .abbreviated, time: .standard))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("docker.event")
    }

    /// Died with an error, ran out of memory, turned unhealthy.
    package nonisolated static func failed(_ entry: DockerEventLog.Entry) -> Bool {
        switch entry.verb {
        case "oom": true
        case "die": !entry.summary.hasSuffix("exit 0")
        case "health_status": entry.summary.hasSuffix("unhealthy")
        default: false
        }
    }
}
