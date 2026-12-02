import Combine
import Foundation

extension Notification.Name {
    /// A root's Lint ended: its findings replace that root's last ones in the
    /// editors (`userInfo["files"]`, the absolute paths either named).
    package static let terraformScanDiagnostics = Notification.Name("overterm.terraformScanDiagnostics")
}

/// Which scanner binary runs (TF-N2), found as terraform is
/// (`TerraformCLI`): its setting (`terraform.tflintPath`…) when it names an
/// executable, else `mise which <tool>` in the root where mise is on the
/// login shell's PATH, else the shell's PATH, then Homebrew's places. A
/// guarded run (a scenario, a unit test) finds only the stand-ins it was
/// given (`standIns`), never the user's. Never installed, never fetched.
package enum TerraformScanBinaries {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var _standIns: [TerraformScanner: URL] = [:]

    /// A guarded run's scanners: stand-in scripts writing fixed JSON.
    package static var standIns: [TerraformScanner: URL] {
        get { lock.withLock { _standIns } }
        set { lock.withLock { _standIns = newValue } }
    }

    /// Why the setting can't be used — set, but not an executable's absolute
    /// path: said, rather than another copy run. Nil in a guarded run.
    package static func settingRefusal(_ tool: TerraformScanner, settingPath: String) -> String? {
        guard !AppEnvironment.guardsTerraform else { return nil }
        let setting = (settingPath.trimmingCharacters(in: .whitespaces) as NSString).expandingTildeInPath
        guard !setting.isEmpty, !(setting.hasPrefix("/") && FileManager.default.isExecutableFile(atPath: setting)) else { return nil }
        return "\(tool.settingKey) names no executable (\(setting.hasPrefix("/") ? "not found" : "not an absolute path"))"
    }

    /// Blocking (the shell, mise): off the main thread.
    package static func binary(_ tool: TerraformScanner, root: URL, settingPath: String) -> URL? {
        let isExecutable = { (path: String) in FileManager.default.isExecutableFile(atPath: path) }
        if AppEnvironment.guardsTerraform {
            guard let standIn = standIns[tool], isExecutable(standIn.path) else { return nil }
            return standIn
        }
        let setting = (settingPath.trimmingCharacters(in: .whitespaces) as NSString).expandingTildeInPath
        // A path set is the one used, or none: never another copy found elsewhere (`settingRefusal` says why).
        if !setting.isEmpty { return setting.hasPrefix("/") && isExecutable(setting) ? URL(fileURLWithPath: setting) : nil }
        let shell = ShellEnvironment.environment()
        if let mise = ShellEnvironment.executable("mise", in: shell),
            let found = try? Git.runBlocking(mise, ["which", tool.rawValue], in: root, success: [0], timeout: 10, outputLimit: 4096)
        {
            let path = found.trimmingCharacters(in: .whitespacesAndNewlines)
            if path.hasPrefix("/"), isExecutable(path) { return URL(fileURLWithPath: path) }
        }
        if let found = ShellEnvironment.executable(tool.rawValue, in: shell, isExecutable: isExecutable) { return found }
        return TerraformCLI.fallbackFolders.map { URL(fileURLWithPath: $0).appendingPathComponent(tool.rawValue) }.first { isExecutable($0.path) }
    }
}

