import Foundation

/// What Grew (6, docs/design/disk/analysis.md 6.10, stage 5): now against
/// an earlier checkpoint — each checkout's classes, the tools, the agents'
/// files and Elsewhere, largest growth first. A checkpoint is what the
/// page read whole, kept when Checkouts or What Grew stops following the
/// census (the page hidden, another section): bytes by checkout and class,
/// tool and agent, never a folder below a class — at most one an hour, 90
/// days, in `AppEnvironment.diskScansDirectory` while `disk.history` is on
/// (`DiskCheckpoints`), written on Disk's history queue. Nothing is walked
/// for it: shown, it wants what Checkouts, Tools and Agents already read.
/// It says two readings of the same thing, never a cause.
extension DiskPageModel {
    package nonisolated static let noCheckpoint =
        "No checkpoint yet: one is kept when the page closes after reading your checkouts — bytes by checkout and class, at most one an hour, for 90 days."
    package nonisolated static let checkpointKeys = "< and > pick What Grew's checkpoint (6)"

    var checkpointsFile: URL { DiskCheckpoints.file(in: AppEnvironment.diskScansDirectory) }

    /// Shown: the checkpoints read, every known checkout wanted, Tools and
    /// Agents measured where stale — what their sections read anyway.
    func readGrew() {
        readCheckpoints()
        refreshKnown()
        if measuredAt.map({ Date().timeIntervalSince($0) > Self.stale }) ?? true || caches.contains(where: { $0.state == .measuring }) { measure() }
        if agentsMeasuredAt.map({ Date().timeIntervalSince($0) > Self.stale }) ?? true || agentRows.contains(where: { $0.state == .measuring }) {
            measureAgents()
        }
    }

    /// `r` with nothing selected: every part read again.
    func measureGrew() {
        for path in wantedCheckouts { census.refresh(path, as: .checkout(top: path)) }
        refreshKnown()
        measure()
        measureAgents()
    }

    /// The kept file read once, off the main thread; with `disk.history`
    /// off, nothing is read — the session's are all there is.
    func readCheckpoints() {
        guard !checkpointsRead, !readingCheckpoints else { return }
        guard Settings.shared.diskHistory else {
            checkpointsRead = true
            return
        }
        readingCheckpoints = true
        let file = checkpointsFile
        let model = self
        DiskQueues.history.async { @Sendable in
            let list = DiskCheckpoints.pruned(DiskCheckpoints.load(from: file), now: Date())
            DispatchQueue.main.async { @Sendable in
                MainActor.assumeIsolated {
                    model.readingCheckpoints = false
                    guard !model.checkpointsRead else { return }
                    model.checkpoints = list
                    model.checkpointsRead = true
                }
            }
        }
    }

    /// What the page read whole now, as a checkpoint: the checkouts in
    /// `paths` (nil: every one) with a whole, unchanged reading; Tools and
    /// Agents when each was measured whole — within `freshFor` when given;
    /// Elsewhere only when all of that covers every known checkout.
    package func checkpointNow(at date: Date = Date(), paths: Set<String>? = nil, freshFor: TimeInterval? = nil) -> DiskCheckpoint {
        var checkpoint = DiskCheckpoint(date: date)
        for checkout in known where paths?.contains(checkout.path) ?? true {
            guard let figures = figures[checkout.path], !figures.partial, !figures.stale, figures.kept == nil else { continue }
            let name = checkout.repositoryName == checkout.name ? checkout.name : "\(checkout.repositoryName) · \(checkout.name)"
            checkpoint.checkouts.append(
                DiskCheckpoint.Checkout(
                    path: checkout.path, name: name,
                    classes: ["build": figures.build, "dependencies": figures.dependencies, "cache": figures.cache, "source": figures.source, "other": figures.other],
                    total: figures.size))
        }
        func fresh(_ at: Date?) -> Bool {
            guard let at else { return false }
            return freshFor.map { date.timeIntervalSince(at) <= $0 } ?? true
        }
        if fresh(measuredAt), !caches.contains(where: { $0.state == .measuring }) {
            checkpoint.tools = caches.compactMap { row in
                if case .look = row.entry.clean { return nil }
                guard row.state == .measured, !row.partial, row.unreadable == 0, let bytes = row.bytes else { return nil }
                return DiskCheckpoint.Part(id: row.id, name: row.entry.name, bytes: bytes)
            }
        }
        let agentFiles = agentRows.filter { !$0.id.hasPrefix("agent:worktree:") }
        if fresh(agentsMeasuredAt), agentFiles.allSatisfy({ $0.state == .measured && !$0.partial }) {
            var parts: [DiskCheckpoint.Part] = []
            for (prefix, id, name) in [("agent:claude:", "agent:claude", "Claude Code transcripts"), ("agent:codex:", "agent:codex", "Codex sessions")] {
                let rows = agentFiles.filter { $0.id.hasPrefix(prefix) }
                guard !rows.isEmpty else { continue }
                parts.append(DiskCheckpoint.Part(id: id, name: name, bytes: rows.compactMap(\.bytes).reduce(0, +)))
            }
            checkpoint.agents = parts
        }
        if let tools = checkpoint.tools, !known.isEmpty, checkpoint.checkouts.count == known.count, let space = DiskSpaceGuard.shared.space {
            // As Volume's Elsewhere: Docker's disk image and ~/Library/Caches left out of what is listed.
            let listed =
                checkpoint.checkouts.map(\.total).reduce(0, +)
                + tools.filter { id in !(caches.first { $0.id == id.id }.map { $0.entry.clean == .docker || $0.entry.id == "lib-caches" } ?? false) }.map(\.bytes)
                .reduce(0, +)
            checkpoint.elsewhere = max(0, space.total - space.free - listed)
        }
        return checkpoint
    }

