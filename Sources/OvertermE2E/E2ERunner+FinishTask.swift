#if E2E
import AppKit
import Foundation

/// AGT-N2: Finish Task — a linked worktree's task wound down from the
/// right slot, step by step: what each step says follows the worktree as
/// it changes, and the worktree's removal is only ever the existing
/// question — cancelled, nothing is removed, and the branch is never
/// deleted here.
extension E2ERunner {
    func finishTaskChecks(worktree read: Worktree, repo: URL) async {
        let model = app.finishTaskModel
        // As listed now: its head has moved since it was read.
        await app.worktrees.refresh()
        func listed() -> Worktree { app.worktrees.worktrees.first { $0.path.standardizedFileURL == read.path.standardizedFileURL } ?? read }
        let worktree = listed()
        app.newTab(in: worktree.path, agent: nil, startAgent: false)
        // Its shell says where it is (OSC 7) a moment after it opens.
        _ = await eventually(10) { !self.app.tabs(in: listed()).isEmpty }
        let tab = app.tabs(in: listed()).last
        check("a tab in the worktree offers Finish Task…", tab.map { app.finishTaskMenuItem(for: $0) != nil } == true)
        let before = Set(app.store.tabs.map(ObjectIdentifier.init))
        if let main = app.worktrees.main { app.newTab(in: main.path, agent: nil, startAgent: false) }
        if let other = app.store.tabs.first(where: { !before.contains(ObjectIdentifier($0)) }) {
            check("…a tab in the main checkout doesn't", app.finishTaskMenuItem(for: other) == nil)
            app.closeTabsWithoutAsking([other])
        }

        app.finishTask(worktree)
        check("it opens in the right slot", app.rightPane.mode == .finish && app.rightPane.finishOpened)
        check(
            "it reads the worktree: its branch, its commits, its tab",
            await eventually(10) {
                let facts = model.facts
                return facts?.branch == "feat/wt-status" && (facts?.ahead ?? 0) > 0 && facts?.tabs.count == 1
            }, "\(String(describing: model.facts))")
        let rows = model.facts.map(FinishTask.rows) ?? []
        check("the steps in order", rows.map(\.step) == [.review, .pullRequest, .stack, .tabs, .worktree], "\(rows.map(\.step))")
        check("review is to do", rows.first?.state == .todo)
        check("its tab is to close", rows.first { $0.step == .tabs }?.state == .todo)
        check("the worktree isn't removable while a tab is in it", rows.last?.state == .blocked && rows.last?.button == nil, "\(String(describing: rows.last))")

        // Its tab closed, the pane says so by itself.
        let closing = app.tabs(in: listed())
        let listedTabs = app.store.tabs.map { "\($0.title)=\($0.workingDirectory ?? "-")|\($0.agentDirectory ?? "-")" }
        app.closeTabsWithoutAsking(closing)
        check(
            "closing its tab ticks the step and offers the removal",
            await eventually(5) {
                guard let facts = model.facts else { return false }
                return facts.tabs.isEmpty && FinishTask.row(.worktree, facts).state == .todo
            }, "closed \(closing.count) of \(listedTabs); \(String(describing: model.facts?.tabs)) mode \(app.rightPane.mode)")
        let remove = model.facts.map { FinishTask.row(.worktree, $0) }
        check("…saying the branch is kept", remove?.detail.contains("The branch feat/wt-status is kept") == true, remove?.detail ?? "")

        // Remove Worktree… is the existing question; cancelled, nothing goes.
        model.act(.worktree)
        let asked = await eventually(8) { self.app.window?.attachedSheet != nil }
        check("removing asks first", asked && sheetTexts().contains { $0.contains("worktree") || $0.contains("“\(worktree.displayName)”") }, "\(sheetTexts())")
        _ = clickSheetButton("Cancel")
        _ = await eventually(3) { self.app.window?.attachedSheet == nil }
        check("…cancelled, the worktree is still there", FileManager.default.fileExists(atPath: worktree.path.path) && !model.removed)

        // Gone outside (git here), the pane says it, the branch kept.
        try? await git(["worktree", "remove", "--force", worktree.path.path], in: repo)
        await app.worktrees.refresh()
        check("a worktree gone is said removed", await eventually(5) { model.removed })
        let branches = ((try? await Git.run(["branch", "--list", "feat/wt-status"], in: repo)) ?? "")
        check("…and its branch is still there", branches.contains("feat/wt-status"), branches)
        app.rightPane.finishOpened = false
        app.rightPane.mode = .changes
    }
}
#endif
