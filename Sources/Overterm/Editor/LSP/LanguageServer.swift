import Foundation

package enum LanguageServerError: LocalizedError, Equatable {
    case launchFailed(String)
    /// Stopped, or died and not (yet) restarted.
    case notRunning
    /// The process ended while the request waited.
    case exited(Int32)
    case timedOut(String)
    /// The server answered with an error (-32800 cancelled, -32801 content
    /// modified are routine: the answer is stale, ask again or drop it).
    case response(code: Int, message: String)

    package var errorDescription: String? {
        switch self {
        case .launchFailed(let why): "language server didn't start: \(why)"
        case .notRunning: "language server isn't running"
        case .exited(let status): "language server exited (\(status))"
        case .timedOut(let method): "\(method) timed out"
        case .response(let code, let message): "\(message) (\(code))"
        }
    }
}

/// One language server process, spoken to over stdin/stdout.
///
/// Safe to use from any thread; the editor calls it from the main actor.
/// Requests are `async throws` and never block a Swift-concurrency thread:
/// the reply arrives on the reader's own GCD thread and resumes the caller.
/// Writes go through a serial GCD queue, so a server slow to read never
/// stalls the main thread on a full pipe.
///
/// Documents are tracked here as well as sent: what was opened before the
/// server answered `initialize` is opened once it has, and a restarted
/// server gets every open document again — the editor never re-sends.
package final class LanguageServer: @unchecked Sendable {
    /// How to launch it.
    package struct Command: Sendable, Hashable {
        package var executable: URL
        package var arguments: [String]
        /// Added to the app's environment.
        package var environment: [String: String]

        package init(executable: URL, arguments: [String] = [], environment: [String: String] = [:]) {
            self.executable = executable
            self.arguments = arguments
            self.environment = environment
        }
    }

    /// What the server said it does, from its `initialize` answer.
    package struct Capabilities: Sendable, Equatable {
        package var completion = false
        /// Typing one of these should ask for completions at once.
        package var completionTriggerCharacters: [String] = []
        package var hover = false
        /// Parameter hints: asked when one of the first is typed, asked
        /// again for the second (a `,`) while they show.
        package var signatureHelp = false
        package var signatureHelpTriggerCharacters: [String] = []
        package var signatureHelpRetriggerCharacters: [String] = []
        package var definition = false
        package var references = false
        package var documentSymbol = false
        package var formatting = false
        /// `textDocument/foldingRange` (EDIT-N10).
        package var foldingRange = false
        /// 0 none, 1 full text, 2 incremental (sent as full text too — legal).
        package var textDocumentSync = 1
        package var openClose = true
        package var save = true
        package var saveIncludesText = false

        package init() {}

        package init(json: [String: Any]) {
            func provided(_ key: String) -> Bool {
                switch json[key] {
                case let flag as Bool: flag
                case is [String: Any]: true
                default: false
                }
            }
            if let completion = json["completionProvider"] as? [String: Any] {
                self.completion = true
                completionTriggerCharacters = completion["triggerCharacters"] as? [String] ?? []
            }
            hover = provided("hoverProvider")
            if let signature = json["signatureHelpProvider"] as? [String: Any] {
                signatureHelp = true
                signatureHelpTriggerCharacters = signature["triggerCharacters"] as? [String] ?? []
                signatureHelpRetriggerCharacters = signature["retriggerCharacters"] as? [String] ?? []
            }
            definition = provided("definitionProvider")
            references = provided("referencesProvider")
            documentSymbol = provided("documentSymbolProvider")
            formatting = provided("documentFormattingProvider")
            foldingRange = provided("foldingRangeProvider")
            switch json["textDocumentSync"] {
            case let kind as Int:
                textDocumentSync = kind
            case let sync as [String: Any]:
                textDocumentSync = sync["change"] as? Int ?? 0
                openClose = sync["openClose"] as? Bool ?? false
                switch sync["save"] {
                case let flag as Bool: save = flag
                case let options as [String: Any]:
                    save = true
                    saveIncludesText = options["includeText"] as? Bool ?? false
                default: save = false
                }
            default:
                break
            }
        }
    }

    package enum State: Sendable, Equatable {
        case idle
        /// Launched; `initialize` not answered yet.
        case starting
        case running
        /// Exited or failed to initialize. `restart()` brings it back.
        case dead
        /// `stop()` ended it.
        case stopped
    }

    package let name: String
    package let command: Command
    /// The workspace root it was started for.
    package let root: URL
    /// `initialize`'s `initializationOptions`, when the server takes some.
    package let initializationOptions: JSONValue?
    /// Variables set in its environment over the app's and the command's
    /// (terraform-ls: `CHECKPOINT_DISABLE`, a scratch `HOME`).
    package let environmentAdded: [String: String]
    /// Names taken out of its environment — the app's, the command's and the
    /// added alike; `AWS_*` takes every name it begins.
    package let environmentRemoved: [String]

    /// Every publishDiagnostics, on the main actor: the file and its whole
    /// current list (an empty list clears it).
    @MainActor package var onDiagnostics: (@MainActor (URL, [LSP.Diagnostic]) -> Void)?

    /// How long a feature request may take. A hover that comes after 10 s is
    /// no use; the request is cancelled at the server too.
    package static let requestTimeout: TimeInterval = 10
    /// Starting can be slow (node, a cold cache); its answer may take this long.
    package static let initializeTimeout: TimeInterval = 60
    package static let stderrLineLimit = 200

    private let lock = NSLock()
    private var _state = State.idle
    private var _capabilities: Capabilities?
    private var nextID = 1
    private var pending: [Int: @Sendable (Result<Data, Error>) -> Void] = [:]
    private var readyWaiters: [CheckedContinuation<Capabilities, Error>] = []
    private var documents: [URL: OpenDocument] = [:]
    private var stderrTail: [String] = []
    private var partialStderr = ""
    /// Which launch the current process is; callbacks from an earlier one are ignored.
    private var generation = 0
    private var process: Process?
    private var input: FileHandle?
    private var exited = DispatchSemaphore(value: 0)
    private var _restartCount = 0
    private let writeQueue = DispatchQueue(label: "LanguageServer.write")
    /// What it asked to hear of (`client/registerCapability`), under `lock`.
    private var watched = LSPWatchedFiles()
    /// The root as FSEvents names it (`/private/var/…`).
    private let realRoot: String
    /// Created, replaced and stopped on the main queue only; not
    /// main-actor-isolated so deinit can hand it back to main (`deinit`).
    private var fileWatcher: DirectoryWatcher?
    @MainActor private var watchedFolders: [String] = []
    /// Matching events against the globs is off the main thread.
    private let watchQueue = DispatchQueue(label: "LanguageServer.watch")

    private struct OpenDocument {
        var languageID: String
        var version: Int
        var text: String
        /// Editors with it open: two windows share a server, and one closing
        /// its tab mustn't close the document under the other.
        var owners = 1
    }

    package init(
        name: String, command: Command, root: URL, initializationOptions: JSONValue? = nil, environmentAdded: [String: String] = [:],
        environmentRemoved: [String] = []
    ) {
        self.name = name
        self.command = command
        self.root = root
        self.initializationOptions = initializationOptions
        self.environmentAdded = environmentAdded
        self.environmentRemoved = environmentRemoved
        realRoot = LSPWatchedFiles.realPath(root.standardizedFileURL.path)
    }

    deinit {
        // The last reference can go on any thread (a request's task, the
        // global queue `stopAll` stops on); an FSEvents stream is stopped
        // and invalidated on the main queue it delivers on, never here.
        if let watcher = fileWatcher {
            DispatchQueue.main.async { MainActor.assumeIsolated { watcher.stop() } }
        }
    }

    /// The environment a server gets: the app's, the command's over it, then
    /// the spec's `setting` over both, then `removed` taken out of all three
    /// — a removed name wins; `X*` takes every name it begins, `*X` every
    /// name it ends, `*X*` every name it is in.
    package static func environment(
        _ base: [String: String], adding: [String: String], setting: [String: String] = [:], removing: [String]
    ) -> [String: String] {
        var environment = base.merging(adding) { _, new in new }.merging(setting) { _, new in new }
        guard !removing.isEmpty else { return environment }
        environment = environment.filter { name, _ in !removing.contains { Self.pattern($0, matches: name) } }
        return environment
    }

    /// What its process is given: `environment(_:adding:setting:removing:)`
    /// over `inherited`, then marked as this run's (D-15) — after the
    /// removals, so no pattern takes the markers.
    package func processEnvironment(_ inherited: [String: String]) -> [String: String] {
        OvertermRun.current.marking(
            Self.environment(inherited, adding: command.environment, setting: environmentAdded, removing: environmentRemoved), helper: .languageServer)
    }

    /// `environmentRemoved`'s patterns: a name, `X*`, `*X`, `*X*` — in
    /// any case: a credential spelt `aws_secret_access_key` is still one
    /// (`TerraformGuards.isCredential` reads names the same way).
    package static func pattern(_ pattern: String, matches name: String) -> Bool {
        let name = name.uppercased()
        let pattern = pattern.uppercased()
        let leading = pattern.hasPrefix("*")
        let trailing = pattern.hasSuffix("*") && pattern.count > 1
        let core = String(pattern.dropFirst(leading ? 1 : 0).dropLast(trailing ? 1 : 0))
        guard !core.isEmpty else { return false }
        switch (leading, trailing) {
        case (true, true): return name.contains(core)
        case (true, false): return name.hasSuffix(core)
        case (false, true): return name.hasPrefix(core)
        case (false, false): return name == core
        }
    }

    package var state: State { lock.withLock { _state } }
    /// nil until `initialize` is answered.
    package var capabilities: Capabilities? { lock.withLock { _capabilities } }
    package var processIdentifier: Int32? { lock.withLock { process?.isRunning == true ? process?.processIdentifier : nil } }
    package var restartCount: Int { lock.withLock { _restartCount } }
    /// The last lines it wrote to stderr: why it failed, when it did.
    package var stderrLines: [String] { lock.withLock { stderrTail } }

    // MARK: - Lifecycle

    /// Launches the process and sends `initialize`; returns at once. Requests
    /// made meanwhile wait for the answer. Throws only if it can't launch.
    package func start() throws {
        let process = Process()
        process.executableURL = command.executable
        process.arguments = command.arguments
        process.currentDirectoryURL = root
        process.environment = processEnvironment(ProcessInfo.processInfo.environment)
        let stdin = Pipe()
        let stdout = Pipe()
        let stderr = Pipe()
        process.standardInput = stdin
        process.standardOutput = stdout
        process.standardError = stderr
        // Writing to a server that died would otherwise raise SIGPIPE and
        // take the app with it.
        _ = fcntl(stdin.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1)

        let exited = DispatchSemaphore(value: 0)
        let generation: Int = lock.withLock {
            self.generation += 1
            self.exited = exited
            // A new process registers what it watches again.
            watched.removeAll()
            return self.generation
        }
        process.terminationHandler = { [weak self] process in
            exited.signal()
            self?.died(generation, status: process.terminationStatus)
        }
        do {
            try process.run()
        } catch {
            lock.withLock { _state = .dead }
            throw LanguageServerError.launchFailed(error.localizedDescription)
        }
        lock.withLock {
            self.process = process
            input = stdin.fileHandleForWriting
            _state = .starting
            _capabilities = nil
        }
        readStderr(stderr, generation: generation)
        readStdout(stdout, generation: generation)
        initialize(generation)
    }

    /// Launches it again after it died, with every open document. The
    /// registry decides whether it should (once, not in a loop).
    package func restart() throws {
        let state = state
        guard state == .dead || state == .idle else { return }
        lock.withLock { _restartCount += 1 }
        try start()
    }

    /// shutdown, exit, and the process gone — killed if it hasn't left in
    /// 2 s. Blocks for up to ~4 s; call it off the main thread, or at quit.
    package func stop() {
        let (state, process, exited) = lock.withLock { (_state, self.process, self.exited) }
        guard state == .starting || state == .running, let process else { return }
        let answered = DispatchSemaphore(value: 0)
        let shutdown = state == .running ? register({ _ in answered.signal() }) : nil
        // From here its exit is expected, not a crash to restart from.
        lock.withLock {
            _state = .stopped
            watched.removeAll()
        }
        watchersChanged()
        if let shutdown {
            send(["jsonrpc": "2.0", "id": .int(shutdown), "method": "shutdown"])
            if answered.wait(timeout: .now() + 2) == .timedOut { _ = take(shutdown) }
            send(["jsonrpc": "2.0", "method": "exit"])
        }
        // What writes are queued go first; closing stdin is the last word.
        writeQueue.sync { try? lock.withLock { input }?.close() }
        if exited.wait(timeout: .now() + 2) == .timedOut {
            process.terminate()
            if exited.wait(timeout: .now() + 1) == .timedOut { kill(process.processIdentifier, SIGKILL) }
        }
        failAll(LanguageServerError.notRunning)
    }

    /// Its process told to end, now, and killed if it hasn't in a second.
    /// Doesn't wait.
    package func end() {
        let (state, process, exited) = lock.withLock { (_state, self.process, self.exited) }
        guard state == .starting || state == .running, let process else { return }
        lock.withLock {
            _state = .stopped
            watched.removeAll()
        }
        watchersChanged()
        process.terminate()
        let after: @Sendable () -> Void = {
            // Its number is another's once it is gone.
            if exited.wait(timeout: .now() + 1) == .timedOut, process.isRunning { kill(process.processIdentifier, SIGKILL) }
        }
        DispatchQueue.global().async(execute: after)
        failAll(LanguageServerError.notRunning)
    }

    private func initialize(_ generation: Int) {
        let rootURI = LSP.uri(for: root)
        var params: [String: JSONValue] = [
            "processId": .int(Int(getpid())),
            "clientInfo": ["name": "Overterm"],
            "locale": "en",
            "rootUri": .string(rootURI),
            "rootPath": .string(root.path),
            "workspaceFolders": [["uri": .string(rootURI), "name": .string(root.lastPathComponent)]],
            "capabilities": Self.clientCapabilities,
        ]
        if let initializationOptions { params["initializationOptions"] = initializationOptions }
        guard let id = register({ [weak self] result in self?.initialized(generation, result) }) else { return }
        send(["jsonrpc": "2.0", "id": .int(id), "method": "initialize", "params": .object(params)])
        DispatchQueue.global().asyncAfter(deadline: .now() + Self.initializeTimeout) { [weak self] in
            guard let self, let handler = take(id) else { return }
            handler(.failure(LanguageServerError.timedOut("initialize")))
        }
    }

    /// What this client can take. Completion resolve isn't offered, so
    /// servers put documentation and additional edits in the list itself.
    package static let clientCapabilities: JSONValue = [
        "general": ["positionEncodings": ["utf-16"]],
        "workspace": [
            "configuration": true,
            "workspaceFolders": true,
            "applyEdit": false,
            // Servers then leave watching to the client: gopls watches
            // nothing itself, rust-analyzer stops its own watcher.
            "didChangeWatchedFiles": ["dynamicRegistration": true, "relativePatternSupport": true],
        ],
        "window": ["workDoneProgress": false],
        "textDocument": [
            "synchronization": ["didSave": true, "willSave": false, "willSaveWaitUntil": false, "dynamicRegistration": false],
            "completion": [
                "completionItem": [
                    "snippetSupport": true,
                    "documentationFormat": ["markdown", "plaintext"],
                    "insertReplaceSupport": false,
                    "deprecatedSupport": false,
                ],
                "contextSupport": true,
            ],
            "hover": ["contentFormat": ["markdown", "plaintext"]],
            "signatureHelp": [
                "signatureInformation": [
                    "documentationFormat": ["markdown", "plaintext"],
                    "parameterInformation": ["labelOffsetSupport": true],
                    "activeParameterSupport": true,
                ],
                "contextSupport": true,
            ],
            "definition": ["linkSupport": true],
            "references": [:],
            "documentSymbol": ["hierarchicalDocumentSymbolSupport": true],
            "formatting": [:],
            // Whole lines only: a fold hides lines, never part of one.
            "foldingRange": ["lineFoldingOnly": true],
            "publishDiagnostics": ["relatedInformation": false, "versionSupport": false],
        ],
    ]

    private func initialized(_ generation: Int, _ result: Result<Data, Error>) {
        let capabilities: Capabilities
        switch result {
        case .success(let data):
            let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
            capabilities = Capabilities(json: json?["capabilities"] as? [String: Any] ?? [:])
        case .failure(let error):
            // A server that can't initialize is no use; end it.
            let process = lock.withLock { self.generation == generation ? self.process : nil }
            process?.terminate()
            died(generation, status: -1, error: error)
            return
        }
        lock.lock()
        guard self.generation == generation, _state == .starting else {
            lock.unlock()
            return
        }
        _state = .running
        _capabilities = capabilities
        let waiters = readyWaiters
        let documents = self.documents
        readyWaiters = []
        lock.unlock()
        send(["jsonrpc": "2.0", "method": "initialized", "params": [:]])
        for (url, document) in documents {
            sendDidOpen(url, document, capabilities)
        }
        for waiter in waiters { waiter.resume(returning: capabilities) }
    }

    /// The process ended (or its stdout closed, or it couldn't initialize).
    private func died(_ generation: Int, status: Int32, error: Error? = nil) {
        let changed: Bool = lock.withLock {
            guard self.generation == generation, _state == .starting || _state == .running else { return false }
            _state = .dead
            watched.removeAll()
            return true
        }
        guard changed else { return }
        watchersChanged()
        failAll(error ?? LanguageServerError.exited(status))
    }

    private func failAll(_ error: Error) {
        let (handlers, waiters) = lock.withLock {
            defer {
                pending = [:]
                readyWaiters = []
            }
            return (Array(pending.values), readyWaiters)
        }
        for handler in handlers { handler(.failure(error)) }
        for waiter in waiters { waiter.resume(throwing: error) }
    }

    /// The capabilities once it's initialized; throws if it dies first.
    package func waitUntilReady() async throws -> Capabilities {
        try await withCheckedThrowingContinuation { continuation in
            lock.lock()
            switch _state {
            case .running:
                let capabilities = _capabilities ?? Capabilities()
                lock.unlock()
                continuation.resume(returning: capabilities)
            case .starting:
                readyWaiters.append(continuation)
                lock.unlock()
            case .idle, .dead, .stopped:
                lock.unlock()
                continuation.resume(throwing: LanguageServerError.notRunning)
            }
        }
    }

    // MARK: - Documents

    /// Opened again by another editor: one more owner, and its text as a
    /// change — the server knows the document once.
    package func didOpen(_ url: URL, languageID: String, version: Int, text: String) {
        let alreadyOpen = lock.withLock { () -> Bool in
            guard documents[url] != nil else { return false }
            documents[url]?.owners += 1
            return true
        }
        if alreadyOpen { return didChange(url, version: version, text: text) }
        let document = OpenDocument(languageID: languageID, version: version, text: text)
        guard let capabilities = track(url, document) else { return }
        sendDidOpen(url, document, capabilities)
    }

    /// The whole new text — also to an incremental server, as one change
    /// without a range, which the protocol allows. The version sent is the
    /// server's own count, always rising: editors in two windows count
    /// their own, and a lower one would be ignored.
    package func didChange(_ url: URL, version: Int, text: String) {
        let opened: (LSP.Capabilities?, Int)? = lock.withLock {
            guard var document = documents[url] else { return nil }
            document.version = max(document.version + 1, version)
            document.text = text
            documents[url] = document
            return (_state == .running ? _capabilities : nil, document.version)
        }
        guard let opened, let capabilities = opened.0, capabilities.textDocumentSync != 0 else { return }
        notify(
            "textDocument/didChange",
            [
                "textDocument": ["uri": .string(LSP.uri(for: url)), "version": .int(opened.1)],
                "contentChanges": [["text": .string(text)]],
            ])
    }

    package func didSave(_ url: URL, text: String) {
        let capabilities: Capabilities? = lock.withLock {
            documents[url]?.text = text
            return documents[url] != nil && _state == .running ? _capabilities : nil
        }
        guard let capabilities, capabilities.save else { return }
        var params: [String: JSONValue] = ["textDocument": ["uri": .string(LSP.uri(for: url))]]
        if capabilities.saveIncludesText { params["text"] = .string(text) }
        notify("textDocument/didSave", .object(params))
    }

    /// The last owner closing it closes it on the server.
    package func didClose(_ url: URL) {
        let capabilities: Capabilities? = lock.withLock {
            guard let document = documents[url] else { return nil }
            if document.owners > 1 {
                documents[url]?.owners -= 1
                return nil
            }
            documents.removeValue(forKey: url)
            return _state == .running ? _capabilities : nil
        }
        guard let capabilities, capabilities.openClose else { return }
        notify("textDocument/didClose", ["textDocument": ["uri": .string(LSP.uri(for: url))]])
    }

    /// Records the document; the capabilities if it should be sent now
    /// (nil while starting — it's sent once initialized).
    private func track(_ url: URL, _ document: OpenDocument) -> Capabilities? {
        lock.withLock {
            documents[url] = document
            return _state == .running ? _capabilities : nil
        }
    }

    private func sendDidOpen(_ url: URL, _ document: OpenDocument, _ capabilities: Capabilities) {
        guard capabilities.openClose else { return }
        notify(
            "textDocument/didOpen",
            [
                "textDocument": [
                    "uri": .string(LSP.uri(for: url)), "languageId": .string(document.languageID), "version": .int(document.version),
                    "text": .string(document.text),
                ]
            ])
    }

    // MARK: - Features

    /// Completions at `position`; `trigger` is the character just typed if
    /// it's one of the server's trigger characters.
    package func completion(_ url: URL, at position: LSP.Position, trigger: String? = nil) async throws -> LSP.CompletionList {
        guard try await waitUntilReady().completion else { return LSP.CompletionList(items: [], isIncomplete: false) }
        let context: JSONValue = trigger.map { ["triggerKind": 2, "triggerCharacter": .string($0)] } ?? ["triggerKind": 1]
        var params = Self.positionParams(url, position)
        params["context"] = context
        return try await request("textDocument/completion", .object(params), as: LSP.CompletionList.self)
    }

    package func completion(_ url: URL, at position: LSP.Position) async throws -> [LSP.CompletionItem] {
        try await completion(url, at: position, trigger: nil).items
    }

    package func hover(_ url: URL, at position: LSP.Position) async throws -> LSP.Hover? {
        guard try await waitUntilReady().hover else { return nil }
        let hover = try await request("textDocument/hover", .object(Self.positionParams(url, position)), as: LSP.Hover?.self)
        guard let hover, !hover.contents.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return hover
    }

    /// The call's signatures at `position` — nil when the caret is in none.
    /// `trigger` is the character just typed, when it is one of the
    /// server's; `isRetrigger` while hints already show (LSP's context).
    package func signatureHelp(
        _ url: URL, at position: LSP.Position, trigger: String? = nil, isRetrigger: Bool = false
    ) async throws -> LSP.SignatureHelp? {
        guard try await waitUntilReady().signatureHelp else { return nil }
        var context: [String: JSONValue] = ["isRetrigger": .bool(isRetrigger)]
        if let trigger {
            context["triggerKind"] = .int(2)
            context["triggerCharacter"] = .string(trigger)
        } else {
            // Invoked by hand, or the text changed under hints that show.
            context["triggerKind"] = .int(isRetrigger ? 3 : 1)
        }
        var params = Self.positionParams(url, position)
        params["context"] = .object(context)
        let help = try await request("textDocument/signatureHelp", .object(params), as: LSP.SignatureHelp?.self)
        guard let help, help.current != nil else { return nil }
        return help
    }

    package func definition(_ url: URL, at position: LSP.Position) async throws -> [LSP.Location] {
        guard try await waitUntilReady().definition else { return [] }
        return try await request("textDocument/definition", .object(Self.positionParams(url, position)), as: LSP.Locations.self).items
    }

    package func references(_ url: URL, at position: LSP.Position, includeDeclaration: Bool = true) async throws -> [LSP.Location] {
        guard try await waitUntilReady().references else { return [] }
        var params = Self.positionParams(url, position)
        params["context"] = ["includeDeclaration": .bool(includeDeclaration)]
        return try await request("textDocument/references", .object(params), as: LSP.Locations.self).items
    }

    package func documentSymbols(_ url: URL) async throws -> [LSP.Symbol] {
        guard try await waitUntilReady().documentSymbol else { return [] }
        return try await request("textDocument/documentSymbol", ["textDocument": ["uri": .string(LSP.uri(for: url))]], as: LSP.Symbols.self)
            .items
    }

    /// What the server can fold (EDIT-N10): line ranges, 0-based.
    package func foldingRanges(_ url: URL) async throws -> [LSP.FoldingRange] {
        guard try await waitUntilReady().foldingRange else { return [] }
        let params: JSONValue = ["textDocument": ["uri": .string(LSP.uri(for: url))]]
        return try await request("textDocument/foldingRange", params, as: [LSP.Lenient<LSP.FoldingRange>]?.self)?.compactMap(\.value) ?? []
    }

    /// The edits that format the document; apply with `LSP.apply(_:to:)`.
    package func formatting(_ url: URL, tabSize: Int, insertSpaces: Bool) async throws -> [LSP.TextEdit] {
        guard try await waitUntilReady().formatting else { return [] }
        let params: JSONValue = [
            "textDocument": ["uri": .string(LSP.uri(for: url))],
            "options": ["tabSize": .int(tabSize), "insertSpaces": .bool(insertSpaces)],
        ]
        return try await request("textDocument/formatting", params, as: [LSP.Lenient<LSP.TextEdit>]?.self)?.compactMap(\.value) ?? []
    }

    private static func positionParams(_ url: URL, _ position: LSP.Position) -> [String: JSONValue] {
        [
            "textDocument": ["uri": .string(LSP.uri(for: url))],
            "position": ["line": .int(position.line), "character": .int(position.character)],
        ]
    }

    // MARK: - Requests

    /// Any request, its result decoded as `T`. Waits for initialization.
    /// Times out after `timeout`; cancelling the task cancels it at the
    /// server (`$/cancelRequest`) and throws CancellationError.
    package func request<T: Decodable>(_ method: String, _ params: JSONValue, as type: T.Type, timeout: TimeInterval = requestTimeout) async throws -> T {
        _ = try await waitUntilReady()
        let data = try await rawRequest(method, params, timeout: timeout)
        return try JSONDecoder().decode(T.self, from: data)
    }

    private func rawRequest(_ method: String, _ params: JSONValue, timeout: TimeInterval) async throws -> Data {
        let id = lock.withLock {
            defer { nextID += 1 }
            return nextID
        }
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Data, Error>) in
                guard register(id: id, { continuation.resume(with: $0) }) else {
                    continuation.resume(throwing: LanguageServerError.notRunning)
                    return
                }
                // Cancelled before the handler was in place: onCancel found nothing.
                if Task.isCancelled {
                    cancel(id, CancellationError())
                    return
                }
                send(["jsonrpc": "2.0", "id": .int(id), "method": .string(method), "params": params])
                DispatchQueue.global().asyncAfter(deadline: .now() + timeout) { [weak self] in
                    self?.cancel(id, LanguageServerError.timedOut(method))
                }
            }
        } onCancel: {
            cancel(id, CancellationError())
        }
    }

    /// Fails a pending request with `error` and tells the server to drop it.
    private func cancel(_ id: Int, _ error: Error) {
        guard let handler = take(id) else { return }
        handler(.failure(error))
        notify("$/cancelRequest", ["id": .int(id)])
    }

    /// A new id with its handler; nil once the server is gone.
    private func register(_ handler: @escaping @Sendable (Result<Data, Error>) -> Void) -> Int? {
        lock.withLock {
            guard _state == .starting || _state == .running else { return nil }
            defer { nextID += 1 }
            pending[nextID] = handler
            return nextID
        }
    }

    private func register(id: Int, _ handler: @escaping @Sendable (Result<Data, Error>) -> Void) -> Bool {
        lock.withLock {
            guard _state == .running else { return false }
            pending[id] = handler
            return true
        }
    }

    private func take(_ id: Int) -> (@Sendable (Result<Data, Error>) -> Void)? {
        lock.withLock { pending.removeValue(forKey: id) }
    }

    private func notify(_ method: String, _ params: JSONValue) {
        send(["jsonrpc": "2.0", "method": .string(method), "params": params])
    }

    private func send(_ message: JSONValue) {
        guard let body = try? message.encoded(), let input = lock.withLock({ input }) else { return }
        let data = JSONRPC.frame(body)
        writeQueue.async {
            // Raw write(2): FileHandle.write raises an Objective-C exception
            // on a closed pipe. EPIPE just means it died; the reader sees that.
            let fd = input.fileDescriptor
            data.withUnsafeBytes { buffer in
                guard var pointer = buffer.baseAddress else { return }
                var left = buffer.count
                while left > 0 {
                    let written = Darwin.write(fd, pointer, left)
                    if written < 0 {
                        if errno == EINTR { continue }
                        return
                    }
                    pointer += written
                    left -= written
                }
            }
        }
    }

    // MARK: - Reading

    /// stdout on a GCD thread of its own for the life of the process: a
    /// blocking read loop, frames decoded as they come.
    private func readStdout(_ pipe: Pipe, generation: Int) {
        DispatchQueue(label: "LanguageServer.read.\(name)").async { [self] in
            // The pipe is captured so its descriptor stays open while read.
            let fd = pipe.fileHandleForReading.fileDescriptor
            var decoder = JSONRPC.FrameDecoder()
            var buffer = [UInt8](repeating: 0, count: 64 * 1024)
            while true {
                let count = buffer.withUnsafeMutableBytes { Darwin.read(fd, $0.baseAddress, $0.count) }
                if count < 0, errno == EINTR { continue }
                guard count > 0 else { break }
                for message in decoder.feed(Data(buffer[0..<count])) {
                    handle(message, generation: generation)
                }
            }
            // stdout closed: whatever the process does now, it can't answer.
            let process = lock.withLock { self.generation == generation ? self.process : nil }
            if process?.isRunning == true, state != .stopped { process?.terminate() }
            died(generation, status: process?.isRunning == false ? process?.terminationStatus ?? -1 : -1)
        }
    }

    private func readStderr(_ pipe: Pipe, generation: Int) {
        pipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let chunk = handle.availableData
            guard !chunk.isEmpty else {
                handle.readabilityHandler = nil
                return
            }
            self?.appendStderr(String(decoding: chunk, as: UTF8.self))
        }
    }

    private func appendStderr(_ text: String) {
        lock.withLock {
            var lines = (partialStderr + text).components(separatedBy: "\n")
            partialStderr = lines.removeLast()
            stderrTail.append(contentsOf: lines)
            if stderrTail.count > Self.stderrLineLimit { stderrTail.removeFirst(stderrTail.count - Self.stderrLineLimit) }
        }
    }

    private func handle(_ body: Data, generation: Int) {
        guard let message = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any] else { return }
        let method = message["method"] as? String
        let id = message["id"]
        switch (method, id) {
        case (nil, let id?):
            // A response to one of ours.
            guard let id = (id as? NSNumber)?.intValue, let handler = take(id) else { return }
            if let error = message["error"] as? [String: Any] {
                let code = (error["code"] as? NSNumber)?.intValue ?? 0
                handler(.failure(LanguageServerError.response(code: code, message: error["message"] as? String ?? "")))
            } else {
                let result = message["result"] ?? NSNull()
                let data = (try? JSONSerialization.data(withJSONObject: result, options: [.fragmentsAllowed])) ?? Data("null".utf8)
                handler(.success(data))
            }
        case (let method?, let id?):
            answer(method, id: JSONValue(foundation: id), params: message["params"])
        case (let method?, nil):
            notification(method, params: message["params"])
        default:
            break
        }
    }

    /// What the server asks of the client. Nothing here edits or
    /// configures: settings are left to the server's defaults. Of the
    /// registrations, the watched files are kept (and watched); the others
    /// are acknowledged only.
    private func answer(_ method: String, id: JSONValue, params: Any?) {
        var reply: [String: JSONValue] = ["jsonrpc": "2.0", "id": id]
        switch method {
        case "workspace/configuration":
            let items = (params as? [String: Any])?["items"] as? [Any] ?? []
            reply["result"] = .array(Array(repeating: .null, count: items.count))
        case "client/registerCapability":
            if lock.withLock({ watched.register(params) }) { watchersChanged() }
            reply["result"] = .null
        case "client/unregisterCapability":
            if lock.withLock({ watched.unregister(params) }) { watchersChanged() }
            reply["result"] = .null
        case "window/workDoneProgress/create", "window/showMessageRequest", "window/showDocument":
            reply["result"] = .null
        case "workspace/applyEdit":
            reply["result"] = ["applied": false]
        case "workspace/workspaceFolders":
            reply["result"] = [["uri": .string(LSP.uri(for: root)), "name": .string(root.lastPathComponent)]]
        default:
            reply["error"] = ["code": -32601, "message": .string("\(method) not supported")]
        }
        send(.object(reply))
    }

    private func notification(_ method: String, params: Any?) {
        guard method == "textDocument/publishDiagnostics", let params,
            let data = try? JSONSerialization.data(withJSONObject: params),
            let published = try? JSONDecoder().decode(LSP.PublishDiagnostics.self, from: data)
        else { return }
        // window/logMessage, $/progress, telemetry: nothing to do.
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                self.onDiagnostics?(published.url, published.diagnostics)
            }
        }
    }
}