    /// A checkpoint of what Checkouts or What Grew followed whole, and what
    /// Tools and Agents measured in the last hour — added off the main
    /// thread (`DiskCheckpoints.adding`: one an hour, the last merged), kept
    /// on disk while `disk.history` is on, else for the session.
    func takeCheckpoint(now: Date = Date()) {
        let checkpoint = checkpointNow(at: now, paths: wantedCheckouts, freshFor: DiskCheckpoints.every)
        guard !checkpoint.isEmpty else { return }
        let keep = Settings.shared.diskHistory
        let file = checkpointsFile
        let session = checkpoints
        let loaded = checkpointsRead
        let model = self
        DiskQueues.history.async { @Sendable in
            let list = keep ? DiskCheckpoints.load(from: file) : session
            guard let added = DiskCheckpoints.adding(checkpoint, to: list) else {
                if !loaded, keep {
                    let pruned = DiskCheckpoints.pruned(list, now: now)
                    DispatchQueue.main.async { @Sendable in MainActor.assumeIsolated { model.publishCheckpoints(pruned) } }
                }
                return
            }
            if keep { DiskCheckpoints.save(added, to: file) } else { DiskCheckpoints.forget(file) }
            DiskHistory.sweep(in: file.deletingLastPathComponent(), all: !keep, now: now)
            DispatchQueue.main.async { @Sendable in MainActor.assumeIsolated { model.publishCheckpoints(added) } }
        }
    }

    private func publishCheckpoints(_ list: [DiskCheckpoint]) {
        checkpoints = list
        checkpointsRead = true
        if let since, !list.contains(where: { $0.date == since }) { self.since = nil }
    }

    /// The checkpoint compared with: the one picked, else the newest a day
    /// old, else the oldest.
    package var grewBaseline: DiskCheckpoint? {
        if let since, let picked = checkpoints.first(where: { $0.date == since }) { return picked }
        return DiskCheckpoints.baseline(in: checkpoints, now: Date())
    }

    /// The section's lines: now against the baseline.
    package func growthRows() -> [DiskGrowthRow] {
        guard let baseline = grewBaseline else { return [] }
        return DiskGrowth.rows(now: checkpointNow(), since: baseline)
    }

    /// The header's sentence: "+9.1 GB of build output since yesterday".
    package var grewSummary: String? {
        guard let baseline = grewBaseline else { return nil }
        return DiskGrowth.summary(growthRows(), since: baseline.date, now: Date())
    }

    /// `<` and `>`: an earlier or a later checkpoint; nil: done, else why not.
    @discardableResult
    package func stepCheckpoint(later: Bool) -> String? {
        guard let baseline = grewBaseline, let at = checkpoints.firstIndex(where: { $0.date == baseline.date }) else { return Self.noCheckpoint }
        let next = later ? at + 1 : at - 1
        guard checkpoints.indices.contains(next) else { return later ? "Already the latest checkpoint" : "Already the earliest checkpoint kept" }
        pickCheckpoint(checkpoints[next].date)
        return nil
    }

    /// The header's menu: a checkpoint by its date.
    package func pickCheckpoint(_ date: Date) {
        since = date
        selection = []
        said = "Compared with " + Self.day(date)
    }

    /// A line's verbs: where it is read, never a cleaning verb here.
    func grewVerbs(_ line: DiskGrowthRow) -> [ResourceVerb] {
        var verbs: [ResourceVerb] = []
        switch line.kind {
        case .checkout:
            guard let path = line.target else { break }
            verbs.append(
                ResourceVerb(title: "Show in Checkouts", symbol: "arrow.triangle.branch", place: .button, key: DiskKey.open.key, group: 0, perform: { [weak self] in self?.show(.checkout(path)) }))
            verbs.append(ResourceVerb(title: "Open in Folders", symbol: "folder", group: 0, perform: { [weak self] in self?.show(.folder(path)) }))
        case .tool:
            guard let id = line.target else { break }
            verbs.append(ResourceVerb(title: "Show in Tools", symbol: "hammer", place: .button, key: DiskKey.open.key, group: 0, perform: { [weak self] in self?.show(.tool(id)) }))
        case .agent:
            verbs.append(ResourceVerb(title: "Show in Agents", symbol: "person.2", place: .button, key: DiskKey.open.key, group: 0, perform: { [weak self] in self?.section = .agents }))
        case .elsewhere:
            verbs.append(ResourceVerb(title: "Show Volume", symbol: "internaldrive", place: .button, key: DiskKey.open.key, group: 0, perform: { [weak self] in self?.show(.volume) }))
        }
        let words = "\(line.name)\t\(line.delta.map { DiskBytes.delta($0) } ?? "not listed then")"
        verbs.append(ResourceVerb(title: "Copy Line", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(words) }))
        return verbs
    }
}
