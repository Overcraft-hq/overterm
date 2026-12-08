import Foundation
import SwiftUI

/// A service built from the checkout whose running image is older than
/// the code it was built from (DOCK-N2): an agent changed the code, the
/// container still runs the old build, and tests pass or fail for the
/// wrong reason. Its image's Created against the commits and uncommitted
/// files under its build context; skipped where the source is mounted in
/// or Watch keeps it in step. Said "probably": a commit may not touch what
/// the image holds. Pure.
package enum ComposeStaleImage {
    /// Commits read back at most: "N or more" past it.
    package static let maxCommits = 100

    /// Whether a service needs no look: Watch syncs or rebuilds it, or a
    /// bind mount brings the context's files (or a folder around them) in.
    package static func skipped(context: String, watched: Bool, bindSources: [String]) -> Bool {
        if watched { return true }
        return bindSources.contains { source in
            let source = source.hasPrefix("/host_mnt/") ? String(source.dropFirst("/host_mnt".count)) : source
            return !WorktreeLeftovers.within(context, [source]).isEmpty || !WorktreeLeftovers.within(source, [context]).isEmpty
        }
    }

    /// `git log --format=%ct` → each commit's time.
    package static func commitTimes(fromLog output: String) -> [Int] {
        output.split(whereSeparator: \.isNewline).compactMap { Int($0.trimmingCharacters(in: .whitespaces)) }
    }

    /// `git status --porcelain` → each path changed, relative to the
    /// repository's top (a rename's new name).
    package static func paths(fromStatus output: String) -> [String] {
        output.split(whereSeparator: \.isNewline).compactMap { line -> String? in
            guard line.count > 3 else { return nil }
            var path = String(line.dropFirst(3))
            if let arrow = path.range(of: " -> ") { path = String(path[arrow.upperBound...]) }
            if path.hasPrefix("\""), path.hasSuffix("\""), path.count >= 2 { path = String(path.dropFirst().dropLast()) }
            return path
        }
    }

    /// The changes newer than the image: commits made after it, files
    /// changed and not committed whose time is after it.
    package static func changes(commitTimes: [Int], dirtyTimes: [Int], created: Int) -> Int {
        commitTimes.filter { $0 > created }.count + dirtyTimes.filter { $0 > created }.count
    }

    /// `web's image is probably older than 3 changes here`; nil for none.
    package static func said(service: String, changes: Int) -> String? {
        guard changes > 0 else { return nil }
        let count = changes >= maxCommits ? "\(maxCommits) or more changes" : changes == 1 ? "1 change" : "\(changes) changes"
        return "\(service)'s image is probably older than \(count) here"
    }
}

/// What the Services tab has found, by project, service and image: read
/// only for a row on screen (its `.task`), at most once a minute a row,
/// git through `Git.run`. Memory only.
@MainActor
package final class ComposeStaleImages: ObservableObject {
    package static let shared = ComposeStaleImages()
    @Published package private(set) var changes: [String: Int] = [:]
    private var checked: [String: Date] = [:]
    package static let interval: TimeInterval = 60

    package static func key(project: String, service: String, image: String) -> String { project + "/" + service + "@" + image }

    /// A row's: its first container's image against its context, once the
    /// facts say where it is built from.
    package func check(_ service: ComposeService, in project: ComposeProject, facts: ComposeFacts?, docker: DockerModel) async {
        guard let facts, let context = facts.contexts[service.name],
            let container = service.containers.first(where: { !$0.isOneOff }), let imageID = container.ImageID,
            let image = docker.images.first(where: { $0.Id == imageID })
        else { return }
        let binds = (container.Mounts ?? []).filter { $0.`Type` == "bind" }.compactMap(\.Source)
        let key = Self.key(project: project.name, service: service.name, image: imageID)
        if ComposeStaleImage.skipped(context: context, watched: facts.watched.contains(service.name), bindSources: binds) {
            changes[key] = 0
            return
        }
        if let last = checked[key], Date().timeIntervalSince(last) < Self.interval { return }
        checked[key] = Date()
        let found = await Self.read(context: context, created: image.Created)
        guard !Task.isCancelled else { return }
        if changes[key] != found { changes[key] = found }
    }

    package func found(_ service: ComposeService, in project: ComposeProject) -> Int {
        guard let imageID = service.containers.first(where: { !$0.isOneOff })?.ImageID else { return 0 }
        return changes[Self.key(project: project.name, service: service.name, image: imageID)] ?? 0
    }

    /// The commits and uncommitted files under `context` newer than
    /// `created`; 0 where git can't say (not a repository).
    nonisolated private static func read(context: String, created: Int) async -> Int {
        let folder = URL(fileURLWithPath: context)
        guard FileManager.default.fileExists(atPath: context),
            let log = try? await Git.run(["log", "--format=%ct", "-n", String(ComposeStaleImage.maxCommits), "HEAD", "--", "."], in: folder, timeout: 10)
        else { return 0 }
        var dirty: [Int] = []
        if let top = try? await Git.run(["rev-parse", "--show-toplevel"], in: folder, timeout: 10),
            let status = try? await Git.run(["status", "--porcelain", "--", "."], in: folder, timeout: 10)
        {
            let root = URL(fileURLWithPath: top.trimmingCharacters(in: .whitespacesAndNewlines))
            for path in ComposeStaleImage.paths(fromStatus: status).prefix(500) {
                let date = (try? FileManager.default.attributesOfItem(atPath: root.appendingPathComponent(path).path))?[.modificationDate] as? Date
                // A deleted file is a change with no time: counted.
                dirty.append(date.map { Int($0.timeIntervalSince1970) } ?? Int.max)
            }
        }
        return ComposeStaleImage.changes(commitTimes: ComposeStaleImage.commitTimes(fromLog: log), dirtyTimes: dirty, created: created)
    }
}

/// The line under a service whose image is older than its code, with the
/// service's own Rebuild.
package struct ComposeStaleImageLine: View {
    package let text: String
    package let rebuild: ResourceVerb?
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "clock.badge.exclamationmark").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(TabStatusStyle.waiting)
                .accessibilityHidden(true)
            Text(verbatim: text).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
            if let rebuild, rebuild.unavailable == nil {
                Button("Rebuild") { rebuild.perform() }.controlSize(.small)
            }
            Spacer(minLength: 0)
        }
        .help("Built before the newest commits or edits under its build folder; a commit may not touch what the image holds")
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("docker.service.stale")
    }
}
