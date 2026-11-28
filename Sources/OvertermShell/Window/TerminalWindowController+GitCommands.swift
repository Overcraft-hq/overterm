import AppKit

/// View ▸ Git (GIT-U2): Overgit's everyday commands from the menu, ⌘K and
/// a key — in the checkout of the tab in front, without the panel open.
/// Each goes through `overgit(_:)`, so it asks what the panel's button
/// asks, says a failure the way the panel does (GIT-U6) and refreshes
/// what reads git after.
extension TerminalWindowController {
    @objc package func gitFetch(_ sender: Any?) { runGitCommand(.fetch) }
    @objc package func gitPull(_ sender: Any?) { runGitCommand(.pull(rebase: false)) }
    @objc package func gitPullRebase(_ sender: Any?) { runGitCommand(.pull(rebase: true)) }
    @objc package func gitPush(_ sender: Any?) { runGitCommand(.push) }
    @objc package func gitStash(_ sender: Any?) { runGitCommand(.stash) }
    @objc package func gitNewBranch(_ sender: Any?) { runGitCommand(.newBranch(from: nil)) }

    /// The changes pane, on the uncommitted changes, its composer open with
    /// the message to type into — the draft Overgit's Changes shares.
    @objc package func gitCommit(_ sender: Any?) {
        guard diff.root != nil else { return NSSound.beep() }
        guard !diff.files.isEmpty else {
            return alert("Nothing to commit", "The working tree of \(diff.branch ?? "this checkout") is clean.")
        }
        if diff.scope != .uncommitted { diff.choose(.uncommitted) }
        showChanges(nil)
        diff.composing = true
    }

    /// Overgit, on its Branches: a branch is checked out from its row.
    @objc package func gitCheckOutBranch(_ sender: Any?) {
        showOvergit(nil)
        if !overgit.isExpanded(.branches) { overgit.toggle(.branches) }
    }

    private func runGitCommand(_ command: OvergitCommand) {
        guard gitCommandsEnabled else { return NSSound.beep() }
        Task { await overgit(command) }
    }

    /// A checkout to run in, and nothing of Overgit's running already.
    package var gitCommandsEnabled: Bool { (overgit.root ?? diff.root) != nil && overgit.running == nil }

    package static let gitCommandSelectors: Set<Selector> = [
        #selector(gitFetch(_:)), #selector(gitPull(_:)), #selector(gitPullRebase(_:)), #selector(gitPush(_:)), #selector(gitStash(_:)),
        #selector(gitNewBranch(_:)), #selector(gitCommit(_:)), #selector(gitCheckOutBranch(_:)),
    ]

    /// ⌘K's rows for the checkout's branches: the other local ones, then
    /// the remote ones not here yet (`CheckOutRows`), from what Overgit
    /// read — or, the panel unread, what ⌘K read as it opened
    /// (`readBranchesForPalette`).
    package func branchPaletteItems() -> [PaletteItem] {
        CheckOutRows.branches(overgit.branches, current: diff.branch).map { branch in
            PaletteItem(
                id: "a.checkOut.\(branch.name)", group: .action, title: "Check Out \(branch.name)",
                subtitle: branch.isRemote ? "Git: a local branch tracking it, checked out" : "Git: switch this checkout to it",
                symbol: branch.isRemote ? "cloud" : "arrow.triangle.branch"
            ) { [weak self] _, _ in self?.checkOut(branch) }
        }
    }

    /// ⌘K just opened on a checkout whose branches Overgit hasn't read (it
    /// reads only while on screen): one `for-each-ref`, then the rows again.
    package func readBranchesForPalette() {
        Task { [weak self] in
            guard let self, await self.overgit.readBranchesIfUnread() else { return }
            self.restockPalette()
        }
    }
}