/// One Lint of a root (TF-N2): each scanner found run once, together,
/// bounded — 120 s, 8 MB of output — as a `TerraformRun` child (its own
/// process group, swept, stopped at quit) with `TerraformScanner.environment`;
/// what each said read by `TerraformScanParse`. Memory only.
@MainActor
package final class TerraformScan: ObservableObject, Identifiable {
    package let id = UUID()
    package let checkout: URL
    /// The root's path in the checkout (`envs/dev`).
    package let root: String
    package let folder: URL
    package let started = Date()
    @Published package private(set) var finished: Date?
    @Published package private(set) var outcomes: [TerraformScanner: TerraformScanOutcome]

    nonisolated package static let timeout: TimeInterval = 120
    nonisolated package static let outputLimit = 8 << 20

    package init(checkout: URL, root: String, folder: URL) {
        self.checkout = checkout
        self.root = root
        self.folder = folder
        outcomes = Dictionary(uniqueKeysWithValues: TerraformScanner.allCases.map { ($0, .running) })
    }

    package var isGoing: Bool { finished == nil }

    /// Every scanner's findings, most severe first.
    package var findings: [TerraformFinding] { outcomes.values.flatMap(\.findings).sorted(by: TerraformFinding.ordered) }

    package var summary: String { TerraformScanOutcome.summary(outcomes) }

    /// `3 findings · tflint 2 · trivy 1 · checkov not installed`.
    package var line: String {
        guard !isGoing else { return "Lint running… " + summary }
        let count = outcomes.values.reduce(0) { total, outcome in
            if case .found(let found, let more) = outcome { return total + found.count + more }
            return total
        }
        let installed = outcomes.values.contains { $0 != .notInstalled }
        guard installed else { return summary }
        return "\(count == 0 ? "no" : "\(count)") finding\(count == 1 ? "" : "s") · " + summary
    }

    /// Each scanner's failure, said: `checkov failed: …`.
    package var failures: [String] {
        TerraformScanner.allCases.compactMap { tool in
            if case .failed(let why) = outcomes[tool] { return "\(tool.rawValue) failed: \(why)" }
            return nil
        }
    }

    package func set(_ tool: TerraformScanner, _ outcome: TerraformScanOutcome) { outcomes[tool] = outcome }

    package func finish() { finished = Date() }

    /// Runs every scanner (nonisolated parts off the main thread) and
    /// returns when all have answered.
    package func run(settingPaths: [TerraformScanner: String]) async {
        let folder = folder
        let rootPath = root
        await withTaskGroup(of: (TerraformScanner, TerraformScanOutcome).self) { group in
            for tool in TerraformScanner.allCases {
                let setting = settingPaths[tool] ?? ""
                group.addTask { (tool, await Self.scan(tool, folder: folder, rootPath: rootPath, settingPath: setting)) }
            }
            for await (tool, outcome) in group { set(tool, outcome) }
        }
        finish()
    }

    /// One scanner, found and run: what came of it. Never on the main thread.
    nonisolated package static func scan(_ tool: TerraformScanner, folder: URL, rootPath: String, settingPath: String) async -> TerraformScanOutcome {
        if let why = TerraformScanBinaries.settingRefusal(tool, settingPath: settingPath) { return .failed(why) }
        let prepared: (URL, [String: String])?? = await TerraformPanelModel.blocking {
            guard let binary = TerraformScanBinaries.binary(tool, root: folder, settingPath: settingPath) else { return .some(nil) }
            guard let base = try? AppEnvironment.terraformBaseEnvironment(),
                let scratch = try? TerraformGuards.prepareScratch(at: AppEnvironment.terraformScratchDirectory)
            else { return nil }
            // trivy's and checkov's own configuration, never the checkout's.
            guard (try? tool.writeConfig(scratch: scratch.folder)) != nil else { return nil }
            return (binary, tool.environment(base: base, home: scratch.home))
        }
        guard let prepared else { return .failed("no scratch folder for its HOME") }
        guard let (binary, environment) = prepared else { return .notInstalled }
        let result: TerraformRun.Result
        do {
            result = try await TerraformRun.short(
                binary, tool.arguments, in: folder, environment: environment, timeout: timeout, limit: outputLimit, scanner: tool)
        } catch is CancellationError {
            return .failed("stopped")
        } catch {
            return .failed(TerraformScanMask.text("\(error)"))
        }
        return outcome(tool, result, rootPath: rootPath, folder: folder.standardizedFileURL.path)
    }

    /// What a run's result says. Pure.
    nonisolated package static func outcome(_ tool: TerraformScanner, _ result: TerraformRun.Result, rootPath: String, folder: String)
        -> TerraformScanOutcome
    {
        if result.timedOut { return .failed("it ran past \(Int(timeout)) s and was stopped") }
        if result.truncated { return .failed("its output passed \(outputLimit >> 20) MB") }
        switch TerraformScanParse.findings(tool, result.stdout, rootPath: rootPath, folder: folder) {
        case .success(let parsed):
            // An exit that says the run itself failed, whatever it printed:
            // tflint's 1 (2 and 3 are issues found, by version), checkov's
            // past 1 (failed checks), trivy's any but 0.
            let failedExit =
                switch tool {
                case .tflint: result.status == 1 || result.status > 3
                case .checkov: result.status > 1
                case .trivy: result.status != 0
                }
            if failedExit || (parsed.findings.isEmpty && tool == .tflint && TerraformScanParse.tflintFailure(result.stdout) != nil) {
                let said =
                    TerraformScanParse.tflintFailure(result.stdout)
                    ?? result.stderr.split(whereSeparator: \.isNewline).map(String.init).first { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
                return .failed(TerraformScanMask.text(said ?? "it exited \(result.status)", limit: 200))
            }
            return .found(parsed.findings, more: parsed.more)
        case .failure:
            let said = result.stderr.split(whereSeparator: \.isNewline).map(String.init).first { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
            return .failed(TerraformScanMask.text(said ?? "it exited \(result.status) with no JSON", limit: 200))
        }
    }
}

/// The session's Lints, the last a root (TF-N2): what the root's card, the
/// plan view and the editor read. Memory only.
@MainActor
package final class TerraformScanResults: ObservableObject {
    package static let shared = TerraformScanResults()

    @Published package private(set) var scans: [String: TerraformScan] = [:]
    /// Moves when a scan starts or ends: what the plan pane joins again on.
    @Published package private(set) var generation = 0
    /// By root (`key`), then absolute path (standardised): the last scan's
    /// findings placed in that file.
    private var placed: [String: [String: [TerraformFinding]]] = [:]
    /// When the scan that placed each root's findings started.
    private var placedStarted: [String: Date] = [:]

    package static func key(checkout: URL, root: String) -> String { TerraformRootStore.key(checkout: checkout, root: root) }

    package func latest(checkout: URL, root: String) -> TerraformScan? { scans[Self.key(checkout: checkout, root: root)] }

    /// Lint the root: never twice at once — the one going is returned.
    @discardableResult
    package func begin(card: TerraformRootCard, checkout: URL, settingPaths: [TerraformScanner: String]) -> TerraformScan {
        let key = Self.key(checkout: checkout, root: card.path)
        if let going = scans[key], going.isGoing { return going }
        let scan = TerraformScan(checkout: checkout, root: card.path, folder: card.folder)
        scans[key] = scan
        generation += 1
        Task { [weak self] in
            await scan.run(settingPaths: settingPaths)
            self?.ended(scan)
        }
        return scan
    }

    /// The settings' paths, each scanner's.
    package static var settingPaths: [TerraformScanner: String] {
        Dictionary(uniqueKeysWithValues: TerraformScanner.allCases.map { ($0, Settings.shared.string($0.settingKey)) })
    }

    private func ended(_ scan: TerraformScan) {
        let key = Self.key(checkout: scan.checkout, root: scan.root)
        guard scans[key] === scan else { return }
        let before = Set(placed[key].map { Array($0.keys) } ?? [])
        var now: [String: [TerraformFinding]] = [:]
        for finding in scan.findings {
            guard let file = finding.file, finding.line != nil else { continue }
            now[scan.checkout.appendingPathComponent(file).standardizedFileURL.path, default: []].append(finding)
        }
        placed[key] = now
        placedStarted[key] = scan.started
        generation += 1
        let files = Array(before.union(now.keys))
        if !files.isEmpty { NotificationCenter.default.post(name: .terraformScanDiagnostics, object: self, userInfo: ["files": files]) }
    }

    /// The last scans' findings in `file`, placed at a line — a scan's left
    /// out when the file was written after it started.
    package func findings(for file: URL) -> [TerraformFinding] {
        let path = file.standardizedFileURL.path
        let written = (try? FileManager.default.attributesOfItem(atPath: path)[.modificationDate]) as? Date
        var found: [TerraformFinding] = []
        for (key, files) in placed {
            guard let here = files[path], let started = placedStarted[key] else { continue }
            // Against the scan that placed them, not one going now.
            if let written, written > started { continue }
            found += here
        }
        return found
    }

    /// Forgets every scan: a test's, a scenario's.
    package func reset() {
        let files = Array(Set(placed.values.flatMap(\.keys)))
        scans = [:]
        placed = [:]
        placedStarted = [:]
        generation += 1
        if !files.isEmpty { NotificationCenter.default.post(name: .terraformScanDiagnostics, object: self, userInfo: ["files": files]) }
    }
}
