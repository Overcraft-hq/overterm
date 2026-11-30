#if E2E
import AppKit
import Foundation

/// Saved layouts (TERM-N2), one check each, in the Kubernetes tab-context
/// scenario for its fake-prod context:
///
/// - **Saved from tabs**: a tab in `web` of a checkout is kept with its
///   folder relative to it, its title and its running command.
/// - **Kept**: in the run's own support folder, 0600, never in the
///   repository; ⌘K offers it.
/// - **Opened in another checkout**: a new island named after it, its
///   split tab split again, each pane in its folder there — a folder that
///   checkout hasn't, its root —, a shell's command run (seen on screen),
///   an agent's line recorded, not typed (an isolated run starts none).
/// - **Production**: a pane pinned to fake-prod comes back pinned there,
///   its command typed with no Return.
/// - **New Task**: the layout picked opens beside the task's tab, in the
///   worktree, all in one island named after the branch.
/// - **Deleted**: gone from the file and from ⌘K.
extension E2ERunner {
    package func savedLayoutChecks() async {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("ot-e2e-layout-\(UUID().uuidString.prefix(6))", isDirectory: true)
            .resolvingSymlinksInPath()
        let first = root.appendingPathComponent("shop", isDirectory: true)
        let second = root.appendingPathComponent("shop-two", isDirectory: true)
        let opened = Set(app.store.tabs.map(\.id))
        defer {
            app.closeTabsWithoutAsking(app.store.tabs.filter { !opened.contains($0.id) })
            try? SavedLayouts.remove(named: "dev")
            try? FileManager.default.removeItem(at: root)
        }
        do {
            for folder in [first.appendingPathComponent("web"), first.appendingPathComponent("api"), second.appendingPathComponent("web")] {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            }
            // A file in each folder: git keeps no empty one, and a worktree would have none.
            for folder in ["web", "api"] { try Data().write(to: first.appendingPathComponent(folder).appendingPathComponent(".keep")) }
            for repo in [first, second] {
                _ = try await Git.run(["init", "-q", "-b", "main"], in: repo)
                _ = try await Git.run(["add", "-A"], in: repo)
                _ = try await Git.run(["-c", "user.name=e2e", "-c", "user.email=e2e@example.invalid", "commit", "-q", "--allow-empty", "-m", "init"], in: repo)
            }
        } catch {
            return check("checkouts of the run's own for layouts", false, "\(error)")
        }

        // Saved from a tab.
        app.newTab(in: first.appendingPathComponent("web"))
        guard let tab = app.store.selected, !opened.contains(tab.id) else { return check("a tab to keep as a layout", false) }
        tab.customTitle = "server"
        app.blocks(of: tab.terminal).titleChanged("npm run dev", cwd: first.appendingPathComponent("web").path)
        let saved = app.layout(of: [tab], checkout: first, name: "from-tab")
        let leaf = saved.tabs.first?.panes.leaves.first
        check("a tab's folder is kept relative to its checkout", leaf?.folder == "web", leaf?.folder ?? "none")
        check("with its title", saved.tabs.first?.title == "server")
        check("and what it is running", leaf?.command == "npm run dev", leaf?.command ?? "none")

        // A richer one, kept.
        let layout = SavedLayout(
            name: "dev", color: TabColor.green.rawValue,
            tabs: [
                .init(
                    title: "work",
                    panes: .split(
                        axis: "horizontal", ratio: 0.5, first: .pane(.init(folder: "web", command: "echo layout-ran-$((40+2))")),
                        second: .pane(.init(folder: "api", agent: .claude))), focusedPane: 1),
                .init(title: "prod", panes: .pane(.init(folder: "", command: "kubectl get pods", kubeContext: "fake-prod"))),
            ])
        check("a layout is kept", app.keepLayout(layout) == nil)
        let file = AppEnvironment.layoutsFile
        check("in the run's own support folder", file.path.hasPrefix(AppEnvironment.supportDirectory.path) && SavedLayouts.load().contains(layout))
        let mode = (try? FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int) ?? 0
        check("readable by its owner alone", mode == 0o600, String(mode, radix: 8))
        check("never in the repository", !FileManager.default.fileExists(atPath: first.appendingPathComponent("layouts.json").path))
        check("⌘K offers it", app.layoutPaletteItems().contains { $0.title == "Open Layout dev" })

        // Opened in another checkout.
        let tabs = app.openLayout(layout, in: second)
        check("its two tabs open", tabs.count == 2, "\(tabs.count)")
        let island = tabs.first.flatMap { app.store.group(of: $0) }
        check("as a new island named after it", island?.name == "dev" && tabs.allSatisfy { $0.groupID == island?.id }, island?.name ?? "none")
        check("in its colour", island?.color == .green)
        guard tabs.count == 2 else { return }
        let work = tabs[0]
        check("its split tab is split again", work.terminals.count == 2, "\(work.terminals.count)")
        check("titled", work.customTitle == "work")
        let folders = work.terminals.map { $0.workingDirectory ?? "" }
        check("each pane in its folder in this checkout", folders.first == second.appendingPathComponent("web").path, folders.first ?? "")
        check("a folder this checkout hasn't: its root", folders.last == second.path, folders.last ?? "")
        check("the focused pane as kept", work.terminal === work.terminals.last)
        if let shell = work.terminals.first {
            check("a shell's command is typed and run", app.layoutStartInputs[ObjectIdentifier(shell)] == "echo layout-ran-$((40+2))\n")
            check("seen on its screen", await eventually(10) { shell.scrollbackText?.contains("layout-ran-42") == true })
        }
        if let agent = work.terminals.last {
            let line = app.layoutStartInputs[ObjectIdentifier(agent)] ?? ""
            check("an agent's line is recorded, not typed", line.hasPrefix("claude") && line.hasSuffix("\n"), line)
            check("and its tab is the agent's", work.agent == .claude, "\(String(describing: work.agent))")
        }
        let prod = tabs[1]
        check("a pane pinned to fake-prod is pinned there", prod.terminal.kubePin?.context == "fake-prod" && prod.terminal.kubePin?.isProduction == true)
        let typed = app.layoutStartInputs[ObjectIdentifier(prod.terminal)] ?? ""
        check("its command typed with no Return", typed.hasSuffix("kubectl get pods") && !typed.contains("\n"), typed)
        check("its KUBECONFIG exported on the line", typed.hasPrefix("export KUBECONFIG="), typed)

        // New Task with the layout.
        do {
            try await app.createTask(repo: first, branch: "feat/layout", base: "main", agent: nil, layout: layout)
        } catch {
            return check("a task with a layout", false, error.localizedDescription)
        }
        let task = app.store.selected
        let taskIsland = task.flatMap { app.store.group(of: $0) }
        check("the task's tab is shown", task?.customTitle == "feat/layout", task?.customTitle ?? "none")
        check("in one island named after the branch", taskIsland?.name == "feat/layout", taskIsland?.name ?? "none")
        check("with the layout's tabs beside it", taskIsland.map { app.store.tabs(in: $0).count } == 3)
        let tree = TaskCreator.worktreePath(repo: first, branch: "feat/layout", location: Settings.shared.worktreeLocation)
        let inTree = taskIsland.map { app.store.tabs(in: $0).dropFirst().first?.terminals.first?.workingDirectory } ?? nil
        check("in the worktree", inTree == tree.appendingPathComponent("web").path, inTree ?? "none")
        app.closeTabsWithoutAsking(taskIsland.map { app.store.tabs(in: $0) } ?? [])
        _ = try? await Git.run(["worktree", "remove", "--force", tree.path], in: first)
        try? FileManager.default.removeItem(at: tree)

        // Deleted.
        try? SavedLayouts.remove(named: "dev")
        app.restockPalette()
        check("deleted, it is gone from the file", !SavedLayouts.load().contains { $0.name == "dev" })
        check("and from ⌘K", !app.layoutPaletteItems().contains { $0.title == "Open Layout dev" })
    }
}
#endif