extension LanguageServer {
    // MARK: - Watched files

    /// The globs changed (or the server went): the watcher follows, on the
    /// main queue, where DirectoryWatcher lives.
    ///
    /// `self` is held strongly: a stop or an exit must reach main and stop
    /// the stream there, even when the last other reference is gone by then
    /// (`stopAll` stops on the global queue, after dropping its own).
    private func watchersChanged() {
        DispatchQueue.main.async {
            MainActor.assumeIsolated { self.updateFileWatcher() }
        }
    }

    /// One FSEvents stream over the root (and any folder outside it a
    /// pattern names), with file events — none while nothing is registered,
    /// so a server that watches nothing (clangd) costs nothing.
    @MainActor private func updateFileWatcher() {
        let (watched, alive) = lock.withLock { (self.watched, _state == .starting || _state == .running) }
        let folders = alive && !watched.isEmpty ? watched.folders(root: realRoot) : []
        guard folders != watchedFolders else { return }
        fileWatcher?.stop()
        fileWatcher = nil
        watchedFolders = folders
        guard !folders.isEmpty else { return }
        fileWatcher = DirectoryWatcher(
            roots: folders.map { URL(fileURLWithPath: $0) }, latency: 0.3,
            fileEvents: { [weak self] events in self?.filesChanged(events) })
    }

