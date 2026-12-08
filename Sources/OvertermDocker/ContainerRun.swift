import SwiftUI

/// A short look inside a running container (DOCK-N6) — `env | grep X`,
/// `ls /app` — run through the engine's exec, its bounded output under the
/// field, without a terminal tab. What wants a terminal (an editor, a
/// pager, a shell or a client with nothing to run) is sent to Open in a
/// Tab. Pure.
package enum ContainerRunLine {
    /// How much output is read, and for how long: a look, not a job.
    package static let limit = 256 << 10
    package static let timeout: Duration = .seconds(30)
    /// What the field keeps, newest first: memory only, never written.
    package static let historyLimit = 30

    /// The exec's argv: the line through the container's `sh`, so pipes
    /// and globs work as typed. Nil for a blank line.
    package static func command(_ line: String) -> [String]? {
        let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : ["sh", "-c", trimmed]
    }

    /// Why the line wants a terminal — its first program reads the
    /// keyboard or draws a screen — or nil when it can run here.
    package static func needsTerminal(_ line: String) -> String? {
        let words = line.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
        // `FOO=1 cmd`, `sudo cmd`, `exec cmd`: the program after them.
        guard let index = words.firstIndex(where: { !$0.contains("=") && !["sudo", "exec", "env", "nice"].contains($0) }) else { return nil }
        let program = (words[index] as NSString).lastPathComponent
        let rest = Array(words[(index + 1)...])
        if screens.contains(program) { return "\(program) draws a screen of its own." }
        if program == "tail" || program == "journalctl", rest.contains(where: { $0 == "-f" || $0 == "-F" || $0 == "--follow" }) {
            return "\(program) -f never ends on its own."
        }
        if shells.contains(program), !rest.contains(where: { $0 == "-c" || !$0.hasPrefix("-") }) { return "\(program) alone waits for typing." }
        if let flags = clients[program], !rest.contains(where: { word in flags.contains { word == $0 || word.hasPrefix($0 + "=") } }) {
            return "\(program) alone waits for typing."
        }
        // A script given, it runs it; alone, a prompt.
        if interpreters.contains(program), !rest.contains(where: { !$0.hasPrefix("-") || ["-c", "-m", "-e", "-p", "--eval", "--print", "--version", "-V", "-v"].contains($0) }) {
            return "\(program) alone waits for typing."
        }
        if ["redis-cli", "sqlite3"].contains(program), rest.isEmpty || (program == "sqlite3" && rest.count == 1) {
            return "\(program) alone waits for typing."
        }
        return nil
    }

    private static let screens: Set<String> = ["vi", "vim", "nvim", "nano", "emacs", "less", "more", "top", "htop", "btop", "watch", "man", "tmux", "screen"]
    private static let shells: Set<String> = ["sh", "bash", "zsh", "ash", "dash", "fish"]
    /// A client and the flags that give it something to run.
    private static let clients: [String: [String]] = [
        "psql": ["-c", "--command", "-f", "--file", "-l", "--list", "--version"],
        "mysql": ["-e", "--execute", "--version"], "mariadb": ["-e", "--execute", "--version"],
        "mongosh": ["--eval", "--version"], "mongo": ["--eval", "--version"],
    ]
    private static let interpreters: Set<String> = ["python", "python3", "node", "irb", "ruby", "php"]

    /// The history with `line` first, once, capped.
    package static func remembered(_ line: String, in history: [String]) -> [String] {
        let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return history }
        return Array(([trimmed] + history.filter { $0 != trimmed }).prefix(historyLimit))
    }

    /// What the field shows of a result: how it ended, then its output —
    /// stderr after stdout, said as such.
    /// Why a line asked about on one engine isn't run: another engine is
    /// connected at the button, or the same one's settings changed (its
    /// class, writable). Nil when it is still the one asked about.
    package static func engineChanged(asked: DockerEndpoint?, _ askedGuard: DockerEngineGuard?, now: DockerEndpoint?, _ nowGuard: DockerEngineGuard?) -> String? {
        asked == now && askedGuard == nowGuard ? nil : "The engine changed while it was asked: nothing was run."
    }

    package static func shown(_ result: DockerEngine.ExecResult) -> (status: String, output: String) {
        var status = result.running ? "still running in the container" : result.exitCode == 0 ? "done" : "exit \(result.exitCode)"
        if let cut = result.cut { status += " — \(cut)" }
        var output = result.stdout
        if !result.stderr.isEmpty { output += (output.isEmpty || output.hasSuffix("\n") ? "" : "\n") + result.stderr }
        return (status, output.isEmpty ? "(no output)" : output)
    }
}

