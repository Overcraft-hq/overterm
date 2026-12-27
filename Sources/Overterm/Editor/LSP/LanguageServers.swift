import Foundation

/// Which language server a file gets, and the running ones: one per
/// language spec and workspace root, started on first use.
///
/// When none can be found — not installed, or it keeps dying — `server(for:)`
/// is nil and the editor goes on without one (buffer-word completion).
@MainActor
package final class LanguageServers {
    package static let shared = LanguageServers()

    /// One kind of server: the files it takes, how to find its root, and
    /// where its executable may be.
    package struct Spec: Sendable, Hashable {
        /// "go", "typescript", "c"… — also its key here.
        package var id: String
        /// Lowercased extension → LSP language id.
        package var extensions: [String: String]
        /// Whole file names (no extension to go by) → LSP language id.
        package var fileNames: [String: String] = [:]
        /// Files whose directory is the project root, nearest first.
        package var rootMarkers: [String] = []
        /// Tried in order; the first found is used.
        package var launch: [ServerDiscovery.Candidate]
        /// Sent as `initialize`'s `initializationOptions` (terraform-ls takes
        /// its settings there). A JSON value, Hashable: Spec is a key.
        package var initializationOptions: JSONValue? = nil
        /// Set in its environment, and so in what it runs (terraform-ls:
        /// `CHECKPOINT_DISABLE=1`, `HOME` a scratch folder, so the providers
        /// `terraform validate` starts find no credential files). Over the
        /// app's and the command's; a removed name still wins.
        package var environmentAdded: [String: String] = [:]
        /// Names never in its environment, nor in what it runs: a server
        /// that starts tools (terraform-ls runs `terraform validate`) gets
        /// no credentials. `AWS_*` takes every name it begins, `*_TOKEN`
        /// every name it ends, `*_SECRET*` every name it is in.
        package var environmentRemoved: [String] = []
    }

    package nonisolated static let specs: [Spec] = [
        Spec(
            id: "go", extensions: ["go": "go"], fileNames: ["go.mod": "go.mod"], rootMarkers: ["go.work", "go.mod"],
            launch: [.executable("gopls"), .zedGopls]),
        Spec(
            id: "typescript",
            extensions: [
                "ts": "typescript", "mts": "typescript", "cts": "typescript", "tsx": "typescriptreact",
                "js": "javascript", "mjs": "javascript", "cjs": "javascript", "jsx": "javascriptreact",
            ],
            rootMarkers: ["tsconfig.json", "jsconfig.json", "package.json"],
            launch: [
                .executable("typescript-language-server", ["--stdio"]), .executable("vtsls", ["--stdio"]),
                .zedNode("vtsls/node_modules/@vtsls/language-server/bin/vtsls.js", ["--stdio"]),
            ]),
        Spec(
            id: "python", extensions: ["py": "python", "pyi": "python"],
            rootMarkers: ["pyproject.toml", "setup.py", "setup.cfg", "pyrightconfig.json", "requirements.txt"],
            launch: [
                .executable("basedpyright-langserver", ["--stdio"]), .executable("pyright-langserver", ["--stdio"]),
                .zedNode("basedpyright/node_modules/basedpyright/langserver.index.js", ["--stdio"]),
            ]),
        Spec(id: "rust", extensions: ["rs": "rust"], rootMarkers: ["Cargo.toml"], launch: [.executable("rust-analyzer")]),
        Spec(
            id: "swift", extensions: ["swift": "swift"], rootMarkers: ["Package.swift", "buildServer.json", "compile_commands.json"],
            launch: [.xcrun("sourcekit-lsp")]),
        Spec(
            id: "c",
            extensions: [
                "c": "c", "h": "c", "cc": "cpp", "cpp": "cpp", "cxx": "cpp", "c++": "cpp", "hh": "cpp", "hpp": "cpp", "hxx": "cpp",
                "m": "objective-c", "mm": "objective-cpp",
            ],
            rootMarkers: ["compile_commands.json", "compile_flags.txt", ".clangd"],
            launch: [.executable("clangd"), .xcrun("clangd")]),
        Spec(
            id: "json", extensions: ["json": "json", "jsonc": "jsonc"],
            fileNames: ["tsconfig.json": "jsonc", "jsconfig.json": "jsonc", ".eslintrc.json": "jsonc"],
            launch: [
                .executable("vscode-json-language-server", ["--stdio"]),
                .zedNode("json-language-server/node_modules/vscode-langservers-extracted/bin/vscode-json-language-server", ["--stdio"]),
            ]),
        Spec(
            id: "yaml", extensions: ["yaml": "yaml", "yml": "yaml"],
            launch: [
                .executable("yaml-language-server", ["--stdio"]),
                .zedNode("yaml-language-server/node_modules/yaml-language-server/bin/yaml-language-server", ["--stdio"]),
            ]),
        Spec(
            id: "bash", extensions: ["sh": "shellscript", "bash": "shellscript", "zsh": "shellscript"],
            fileNames: [
                ".bashrc": "shellscript", ".bash_profile": "shellscript", ".zshrc": "shellscript", ".zprofile": "shellscript",
                ".profile": "shellscript",
            ],
            launch: [
                .executable("bash-language-server", ["start"]),
                .zedNode("bash-language-server/node_modules/bash-language-server/out/cli.js", ["start"]),
            ]),
        // PHP: Intelephense (npm i -g intelephense), else Phpactor — rooted at composer.json.
        Spec(
            id: "php", extensions: ["php": "php", "phtml": "php", "php4": "php", "php5": "php", "phps": "php", "inc": "php", "ctp": "php"],
            rootMarkers: ["composer.json"],
            launch: [.executable("intelephense", ["--stdio"]), .executable("phpactor", ["language-server"])]),
        // Terraform (analysis 4.14): rooted at the git top (no markers), a
        // linked worktree's own — one server a worktree. Its validate on
        // save off: Overterm's runs it, stripped (`TerraformFolder.validate`).
        // No credential in its environment nor in the terraform it runs, a
        // scratch HOME and CLI config (made before it starts,
        // `prepareLaunch`), no call home; `terraform.path` is added at
        // launch (`launchOptions`). `ignoreDirectoryNames`, not
        // `ignorePaths`: these are names, wherever they are; `ignorePaths`
        // takes whole paths.
        Spec(
            id: "terraform", extensions: ["tf": "terraform", "tfvars": "terraform-vars", "tofu": "opentofu"],
            launch: [.executable("terraform-ls", ["serve"]), .zedTerraformLS],
            initializationOptions: .object([
                "indexing": .object(["ignoreDirectoryNames": .array([.string(".terragrunt-cache"), .string("node_modules")])]),
                "experimentalFeatures": .object(["validateOnSave": .bool(false)]),
            ]),
            environmentAdded: terraformEnvironment.added, environmentRemoved: terraformEnvironment.removed),
    ]

    /// The spec whose files these are.
    package nonisolated static func spec(for url: URL) -> Spec? {
        let name = url.lastPathComponent
        let ext = url.pathExtension.lowercased()
        // A file name first: tsconfig.json is JSON with comments.
        if let spec = specs.first(where: { $0.fileNames[name] != nil }) { return spec }
        guard !ext.isEmpty else { return nil }
        return specs.first { $0.extensions[ext] != nil }
    }

    /// The LSP language id for didOpen: go, typescript, typescriptreact,
    /// javascript, javascriptreact, python, rust, swift, c, cpp, objective-c,
    /// objective-cpp, json, jsonc, yaml, shellscript. go.mod is "go.mod".
    package nonisolated static func languageID(for url: URL) -> String? {
        guard let spec = spec(for: url) else { return nil }
        return spec.fileNames[url.lastPathComponent] ?? spec.extensions[url.pathExtension.lowercased()]
    }

    /// The workspace a file belongs to: the nearest directory holding one of
    /// the language's markers, else the git checkout's top, else its folder.
    package nonisolated static func root(for url: URL, markers: [String], fileManager: FileManager = .default) -> URL {
        let folder = url.standardizedFileURL.deletingLastPathComponent()
        func nearest(_ names: [String]) -> URL? {
            var directory = folder
            // Bounded, and stopping at "/": the root's deletingLastPathComponent
            // is "/../", never "/" again — compared by path, the walk went on
            // up "/../../…" forever and took the machine's memory with it.
            for _ in 0..<256 {
                if names.contains(where: { fileManager.fileExists(atPath: directory.appendingPathComponent($0).path) }) { return directory }
                if directory.pathComponents.count <= 1 { return nil }
                directory = directory.deletingLastPathComponent().standardizedFileURL
            }
            return nil
        }
        return (markers.isEmpty ? nil : nearest(markers)) ?? nearest([".git"]) ?? folder
    }

    /// Replaces discovery entirely — the end-to-end tests hand in a fake
    /// server. An isolated run or a unit test without one finds nothing: it
    /// must never launch the user's real servers.
    package var discoveryOverride: ((Spec) -> LanguageServer.Command?)?
    /// Every server's diagnostics, on the main actor.
    package var onDiagnostics: ((URL, [LSP.Diagnostic]) -> Void)?

    /// Deaths (or failed starts) per spec before it is left alone for the
    /// rest of the run: the first restart is free, the next isn't made.
    package static let maxFailures = 2

    private let discovery: ServerDiscovery
    private let launchesRealServers: Bool
    private var servers: [String: LanguageServer] = [:]
    private var commands: [String: LanguageServer.Command?] = [:]
    private var failures: [String: Int] = [:]

    package init(discovery: ServerDiscovery = ServerDiscovery(), launchesRealServers: Bool = LanguageServers.mayLaunchRealServers) {
        self.discovery = discovery
        self.launchesRealServers = launchesRealServers
    }

    /// Not in an isolated run, nor inside a test process.
    package nonisolated static var mayLaunchRealServers: Bool {
        !AppEnvironment.isIsolated && NSClassFromString("XCTestCase") == nil
    }

    /// The running servers, for diagnostics (Tab Info) and tests.
    package var running: [LanguageServer] { Array(servers.values) }

    /// The server for this file, launched if it isn't yet — it may still be
    /// initializing; requests wait for that. nil when the language has none
    /// on this machine, or its server has failed for good. A server that
    /// died is restarted here, once per spec per run.
    package func server(for url: URL) -> LanguageServer? {
        guard let spec = Self.spec(for: url), failures[spec.id, default: 0] < Self.maxFailures else { return nil }
        let root = Self.root(for: url, markers: spec.rootMarkers)
        let key = "\(spec.id)\u{0}\(root.path)"
        if let server = servers[key] {
            switch server.state {
            case .starting, .running:
                return server
            case .dead, .idle, .stopped:
                // Asked first: one that has to wait hasn't failed again.
                guard Self.mayStart(spec, root: root) else { return nil }
                guard fail(spec) else {
                    servers[key] = nil
                    return nil
                }
                do {
                    Self.prepareLaunch(spec)
                    try server.restart()
                    return server
                } catch {
                    _ = fail(spec)
                    servers[key] = nil
                    return nil
                }
            }
        }
        guard let command = command(for: spec), Self.mayStart(spec, root: root) else { return nil }
        Self.prepareLaunch(spec)
        let server = LanguageServer(
            name: spec.id, command: command, root: root, initializationOptions: Self.launchOptions(spec, terraformPath: Self.terraformPath(spec)),
            environmentAdded: spec.environmentAdded, environmentRemoved: spec.environmentRemoved)
        server.onDiagnostics = { [weak self] url, diagnostics in self?.onDiagnostics?(url, diagnostics) }
        do {
            try server.start()
        } catch {
            _ = fail(spec)
            return nil
        }
        servers[key] = server
        return server
    }

    /// What a spec's server needs on disk before it starts: terraform-ls's
    /// scratch HOME and CLI config (`TerraformEnvironment.languageServerAdded`
    /// names them), made here, before the spawn — made later, the server
    /// and the terraform it runs would start with a HOME and a
    /// `TF_CLI_CONFIG_FILE` that don't exist. A folder and a small file,
    /// once a launch.
    package static func prepareLaunch(_ spec: Spec) {
        guard spec.id == "terraform" else { return }
        _ = try? TerraformGuards.prepareScratch(at: AppEnvironment.terraformScratchDirectory)
    }

    /// The terraform terraform-ls runs (analysis 4.14, 4.2): the one
    /// Overterm's own runs use, as far as it is known without waiting —
    /// `TerraformCLI.knownBinary`, warmed when a Terraform file opens.
    package static func terraformPath(_ spec: Spec) -> String? {
        guard spec.id == "terraform" else { return nil }
        return terraformKnownPath?()
    }

    /// terraform-ls's environment, Terraform's to say (`TerraformEnvironment`):
    /// no credential, the scratch HOME. Set at install (`OvertermFeatures`).
    package nonisolated static var terraformEnvironment: (added: [String: String], removed: [String]) {
        FeatureHooks.ensure()
        return terraformEnvironmentStorage
    }
    package nonisolated(unsafe) static var terraformEnvironmentStorage: (added: [String: String], removed: [String]) = ([:], [])
    /// `TerraformCLI.knownBinary`'s path, Terraform's to say.
    package nonisolated(unsafe) static var terraformKnownPathStorage: (@Sendable () -> String?)?
    package nonisolated static var terraformKnownPath: (@Sendable () -> String?)? {
        FeatureHooks.ensure()
        return terraformKnownPathStorage
    }

    /// Whether a spec's server may start for `root` now. terraform-ls runs
    /// the providers that are there, which can have come with the repository:
    /// Terraform's to say (`TerraformCarriedProviders`), which posts
    /// `languageServersMayStart` when its answer has changed.
    private static func mayStart(_ spec: Spec, root: URL) -> Bool {
        guard spec.id == "terraform" else { return true }
        FeatureHooks.ensure()
        return terraformMayStartStorage?(root) ?? true
    }
    package nonisolated(unsafe) static var terraformMayStartStorage: (@MainActor (URL) -> Bool)?

    /// The spec's `initializationOptions`, with `terraform.path` for
    /// terraform-ls when there is one: without it, the server finds
    /// terraform on its own PATH, which needn't be the one Overterm chose.
    package nonisolated static func launchOptions(_ spec: Spec, terraformPath: String?) -> JSONValue? {
        guard spec.id == "terraform", let terraformPath, case .object(var options)? = spec.initializationOptions else {
            return spec.initializationOptions
        }
        options["terraform"] = .object(["path": .string(terraformPath)])
        return .object(options)
    }

    /// The server already running for this file, if any — never starts one.
    package func existingServer(for url: URL) -> LanguageServer? {
        guard let spec = Self.spec(for: url) else { return nil }
        return servers["\(spec.id)\u{0}\(Self.root(for: url, markers: spec.rootMarkers).path)"]
    }

    /// Counts a failure; whether one more try is allowed.
    private func fail(_ spec: Spec) -> Bool {
        failures[spec.id, default: 0] += 1
        return failures[spec.id, default: 0] < Self.maxFailures
    }

    /// How this spec's server is launched on this machine, looked up once.
    package func command(for spec: Spec) -> LanguageServer.Command? {
        if let discoveryOverride { return discoveryOverride(spec) }
        guard launchesRealServers else { return nil }
        if let known = commands[spec.id] { return known }
        let command = discovery.command(for: spec)
        commands[spec.id] = command
        return command
    }

    /// Ends a spec's server at a root at once, with no word to it: what it
    /// would do next is what it is stopped for. `languageServerStopped` tells
    /// the editors, for whom it is as if there had been none.
    package func stop(_ id: String, root: URL) {
        guard let server = servers.removeValue(forKey: "\(id)\u{0}\(root.path)") else { return }
        server.end()
        NotificationCenter.default.post(name: .languageServerStopped, object: server)
    }

    /// Ends every server (shutdown, exit, killed after 2 s), all at once.
    /// Blocks until they're gone or ~4.5 s have passed: for app termination.
    package func stopAll() {
        let all = Array(servers.values)
        servers = [:]
        let group = DispatchGroup()
        for server in all {
            DispatchQueue.global().async(group: group) { server.stop() }
        }
        _ = group.wait(timeout: .now() + 4.5)
    }
}

