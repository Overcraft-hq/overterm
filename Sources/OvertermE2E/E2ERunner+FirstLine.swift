#if E2E
import AppKit
import Foundation

/// The first line of a new tab, which the app types for the person: it runs
/// whole, however long it is and however long the shell takes to start. A
/// terminal in line mode holds 1,024 bytes on macOS and drops the rest, the
/// Return at its end too — and an agent's command with Terraform's writes
/// denied is more than three times that.
///
/// The harness gives the shell startup files of the test's own
/// (`OVERTERM_E2E_SHELL_FILES`, zsh's ZDOTDIR): slow ones, and a PATH with a
/// stand-in `claude` and `opencode` first and no other. No agent is started
/// before the shell says that its `claude` and `opencode` are those.
extension E2ERunner {
    /// What a stand-in was given, each run a file: its folder, then its words.
    private struct Given {
        let folder: String
        let words: [String]
    }

    private var shellFiles: URL? {
        ProcessInfo.processInfo.environment["OVERTERM_E2E_SHELL_FILES"].map { URL(fileURLWithPath: $0, isDirectory: true) }
    }

    private func names(in files: URL) -> Set<String> {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: files.appendingPathComponent("got").path)) ?? []
        return Set(names.filter { !$0.hasSuffix(".part") })
    }

    /// What a stand-in was given since `before`, once it was.
    private func given(since before: Set<String>, in files: URL, within limit: TimeInterval) async -> Given? {
        var name: String?
        await eventually(limit) {
            name = self.names(in: files).subtracting(before).first
            return name != nil
        }
        guard let name, let data = try? Data(contentsOf: files.appendingPathComponent("got").appendingPathComponent(name)) else { return nil }
        let words = data.split(separator: 0, omittingEmptySubsequences: false).dropLast().map { String(decoding: $0, as: UTF8.self) }
        return words.first.map { Given(folder: $0, words: Array(words.dropFirst())) }
    }

    /// The words of `line` as a shell that isn't typed to reads them.
    private func words(of line: String, in files: URL) async -> [String]? {
        let before = names(in: files)
        let shell = Process()
        shell.executableURL = URL(fileURLWithPath: "/bin/zsh")
        shell.arguments = ["-fc", line]
        shell.environment = ["PATH": "\(files.path)/bin:/usr/bin:/bin"]
        shell.currentDirectoryURL = files
        shell.standardInput = FileHandle.nullDevice
        guard (try? shell.run()) != nil else { return nil }
        return await given(since: before, in: files, within: 10)?.words
    }

    /// The end of what a pane shows, for a check that failed.
    private func end(of pane: TerminalView?) -> String {
        let text = (pane?.visibleText ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return "its screen ends: \(String(text.suffix(300)).debugDescription)"
    }

    /// Opens a tab with `open` and says what the stand-in in it was given.
    @discardableResult
    private func started(_ name: String, in files: URL, folder: String? = nil, _ open: () async throws -> Void) async -> (tab: Tab?, given: Given?) {
        let before = names(in: files)
        let tabs = Set(app.store.tabs.map(\.id))
        let start = Date()
        do { try await open() } catch {
            check(name, false, "\(error)")
            return (nil, nil)
        }
        let tab = app.store.tabs.first { !tabs.contains($0.id) }
        let given = await given(since: before, in: files, within: 15)
        check(name, given != nil, "nothing ran in 15 s; \(end(of: tab?.terminal))")
        if given != nil { note("\(name): after \(String(format: "%.2f", Date().timeIntervalSince(start))) s") }
        if let given, let folder {
            check("\(name): in its folder", FileTreeModel.realPath(URL(fileURLWithPath: given.folder)) == FileTreeModel.realPath(URL(fileURLWithPath: folder)), given.folder)
        }
        return (tab, given)
    }

    package func firstLineScenario() async {
        guard let files = shellFiles else {
            print("E2E SKIP firstLine: no OVERTERM_E2E_SHELL_FILES — the test makes the shell's startup files")
            return
        }
        let said = "'\(files.path)/bin/said'"
        // The whole line's bytes, its Return counted: just what line mode holds, one more, and far more.
        for length in [500, FirstLine.lineModeHolds, FirstLine.lineModeHolds + 1, 3_000, 9_000] {
            let around = "\(said) '' end\n".utf8.count
            let word = String((0..<(length - around)).map { Character(UnicodeScalar(UInt8(97 + $0 % 26))) })
            let (tab, given) = await started("a first line of \(length) bytes runs", in: files) {
                app.newTab(in: files, running: "\(said) '\(word)' end")
            }
            if let given { check("and whole", given.words == [word, "end"], "\(given.words.map(\.count))") }
            if let tab { app.closeTabsWithoutAsking([tab]) }
        }
        // How soon a short line runs: a tab opened with one, the shell's startup files quick.
        var took: [Double] = []
        for _ in 0..<10 {
            let before = names(in: files)
            let start = Date()
            let tab = app.newTab(in: files, environment: ["E2E_FAST": "1"], kubePin: nil, running: "\(said) quick")
            guard await given(since: before, in: files, within: 15) != nil else {
                check("a short line runs", false, end(of: tab?.terminal))
                break
            }
            took.append(Date().timeIntervalSince(start))
            if let tab { app.closeTabsWithoutAsking([tab]) }
        }
        note("a short line ran after \(took.sorted().map { String(format: "%.2f", $0) }.joined(separator: " ")) s")
        // Only zsh is given startup files of the test's own: no `claude` is started in another shell.
        guard ProcessInfo.processInfo.environment["ZDOTDIR"] == files.path else { return }
        check("Ghostty says whether a pane is at its prompt", GhosttyRuntime.shared.configWord("confirm-close-surface") == "true")
        check("and loads its integration", GhosttyRuntime.shared.configWord("shell-integration") == "detect")
        // Its startup files ask for a passphrase, which nobody types for a minute.
        let asking = app.newTab(in: files, environment: ["E2E_ASKS": "1"], kubePin: nil, running: "\(said) asked")
        let marking = app.newTab(in: files, environment: ["E2E_ASKS": "1"], kubePin: nil, running: "\(said) marked")
        await firstLineTypedInto(in: files, said: said)
        await firstLineOfAgents(in: files)
        await firstLineNeverTyped(asking, in: files)
        await agentsLineAfterAMark(marking, said: "\(said) marked", in: files)
    }

    /// An agent's line that was never typed, and a root marked production
    /// since: Try Again starts it with what is denied it now.
    private func agentsLineAfterAMark(_ tab: Tab?, said: String, in files: URL) async {
        guard let tab, let pane = tab.terminal as TerminalView? else { return check("a second tab whose shell asks first", false) }
        await eventually(FirstLine.limit + 10) { app.blocks(of: pane).untypedLine != nil }
        let checkout = scratch.appendingPathComponent("acme")
        app.blocks(of: pane).agentStart = AgentStart(
            command: said, launch: .none, kills: .none, policy: .none, sandbox: .none,
            request: AgentStartRequest(agent: .claude, base: said, directory: checkout))
        Settings.shared.set("terraform.roots", Self.prodRootMarked)
        defer { Settings.shared.set("terraform.roots", nil) }
        await TerraformAgentGuards.shared.decide(checkout)
        let (_, given) = await started("an agent's line typed again after a mark runs", in: files) {
            pane.pressReturn()
            app.typeFirstLineAgain(in: pane)
        }
        check("with Terraform's writes denied it now", given?.words.contains { $0.hasPrefix(TerraformAgentGuard.claudeRules.joined(separator: ",")) } == true, end(of: pane))
        check("and its header says so", pane.terraformAgentGuard == .denied)
        app.closeTabsWithoutAsking([tab])
    }

    /// A person types while the tab starts, a key every 15 ms: none of it is in the line, and the line is whole.
    private func firstLineTypedInto(in files: URL, said: String) async {
        let word = String(repeating: "abcdefghij", count: 300)
        for wait in [0.0, 0.9] {
            let start = Date()
            let (tab, given) = await started("a tab typed into from \(wait) s on runs its line", in: files) {
                app.newTab(in: files, running: "\(said) '\(word)' end")
                let pane = app.store.selected?.terminal
                await pause(wait)
                while pane?.untyped != nil, Date().timeIntervalSince(start) < 15 {
                    pane?.typeAsKeys("x")
                    await pause(0.015)
                }
            }
            if let given { check("and none of what was typed is in it", given.words == [word, "end"], "\(given.words.map(\.count))") }
            if let tab { app.closeTabsWithoutAsking([tab]) }
        }
        // A program its startup files run is typed into: it isn't stopped, and the line waits for it.
        let mark = { (name: String) in FileManager.default.fileExists(atPath: files.appendingPathComponent(name).path) }
        let (running, given) = await started("a tab whose startup runs a program, typed into, runs its line", in: files) {
            app.newTab(in: files, environment: ["E2E_RUNS": "1"], kubePin: nil, running: "\(said) '\(word)' end")
            let pane = app.store.selected?.terminal
            for _ in 0..<60 {
                pane?.typeAsKeys("x")
                await pause(0.025)
            }
            check("its line waits while that program runs", pane?.untyped != nil && !mark("ran"))
        }
        check("the program wasn't stopped", mark("ran") && !mark("stopped"))
        if let given { check("and none of what was typed is in the line", given.words == [word, "end"], "\(given.words.map(\.count))") }
        if let running { app.closeTabsWithoutAsking([running]) }

        let layout = SavedLayout(name: "long", tabs: [.init(panes: .pane(.init(folder: "", command: "\(said) '\(word)' layout")))])
        let laid = await started("a saved layout's long command runs", in: files, folder: files.path) { app.openLayout(layout, in: files) }
        if let given = laid.given { check("and whole", given.words == [word, "layout"], "\(given.words.map(\.count))") }
        if let tab = laid.tab { app.closeTabsWithoutAsking([tab]) }

        let (tab, _) = await started("a line behind a locked pane runs", in: files) {
            app.newTab(in: files, running: "\(said) locked")
            if let pane = app.store.selected?.terminal { app.setInputLock(true, on: pane) }
        }
        if let tab { app.closeTabsWithoutAsking([tab]) }
    }

    private func firstLineNeverTyped(_ tab: Tab?, in files: URL) async {
        guard let tab, let pane = tab.terminal as TerminalView? else { return check("a tab whose shell asks first", false) }
        let blocks = app.blocks(of: pane)
        await eventually(FirstLine.limit + 10) { blocks.untypedLine != nil }
        check("a shell that shows no prompt for a minute: its pane says so", blocks.untypedLine?.hasSuffix(" asked") == true, end(of: pane))
        check("and nothing was typed into its question", pane.visibleText?.contains("asked") != true, end(of: pane))
        // Answered: Try Again types it at the prompt.
        let answered = await started("answered, Try Again runs it", in: files) {
            pane.pressReturn()
            // Words left on the line since: gone, never run with it.
            pane.typeAsKeys("echo ")
            pane.typeFirstLineAgain()
        }
        check("and only once", answered.given?.words == ["asked"] && pane.untyped == nil && blocks.untypedLine == nil)
        app.closeTabsWithoutAsking([tab])
    }

    private func firstLineOfAgents(in files: URL) async {
        let which = files.appendingPathComponent("which")
        app.newTab(in: files)
        await settledPrompt()
        app.store.selected?.terminal.insertText("command -v claude opencode > '\(which.path)'; alias claude opencode >> '\(which.path)'")
        app.store.selected?.terminal.pressReturn()
        let stand = ["claude", "opencode"].map { files.appendingPathComponent("bin/\($0)").path }.joined(separator: "\n")
        let read = { (try? String(contentsOf: which, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "" }
        guard await eventually(10, { read() == stand }) else {
            return check("the shell's agents are the stand-ins: none is started otherwise", false, read())
        }

        let checkout = scratch.appendingPathComponent("acme")
        let root = checkout.appendingPathComponent("envs/prod")
        do {
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            try "resource \"terraform_data\" \"acme\" {}\n".write(to: root.appendingPathComponent("main.tf"), atomically: true, encoding: .utf8)
            try await git(["init", "-q", "-b", "main"], in: checkout)
            try await git(["add", "."], in: checkout)
            try await git(["commit", "-q", "-m", "init"], in: checkout)
        } catch { return check("a checkout with a root", false, "\(error)") }
        Settings.shared.set("terraform.roots", Self.prodRootMarked)
        app.startsRestoredAgents = true
        defer {
            Settings.shared.set("terraform.roots", nil)
            app.startsRestoredAgents = false
        }
        await TerraformAgentGuards.shared.decide(checkout)
        let line = app.agentCommand(.claude, in: checkout).line ?? ""
        check("a root marked production denies Claude Code Terraform's writes", TerraformAgentGuard.carriesRules(line), line)
        note("Claude Code's line there has \(line.utf8.count) bytes")
        guard let expected = await words(of: line, in: files) else { return check("the line can be read", false, line) }

        func sameDenials(_ given: Given?, _ name: String) {
            guard let given else { return }
            check("\(name): with every denial", given.words.last == expected.last, "\(given.words.last?.count ?? 0) of \(expected.last?.count ?? 0) characters")
        }
        let first = await started("New Claude Tab starts it", in: files, folder: checkout.path) { app.newTab(in: checkout, agent: .claude) }
        sameDenials(first.given, "New Claude Tab")
        // opencode's line is over what a terminal in line mode holds in any checkout.
        await started("New opencode Tab starts it", in: files, folder: checkout.path) { app.newTab(in: checkout, agent: .opencode) }
        let task = await started("New Task starts it", in: files) {
            try await app.createTask(repo: checkout, branch: "feat/first", base: "main", agent: .claude)
        }
        sameDenials(task.given, "New Task")
        let session = "00000000-0000-4000-8000-0000000000a1"
        let saved = SessionState.TabState(
            workingDirectory: checkout.path, isPinned: false, agent: .claude, paneAgents: [AgentResume(agent: .claude, session: session)])
        let restored = await started("a restored session starts it", in: files, folder: checkout.path) {
            var lost: [KubeTerminalLost] = []
            app.rebuildTab(saved, island: nil, after: app.store.tabs.last, resumesAgents: true, kube: nil, lost: &lost)
        }
        sameDenials(restored.given, "a restored session")
        if let given = restored.given { check("with its own conversation", given.words.contains(session), "\(given.words.prefix(6))") }
    }
}
#endif