/// The field's state for one container: what ran, its answer, and the
/// lines run before — in memory only, gone with the session.
@MainActor
package final class ContainerRunModel: ObservableObject {
    @Published package var line = ""
    @Published package private(set) var running = false
    @Published package private(set) var status: String?
    @Published package private(set) var output: String?
    @Published package private(set) var history: [String] = []
    private var task: Task<Void, Never>?

    package init() {}

    /// Runs the field's line in `container` once the engine allows it — a
    /// production engine's name typed first, a read-only one's refused.
    package func run(in container: ContainerSummary, docker: DockerModel, actions: DockerActions) {
        let line = line
        guard let command = ContainerRunLine.command(line), !running else { return }
        if let why = ContainerRunLine.needsTerminal(line) {
            status = why + " Open it in a tab."
            output = nil
            return
        }
        gated("Run “\(line)”", in: container, docker: docker, actions: actions) { [weak self] engine in
            self?.start(command, line: line, in: container, on: engine)
        }
    }

    /// `then` once the engine allows an exec: at once on most, the
    /// engine's name typed on production, refused on a read-only one —
    /// with the engine connected when it was asked, and only while it is
    /// still the one connected.
    private func gated(
        _ what: String, in container: ContainerSummary, docker: DockerModel, actions: DockerActions, _ go: @escaping (DockerEngine) -> Void
    ) {
        let askedEngine = docker.engine
        let askedEndpoint = docker.endpoint
        let askedGuard = docker.engineGuard
        let then: () -> Void = { [weak self] in
            guard let askedEngine else {
                self?.status = "Docker isn't answering."
                return
            }
            if let why = ContainerRunLine.engineChanged(asked: askedEndpoint, askedGuard, now: docker.endpoint, docker.engineGuard)
                ?? (docker.engine === askedEngine ? nil : "The engine changed while it was asked: nothing was run.")
            {
                self?.status = why
                self?.output = nil
                return
            }
            go(askedEngine)
        }
        guard let engine = askedGuard else { return then() }
        let title = "\(what) in “\(container.name)” on \(engine.name)?"
        let detail = "It runs inside the container, on the production engine \(engine.name)."
        switch engine.gate(.exec) {
        case .none: then()
        case .refused(let why):
            status = why
            output = nil
        case .plain: actions.confirm(title, engine.questionScope + "\n" + detail, "Run", then)
        case .typed(let name):
            if let typed = actions.confirmTyped {
                typed(title, detail, "Run", name, false, then)
            } else {
                actions.confirm(title, engine.questionScope + "\n" + detail, "Run", then)
            }
        }
    }

    /// The line in a terminal tab: `docker exec -it`, for what wants one.
    package func openInTab(_ container: ContainerSummary, docker: DockerModel, actions: DockerActions) {
        let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let endpoint = docker.endpoint
        gated("Run “\(trimmed)” in a tab", in: container, docker: docker, actions: actions) { [weak self] _ in
            guard let self else { return }
            self.history = ContainerRunLine.remembered(trimmed, in: self.history)
            actions.run(DockerCommands.exec(trimmed, in: container, endpoint: endpoint), nil)
        }
    }

    private func start(_ command: [String], line: String, in container: ContainerSummary, on engine: DockerEngine) {
        history = ContainerRunLine.remembered(line, in: history)
        running = true
        status = "Running…"
        output = nil
        let id = container.Id
        task = Task { [weak self] in
            let said: (status: String, output: String)
            do {
                let result = try await engine.exec(id, command, limit: ContainerRunLine.limit, timeout: ContainerRunLine.timeout)
                said = ContainerRunLine.shown(result)
            } catch {
                said = ("couldn't run it", error.localizedDescription)
            }
            // Stopped: what Stop said stays, not the cancellation's error.
            guard let self, !Task.isCancelled else { return }
            self.running = false
            self.status = said.status
            self.output = said.output
            self.task = nil
        }
    }

    package func cancel() {
        guard let task else { return }
        task.cancel()
        self.task = nil
        running = false
        status = "stopped"
    }
}

/// The field under a running container's overview: a line, Run, Open in a
/// Tab, the answer below it; ↑ brings back the line run before.
package struct ContainerRunField: View {
    package let container: ContainerSummary
    @ObservedObject package var model: ContainerRunModel
    @ObservedObject package var docker: DockerModel
    @ObservedObject package var theme: ChromeTheme
    package let actions: DockerActions
    @State private var recalled = -1

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Run in It").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text2)
            HStack(spacing: 6) {
                TextField("A command, as sh -c runs it — env | grep PORT", text: $model.line)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .onSubmit { run() }
                    .onKeyPress(.upArrow) { recall(1) }
                    .onKeyPress(.downArrow) { recall(-1) }
                    .accessibilityIdentifier("docker.run.field")
                Button("Run") { run() }
                    .disabled(model.running || model.line.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("docker.run.button")
                Button("Open in a Tab") { model.openInTab(container, docker: docker, actions: actions) }
                    .disabled(model.line.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            if let status = model.status {
                HStack(spacing: 6) {
                    if model.running { ProgressView().controlSize(.small) }
                    Text(verbatim: status).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3)
                }
            }
            if let output = model.output {
                ScrollView {
                    Text(verbatim: output)
                        .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                        .foregroundStyle(theme.text)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(8)
                }
                .frame(maxHeight: 260)
                .background(RoundedRectangle(cornerRadius: 6).fill(theme.text.opacity(0.05)))
                .accessibilityIdentifier("docker.run.output")
            }
        }
    }

    private func run() {
        recalled = -1
        model.run(in: container, docker: docker, actions: actions)
    }

    private func recall(_ step: Int) -> KeyPress.Result {
        let next = recalled + step
        guard next >= -1, next < model.history.count else { return .ignored }
        recalled = next
        model.line = next == -1 ? "" : model.history[next]
        return .handled
    }
}
