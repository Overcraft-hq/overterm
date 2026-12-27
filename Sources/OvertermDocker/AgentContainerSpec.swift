import CryptoKit
import Foundation

/// An agent's container for one worktree, as Overterm makes it
/// (docs/architecture.md, Agent containers; the design is the container
/// analysis, Sections 5–6, and docs/design/sandbox/container-spikes.md):
/// the `docker create` request and the `docker run` line that says the
/// same. Pure: what the folders hold comes in `Checkout`, read by
/// `AgentContainers.checkout(of:)`.
///
/// - **Mounts at their host paths**, so the worktree's `gitdir:` line,
///   Claude's transcript folder's name and every path in an error read
///   the same on both sides: the worktree and the repository's common git
///   folder writable; over the common folder `config`, `hooks/` and
///   `info/` read-only (what git would run on the host: `core.fsmonitor`,
///   a hook); over the worktree its `.git` file, and in its own git folder
///   `commondir`, `gitdir` and `config.worktree`, read-only too — each
///   says where git finds a config, and the agent pointing one at a config
///   of its own would be the same escape. The other worktrees' git
///   folders and the submodules' are read-only whole.
/// - **Never** a credential, the home folder, `~/.ssh` and the like, or
///   the Docker socket (`refusal`): the environment is a closed set
///   (`environmentNames`), every mount one of the above.
/// - `--user 1000:1000` (the image's `agent`, no sudo), `--init`, a process
///   that waits (`sleep infinity`): the agent and every shell come in by
///   `exec`. No capabilities, no new privileges, the limits of `Limits`.
/// - Its network (`AgentContainerNetwork`): open is Docker's default
///   bridge, ports published at creation on 127.0.0.1 (`ports`), each at
///   the same number on the Mac — the task's port block, so `$PORT` inside
///   is `localhost:$PORT` outside. Internet only and allowed hosts put it
///   on an internal network of its own (`internalNetwork`) with the proxy
///   variables naming the egress (`AgentEgressSpec`), which publishes and
///   forwards the ports instead: publishing does nothing on an internal
///   network (spike 6).
/// - Claude Code's own folder on a named volume (`claudeVolume`, one per
///   repository): its sign-in, settings and transcripts outlive the
///   container, so `/login` is done once a repository — never a copy of
///   this Mac's `~/.claude` or its keychain item.
package struct AgentContainerSpec: Equatable, Sendable {
    /// What git says of the worktree, and what is there — read, never
    /// guessed (`AgentContainers.checkout(of:)`). Real paths.
    package struct Checkout: Equatable, Sendable {
        /// The worktree's top (`--show-toplevel`).
        package var worktree: String
        /// Its own git folder (`--git-dir`): `<common>/worktrees/<name>` for
        /// a linked worktree, the common folder itself for the main one.
        package var gitDir: String
        /// The repository's (`--git-common-dir`).
        package var commonDir: String
        /// `<common>/worktrees` is there: the other worktrees' folders.
        package var hasWorktreesFolder = false
        /// `<common>/modules` is there: the submodules' git folders.
        package var hasModulesFolder = false

        package init(worktree: String, gitDir: String, commonDir: String, hasWorktreesFolder: Bool = false, hasModulesFolder: Bool = false) {
            self.worktree = worktree
            self.gitDir = gitDir
            self.commonDir = commonDir
            self.hasWorktreesFolder = hasWorktreesFolder
            self.hasModulesFolder = hasModulesFolder
        }

        /// A linked worktree: its `.git` is a file naming its git folder.
        package var isLinked: Bool { gitDir != commonDir }

        /// The main checkout: the common folder's parent when it is a
        /// `.git`, else the common folder (a bare repository's).
        package var repository: String {
            commonDir.hasSuffix("/.git") ? String(commonDir.dropLast(5)) : commonDir
        }
    }

    /// Who the agent commits as: the host's `user.name` and `user.email`,
    /// passed as git's variables — the container's git can't write config.
    package struct Identity: Equatable, Sendable {
        package var name: String
        package var email: String

        package init(name: String, email: String) {
            self.name = name
            self.email = email
        }
    }

    /// What one agent's container may take of Docker's VM, so no one agent
    /// takes all of it.
    package struct Limits: Equatable, Sendable {
        package var memory: Int
        package var cpus: Double
        package var pids: Int

        package init(memory: Int, cpus: Double, pids: Int) {
            self.memory = memory
            self.cpus = cpus
            self.pids = pids
        }

        /// Half the VM, at most 4 GiB and 4 CPUs; 2 GiB and 2 CPUs when the
        /// engine didn't say.
        package static func defaults(engineCPUs: Int?, engineMemory: Int?) -> Limits {
            let memory = engineMemory.map { max(1 << 30, min(4 << 30, $0 / 2)) } ?? 2 << 30
            let cpus = engineCPUs.map { Double(max(1, min(4, $0 / 2))) } ?? 2
            return Limits(memory: memory, cpus: cpus, pids: 2048)
        }
    }

    package struct Mount: Equatable, Sendable {
        package var source: String
        package var target: String
        package var readOnly: Bool

        package init(_ path: String, readOnly: Bool) {
            source = path
            target = path
            self.readOnly = readOnly
        }

        package init(source: String, target: String, readOnly: Bool) {
            self.source = source
            self.target = target
            self.readOnly = readOnly
        }
    }

    package var name: String
    package var image: String
    package var checkout: Checkout
    /// What the container is for: the task's branch, as its label says.
    package var task: String
    package var identity: Identity?
    /// The container's own MCP folder on the host
    /// (`…/agent-containers/<name>/mcp`), mounted read-only: only its own
    /// panes' config files (the token stays in each exec's environment).
    package var mcpFolder: String?
    package var limits: Limits
    /// Container ports published on 127.0.0.1 at the same number on the
    /// Mac (the task's port block): a server on `$PORT` inside is
    /// `localhost:$PORT` here.
    package var ports: [Int]
    /// The named volume Claude Code's folder is on (`claudeVolumeName`),
    /// mounted at `claudeHome` with `CLAUDE_CONFIG_DIR` naming it; nil
    /// for none (the agent's sign-in goes with the container).
    package var claudeVolume: String?
    /// Codex's folder's volume (`codexVolumeName`), mounted at `codexHome`
    /// with `CODEX_HOME` naming it; nil for none.
    package var codexVolume: String?
    /// Who made it: this app's support folder, hashed (`AgentContainers.owner`).
    /// The launch sweep removes only containers carrying its own.
    package var owner: String?
    package var network: AgentContainerNetwork
    /// The user's home, for the checks: nothing of it is mounted but the
    /// worktree and the repository.
    package var home: String

    package init(
        name: String, image: String, checkout: Checkout, task: String, identity: Identity? = nil, mcpFolder: String? = nil,
        limits: Limits = .defaults(engineCPUs: nil, engineMemory: nil), ports: [Int] = [], network: AgentContainerNetwork = .open,
        claudeVolume: String? = nil, codexVolume: String? = nil, owner: String? = nil, home: String = NSHomeDirectory()
    ) {
        self.name = name
        self.image = image
        self.checkout = checkout
        self.task = task
        self.identity = identity
        self.mcpFolder = mcpFolder
        self.limits = limits
        self.ports = ports
        self.network = network
        self.claudeVolume = claudeVolume
        self.codexVolume = codexVolume
        self.owner = owner
        self.home = home
    }

    // MARK: Fixed

    /// The image's `agent`: never root.
    package static let user = "1000:1000"
    package static let agentHome = "/home/agent"
    /// Where the MCP folder is inside.
    package static let mcpMount = "/home/agent/.overterm/mcp"
    /// What runs as the container's process: nothing, waiting.
    package static let command = ["sleep", "infinity"]
    /// The labels' keys: Docker's page and the records find the container
    /// by them, as Compose's labels find a project's.
    package static let label = "overterm.agent-container"
    package static let worktreeLabel = "overterm.worktree"
    package static let repositoryLabel = "overterm.repository"
    package static let imageLabel = "overterm.image"
    package static let taskLabel = "overterm.task"
    /// Whose it is: `AgentContainers.owner`, this app's support folder.
    package static let ownerLabel = "overterm.owner"
    /// A Claude identity volume's label (`claudeVolume`).
    package static let identityLabel = "overterm.agent-identity"

    /// Where Claude Code's folder is inside: the volume's mount, and
    /// `CLAUDE_CONFIG_DIR` — so its `.claude.json` (onboarding, settings)
    /// is in the volume too, not beside it in the home folder.
    package static let claudeHome = "/home/agent/.claude"
    package static let claudeConfigVariable = "CLAUDE_CONFIG_DIR"

    /// Where Codex's folder is inside: its volume's mount, and `CODEX_HOME`.
    package static let codexHome = "/home/agent/.codex"
    package static let codexHomeVariable = "CODEX_HOME"

    /// A repository's Codex identity volume: `overterm-codex-<name>-<hash>`,
    /// as `claudeVolumeName`.
    package static func codexVolumeName(repository: String) -> String {
        identityVolumeName("overterm-codex-", repository: repository)
    }

    /// The internal network a policy container is on: its own, by its name.
    package static func internalNetwork(of name: String) -> String { name + "-net" }

    /// A repository's Claude identity volume: `overterm-claude-<name>-<hash>`,
    /// the hash of its path, so two repositories of one name are two
    /// volumes. Per repository, not per app: an agent in one project
    /// never reads another's transcripts; one `/login` a repository.
    package static func claudeVolumeName(repository: String) -> String {
        identityVolumeName("overterm-claude-", repository: repository)
    }

    private static func identityVolumeName(_ prefix: String, repository: String) -> String {
        let digest = SHA256.hash(data: Data(repository.utf8)).prefix(4).map { String(format: "%02x", $0) }.joined()
        let base = String((prefix + slug(URL(fileURLWithPath: repository).lastPathComponent)).prefix(50))
        return (base.hasSuffix("-") ? String(base.dropLast()) : base) + "-" + digest
    }

    /// Every variable the container is made with; nothing else is ever
    /// set at create — not a token, a key or an agent's socket.
    package static let environmentNames: Set<String> = Set([
        "HOME", "TERM", "TERM_PROGRAM", "COLORTERM", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
    ]).union(AgentContainerEgress.environmentNames)

    /// Folders of the home that are never mounted, whole or in part.
    package static let neverMounted = [".ssh", ".aws", ".kube", ".config/gh", ".docker", ".gnupg", ".netrc", ".claude", ".codex", "Library/Keychains"]

    // MARK: Made

    /// In the order Docker mounts them (a folder before what is mounted
    /// over it).
    package var mounts: [Mount] {
        let common = checkout.commonDir
        var mounts = [Mount(checkout.worktree, readOnly: false)]
        if !Self.inside(common, checkout.worktree) { mounts.append(Mount(common, readOnly: false)) }
        mounts += ["config", "hooks", "info"].map { Mount(common + "/" + $0, readOnly: true) }
        if checkout.hasWorktreesFolder { mounts.append(Mount(common + "/worktrees", readOnly: true)) }
        if checkout.hasModulesFolder { mounts.append(Mount(common + "/modules", readOnly: true)) }
        if checkout.isLinked {
            // Its own folder writable again over the read-only `worktrees`:
            // its index, HEAD and logs are here.
            mounts.append(Mount(checkout.gitDir, readOnly: false))
            mounts += ["commondir", "gitdir"].map { Mount(checkout.gitDir + "/" + $0, readOnly: true) }
            mounts.append(Mount(checkout.worktree + "/.git", readOnly: true))
        }
        mounts.append(Mount(checkout.gitDir + "/config.worktree", readOnly: true))
        if let mcpFolder { mounts.append(Mount(source: mcpFolder, target: Self.mcpMount, readOnly: true)) }
        return mounts
    }

    /// `KEY=value`, the closed set of `environmentNames`.
    package var environment: [String] {
        var env = ["HOME=\(Self.agentHome)", "TERM=xterm-256color", "TERM_PROGRAM=ghostty", "COLORTERM=truecolor"]
        if claudeVolume != nil { env.append("\(Self.claudeConfigVariable)=\(Self.claudeHome)") }
        if codexVolume != nil { env.append("\(Self.codexHomeVariable)=\(Self.codexHome)") }
        if network.isPolicy { env += AgentContainerEgress.environment }
        if let identity, !identity.name.isEmpty, !identity.email.isEmpty {
            env += [
                "GIT_AUTHOR_NAME=\(identity.name)", "GIT_AUTHOR_EMAIL=\(identity.email)", "GIT_COMMITTER_NAME=\(identity.name)",
                "GIT_COMMITTER_EMAIL=\(identity.email)",
            ]
        }
        return env
    }

    package var labels: [String: String] {
        var labels = [
            Self.label: "1", Self.worktreeLabel: checkout.worktree, Self.repositoryLabel: checkout.repository, Self.imageLabel: image,
            Self.taskLabel: task,
        ]
        if let owner { labels[Self.ownerLabel] = owner }
        return labels
    }

    /// The identity volume's labels, set by the engine as it makes it.
    package var volumeLabels: [String: String] {
        [Self.identityLabel: "1", Self.repositoryLabel: checkout.repository]
    }

    /// Why this container mustn't be made, or nil.
    package var refusal: String? {
        if !Self.isName(name) { return "“\(name)” isn't a container name Docker takes." }
        if image.trimmingCharacters(in: .whitespaces).isEmpty || image.hasPrefix("-") { return "No image to make it from." }
        for volume in [claudeVolume, codexVolume].compactMap({ $0 }) where !Self.isName(volume) {
            return "“\(volume)” isn't a volume name Docker takes."
        }
        if let bad = ports.first(where: { !(1...65535).contains($0) }) { return "\(bad) isn't a port." }
        let paths = [checkout.worktree, checkout.gitDir, checkout.commonDir] + (mcpFolder.map { [$0] } ?? [])
        for path in paths where !Self.isPlain(path) { return "“\(path)” isn't a plain absolute path." }
        if !Self.inside(checkout.gitDir, checkout.commonDir) { return "The worktree's git folder isn't in its repository's." }
        let home = Self.trimmed(home)
        for mount in mounts {
            let source = mount.source
            if Self.inside(home, source) { return "It would mount \(source), which holds the home folder." }
            if let folder = Self.neverMounted.first(where: { Self.inside(source, home + "/" + $0) || Self.inside(home + "/" + $0, source) }) {
                return "It would mount \(source), which touches ~/\(folder)."
            }
            if source.contains("docker.sock") || Self.inside(source, "/var/run") || Self.inside(source, "/private/var/run") || Self.inside(source, "/run") {
                return "It would mount \(source): never the Docker socket."
            }
        }
        if let bad = environment.first(where: { entry in !Self.environmentNames.contains(String(entry.prefix { $0 != "=" })) }) {
            return "It would set \(bad.prefix { $0 != "=" }), which a container is never made with."
        }
        return nil
    }

    /// `POST /containers/create`'s body (`?name=` is `name`). Throws the
    /// refusal.
    package func createBody() throws -> Data {
        if let refusal { throw AgentContainerError(refusal) }
        var exposed: [String: [String: String]] = [:]
        var bindings: [String: [[String: String]]] = [:]
        // Behind the egress, which publishes them: here they would do nothing.
        for port in network.isPolicy ? [] : ports {
            exposed["\(port)/tcp"] = [:]
            bindings["\(port)/tcp"] = [["HostIp": "127.0.0.1", "HostPort": String(port)]]
        }
        var mounted: [[String: Any]] = mounts.map { ["Type": "bind", "Source": $0.source, "Target": $0.target, "ReadOnly": $0.readOnly] }
        for (volume, target) in identityVolumes {
            mounted.append(["Type": "volume", "Source": volume, "Target": target, "ReadOnly": false, "VolumeOptions": ["Labels": volumeLabels]])
        }
        let host: [String: Any] = [
            "Init": true,
            "Mounts": mounted,
            "Memory": limits.memory, "MemorySwap": limits.memory, "NanoCpus": Int(limits.cpus * 1_000_000_000), "PidsLimit": limits.pids,
            "CapDrop": ["ALL"], "SecurityOpt": ["no-new-privileges"], "PortBindings": bindings, "NetworkMode": networkMode,
            "RestartPolicy": ["Name": "no"],
        ]
        let body: [String: Any] = [
            "Image": image, "Cmd": Self.command, "User": Self.user, "WorkingDir": checkout.worktree, "Env": environment, "Labels": labels,
            "ExposedPorts": exposed, "Tty": false, "HostConfig": host,
        ]
        return try JSONSerialization.data(withJSONObject: body, options: [.sortedKeys])
    }

    /// Docker's default bridge, or the container's own internal network.
    package var networkMode: String { network.isPolicy ? Self.internalNetwork(of: name) : "bridge" }

    /// Each identity volume with where it is mounted.
    private var identityVolumes: [(String, String)] {
        [claudeVolume.map { ($0, Self.claudeHome) }, codexVolume.map { ($0, Self.codexHome) }].compactMap { $0 }
    }

    /// Copy as `docker run`: the same container, each word quoted for zsh.
    package func line() -> String {
        var words = ["docker", "run", "-d", "--name", name, "--init", "--user", Self.user, "--workdir", checkout.worktree]
        words += ["--cap-drop", "ALL", "--security-opt", "no-new-privileges"]
        words += ["--memory", Self.bytes(limits.memory), "--memory-swap", Self.bytes(limits.memory)]
        words += ["--cpus", Self.number(limits.cpus), "--pids-limit", String(limits.pids)]
        for key in labels.keys.sorted() { words += ["--label", "\(key)=\(labels[key] ?? "")"] }
        for entry in environment { words += ["-e", entry] }
        for mount in mounts {
            var fields = ["type=bind", "source=\(mount.source)", "target=\(mount.target)"]
            if mount.readOnly { fields.append("readonly") }
            words += ["--mount", fields.map(Self.csvField).joined(separator: ",")]
        }
        for (volume, target) in identityVolumes {
            var fields = ["type=volume", "source=\(volume)", "target=\(target)"]
            fields += volumeLabels.keys.sorted().map { "volume-label=\($0)=\(volumeLabels[$0] ?? "")" }
            words += ["--mount", fields.map(Self.csvField).joined(separator: ",")]
        }
        if network.isPolicy {
            words += ["--network", Self.internalNetwork(of: name)]
        } else {
            for port in ports { words += ["-p", "127.0.0.1:\(port):\(port)"] }
        }
        words.append(image)
        words += Self.command
        return words.map(Self.quote).joined(separator: " ")
    }

    // MARK: Per pane (the seams the tab's exec takes)

    /// What a pane's `docker exec` adds: `docker exec` carries none of the
    /// terminal's variables, and Claude sends its attention signals only
    /// to a terminal that says it is Ghostty. The pane's MCP config is its
    /// own file in the container's folder; its token goes the same way, by
    /// name, never in the file or on the line.
    /// `bridge` (`AgentContainerNetwork.bridge`): the pane's MCP URL too,
    /// for an agent that takes the bridge by URL (Codex).
    package static func execEnvironment(paneTag: String, bridge: String? = nil) -> [String] {
        var env = ["TERM=xterm-256color", "TERM_PROGRAM=ghostty", "COLORTERM=truecolor", "OVERTERM_MCP_CONFIG=\(mcpMount)/\(paneTag).json"]
        if let bridge { env.append("OVERTERM_MCP_URL=\(bridge)/mcp/\(paneTag)") }
        return env
    }

    /// The pane's tag as its host shell knows it (`OVERTERM_TAB_ID`, in
    /// every pane's environment): the line names it, so the same line is
    /// right in any pane and no tag is typed.
    package static let paneTagReference = "$OVERTERM_TAB_ID"

    /// What a container pane's host shell runs: `docker exec -it` into
    /// `container`, in `worktree`, with `execEnvironment` — the pane's MCP
    /// config by its tag, the bridge's token passed by name only (`-e
    /// NAME`: Docker's CLI takes the value from the shell's environment,
    /// so it is never on the line) — then a login bash. `script` (the
    /// setup command and the agent's launch) runs first in that bash's
    /// place, single-quoted whole so this Mac's shell expands nothing of
    /// it, and a login shell follows it: the agent leaving leaves the
    /// person in the container. The exec ends 0 whenever the container was
    /// reached, and the pane's shell then exits with it (`&& exit`); a
    /// refusal of Docker's stays on screen. Each word quoted for zsh. Pure.
    package static func execLine(
        container: String, worktree: String, script: String? = nil, passing names: [String] = [], endpoint: DockerEndpoint? = nil,
        bridge: String? = nil
    ) -> String {
        var words = ["docker", "exec", "-it", "-w", quote(worktree)]
        for entry in execEnvironment(paneTag: paneTagReference, bridge: bridge) {
            // The one word this Mac's shell expands: the tag, in double quotes.
            words += ["-e", entry.contains(paneTagReference) ? "\"" + entry + "\"" : quote(entry)]
        }
        for name in names where isVariableName(name) { words += ["-e", name] }
        words.append(quote(container))
        let inner = [script?.trimmingCharacters(in: .whitespacesAndNewlines), "bash -l", "true"].compactMap { $0 }.filter { !$0.isEmpty }
        words += ["bash", "-lc", "'" + inner.joined(separator: "; ").replacingOccurrences(of: "'", with: #"'\''"#, options: .literal) + "'"]
        return DockerCommands.prefix(for: endpoint) + words.joined(separator: " ") + " && exit"
    }

    private static func isVariableName(_ name: String) -> Bool {
        guard let first = name.unicodeScalars.first, first.isASCII, CharacterSet.letters.contains(first) || first == "_" else { return false }
        return name.unicodeScalars.allSatisfy { $0.isASCII && (CharacterSet.alphanumerics.contains($0) || $0 == "_") }
    }

    /// The bridge from inside: its loopback port at Docker Desktop's name
    /// for the Mac (spike 1), or the egress's forward behind a policy.
    package static func bridgeURL(port: Int, paneTag: String, network: AgentContainerNetwork = .open) -> String {
        network.bridge(port: port) + "/mcp/\(paneTag)"
    }

    // MARK: Names

    /// `overterm-<repository>-<branch>`, as Docker takes a name — then
    /// `-2`, `-3`… past those `taken`.
    package static func containerName(repository: String, branch: String, taken: Set<String> = []) -> String {
        let base = String(("overterm-" + slug(URL(fileURLWithPath: repository).lastPathComponent) + "-" + slug(branch)).prefix(60))
        let trimmed = base.hasSuffix("-") ? String(base.dropLast()) : base
        guard taken.contains(trimmed) else { return trimmed }
        var n = 2
        while taken.contains("\(trimmed)-\(n)") { n += 1 }
        return "\(trimmed)-\(n)"
    }

    /// ASCII letters and digits, `.`, `_`; `-` for the rest, once.
    package static func slug(_ text: String) -> String {
        var result = ""
        for scalar in text.lowercased().unicodeScalars {
            let keep = scalar.isASCII && (CharacterSet.alphanumerics.contains(scalar) || scalar == "." || scalar == "_")
            if keep {
                result.unicodeScalars.append(scalar)
            } else if result.last != "-" {
                result.append("-")
            }
        }
        let cut = result.trimmingCharacters(in: CharacterSet(charactersIn: "-._"))
        return cut.isEmpty ? "x" : cut
    }

    /// Docker's rule: `[a-zA-Z0-9][a-zA-Z0-9_.-]+`.
    package static func isName(_ name: String) -> Bool {
        guard name.count >= 2, let first = name.unicodeScalars.first, first.isASCII, CharacterSet.alphanumerics.contains(first) else { return false }
        return name.unicodeScalars.allSatisfy { $0.isASCII && (CharacterSet.alphanumerics.contains($0) || "_.-".unicodeScalars.contains($0)) }
    }

    // MARK: Paths and words

    /// `path` is `folder` or inside it, by whole components.
    package static func inside(_ path: String, _ folder: String) -> Bool {
        let path = trimmed(path)
        let folder = trimmed(folder)
        return path == folder || folder == "/" || path.hasPrefix(folder + "/")
    }

    private static func trimmed(_ path: String) -> String {
        path.count > 1 && path.hasSuffix("/") ? String(path.dropLast()) : path
    }

    /// Absolute, no `.` or `..` part, no empty part, no control character,
    /// never `/` itself.
    private static func isPlain(_ path: String) -> Bool {
        guard path.hasPrefix("/"), path != "/", !path.contains("//") else { return false }
        if path.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) { return false }
        return !path.split(separator: "/").contains { $0 == "." || $0 == ".." }
    }

    /// A `--mount` field as the CLI's CSV reader takes it: quoted when it
    /// holds a comma or a quote.
    private static func csvField(_ field: String) -> String {
        guard field.unicodeScalars.contains(where: { $0 == "," || $0 == "\"" || $0 == "\n" || $0 == "\r" }) else { return field }
        return "\"" + field.replacingOccurrences(of: "\"", with: "\"\"", options: .literal) + "\""
    }

    /// For zsh: `DockerCommands.quote`, and a word starting `=` quoted too
    /// (zsh would expand it to a command's path).
    package static func quote(_ word: String) -> String {
        word.hasPrefix("=") ? "'" + word.replacingOccurrences(of: "'", with: #"'\''"#, options: .literal) + "'" : DockerCommands.quote(word)
    }

    /// `4g`, `512m`, else bytes.
    private static func bytes(_ count: Int) -> String {
        if count % (1 << 30) == 0 { return "\(count >> 30)g" }
        if count % (1 << 20) == 0 { return "\(count >> 20)m" }
        return String(count)
    }

    private static func number(_ value: Double) -> String {
        value == value.rounded() ? String(Int(value)) : String(value)
    }
}

/// Why an agent's container wasn't made: what Overterm checked, said.
package struct AgentContainerError: LocalizedError, Equatable, Sendable {
    package var message: String

    package init(_ message: String) { self.message = message }

    package var errorDescription: String? { message }
}
