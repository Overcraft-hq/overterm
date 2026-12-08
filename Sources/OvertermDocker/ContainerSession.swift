import Combine
import Foundation

/// The container a detail shows, read as long as it shows: its inspect
/// data, read again when the list says its state changed; its logs while
/// the Logs tab is open, its stats while Stats is.
@MainActor
package final class ContainerSession: ObservableObject {
    package let id: String
    @Published package private(set) var detail: ContainerDetail?
    @Published package private(set) var error: String?

    /// Its log, as the Logs tab shows it.
    package let feed = LogFeed()
    /// Run in It's field (DOCK-N6): its lines, memory only.
    package let runner = ContainerRunModel()
    package var lines: [LogLine] { feed.lines }
    /// Whether the log is followed now — false once the container stops
    /// (the engine ends the stream), true again when it starts.
    package var following: Bool { feed.following }
    /// Older lines asked of the engine now (`loadOlder`).
    @Published package private(set) var loadingOlder = false
    /// The engine gave its whole log to a Load Older: the log's start shows.
    @Published package private(set) var reachedStart = false
    @Published package private(set) var usage: DockerUsage?
    /// The samples of the last 15 minutes the Stats tab showed, and their
    /// charts (DOCK-U12): kept while the container's detail is open.
    @Published package private(set) var stats = DockerStatsHistory()
    /// The samples kept, oldest first.
    package var history: [DockerUsage] { stats.samples.map(\.usage) }
    /// Inspect as the engine wrote it, secrets taken out.
    @Published package private(set) var json: String?
    /// The Files tab: the folder shown, its entries, what went wrong.
    @Published package private(set) var folder: String?
    @Published package private(set) var entries: [DockerFiles.Entry] = []
    @Published package private(set) var filesError: String?
    @Published package private(set) var listing = false
    /// Its processes, as `top` says them, while Stats shows.
    @Published package private(set) var processes: (titles: [String], rows: [[String]])?
    /// What changed in its filesystem since it started (Files ▸ Changes).
    @Published package private(set) var changes: [DockerEngine.Change]?

    /// It couldn't start: its host port is taken, and by whom.
    @Published package private(set) var conflict: DockerPortConflict?
    /// The windows' tab holding a port: its id, title and process — from
    /// a census of every pane, a tab never visited too (the app sets it).
    package static var tabHolding: @MainActor (Int) async -> (UUID, String, String)? = { _ in nil }

    package static let tail = 500

    package let docker: DockerModel
    private var watching: AnyCancellable?
    private var starts: AnyCancellable?
    private var loading: Task<Void, Never>?
    private var follower: LogFollower?
    private var logSource: DockerLogSource?
    private var olderLoad: Task<Void, Never>?
    private var sampling: Task<Void, Never>?
    private var lastState: String?
    private var wantsLogs = false
    private var wantsStats = false
    /// Off screen (`follow(_:shown: false)`: its page hidden, its slot
    /// closed, the selection kept for the next opening): the list's changes
    /// and the engine's events read nothing — no inspect, no port search —
    /// until it shows again, when it is read at once.
    private var hidden = false

    /// `shown`: whether it is on screen as it is made — a page hidden with
    /// its selection restored makes one that reads nothing yet.
    package init(id: String, docker: DockerModel = .shared, shown: Bool = true) {
        self.id = id
        self.docker = docker
        hidden = !shown
        if shown { load() }
        // A list that says something else (started, exited, renamed) is a
        // reason to read the rest again — and to follow the log again.
        watching = docker.$containers
            .map { containers in containers.first { $0.Id == id }.map { "\($0.State)|\($0.Status)|\($0.name)" } }
            .removeDuplicates()
            .dropFirst()
            .sink { [weak self] state in
                guard let self, !self.hidden, state != nil, state != self.lastState else { return }
                self.lastState = state
                self.load()
            }
        // Its own start, from the engine: a list read after a quick restart
        // may look as it did before it. Its settings changed (`docker
        // update`, here or from the CLI): nothing the list says changes, so
        // its inspect is read again at the event.
        starts = docker.events
            .filter { $0.Actor.ID == id && ["start", "restart", "unpause", "update"].contains($0.verb) }
            .sink { [weak self] event in
                guard let self, !self.hidden else { return }
                if event.verb == "update" { self.load() } else { self.started() }
            }
    }

    private func started() {
        load()
        if wantsLogs, !following { followLogs() }
        if wantsStats, sampling == nil { sample(running: true) }
    }

    private var container: ContainerSummary? { docker.container(id) }

    package func load() {
        loading?.cancel()
        loading = Task { [weak self, docker, id] in
            guard let engine = docker.engine else { return }
            do {
                let detail = try await engine.container(id)
                guard !Task.isCancelled else { return }
                self?.detail = detail
                self?.error = nil
                if self?.json != nil { self?.loadJSON() }
                await self?.findConflict(detail)
            } catch {
                guard !Task.isCancelled else { return }
                self?.error = error.localizedDescription
            }
        }
    }

    /// Who has the port its start failed on, when that is why.
    private func findConflict(_ detail: ContainerDetail) async {
        guard detail.State.Running != true, let port = detail.State.Error.flatMap(PortConflicts.port(in:)) else {
            if conflict != nil { conflict = nil }
            return
        }
        let proto = PortConflicts.proto(of: port, in: detail)
        if let holder = PortConflicts.container(holding: port, among: docker.containers, except: id) {
            conflict = DockerPortConflict(
                port: port, holder: .container(id: holder.Id, name: holder.name, project: holder.composeProject, folder: holder.composeWorkingDir),
                proto: proto)
        } else if docker.publishedHost != nil {
            // A remote engine's port is its host's: nothing here holds it.
            conflict = DockerPortConflict(port: port, holder: .unknown, proto: proto)
        } else if proto == "tcp", let (tab, title, process) = await Self.tabHolding(port) {
            conflict = DockerPortConflict(port: port, holder: .tab(id: tab, title: title, process: process), proto: proto)
        } else if let process = await ListeningPorts.holder(of: port, proto: proto) {
            conflict = DockerPortConflict(port: port, holder: .process(pid: process.pid, command: process.process), proto: proto)
        } else {
            conflict = DockerPortConflict(port: port, holder: .unknown, proto: proto)
        }
    }

    /// Logs read only while Logs shows, stats while Stats does — on
    /// screen; off screen, nothing at all (`hidden`), and read again when it
    /// shows again. Its owner calls this as those change.
    package func follow(_ tab: ContainerTab, shown: Bool) {
        if shown == hidden {
            hidden = !shown
            if shown {
                load()
            } else {
                loading?.cancel()
                loading = nil
            }
        }
        if shown && tab == .logs { showLogs() } else { hideLogs() }
        if shown && tab == .stats { showStats() } else { hideStats() }
        if shown && tab == .files && folder == nil { open(detail?.Config.WorkingDir.flatMap { $0.isEmpty ? nil : $0 } ?? "/") }
    }

    // MARK: Files

    package func loadChanges() {
        Task { [weak self, docker, id] in
            guard let engine = docker.engine else { return }
            let changes = (try? await engine.changes(id)) ?? []
            self?.changes = changes.sorted { $0.Path < $1.Path }
        }
    }

    /// A folder of the container, listed (a running one: `exec`). Another
    /// folder's entries go at once: under its path, a row would name a
    /// file that isn't there — opened, dragged out, or taken for one a
    /// drop replaces.
    package func open(_ folder: String) {
        if folder != self.folder { entries = [] }
        self.folder = folder
        listing = true
        Task { [weak self, docker, id] in
            guard let engine = docker.engine else { return }
            do {
                let entries = try await engine.list(id, folder: folder)
                guard self?.folder == folder else { return }
                self?.entries = entries
                self?.filesError = nil
            } catch {
                guard self?.folder == folder else { return }
                self?.entries = []
                let stopped = (error as? DockerError)?.status == 409
                self?.filesError = stopped ? "It isn't running: start it to see its folders. A file can still be opened by its path, and files dropped here still go in." : error.localizedDescription
            }
            self?.listing = false
        }
    }

    // MARK: Logs

    /// The Logs tab is open: the last lines, then what comes.
    package func showLogs() {
        wantsLogs = true
        if !following { followLogs() }
    }

    package func hideLogs() {
        wantsLogs = false
        follower?.stop()
    }

    /// The view's lines go; what comes after now still shows.
    package func clearLogs() { feed.clear() }

    private func followLogs() {
        if follower == nil {
            let source = DockerLogSource(id: id, docker: docker)
            let follower = LogFollower(source: source, feed: feed, merging: false)
            follower.onChange = { [weak self, weak follower] in self?.feed.following = follower?.following ?? false }
            self.follower = follower
            logSource = source
        }
        if let container { feed.terminalCommand = DockerCommands.followLogs(of: container, endpoint: docker.endpoint) }
        // The detail's word on its TTY; else the engine is asked.
        logSource?.tty = detail?.Config.Tty
        follower?.start(tail: Self.tail)
    }

    /// Scrolled to the oldest line: what the engine has before it, put in
    /// front (`DockerLogSource.lines(olderThan:wanted:)`) — as many as the
    /// feed has room for, up to `olderTail` at a time. The engine gave its
    /// whole log: none older is left, and nothing more is asked.
    package func loadOlder() {
        guard !loadingOlder, !reachedStart, feed.lines.first?.timestamp != nil, feed.lines.count < LogFeed.keep else { return }
        let source = logSource ?? DockerLogSource(id: id, tty: detail?.Config.Tty, docker: docker)
        let held = feed.lines
        let wanted = min(Self.olderTail, LogFeed.keep - held.count)
        loadingOlder = true
        olderLoad = Task { [weak self] in
            let answer = try? await source.lines(olderThan: held, wanted: wanted)
            guard let self, !Task.isCancelled else { return }
            self.loadingOlder = false
            guard let answer else { return }
            self.feed.prepend(DockerLogSource.older(answer.lines, than: self.feed.lines))
            self.reachedStart = answer.atStart
        }
    }

    /// How many older lines one scroll to the top asks for.
    package static let olderTail = 1000

    /// What Save As suggests for its log.
    package var logFileName: String { DockerLogSource.fileName([container?.name ?? String(id.prefix(12))]) }

    // MARK: Stats

    package func showStats() {
        wantsStats = true
        if sampling == nil { sample(running: container?.state == .running) }
    }

    package func hideStats() {
        wantsStats = false
        sampling?.cancel()
        sampling = nil
    }

    private func sample(running: Bool) {
        guard running else { return }
        sampling = Task { [weak self, docker, id] in
            guard let engine = docker.engine else { return }
            do {
                var tick = 0
                for try await sample in engine.stats(id) {
                    guard let self else { return }
                    let usage = DockerUsage(sample)
                    self.usage = usage
                    // Timed when the engine took it, not when it was got to.
                    self.stats.add(usage, at: DockerStatsHistory.time(of: sample, else: Date()))
                    // Its processes every other sample: `ps` in the container is no free read.
                    if tick % 2 == 0, let top = try? await engine.top(id) { self.processes = (top.titles, top.processes) }
                    tick += 1
                }
            } catch {}
            // Cancelled, it was let go already (hideStats), and a newer one
            // may be in `sampling` now: only an end of its own clears it.
            guard !Task.isCancelled else { return }
            self?.sampling = nil
        }
    }

    // MARK: Inspect

    package func loadJSON() {
        Task { [weak self, docker, id] in
            guard let engine = docker.engine, let text = try? await engine.containerJSON(id) else { return }
            self?.json = Self.redacted(inspect: text)
        }
    }

    /// Inspect's text with its env's secrets taken out — the env read from
    /// the same text: a detail read apart may not have come yet, and the
    /// text went up unmasked then.
    package nonisolated static func redacted(inspect text: String) -> String {
        let json = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any]
        let env = ((json?["Config"] as? [String: Any])?["Env"] as? [String] ?? []).map { entry -> (key: String, value: String) in
            let parts = entry.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            return (String(parts[0]), parts.count > 1 ? String(parts[1]) : "")
        }
        // The text is JSON: a `"` or `\\` in a value is written escaped.
        let values = DockerSecrets.values(in: env).flatMap { value -> [String] in
            guard let data = try? JSONSerialization.data(withJSONObject: [value], options: [.withoutEscapingSlashes]),
                let quoted = String(data: data, encoding: .utf8), quoted.count > 4
            else { return [value] }
            return [value, String(quoted.dropFirst(2).dropLast(2))]
        }
        return DockerSecrets.maskURLs(in: DockerSecrets.redact(text, values: values))
    }

    package func close() {
        runner.cancel()
        loading?.cancel()
        olderLoad?.cancel()
        hideLogs()
        hideStats()
        watching = nil
        starts = nil
    }
}
