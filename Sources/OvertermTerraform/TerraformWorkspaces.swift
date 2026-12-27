import Foundation

/// The workspace chip's list and Select (analysis 4.9, 6.2): `workspace
/// list` (a remote backend's cached by identity in the registry) and
/// `workspace select <name>`, both with `TF_WORKSPACE` removed — `select`
/// refuses an unknown name and never creates one (no `-or-create`). Select
/// writes the checkout's `.terraform/environment`, which every terminal in
/// that root then follows: the menu says so.
package enum TerraformWorkspaces {
    package enum Answer: Sendable, Equatable {
        case names([String])
        case failed(String)
    }

    /// A local backend's: `default` and `terraform.tfstate.d`'s folders;
    /// any other's: `workspace list`. Blocking: a GCD thread's.
    /// `binary`: a test's.
    package static func list(root: URL, checkout: URL, settingPath: String, hasVersionFile: Bool, binary given: URL? = nil) -> Answer {
        let facts = TerraformRootFacts.read(root: root, checkout: checkout)
        if facts.backend.type == "local" { return .names((["default"] + facts.localWorkspaces).reduce(into: []) { if !$0.contains($1) { $0.append($1) } }) }
        guard let binary = given ?? TerraformCLI.binary(forRoot: root, settingPath: settingPath, hasVersionFile: hasVersionFile) else {
            return .failed("No terraform found.")
        }
        guard let base = try? AppEnvironment.terraformBaseEnvironment(), let scratch = try? TerraformGuards.prepareScratch(at: AppEnvironment.terraformScratchDirectory)
        else { return .failed("The environment for terraform couldn't be read.") }
        let environment = TerraformEnvironment.build(base: base, purpose: .run(workspace: nil, pluginCache: nil), root: root, scratch: scratch)
        guard let result = try? TerraformRun.runBlocking(binary, TerraformCommands.workspaceList, in: root, environment: environment, input: nil, timeout: 60)
        else { return .failed("terraform workspace list couldn't start.") }
        guard result.status == 0 else { return .failed(TerraformEditorModel.firstError(result.stderr) ?? "terraform workspace list failed (exit \(result.status)).") }
        return .names(TerraformWorkspaceCheck.parseList(String(decoding: result.stdout, as: UTF8.self)))
    }

    /// `workspace select <name>`: nil when done, else why not. Blocking.
    package static func select(_ name: String, root: URL, settingPath: String, hasVersionFile: Bool) -> String? {
        guard let arguments = TerraformCommands.workspaceSelect(name) else { return "“\(name)” isn't a workspace's name." }
        guard let binary = TerraformCLI.binary(forRoot: root, settingPath: settingPath, hasVersionFile: hasVersionFile) else { return "No terraform found." }
        guard let base = try? AppEnvironment.terraformBaseEnvironment(), let scratch = try? TerraformGuards.prepareScratch(at: AppEnvironment.terraformScratchDirectory)
        else { return "The environment for terraform couldn't be read." }
        let environment = TerraformEnvironment.build(base: base, purpose: .run(workspace: nil, pluginCache: nil), root: root, scratch: scratch)
        guard let result = try? TerraformRun.runBlocking(binary, arguments, in: root, environment: environment, input: nil, timeout: 60) else {
            return "terraform workspace select couldn't start."
        }
        return result.status == 0 ? nil : TerraformEditorModel.firstError(result.stderr) ?? "terraform workspace select failed (exit \(result.status))."
    }
}

/// The chip's list (TF-U12): a remote backend's last `workspace list`
/// shown at once from the registry — the same list a run checks its
/// workspace against — with Read Again; read only when none was, the chip
/// saying so meanwhile. A local backend's folders are read each time:
/// they cost nothing.
extension TerraformWorkspaces {
    /// Whose list is kept: any backend but the local one.
    package static func remembers(_ backend: TerraformConfigFacts.Backend) -> Bool { backend.type != "local" }

    /// The registry's key for a root's list: its default workspace's state.
    package static func listKey(backend: TerraformConfigFacts.Backend, root: URL) -> String {
        TerraformStateIdentity.of(backend: backend, workspace: "default", root: root)?.description ?? root.path
    }

    /// The list read before, when it is kept.
    @MainActor
    package static func remembered(_ card: TerraformRootCard, registry: TerraformRunRegistry = .shared) -> [String]? {
        guard remembers(card.facts.backend) else { return nil }
        return registry.workspaceLists[listKey(backend: card.facts.backend, root: card.folder)]
    }

    /// Reads the list off the main thread and keeps a remote one.
    @MainActor
    package static func read(
        _ card: TerraformRootCard, checkout: URL, registry: TerraformRunRegistry = .shared, settingPath: String, binary: URL? = nil
    ) async -> Answer {
        let root = card.folder
        let hasVersionFile = card.facts.hasVersionFile
        let answer = await withCheckedContinuation { (continuation: CheckedContinuation<Answer, Never>) in
            let job: @Sendable () -> Void = {
                continuation.resume(returning: list(root: root, checkout: checkout, settingPath: settingPath, hasVersionFile: hasVersionFile, binary: binary))
            }
            DispatchQueue.global(qos: .userInitiated).async(execute: job)
        }
        if case .names(let names) = answer, remembers(card.facts.backend) {
            registry.workspaceLists[listKey(backend: card.facts.backend, root: root)] = names
        }
        return answer
    }

    /// What the chip's menu holds, in order.
    package enum MenuEntry: Equatable, Sendable {
        case note(String)
        case separator
        case workspace(String, current: Bool)
        case readAgain
    }

    package static func menu(names: [String], current: String, rootName: String, remembered: Bool) -> [MenuEntry] {
        var entries: [MenuEntry] = [.note("Select writes \(rootName)/.terraform/environment: every terminal there follows it"), .separator]
        entries += names.map { .workspace($0, current: $0 == current) }
        if !names.contains(current) { entries.insert(.note("\(current) isn't in the list"), at: 1) }
        if remembered { entries += [.separator, .readAgain] }
        return entries
    }
}

extension TerraformRunRisks {
    /// The base branch's side of a root (5.4, 5.5): its `.tf` files and
    /// lock file at `base` (the diff's merge base, else `HEAD`), read with
    /// `git show`, bounded. Nil when the root isn't there.
    package static func readBase(checkout: URL, rootPath: String, base: String) async -> Base? {
        let prefix = rootPath.isEmpty ? "" : rootPath + "/"
        guard let listed = try? await Git.run(["ls-tree", "-z", "--name-only", base, "--", prefix.isEmpty ? "." : prefix], in: checkout) else { return nil }
        let names = listed.split(separator: "\0").map(String.init).filter { ($0 as NSString).deletingLastPathComponent == rootPath }
        var files: [(name: String, text: String)] = []
        var lock: [TerraformLockFile.Provider]?
        for path in names.prefix(TerraformRootGuess.maxFilesPerFolder) {
            let name = (path as NSString).lastPathComponent
            // OpenTofu's .tofu too, as the panel reads a root (`isConfigFile`).
            guard name.hasSuffix(".tf") || name.hasSuffix(".tofu") || name == ".terraform.lock.hcl" else { continue }
            guard let text = try? await Git.run(["show", "\(base):\(path)"], in: checkout), text.utf8.count <= TerraformRootGuess.maxBytesPerFile else { continue }
            if name == ".terraform.lock.hcl" { lock = TerraformLockFile.providers(in: text) } else { files.append((name, text)) }
        }
        guard !files.isEmpty || lock != nil else { return nil }
        return Base(config: TerraformConfigFacts.read(files), lockProviders: lock)
    }
}
