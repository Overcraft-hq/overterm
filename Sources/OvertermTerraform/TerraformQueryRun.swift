import Combine
import Darwin
import Foundation

/// One `terraform query` of a root (TF-N5): its `list` blocks run against
/// the cloud with the person's credentials, the resources they find listed
/// in the right slot to tick, then written as `import` blocks into the
/// root's `imports.tf` — by the person's press, as one undoable editor
/// edit (`TerminalWindowController.writeTerraformImports`); a plan after
/// the save shows them as imports. Never an agent's.
///
/// A read: nothing changes in the cloud, no lock is taken, no state is
/// touched — but providers run with the credentials and list the account,
/// so it is asked every time, production said, and never started in an
/// HCP root. Its stream read as it comes (`TerraformStreamRun`), through
/// `TerraformImportBlocks`' allow-list: each result's `resource_object`
/// dropped as it is read, its generated block masked. Memory only; one a
/// root at a time.
@MainActor
package final class TerraformQueryRun: ObservableObject, Identifiable {
    package enum Phase: Equatable, Sendable {
        case preparing
        case running
        case finished
        case failed(String)
        case refused(String)
        case stopped
    }

    package static let maxLog = 2_000
    /// The most results kept: a list of a whole account stops being a choice.
    package static let maxFound = 2_000

    package let id = "tfq-" + UUID().uuidString.prefix(8).lowercased()
    package let checkout: URL
    package let card: TerraformRootCard
    @Published package private(set) var phase: Phase = .preparing
    @Published package private(set) var found: [TerraformImportBlocks.Found] = []
    /// Found past `maxFound`, not kept.
    @Published package private(set) var dropped = 0
    /// The list blocks that ended, with how many each found.
    @Published package private(set) var lists: [String: Int] = [:]
    /// Ticked, by `Found.id`.
    @Published package var ticked: Set<String> = []
    /// Results the root's state already has (the person's last state
    /// read), by `Found.id`: never ticked by themselves.
    @Published package private(set) var managed: [String: String] = [:]
    /// Whether a state read was there to compare with.
    @Published package private(set) var comparedWithState = false
    /// The query files it ran, relative to the root.
    @Published package private(set) var files: [String] = []
    @Published package private(set) var log: [String] = []
    @Published package private(set) var logDropped = 0
    /// What was written last, said under the header.
    @Published package var written: String?
    package let started = Date()
    @Published package private(set) var finished: Date?
    private var pid: pid_t?
    private var stopping = false

    package init(checkout: URL, card: TerraformRootCard) {
        self.checkout = checkout
        self.card = card
    }

    package var isGoing: Bool { phase == .preparing || phase == .running }

    /// The ticked results, in the order listed.
    package var chosen: [TerraformImportBlocks.Found] { found.filter { ticked.contains($0.id) && $0.refusal == nil } }

    /// What the results may be ticked for: writable, not already managed.
    package func mayTick(_ item: TerraformImportBlocks.Found) -> Bool { item.refusal == nil && managed[item.id] == nil }

    package func toggle(_ item: TerraformImportBlocks.Found) {
        guard mayTick(item) else { return }
        if ticked.contains(item.id) { ticked.remove(item.id) } else { ticked.insert(item.id) }
    }

    package func tickAll(_ on: Bool) {
        ticked = on ? Set(found.filter(mayTick).map(\.id)) : []
    }

    package func stop() {
        guard isGoing else { return }
        stopping = true
        if let pid { TerraformStreamRun.interrupt(pid) }
    }

    package func refuse(_ why: String) {
        phase = .refused(why)
        finished = Date()
        append(["Refused: " + why])
    }

    private func append(_ lines: [String]) {
        TerraformRunLog.append(lines.map(TerraformPlan.scrub), to: &log, dropped: &logDropped, max: Self.maxLog)
    }

    package func absorb(_ messages: [TerraformUIMessage]) {
        var lines: [String] = []
        var found = self.found
        var known = Set(found.map(\.id))
        for message in messages {
            lines.append(message.logLine)
            guard case .query(let query) = message else { continue }
            switch query {
            case .found(let item):
                guard known.insert(item.id).inserted else { continue }
                if found.count < Self.maxFound { found.append(item) } else { dropped += 1 }
            case .complete(let list, _, let total):
                lists[list] = total
            case .start(let list, _):
                if lists[list] == nil { lists[list] = -1 }
            }
        }
        if found != self.found {
            self.found = found
            updateManaged()
        }
        TerraformRunLog.append(lines, to: &log, dropped: &logDropped, max: Self.maxLog)
    }

    /// The results the person's last state read of this root has: never
    /// ticked, said on their row.
    package func updateManaged(reads: TerraformStateReads = .shared) {
        let read = reads.latest(checkout: checkout, root: card.path, reader: .person)
        comparedWithState = read?.state != nil
        let managed = TerraformImportBlocks.managed(found, state: read?.state)
        if managed != self.managed {
            self.managed = managed
            ticked.subtract(managed.keys)
        }
    }

    fileprivate func began(_ pid: pid_t) {
        self.pid = pid
        if stopping { TerraformStreamRun.interrupt(pid) }
    }

    package func age(now: Date = Date()) -> String {
        let seconds = Int(max(0, now.timeIntervalSince(finished ?? started)))
        if seconds < 60 { return "just now" }
        if seconds < 3_600 { return "\(seconds / 60) min ago" }
        return "\(seconds / 3_600) h ago"
    }

    // MARK: Before it runs

    /// What a run needs, read off the main thread.
    package struct Prepared: Sendable {
        /// The root's `.tfquery.hcl` files, sorted.
        package var files: [String]
        package var binary: URL?
        package var base: [String: String]?
        package var scratch: TerraformGuards.Scratch?
    }

    package nonisolated static func queryFiles(in root: URL) -> [String] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []
        return names.filter { $0.hasSuffix(".tfquery.hcl") && !$0.hasPrefix(".") }.sorted()
    }

    package nonisolated static func prepare(card: TerraformRootCard, settingPath: String) async -> Prepared {
        let root = card.folder
        let hasVersionFile = card.facts.hasVersionFile
        return await TerraformPanelModel.blocking { () -> Prepared in
            Prepared(
                files: queryFiles(in: root),
                binary: TerraformCLI.binary(forRoot: root, settingPath: settingPath, hasVersionFile: hasVersionFile),
                base: try? AppEnvironment.terraformBaseEnvironment(),
                scratch: try? TerraformGuards.prepareScratch(at: AppEnvironment.terraformScratchDirectory))
        }
    }

    /// Why a query of `card` may not start, or nil. Pure.
    package static func refusal(_ prepared: Prepared, card: TerraformRootCard) -> String? {
        if let why = TerraformProcessCheck.refused(.query, backendType: card.facts.backend.type) { return why }
        if let why = card.openTofuRefusal { return why }
        guard !prepared.files.isEmpty else {
            return
                "No query files: terraform query runs the list blocks of the root's .tfquery.hcl files (Terraform 1.14+), such as list \"aws_instance\" \"all\" { provider = aws }."
        }
        return nil
    }

    /// The question asked before every query: what runs, with what, and
    /// that nothing is written until the press.
    package static func question(_ prepared: Prepared, card: TerraformRootCard, varFiles: [String], carried: String? = nil) -> TerraformPlanGate.Question {
        var lines = [
            "terraform query runs the list blocks of \(prepared.files.joined(separator: ", ")) with your credentials (AWS_PROFILE and the rest of your environment): the providers list what the account has.",
            "A read: it changes nothing in the cloud, takes no lock and touches no state. What it finds is listed here; nothing is written until you tick some and press Write import Blocks.",
        ]
        if !varFiles.isEmpty { lines.append("Var files: " + varFiles.joined(separator: ", ")) }
        if card.isProduction { lines.append("\(card.name) is production.") }
        if let carried { lines.append(carried) }
        return TerraformPlanGate.Question(
            title: "Query \(card.name)'s cloud for resources to import?", detail: lines.joined(separator: "\n"), button: "Query", production: card.isProduction)
    }

    /// Starts a query of `card`'s root: one going is shown again, one
    /// being prepared refuses another; refused (`refusal`), asked (`ask`,
    /// false: declined — a failure with no message), then run.
    package static func begin(
        card: TerraformRootCard, checkout: URL, varFiles: [String], settingPath: String, runs: TerraformQueryRuns = .shared,
        ask: (TerraformPlanGate.Question) async -> Bool, show: (TerraformQueryRun) -> Void
    ) async -> Result<TerraformQueryRun, TerraformReadFailure> {
        if let going = runs.latest(checkout: checkout, root: card.path), going.isGoing {
            show(going)
            return .success(going)
        }
        if let why = TerraformWorktreeSetup.shared.refusal(card.folder) { return .failure(TerraformReadFailure(message: why)) }
        let key = TerraformRootStore.key(checkout: checkout, root: card.path)
        guard runs.starting.insert(key).inserted else {
            return .failure(TerraformReadFailure(message: "A query of \(card.name) is starting already."))
        }
        defer { runs.starting.remove(key) }
        let prepared = await prepare(card: card, settingPath: settingPath)
        if let why = refusal(prepared, card: card) { return .failure(TerraformReadFailure(message: why)) }
        let providers = TerraformCarriedProviders.shared
        let carried = await providers.read(card.folder, .run(settings: prepared.base.flatMap(TerraformEnvironment.settingsFile(in:))))
        guard await ask(question(prepared, card: card, varFiles: varFiles, carried: carried?.sentence)) else {
            return .failure(TerraformReadFailure(message: ""))
        }
        if let carried { providers.agree(carried) }
        let run = TerraformQueryRun(checkout: checkout, card: card)
        runs.add(run)
        show(run)
        Task { @MainActor in await run.start(prepared, varFiles: varFiles) }
        return .success(run)
    }

    // MARK: The run

    package func start(_ prepared: Prepared, varFiles: [String]) async {
        files = prepared.files
        guard let binary = prepared.binary else { return refuse("No terraform found: set Settings ▸ Terraform ▸ terraform, or install it.") }
        guard let base = prepared.base, let scratch = prepared.scratch else { return refuse("The environment for terraform couldn't be read.") }
        guard let folder = try? TerraformRunFolder.makeRun() else { return refuse("The run's folder couldn't be made.") }
        defer { TerraformRunFolder.remove(folder) }
        guard let arguments = TerraformCommands.query(generatedConfig: folder.appendingPathComponent("generated.tf").path, varFiles: varFiles) else {
            return refuse("A var file isn't one inside the root.")
        }
        guard !stopping else { return end(.stopped) }
        let root = card.folder
        // The person's credentials, as a plan's: the providers list the account.
        let environment = TerraformEnvironment.build(base: base, purpose: .run(workspace: nil, pluginCache: nil), root: root, scratch: scratch)
        if let why = await TerraformCarriedProviders.shared.refusal(card.name, root, .run(settings: TerraformEnvironment.settingsFile(in: environment))) {
            return refuse(why)
        }
        guard !stopping else { return end(.stopped) }
        phase = .running
        append(["terraform query -json -no-color" + varFiles.map { " -var-file=" + $0 }.joined()])
        let outcome = await Self.stream(binary, arguments, in: root, environment: environment, run: self)
        switch outcome {
        case .failure(let error):
            end(.failed(TerraformPlan.scrub("\(error)")))
        case .success(let result):
            if !result.stderr.isEmpty { append(result.stderr.split(separator: "\n").suffix(20).map(String.init)) }
            if stopping, result.status != 0 { return end(.stopped) }
            if result.status == 0 {
                end(.finished)
            } else {
                let first = log.last { $0.hasPrefix("Error:") } ?? "terraform query exited \(result.status)"
                end(.failed(first))
            }
        }
    }

    private func end(_ phase: Phase) {
        self.phase = phase
        finished = Date()
        updateManaged()
    }

    nonisolated private static func stream(
        _ binary: URL, _ arguments: [String], in root: URL, environment: [String: String], run: TerraformQueryRun
    ) async -> Result<TerraformStreamRun.Outcome, Error> {
        let pid: @Sendable (pid_t) -> Void = { pid in DispatchQueue.main.async { MainActor.assumeIsolated { run.began(pid) } } }
        let batch: @Sendable ([TerraformUIMessage]) -> Void = { messages in DispatchQueue.main.async { MainActor.assumeIsolated { run.absorb(messages) } } }
        let result = await withCheckedContinuation { (continuation: CheckedContinuation<Result<TerraformStreamRun.Outcome, Error>, Never>) in
            let work: @Sendable () -> Void = {
                continuation.resume(
                    returning: Result { try TerraformStreamRun.run(binary, arguments, in: root, environment: environment, started: pid, batch: batch) })
            }
            DispatchQueue.global(qos: .userInitiated).async(execute: work)
        }
        // The last batches were queued on the main queue before this: let them land.
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            let done: @Sendable () -> Void = { continuation.resume() }
            DispatchQueue.main.async(execute: done)
        }
        return result
    }
}

/// The app's queries (TF-N5), in memory: the newest of each root.
@MainActor
package final class TerraformQueryRuns: ObservableObject {
    package static let shared = TerraformQueryRuns()

    @Published package private(set) var runs: [TerraformQueryRun] = []
    package static let keep = 10
    /// The roots whose query is being prepared or asked about.
    package var starting: Set<String> = []

    package func add(_ run: TerraformQueryRun) {
        guard !runs.contains(where: { $0 === run }) else { return }
        runs.append(run)
        if runs.count > Self.keep, let drop = runs.firstIndex(where: { !$0.isGoing }) { runs.remove(at: drop) }
    }

    package func latest(checkout: URL, root: String) -> TerraformQueryRun? {
        let path = checkout.standardizedFileURL.path
        return runs.last { $0.card.path == root && $0.checkout.standardizedFileURL.path == path }
    }

    package func reset() {
        runs = []
        starting = []
    }
}
