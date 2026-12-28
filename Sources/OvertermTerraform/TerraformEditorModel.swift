import Combine
import Foundation

extension Notification.Name {
    /// A folder's `terraform validate` answered: its editors lay the
    /// diagnostics over their buffers. The object is the `TerraformFolder`.
    package static let terraformDiagnostics = Notification.Name("overterm.terraformDiagnostics")
}

/// The editor's Terraform, stage 1a (analysis 4.14): a module folder's
/// validate, `terraform fmt` over a buffer, and whether a checkout already
/// passes `fmt -check` (format on save is on only where it does). One for
/// the app. Nothing runs by itself but what a person did: opening a file
/// asks `fmt -check` of its checkout once, saving one validates its folder
/// where terraform-ls isn't running, and the bar's buttons. No init, ever.
@MainActor
package final class TerraformEditorModel: ObservableObject {
    package static let shared = TerraformEditorModel()

    private var folders: [String: TerraformFolder] = [:]
    /// A checkout's `fmt -check`: true passes, false doesn't, absent while
    /// asked or never.
    @Published private var formatChecks: [String: Bool] = [:]
    private var formatChecking: Set<String> = []

    /// The folder `file` is in: its module, the root terraform runs in.
    /// Its checkout is found once, here, never on a redraw or a save.
    /// The folder already made for `url`, else nil: what a card shows
    /// without making one (TF-U11).
    package func existingFolder(at url: URL) -> TerraformFolder? { folders[url.standardizedFileURL.path] }

    package func folder(for file: URL) -> TerraformFolder {
        let url = file.standardizedFileURL.deletingLastPathComponent()
        if let folder = folders[url.path] { return folder }
        let gitRoot = EditorViewController.gitRoot(of: file)
        let folder = TerraformFolder(
            url: url, checkout: gitRoot?.standardizedFileURL ?? url, formatScope: Self.formatScope(of: file, gitRoot: gitRoot, home: NSHomeDirectory()))
        folders[url.path] = folder
        return folder
    }

    /// The files whose formatting is terraform's: `fmt` reads them all as
    /// HCL. Not the lock file, which `init` writes, nor Terragrunt's.
    package nonisolated static func isFormattable(_ url: URL) -> Bool {
        let name = url.lastPathComponent.lowercased()
        return ["tf", "tfvars", "tofu"].contains(url.pathExtension.lowercased()) || name.hasSuffix(".tftest.hcl") || name.hasSuffix(".tfmock.hcl")
    }

    /// The files validate speaks of, and F12 and ⇧⌘O read.
    package nonisolated static func isTerraform(_ url: URL) -> Bool {
        isFormattable(url) && !url.lastPathComponent.lowercased().hasSuffix(".tfmock.hcl")
    }

    // MARK: Format on save

    /// Where `fmt -check` looks for a file: its checkout's top, all of it,
    /// when that is a git top narrower than the home folder; else the
    /// file's own folder alone. A dotfiles repository makes `~` a git top,
    /// and a loose `~/main.tf` or `/Volumes/x/main.tf` has none: a
    /// recursive check there would read the whole disk and bring up
    /// macOS's privacy prompts in Overterm's name — the rule the language
    /// servers' roots keep (`LSPWatchedFiles.watchable`).
    package struct FormatScope: Equatable, Sendable {
        package var folder: URL
        package var recursive: Bool
        package var arguments: [String] { recursive ? TerraformCommands.formatCheck : TerraformCommands.formatCheckFolder }
        package var key: String { (recursive ? "recursive\u{0}" : "folder\u{0}") + folder.path }
    }

    package nonisolated static func formatScope(of file: URL, gitRoot: URL?, home: String) -> FormatScope {
        if let top = gitRoot?.standardizedFileURL, LSPWatchedFiles.watchable(top.path, home: home) {
            return FormatScope(folder: top, recursive: true)
        }
        return FormatScope(folder: file.standardizedFileURL.deletingLastPathComponent(), recursive: false)
    }

    /// Asks `fmt -check` of `folder`'s scope: once a run when it opens,
    /// again (`again`) on a manual Format or Validate — a person who ran
    /// `terraform fmt -recursive` in a terminal sees the bar follow.
    package func checkFormat(for folder: TerraformFolder, again: Bool = false) {
        guard Settings.shared.terraformFormatOnSave else { return }
        let scope = folder.formatScope
        let key = scope.key
        guard again || formatChecks[key] == nil, !formatChecking.contains(key) else { return }
        formatChecking.insert(key)
        Task { [weak self] in
            let result = await Self.run(scope.arguments, purpose: .format, in: scope.folder)
            guard let self else { return }
            self.formatChecking.remove(key)
            // 0: every file formatted; 3: some aren't (listed). Anything else says nothing.
            switch result {
            case .success(let run) where run.status == 0 && !run.timedOut: self.formatChecks[key] = true
            case .success(let run) where run.status == 3: self.formatChecks[key] = false
            default: break
            }
        }
    }

    /// Whether saving `file` formats it first.
    package func formatsOnSave(_ file: URL) -> Bool {
        Settings.shared.terraformFormatOnSave && Self.isFormattable(file) && checkoutPassesFormat(folder(for: file)) == true
    }

    /// What `fmt -check` said of `folder`'s checkout, nil while unknown.
    package func checkoutPassesFormat(_ folder: TerraformFolder) -> Bool? { formatChecks[folder.formatScope.key] }

    /// The same for `file`'s folder.
    package func checkoutPassesFormat(_ file: URL) -> Bool? { checkoutPassesFormat(folder(for: file)) }

    package enum FormatResult: Equatable {
        case formatted(String)
        case failed(String)
        case noTerraform
    }

    /// `text` as `terraform fmt -` gives it back. Writes nothing.
    package func format(_ text: String, file: URL) async -> FormatResult {
        let folder = file.standardizedFileURL.deletingLastPathComponent()
        switch await Self.run(TerraformCommands.formatStandardInput, purpose: .format, in: folder, input: Data(text.utf8)) {
        case .failure(.noTerraform): return .noTerraform
        case .failure(let failure): return .failed(failure.description)
        case .success(let run):
            if run.truncated { return .failed("the file is too large to format here (its formatted text is over 1 MB)") }
            if run.timedOut { return .failed("terraform fmt took longer than \(Int(TerraformRun.timeout)) s") }
            if run.status == 0 { return .formatted(String(decoding: run.stdout, as: UTF8.self)) }
            return .failed(Self.firstError(run.stderr) ?? "terraform fmt exited \(run.status)")
        }
    }

    /// The first `Error: …` of terraform's text, and the line it names.
    package nonisolated static func firstError(_ stderr: String) -> String? {
        let lines = stderr.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }
        guard let index = lines.firstIndex(where: { $0.hasPrefix("Error:") }) else {
            return lines.first { !$0.isEmpty }
        }
        let summary = String(lines[index].dropFirst("Error:".count)).trimmingCharacters(in: .whitespaces)
        if let on = lines[index...].first(where: { $0.hasPrefix("on <stdin> line ") }),
            let line = on.dropFirst("on <stdin> line ".count).split(whereSeparator: { !$0.isNumber }).first
        {
            return "line \(line): \(summary)"
        }
        return summary
    }

    // MARK: Running

    package enum RunFailure: Error, Equatable, CustomStringConvertible {
        case noTerraform
        case environment(String)
        case run(String)

        package var description: String {
            switch self {
            case .noTerraform: "No terraform found"
            case .environment(let why): why
            case .run(let why): why
            }
        }
    }

    /// One of `TerraformCommands`' lines in `folder`, in the stripped
    /// environment (`TerraformEnvironment`), off the main thread.
    /// `file`, `limit`, `timeout`: `TerraformRun.short`'s (an agent's
    /// saved plan by its descriptor, its JSON's bound).
    package nonisolated static func run(
        _ arguments: [String], purpose: TerraformEnvironment.Purpose, in folder: URL, input: Data? = nil, file: Int32? = nil,
        limit: Int = TerraformRun.outputLimit, timeout: TimeInterval = TerraformRun.timeout, interruptible: Bool = true
    ) async -> Result<TerraformRun.Result, RunFailure> {
        let setUp: Result<(URL, [String: String]), RunFailure> = await withCheckedContinuation { continuation in
            let work: @Sendable () -> Void = { continuation.resume(returning: prepare(purpose: purpose, root: folder)) }
            DispatchQueue.global(qos: .userInitiated).async(execute: work)
        }
        switch setUp {
        case .failure(let failure): return .failure(failure)
        case .success(let (binary, environment)):
            do {
                return .success(
                    try await TerraformRun.short(
                        binary, arguments, in: folder, environment: environment, input: input, timeout: timeout, file: file, limit: limit,
                        interruptible: interruptible))
            } catch {
                return .failure(.run("\(error)"))
            }
        }
    }

    /// The binary and the environment for a run in `root`. Blocking (the
    /// login shell, the scratch folder): a GCD thread's.
    package nonisolated static func prepare(purpose: TerraformEnvironment.Purpose, root: URL) -> Result<(URL, [String: String]), RunFailure> {
        guard let binary = TerraformCLI.binary() else { return .failure(.noTerraform) }
        do {
            let base = try AppEnvironment.terraformBaseEnvironment()
            let scratch = try TerraformGuards.prepareScratch(at: AppEnvironment.terraformScratchDirectory)
            return .success((binary, TerraformEnvironment.build(base: base, purpose: purpose, root: root, scratch: scratch)))
        } catch {
            return .failure(.environment("Terraform's scratch folder: \(error.localizedDescription)"))
        }
    }

}

