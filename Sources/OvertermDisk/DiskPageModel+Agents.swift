import Foundation

/// Agents (5, docs/design/disk/analysis.md 6.5, stage 4): what the agents
/// keep — Claude Code's transcripts a project, mapped to a known checkout's
/// name where one matches; Codex's sessions a month — and the worktrees
/// they made. Read only: Reveal, Copy Path and Measure Again; each row says
/// who keeps it and for how long, and no row has a cleaning verb (an
/// agent's memory is State, never offered). Read only while shown.
extension DiskPageModel {
    package nonisolated static let noAgentFiles = "No agent's transcripts or worktrees here."
    package nonisolated static let claudeRetention = "Claude Code removes transcripts after 30 days — cleanupPeriodDays in its settings"
    package nonisolated static let codexRetention = "Codex keeps its sessions until they are removed — nothing here removes them"
    package nonisolated static let worktreeKept = "A checkout: Remove Worktree… in Checkouts (1), asked"

    /// Every agent folder listed, then each measured as its walk ends.
    package func measureAgents() {
        agentsMeasuring.cancel()
        let cancel = DiskCancel()
        agentsMeasuring = cancel
        let claude = AppEnvironment.claudeProjectsDirectory
        let codex = AppEnvironment.codexSessionsDirectory
        let model = self
        actions.knownCheckouts { known in
            guard !cancel.isCancelled else { return }
            DiskQueues.walk.async { @Sendable in
                let entries = DiskWalkThread.withoutMaterialising { Self.agentCatalog(claudeProjects: claude, codexSessions: codex, known: known) }
                DispatchQueue.main.async { @Sendable in
                    MainActor.assumeIsolated {
                        guard !cancel.isCancelled else { return }
                        model.agentRows = entries.map { entry in
                            if let old = model.agentRows.first(where: { $0.id == entry.id }), old.state == .measured {
                                return DiskCacheRow(entry: entry, bytes: old.bytes, partial: old.partial, state: .measuring)
                            }
                            return DiskCacheRow(entry: entry)
                        }
                        if entries.isEmpty { model.agentsMeasuredAt = Date() }
                    }
                }
                let width = DispatchSemaphore(value: Self.measureWidth)
                let group = DispatchGroup()
                for entry in entries {
                    if cancel.isCancelled { break }
                    width.wait()
                    group.enter()
                    DiskQueues.measure.async { @Sendable in
                        defer {
                            width.signal()
                            group.leave()
                        }
                        guard !cancel.isCancelled else { return }
                        let row = Self.measured(entry, cancel: cancel)
                        DispatchQueue.main.async { @Sendable in
                            MainActor.assumeIsolated {
                                guard !cancel.isCancelled, let at = model.agentRows.firstIndex(where: { $0.id == row.id }) else { return }
                                model.agentRows[at] = row
                            }
                        }
                    }
                }
                group.wait()
                DispatchQueue.main.async { @Sendable in
                    MainActor.assumeIsolated { if !cancel.isCancelled { model.agentsMeasuredAt = Date() } }
                }
            }
        }
    }

    /// The agents' folders, listed — one directory listing each, never a
    /// file opened. Blocking; pure but for the listings.
    package nonisolated static func agentCatalog(claudeProjects: URL, codexSessions: URL, known: [DiskKnownCheckout]) -> [DiskCacheEntry] {
        let files = FileManager.default
        var entries: [DiskCacheEntry] = []
        // Claude Code: a folder a project, named after its directory.
        var byFolder: [String: DiskKnownCheckout] = [:]
        // As the agent's working directory said it: the real path, or the
        // one without /private (a temporary folder's).
        for checkout in known {
            for path in [checkout.path, DiskCensus.standard(checkout.path), FileTreeModel.realPath(URL(fileURLWithPath: checkout.path))] {
                byFolder[ClaudeUsageReader.projectFolder(for: path)] = checkout
            }
        }
        let projects = (try? files.contentsOfDirectory(atPath: claudeProjects.path)) ?? []
        for folder in projects.sorted() where !folder.hasPrefix(".") {
            let path = claudeProjects.appendingPathComponent(folder).path
            var isFolder: ObjCBool = false
            guard files.fileExists(atPath: path, isDirectory: &isFolder), isFolder.boolValue else { continue }
            let checkout = byFolder[folder]
            let name = "Claude Code · " + (checkout.map { "\($0.repositoryName) · \($0.name)" } ?? folder)
            let note = checkout == nil ? "transcripts of a folder no tab here is in" : "transcripts; its memory is kept apart, never offered"
            entries.append(DiskCacheEntry(id: "agent:claude:" + folder, name: name, paths: [path], clean: .none(claudeRetention), note: note))
        }
        // Codex: sessions/YYYY/MM.
        let years = (try? files.contentsOfDirectory(atPath: codexSessions.path)) ?? []
        for year in years.sorted(by: >) where year.count == 4 && year.allSatisfy(\.isNumber) {
            let yearPath = codexSessions.appendingPathComponent(year)
            let months = (try? files.contentsOfDirectory(atPath: yearPath.path)) ?? []
            for month in months.sorted(by: >) where month.count == 2 && month.allSatisfy(\.isNumber) {
                let path = yearPath.appendingPathComponent(month).path
                entries.append(DiskCacheEntry(id: "agent:codex:\(year)-\(month)", name: "Codex · \(year)-\(month)", paths: [path], clean: .none(codexRetention), note: "sessions"))
            }
        }
        // The worktrees agents made: Checkouts' rows, said here too.
        for checkout in known where !checkout.isMain {
            guard let agent = checkout.agent ?? DiskKnownCheckout.agent(byPath: checkout.path) else { continue }
            entries.append(
                DiskCacheEntry(
                    id: "agent:worktree:" + checkout.path, name: "\(agent)'s worktree · \(checkout.repositoryName) · \(checkout.name)", paths: [checkout.path],
                    clean: .none(worktreeKept), note: checkout.tabs.isEmpty ? "no tab open in it" : "a tab is open in it"))
        }
        return entries
    }

    /// A row's verbs: Reveal, Copy Path, Measure Again — never a clean.
    func agentVerbs(_ row: DiskCacheRow) -> [ResourceVerb] {
        guard let path = row.entry.paths.first else { return [] }
        var verbs = [
            ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", place: .button, key: "⌥o", group: 0, perform: { [weak self] in self?.actions.reveal(path) }),
            ResourceVerb(title: "Copy Path", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(path) }),
            ResourceVerb(
                title: "Measure Again", symbol: "arrow.clockwise", key: DiskKey.measure.key, unavailable: row.state == .measuring ? "Still measuring" : nil, group: 1,
                perform: { [weak self] in self?.measureAgents() }),
        ]
        if row.id.hasPrefix("agent:worktree:") {
            verbs.insert(
                ResourceVerb(
                    title: "Show in Checkouts", symbol: "arrow.triangle.branch", key: DiskKey.open.key, group: 0,
                    perform: { [weak self] in self?.show(.checkout(path)) }), at: 0)
        }
        return verbs
    }
}