    /// The folders watched for it now: for tests and Tab Info.
    @MainActor package var watchedFileFolders: [String] { watchedFolders }

    private func filesChanged(_ events: [DirectoryWatcher.Event]) {
        watchQueue.async { [weak self] in self?.sendWatchedChanges(events) }
    }

    private func sendWatchedChanges(_ events: [DirectoryWatcher.Event]) {
        let (watched, running) = lock.withLock { (self.watched, _state == .running) }
        guard running else { return }
        let changes = watched.changes(for: events, root: realRoot) { FileManager.default.fileExists(atPath: $0) }
        guard !changes.isEmpty else { return }
        let rootPath = root.standardizedFileURL.path
        for start in stride(from: 0, to: changes.count, by: LSPWatchedFiles.batchLimit) {
            let batch = changes[start..<min(start + LSPWatchedFiles.batchLimit, changes.count)]
            let items: [JSONValue] = batch.map { change in
                // As the server spelled it: under the root as it was given
                // (not /private/var), or under its own folder (/tmp, a link).
                let path = watched.serverPath(change.path, realRoot: realRoot, rootSpelling: rootPath)
                return ["uri": .string(LSP.uri(for: URL(fileURLWithPath: path, isDirectory: false))), "type": .int(change.type.rawValue)]
            }
            notify(LSPWatchedFiles.method, ["changes": .array(items)])
        }
    }
}

extension LSP {
    package typealias Capabilities = LanguageServer.Capabilities
}