/// One module folder: its last validate, and what it found per file.
@MainActor
package final class TerraformFolder: ObservableObject {
    /// The roots a file of this folder belongs to (TF-U5): the nearest root
    /// above it, or the roots that call it as a module — the review's read
    /// of one path, done while the editor's bar shows it.
    package let roots = TerraformReviewModel()
    package enum State: Equatable {
        case idle
        case running
        case valid(warnings: Int)
        case problems(errors: Int, warnings: Int)
        /// Validate can't say anything until the folder is initialised:
        /// said once; a save doesn't validate it again until asked.
        case needsInit(String)
        /// Its providers came with the repository, and nobody said yes to them.
        case carried
        case noTerraform
        case failed(String)

        package var text: String {
            switch self {
            case .idle: ""
            case .running: "Validating…"
            case .valid(let warnings): warnings == 0 ? "Valid" : "Valid · \(warnings) warning\(warnings == 1 ? "" : "s")"
            case .problems(let errors, let warnings):
                [errors > 0 ? "\(errors) error\(errors == 1 ? "" : "s")" : nil, warnings > 0 ? "\(warnings) warning\(warnings == 1 ? "" : "s")" : nil]
                    .compactMap { $0 }.joined(separator: " · ")
            case .needsInit(let summary): "Needs init (\(summary)): run terraform init in a terminal"
            case .carried: "Providers come with the repository: Validate asks first"
            case .noTerraform: "No terraform found"
            case .failed(let why): why
            }
        }
    }

    package let url: URL
    /// Its git top, else the folder itself: the bar's title starts there.
    package let checkout: URL
    /// Where `fmt -check` looks for it (`TerraformEditorModel.formatScope`).
    package let formatScope: TerraformEditorModel.FormatScope
    @Published package private(set) var state = State.idle
    /// How the last Format went, when it didn't format.
    @Published package var formatNote: String?
    /// The last validate's diagnostics, by file path.
    package private(set) var diagnostics: [String: [TerraformDiagnostic]] = [:]
    /// Files the last validate spoke of: their marks are cleared on the next.
    package private(set) var files: Set<String> = []
    private var again = false
    /// The question of a Validate pressed while one ran: asked by the next.
    private var askAgain: (@MainActor (TerraformCarried) async -> Bool)?
    /// The one that runs may ask itself.
    private var mayAsk = false
    package var providers = TerraformCarriedProviders.shared
    /// The buffers showing its files, and each one's version when the
    /// running validate started: a result is laid only over a buffer that
    /// still holds the text validate read (`describes`).
    private let members = NSHashTable<EditorBuffer>.weakObjects()
    private var versionsAtStart: [ObjectIdentifier: Int] = [:]

    package init(url: URL, checkout: URL? = nil, formatScope: TerraformEditorModel.FormatScope? = nil) {
        self.url = url
        self.checkout = checkout ?? url
        self.formatScope = formatScope ?? TerraformEditorModel.FormatScope(folder: url, recursive: false)
    }

    /// A buffer showing one of its files.
    package func attach(_ buffer: EditorBuffer) { members.add(buffer) }

    /// Whether the last validate's result describes `buffer`'s text: not
    /// edited since that validate started, nothing unsaved — the file it
    /// read is the text on screen. Else its marks would land on the wrong
    /// lines; the save after the edit validates again.
    package func describes(_ buffer: EditorBuffer) -> Bool {
        versionsAtStart[ObjectIdentifier(buffer)] == buffer.version && !buffer.document.isDirty
    }

    package var isRunning: Bool { state == .running }

    /// Validates the folder. On save (`manual` false) a folder that needs
    /// init isn't asked again; a run already going runs once more after.
    /// `ask`: the person, about providers that came with the repository —
    /// the checkout's, when its terraform-ls waits for a yes to them too.
    /// Without it they aren't started.
    package func validate(manual: Bool, ask: (@MainActor (TerraformCarried) async -> Bool)? = nil) {
        if case .needsInit = state, !manual { return }
        guard state != .running else {
            again = true
            if let ask, !mayAsk { askAgain = ask }
            return
        }
        state = .running
        mayAsk = ask != nil
        let folder = url
        Task { [weak self] in
            guard let self else { return }
            guard await self.mayStartProviders(ask) else { return self.stand(.carried) }
            self.versionsAtStart = Dictionary(
                self.members.allObjects.map { (ObjectIdentifier($0), $0.version) }, uniquingKeysWith: { first, _ in first })
            let result = await TerraformEditorModel.run(TerraformCommands.validate, purpose: .validate, in: folder)
            self.finish(result)
        }
    }

    private func mayStartProviders(_ ask: (@MainActor (TerraformCarried) async -> Bool)?) async -> Bool {
        let own = await providers.notAgreed(url)
        guard let ask else { return own == nil }
        // One yes for the server that waits for it, too.
        let whole = providers.holds(checkout).flatMap { $0.files.isSuperset(of: own?.files ?? []) ? $0 : nil }
        guard let question = whole ?? own else { return true }
        guard await ask(question) else { return own == nil }
        providers.agree(question)
        // What was put there while the question stood is another.
        return await providers.notAgreed(url) == nil
    }

    /// Nothing ran: what an earlier validate said is gone.
    private func stand(_ state: State) {
        let before = files
        (diagnostics, files, again) = ([:], [], false)
        self.state = state
        NotificationCenter.default.post(name: .terraformDiagnostics, object: self, userInfo: ["files": Array(before)])
        // A save's stood here; the person pressed Validate meanwhile.
        if let ask = askAgain {
            askAgain = nil
            validate(manual: true, ask: ask)
        }
    }

    private func finish(_ result: Result<TerraformRun.Result, TerraformEditorModel.RunFailure>) {
        let before = files
        diagnostics = [:]
        switch result {
        case .failure(.noTerraform): state = .noTerraform
        case .failure(let failure): state = .failed(failure.description)
        case .success(let run):
            // 0 valid, 1 not: either way the JSON says (an exit code decides only that it ran).
            if let validation = try? TerraformValidation.decode(run.stdout, scrub: TerraformValidation.scrub) {
                if validation.needsInit, let first = validation.diagnostics.first(where: TerraformValidation.isInitDiagnostic) {
                    state = .needsInit(first.summary)
                } else {
                    for diagnostic in validation.diagnostics {
                        let path = diagnostic.file.map { url.appendingPathComponent($0).standardizedFileURL.path } ?? ""
                        diagnostics[path, default: []].append(diagnostic)
                    }
                    state = validation.errors == 0 ? .valid(warnings: validation.warnings) : .problems(errors: validation.errors, warnings: validation.warnings)
                }
            } else {
                state = .failed(TerraformEditorModel.firstError(run.stderr).map { "Validate failed: \($0)" } ?? "Validate failed (exit \(run.status))")
            }
        }
        files = Set(diagnostics.keys).subtracting([""])
        // Every file marked before or now hears: the old marks go.
        NotificationCenter.default.post(name: .terraformDiagnostics, object: self, userInfo: ["files": Array(before.union(files))])
        if again {
            let ask = askAgain
            (again, askAgain) = (false, nil)
            validate(manual: true, ask: ask)
        }
    }

    /// Every diagnostic of the last validate, files in order: Ask Why's (5.10).
    package var allDiagnostics: [TerraformDiagnostic] { diagnostics.keys.sorted().flatMap { diagnostics[$0] ?? [] } }

    /// The last validate's diagnostics of `file`.
    package func diagnostics(for file: URL) -> [TerraformDiagnostic] {
        diagnostics[file.standardizedFileURL.path] ?? []
    }
}
