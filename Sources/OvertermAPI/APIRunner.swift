import Foundation

/// A collection or a folder run from top to bottom, as Bruno's runner runs
/// it: each request with its scripts and tests, the runtime variables one
/// sets reaching the next, `bru.setNextRequest` jumping, `skipRequest`
/// and `stopExecution` honoured. What ran, and how, stays for the pane.
@MainActor
package final class APIRunner: ObservableObject {
    package struct Entry: Identifiable, Equatable {
        package enum State: Equatable { case waiting, running, done, skipped }
        package let url: URL
        package let name: String
        package let method: String
        /// Where it sits, for the row: "Users / Admin".
        package let folder: String
        package var state: State = .waiting
        package var result: APIExecution.Result?
        /// Which time round the list it is, from 1 (`Options.iterations`).
        package var iteration = 1

        package init(
            url: URL, name: String, method: String, folder: String, state: State = .waiting, result: APIExecution.Result? = nil, iteration: Int = 1
        ) {
            self.url = url
            self.name = name
            self.method = method
            self.folder = folder
            self.state = state
            self.result = result
            self.iteration = iteration
        }
        package var id: String { iteration == 1 ? url.path : "\(iteration)|\(url.path)" }

        package var passed: Bool { result?.succeeded == true }
    }

    package enum Filter: String, CaseIterable, Identifiable {
        case all, passed, failed
        package var id: String { rawValue }
        package var title: String { rawValue.capitalized }
    }

    @Published package private(set) var entries: [Entry] = []
    @Published package private(set) var title = ""
    @Published package private(set) var isRunning = false
    @Published package private(set) var started: Date?
    @Published package private(set) var duration: TimeInterval = 0
    @Published package var filter: Filter = .all

    /// How a run of the panel's goes (API-G8): stopped at its first
    /// failure, a pause between requests, the list run more than once.
    package struct Options: Equatable, Sendable {
        package var stopAtFirstFailure = false
        /// Milliseconds between one request's end and the next's start.
        package var delay = 0
        package var iterations = 1

        package init(stopAtFirstFailure: Bool = false, delay: Int = 0, iterations: Int = 1) {
            self.stopAtFirstFailure = stopAtFirstFailure
            self.delay = delay
            self.iterations = iterations
        }

        package static let maxIterations = 100
        package static let maxDelay = 60_000

        /// Within its bounds.
        package var bounded: Options {
            Options(
                stopAtFirstFailure: stopAtFirstFailure, delay: min(max(delay, 0), Self.maxDelay), iterations: min(max(iterations, 1), Self.maxIterations))
        }
    }

    /// The panel's next runs' options; an agent's api_run takes none of them.
    @Published package var options = Options()
    /// The options the run going on (or the last) was started with.
    @Published package private(set) var runOptions = Options()
    /// Why the run ended before its list did, when it did: "Stopped at the
    /// first failure".
    @Published package private(set) var endNote: String?
    /// What a run that was asked for covers, to run it again.
    package private(set) var lastItems: [APIItem] = []
    package private(set) var collectionRoot: URL?
    /// The environment the run was asked for (an agent's), nil for the panel's.
    package private(set) var lastEnvironment: String?
    /// The environment the run uses, fixed when it starts: the picker
    /// changed mid-run must not send the rest elsewhere. Shown in the pane.
    @Published package private(set) var environment: String?
    private var task: Task<Void, Never>?
    /// Which run the state is: a cancelled one that wakes up after another
    /// has started must not touch it.
    package private(set) var runID = UUID()

    package var hasRun: Bool { !entries.isEmpty }
    package var done: Int { entries.filter { $0.state == .done || $0.state == .skipped }.count }
    package var passedCount: Int { entries.filter(\.passed).count }
    package var failedCount: Int { entries.filter { $0.state == .done && !$0.passed }.count }
    package var testsPassed: Int { entries.compactMap(\.result).reduce(0) { $0 + $1.passed } }
    package var testsTotal: Int { entries.compactMap(\.result).reduce(0) { $0 + $1.tests.count } }

    package var shown: [Entry] {
        switch filter {
        case .all: entries
        case .passed: entries.filter(\.passed)
        case .failed: entries.filter { $0.state == .done && !$0.passed }
        }
    }

    /// A ceiling on steps: setNextRequest can send a run round in a circle.
    package static let maxSteps = 1000

    /// Runs `items` (requests, folders) through `workspace`, in order;
    /// the run's identity, to wait on it.
    @discardableResult
    /// - Parameter options: nil for the panel's (`options`).
    package func run(
        _ items: [APIItem], title: String, in collection: BrunoCollection, workspace: APIWorkspace, environment: String? = nil,
        options: Options? = nil
    ) -> UUID {
        cancel()
        let id = UUID()
        runID = id
        runOptions = (options ?? self.options).bounded
        endNote = nil
        lastEnvironment = environment
        // An agent's, or the one picked now — for the whole run, "none" too.
        let pinned = workspace.fixed(environment.map(APIWorkspace.EnvironmentChoice.named) ?? .panel, for: collection)
        if case .named(let name) = pinned { self.environment = name } else { self.environment = nil }
        lastItems = items
        collectionRoot = collection.root
        self.title = title
        let requests = items.flatMap(\.allRequests)
        entries = (1...runOptions.iterations).flatMap { iteration in
            requests.map { item in
                Entry(url: item.url, name: item.name, method: item.method ?? "GET", folder: Self.folderLabel(item.url, in: collection), iteration: iteration)
            }
        }
        started = Date()
        duration = 0
        isRunning = true
        task = Task { [weak self] in
            await self?.loop(workspace, id: id, environment: pinned)
        }
        return id
    }

    package func isRunning(_ id: UUID) -> Bool { runID == id && isRunning }

    /// The entries of run `id`, or none once another has replaced it.
    package func entries(of id: UUID) -> [Entry] { runID == id ? entries : [] }

    package func runAgain(workspace: APIWorkspace) {
        guard let collection = workspace.collections.first(where: { $0.root == collectionRoot }) else { return }
        // Fresh items: names and order may have changed since.
        let items = lastItems.compactMap { collection.item(at: $0.url) }
        // The panel's pick, not an agent's environment of the run before —
        // asked first on production (API-G1).
        let chosen = items.isEmpty ? lastItems : items
        let title = title
        workspace.confirmRun(chosen, title: title, in: collection) { [weak self, weak workspace] environment in
            guard let self, let workspace else { return }
            self.run(chosen, title: title, in: collection, workspace: workspace, environment: environment)
        }
    }

    package func cancel() {
        task?.cancel()
        task = nil
        if isRunning { finish(runID) }
    }

    package func clear() {
        cancel()
        entries = []
        title = ""
    }

    private func loop(_ workspace: APIWorkspace, id: UUID, environment: APIWorkspace.EnvironmentChoice) async {
        var index = 0
        var steps = 0
        let options = runOptions
        while runID == id, index < entries.count, steps < Self.maxSteps * options.iterations, !Task.isCancelled {
            if steps > 0, options.delay > 0 {
                try? await Task.sleep(for: .milliseconds(options.delay))
                guard !Task.isCancelled, runID == id else { break }
            }
            steps += 1
            entries[index].state = .running
            let url = entries[index].url
            guard let text = try? String(contentsOf: url, encoding: .utf8) else {
                entries[index].state = .done
                entries[index].result = APIExecution.Result(error: "The file can't be read.")
                index += 1
                continue
            }
            let file = BruFile(parsing: text)
            let result: APIExecution.Result
            if file.isWebSocket {
                // A socket stays open for a person to talk over: run in its tab, not here.
                result = APIExecution.Result(error: "A WebSocket request is opened in its tab — Connect — not run.", skipped: true)
            } else if file.isGRPC {
                // A gRPC request is called as gRPC, not sent as HTTP (API-N8).
                var called = await workspace.runGRPC(file, at: url, environment: environment).executionResult
                if case .named(let name) = environment { called.environmentName = name }
                result = called
            } else {
                result = await workspace.run(file, at: url, environment: environment)
            }
            guard !Task.isCancelled, runID == id else { break }
            entries[index].result = result
            entries[index].state = result.skipped ? .skipped : .done
            duration = Date().timeIntervalSince(started ?? Date())
            if result.stop { break }
            if options.stopAtFirstFailure, !result.skipped, !entries[index].passed {
                endNote = "Stopped at the first failure"
                break
            }
            // setNextRequest jumps within the same time round the list.
            let round = entries[index].iteration
            if let next = result.nextRequest, let target = entries.firstIndex(where: { $0.name == next && $0.iteration == round }) {
                index = target
                // A request visited again shows its latest run.
                entries[target].state = .waiting
            } else {
                index += 1
            }
        }
        finish(id)
    }

    private func finish(_ id: UUID) {
        guard id == runID else { return }
        isRunning = false
        duration = Date().timeIntervalSince(started ?? Date())
        for index in entries.indices where entries[index].state == .running { entries[index].state = .waiting }
    }

    private static func folderLabel(_ url: URL, in collection: BrunoCollection) -> String {
        collection.folders(containing: url).map { folder in
            BrunoCollection.folderFile(folder).map(\.name).flatMap { $0.isEmpty ? nil : $0 } ?? folder.lastPathComponent
        }.joined(separator: " / ")
    }

    // MARK: bru

    /// `bru` on this machine — for collections whose scripts need npm
    /// packages, which run under Bruno's own CLI, in a terminal tab.
    package static func bruExecutable() -> String? {
        let paths = ["/opt/homebrew/bin/bru", "/usr/local/bin/bru", NSHomeDirectory() + "/.npm-global/bin/bru"]
        if let found = paths.first(where: { FileManager.default.isExecutableFile(atPath: $0) }) { return found }
        for dir in (ProcessInfo.processInfo.environment["PATH"] ?? "").split(separator: ":") {
            let candidate = "\(dir)/bru"
            if FileManager.default.isExecutableFile(atPath: candidate) { return candidate }
        }
        return nil
    }

    /// The command that runs the same thing under bru, from the collection's folder.
    package static func bruCommand(for items: [APIItem], in collection: BrunoCollection, environment: String?) -> String {
        func quote(_ text: String) -> String { "'" + text.replacingOccurrences(of: "'", with: "'\\''", options: .literal) + "'" }
        let rootPath = collection.root.standardizedFileURL.path
        let targets = items.map { item -> String in
            let path = item.url.standardizedFileURL.path
            return path == rootPath ? "" : quote(String(path.dropFirst(rootPath.count + 1)))
        }.filter { !$0.isEmpty }
        var command = "bru run"
        if !targets.isEmpty { command += " " + targets.joined(separator: " ") }
        if items.contains(where: \.isFolder) { command += " -r" }
        if let environment { command += " --env \(quote(environment))" }
        return command
    }
}