/// Finds a server's executable. A GUI app's PATH has no Homebrew, so the
/// usual install places are searched by hand; then Xcode's toolchain; then
/// what Zed downloaded for itself (`~/Library/Application Support/Zed`),
/// run with whatever node there is.
package struct ServerDiscovery: Sendable {
    package enum Candidate: Sendable, Hashable {
        /// A binary in one of `searchDirectories`.
        case executable(String, [String] = [])
        /// A binary in the Xcode toolchain (sourcekit-lsp, clangd).
        case xcrun(String, [String] = [])
        /// Zed's gopls: `languages/gopls/gopls_<version>_go_<version>`.
        case zedGopls
        /// Zed's terraform-ls, which its Terraform extension downloads:
        /// `extensions/work/terraform/terraform-ls-<version>/terraform-ls`,
        /// run as `terraform-ls serve`.
        case zedTerraformLS
        /// A script under Zed's `languages/`, run with node.
        case zedNode(String, [String])
    }

    package var home: URL
    /// Absolute executables by spec id, ahead of everything else — for a
    /// setting naming one.
    package var overrides: [String: LanguageServer.Command]
    package var searchDirectories: [URL]
    /// Xcode's toolchains, looked in before asking xcrun.
    package var toolchainDirectories: [URL]
    package var runsXcrun: Bool

    package init(
        home: URL = FileManager.default.homeDirectoryForCurrentUser, overrides: [String: LanguageServer.Command] = [:],
        searchDirectories: [URL]? = nil, toolchainDirectories: [URL]? = nil, runsXcrun: Bool = true
    ) {
        self.home = home
        self.overrides = overrides
        self.searchDirectories =
            searchDirectories
            ?? (["/opt/homebrew/bin", "/usr/local/bin"].map { URL(fileURLWithPath: $0) }
                + ["go/bin", ".cargo/bin", ".local/bin"].map { home.appendingPathComponent($0) }
                + [URL(fileURLWithPath: "/usr/bin")])
        self.toolchainDirectories =
            toolchainDirectories
            ?? [
                "/Applications/Xcode.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/bin",
                "/Library/Developer/CommandLineTools/usr/bin",
            ].map { URL(fileURLWithPath: $0) }
        self.runsXcrun = runsXcrun
    }

    package var zedDirectory: URL { home.appendingPathComponent("Library/Application Support/Zed") }

    package func command(for spec: LanguageServers.Spec) -> LanguageServer.Command? {
        if let command = overrides[spec.id] { return command }
        for candidate in spec.launch {
            if let command = command(for: candidate) { return command }
        }
        return nil
    }

    /// The search directories on the server's PATH as well: gopls runs `go`,
    /// rust-analyzer `cargo`, and a node script `#!/usr/bin/env node`.
    package var environment: [String: String] {
        let path = ProcessInfo.processInfo.environment["PATH"] ?? "/usr/bin:/bin:/usr/sbin:/sbin"
        return ["PATH": (searchDirectories.map(\.path) + [path]).joined(separator: ":")]
    }

    package func command(for candidate: Candidate) -> LanguageServer.Command? {
        switch candidate {
        case .executable(let name, let arguments):
            guard let executable = find(name) else { return nil }
            return LanguageServer.Command(executable: executable, arguments: arguments, environment: environment)
        case .xcrun(let name, let arguments):
            guard let executable = toolchain(name) else { return nil }
            return LanguageServer.Command(executable: executable, arguments: arguments, environment: environment)
        case .zedGopls:
            guard let executable = zedGopls() else { return nil }
            return LanguageServer.Command(executable: executable, environment: environment)
        case .zedTerraformLS:
            guard let executable = zedTerraformLS() else { return nil }
            return LanguageServer.Command(executable: executable, arguments: ["serve"], environment: environment)
        case .zedNode(let script, let arguments):
            let script = zedDirectory.appendingPathComponent("languages").appendingPathComponent(script)
            guard FileManager.default.fileExists(atPath: script.path), let node = node() else { return nil }
            return LanguageServer.Command(executable: node, arguments: [script.path] + arguments, environment: environment)
        }
    }

    /// The first executable of that name in the search directories. A rustup
    /// proxy for a component that isn't installed only prints an error, so
    /// rust-analyzer in ~/.cargo/bin counts only if a toolchain has it.
    package func find(_ name: String) -> URL? {
        for directory in searchDirectories {
            let url = directory.appendingPathComponent(name)
            guard FileManager.default.isExecutableFile(atPath: url.path) else { continue }
            if name == "rust-analyzer", url.resolvingSymlinksInPath().lastPathComponent == "rustup", !rustupHasRustAnalyzer() { continue }
            return url
        }
        return nil
    }

    private func rustupHasRustAnalyzer() -> Bool {
        let toolchains = home.appendingPathComponent(".rustup/toolchains")
        let names = (try? FileManager.default.contentsOfDirectory(atPath: toolchains.path)) ?? []
        return names.contains { FileManager.default.isExecutableFile(atPath: toolchains.appendingPathComponent("\($0)/bin/rust-analyzer").path) }
    }

    /// In Xcode's (or the Command Line Tools') toolchain, else `xcrun --find`
    /// for another selected Xcode. xcrun only runs when developer tools are
    /// there at all — without them it offers to install them, in a dialog.
    package func toolchain(_ name: String) -> URL? {
        for directory in toolchainDirectories {
            let url = directory.appendingPathComponent(name)
            if FileManager.default.isExecutableFile(atPath: url.path) { return url }
        }
        guard runsXcrun,
            FileManager.default.fileExists(atPath: "/Library/Developer/CommandLineTools")
                || FileManager.default.fileExists(atPath: "/Applications/Xcode.app")
        else { return nil }
        let output = try? Git.runBlocking(
            URL(fileURLWithPath: "/usr/bin/xcrun"), ["--find", name], in: home, success: [0], timeout: 5)
        let path = output?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return !path.isEmpty && FileManager.default.isExecutableFile(atPath: path) ? URL(fileURLWithPath: path) : nil
    }

    /// Zed keeps gopls as `languages/gopls/gopls_<gopls>_go_<go>` — the
    /// binary itself (a directory holding `gopls` is taken too). The newest.
    package func zedGopls() -> URL? {
        let directory = zedDirectory.appendingPathComponent("languages/gopls")
        let names = (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []
        for name in names.filter({ $0.hasPrefix("gopls_") }).sorted(by: { $0.compare($1, options: .numeric) == .orderedDescending }) {
            let url = directory.appendingPathComponent(name)
            var isDirectory: ObjCBool = false
            guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory) else { continue }
            let binary = isDirectory.boolValue ? url.appendingPathComponent("gopls") : url
            if FileManager.default.isExecutableFile(atPath: binary.path) { return binary }
        }
        let gobin = directory.appendingPathComponent("gobin/gopls")
        return FileManager.default.isExecutableFile(atPath: gobin.path) ? gobin : nil
    }

    /// The newest terraform-ls Zed's Terraform extension keeps
    /// (`terraform-ls-0.36.4`, or the release tag's `terraform-ls-v0.36.4`).
    package func zedTerraformLS() -> URL? {
        let directory = zedDirectory.appendingPathComponent("extensions/work/terraform")
        let names = (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []
        func version(_ name: String) -> String {
            let rest = name.dropFirst("terraform-ls-".count)
            return String(rest.hasPrefix("v") ? rest.dropFirst() : rest)
        }
        let versions = names.filter { $0.hasPrefix("terraform-ls-") }
            .sorted { version($0).compare(version($1), options: .numeric) == .orderedDescending }
        for name in versions {
            let binary = directory.appendingPathComponent("\(name)/terraform-ls")
            if FileManager.default.isExecutableFile(atPath: binary.path) { return binary }
        }
        return nil
    }

    /// node from the search directories, else the one Zed downloaded
    /// (`node/node-v<version>-darwin-<arch>/bin/node`).
    package func node() -> URL? {
        if let node = find("node") { return node }
        let directory = zedDirectory.appendingPathComponent("node")
        let names = (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []
        for name in names.filter({ $0.hasPrefix("node-") }).sorted(by: { $0.compare($1, options: .numeric) == .orderedDescending }) {
            let node = directory.appendingPathComponent("\(name)/bin/node")
            if FileManager.default.isExecutableFile(atPath: node.path) { return node }
        }
        return nil
    }
}
