import AppKit

/// What an agent opens in front of the person (MCP-G13): `ui_open_file`, a
/// file of its pane's own checkout at a line in the editor, and
/// `ui_open_review`, a review tab of that checkout (its branch against the
/// base, what isn't committed, a range, or a pull request) — behind
/// `agents.openInFront`, held when edited outside the page.
///
/// **Never the keyboard, never the selected tab** (`AgentShow.placement`).
/// With the pane's window in front, its tab the one shown and nothing over
/// the body, a file opens in the editor beside the terminal — the
/// keyboard put back where it was — and a review joins the strip as a tab,
/// unshown. Anywhere else it is offered as an MCP request is asked
/// (`MCPApprovals`, `show`): the Inbox's card in Overterm's words, the
/// pane's tab marked, never a sheet; its Open does it then, with the tab
/// selected — the person asked. The call returns at once either way; one
/// offer a pane, a newer one in its place, and at most `AgentShow.Rate.limit`
/// a minute from a pane.
///
/// **Where.** Only the pane's checkout as Overterm knows it: a path
/// resolved by `realpath`, inside it and a regular file (a symlink out, `..`
/// out, git's own files refused); refs checked by `AgentShow.isRef`, then
/// by git as commits. Nothing is read or written for the agent: it hears
/// only what was opened or offered.
@MainActor
package enum AgentShowMCP {
    package static let names = ["ui_open_file", "ui_open_review"]

    package static func handles(_ name: String) -> Bool { names.contains(name) }

    package static let instructions =
        "Showing the person something (Overterm): ui_open_file opens a file of your checkout at a line in the editor beside your terminal, ui_open_review a review tab of your checkout — your branch against its base, the uncommitted changes, a range, or a pull request. Use it when you point at code (\"look at line 120\") instead of pasting it. Neither takes the person's keyboard: when they aren't looking at your tab it waits as a card in their Inbox. At most six a minute."

    package static let tools: [[String: Any]] = [
        [
            "name": "ui_open_file",
            "description":
                "Opens a file of your checkout in the editor beside your terminal, at a line if given — without taking the keyboard or changing the person's tab. When they aren't looking at your tab it is offered as an Inbox card instead. Only files inside your checkout.",
            "inputSchema": [
                "type": "object",
                "properties": [
                    "path": ["type": "string", "description": "The file, relative to your checkout (or absolute, inside it)."],
                    "line": ["type": "integer", "minimum": 1, "description": "The line to show, from 1. Optional."] as [String: Any],
                ] as [String: Any],
                "required": ["path"],
            ] as [String: Any],
        ],
        [
            "name": "ui_open_review",
            "description":
                "Opens a review tab of your checkout beside your terminal's tab, unshown — the person opens it from the strip; when they aren't looking at your tab it is offered as an Inbox card. kind: branch (default: your branch against its base, with uncommitted changes), uncommitted, range (base, head — HEAD by default), pull_request (number).",
            "inputSchema": [
                "type": "object",
                "properties": [
                    "kind": ["type": "string", "enum": AgentShow.reviewKinds] as [String: Any],
                    "base": ["type": "string", "description": "range: the branch, tag or commit to compare with."],
                    "head": ["type": "string", "description": "range: what is reviewed; HEAD by default."],
                    "number": ["type": "integer", "minimum": 1, "description": "pull_request: its number."] as [String: Any],
                ] as [String: Any],
            ] as [String: Any],
        ],
    ]

    /// Sets the provider, after the hand-back's (`OvertermFeatures.install`).
    package nonisolated static func install() {
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { handles($0) }, enabled: { $0.agentOpensInFront },
                unavailable: "Opening files and reviews for the person is off — Settings ▸ Agents.",
                tools: { tools }, instructions: { _ in instructions },
                call: { name, arguments, context in try await call(name, arguments, pane: context.pane) },
                said: { AgentText.scrub($0.localizedDescription) }))
    }

    /// Opens a pane's window can show, each a minute's.
    package static var rate = AgentShow.Rate()
    package static var now: () -> Date = { Date() }

    package static func call(_ name: String, _ arguments: [String: Any], pane: String?) async throws -> [String: Any] {
        guard names.contains(name) else { throw BrowserMCP.ToolError(message: "Unknown tool: \(name).") }
        guard let pane, let (_, tab) = TerminalWindowController.locate(pane: pane) else {
            return BrowserMCP.errorResult("\(name) answers for the Overterm pane you run in, and this call came from a pane no window has.")
        }
        guard let root = await TerminalWindowController.paneCheckout(pane) ?? tab.checkoutSource?.root, let checkout = real(root.path) else {
            return BrowserMCP.errorResult("Your pane works in no checkout Overterm knows: there is nothing of yours to open.")
        }
        let show: AgentShow
        switch name == "ui_open_file" ? fileShow(arguments, checkout: checkout) : await reviewShow(arguments, checkout: checkout) {
        case .success(let made): show = made
        case .failure(let refusal): return BrowserMCP.errorResult(refusal.message)
        }
        guard rate.take(pane: pane, now: now()) else { return BrowserMCP.errorResult(AgentShow.Rate.refused) }
        // Read again after the awaits: the pane may have moved windows meanwhile.
        guard let (controller, now) = TerminalWindowController.locate(pane: pane) else {
            return BrowserMCP.errorResult("Your pane closed before anything was opened.")
        }
        if MCPAsker.isClosing(pane) { return BrowserMCP.errorResult(MCPApprovals.closedMessage) }
        switch AgentShow.placement(show.target, in: controller.agentShowScene(tab: now)) {
        case .beside:
            controller.showBeside(show)
            return BrowserMCP.textResult(show.opened)
        case .offer:
            await offer(show, pane: pane)
            return BrowserMCP.textResult(show.offered)
        }
    }

    /// The Inbox's card for `show`: an older one of the pane's goes first.
    private static func offer(_ show: AgentShow, pane: String) async {
        let approvals = MCPApprovals.shared
        if let older = approvals.showing(pane: pane) { approvals.answer(older.id, typed: nil) }
        var confirmation = WriteConfirmation(title: show.title, detail: show.detail, button: show.button, cancel: AgentShow.notNow)
        confirmation.asker = await MCPAsker.current()
        Task { @MainActor in
            guard case .allowed = await approvals.request(confirmation, pane: pane, show: show) else { return }
            open(show, pane: pane)
        }
        // The card is up before the agent hears it was offered.
        var turns = 0
        while approvals.showing(pane: pane)?.show != show, turns < 100 {
            turns += 1
            await Task.yield()
        }
    }

    /// The card's Open: the pane's tab selected and the thing shown, the
    /// file resolved again — never in another checkout the pane moved to.
    package static func open(_ show: AgentShow, pane: String) {
        guard let (controller, tab) = TerminalWindowController.locate(pane: pane),
            let root = tab.checkoutSource?.root, real(root.path) == show.checkout
        else { return }
        controller.window?.makeKeyAndOrderFront(nil)
        controller.store.select(tab)
        switch show.target {
        case .file(_, let relative, let line):
            guard case .success(let file) = resolve(relative, checkout: show.checkout) else { return }
            controller.hideReviewPage(focus: false)
            controller.openInEditor(URL(fileURLWithPath: file.path), line: line)
        case .review(let source):
            controller.openReview(source, in: URL(fileURLWithPath: show.checkout, isDirectory: true))
        }
    }

    // MARK: The arguments, checked

    private static func fileShow(_ arguments: [String: Any], checkout: String) -> Result<AgentShow, AgentShow.Refusal> {
        let line: Int?
        switch AgentShow.line(arguments["line"]) {
        case .success(let value): line = value
        case .failure(let refusal): return .failure(refusal)
        }
        switch resolve(arguments["path"] as? String ?? "", checkout: checkout) {
        case .success(let file): return .success(AgentShow(target: .file(path: file.path, relative: file.relative, line: line), checkout: checkout))
        case .failure(let refusal): return .failure(refusal)
        }
    }

    private static func reviewShow(_ arguments: [String: Any], checkout: String) async -> Result<AgentShow, AgentShow.Refusal> {
        let ask: AgentShow.ReviewAsk
        switch AgentShow.reviewAsk(arguments) {
        case .success(let value): ask = value
        case .failure(let refusal): return .failure(refusal)
        }
        let root = URL(fileURLWithPath: checkout, isDirectory: true)
        func made(_ source: ReviewSource) -> Result<AgentShow, AgentShow.Refusal> { .success(AgentShow(target: .review(source), checkout: checkout)) }
        switch ask {
        case .branch:
            guard let comparison = await DiffModel.branchComparison(in: root) else {
                return .failure(AgentShow.Refusal("Your checkout's branch has no base to compare with (on the base branch, or no commits): ask for kind uncommitted, or a range."))
            }
            return made(.branch(mergeBase: comparison.mergeBase, base: comparison.base, branch: await branch(in: root) ?? "HEAD"))
        case .uncommitted:
            return made(.uncommitted(branch: await branch(in: root)))
        case .range(let base, let head):
            for ref in [base, head] where !(await isCommit(ref, in: root)) {
                return .failure(AgentShow.Refusal("“\(ref)” names no commit in your checkout."))
            }
            return made(.range(base: base, head: head))
        case .pullRequest(let number):
            return made(.pullRequest(number: number))
        }
    }

    private static func branch(in root: URL) async -> String? {
        let head = (try? await Git.run(["rev-parse", "--abbrev-ref", "HEAD"], in: root))?.trimmingCharacters(in: .whitespacesAndNewlines)
        return head == nil || head == "HEAD" || head?.isEmpty == true ? nil : head
    }

    /// `ref` names a commit here — checked by `AgentShow.isRef` first, so never an option.
    private static func isCommit(_ ref: String, in root: URL) async -> Bool {
        guard AgentShow.isRef(ref) else { return false }
        let found = try? await Git.run(["rev-parse", "--verify", "--quiet", "--end-of-options", "\(ref)^{commit}"], in: root)
        return found?.isEmpty == false
    }

    package static func resolve(_ path: String, checkout: String) -> Result<(path: String, relative: String), AgentShow.Refusal> {
        AgentShow.resolve(
            path, checkout: checkout, realpath: real,
            isFile: { path in
                var isDirectory: ObjCBool = false
                return FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory) && !isDirectory.boolValue
            })
    }

    package static func real(_ path: String) -> String? {
        guard let resolved = realpath(path, nil) else { return nil }
        defer { free(resolved) }
        return String(cString: resolved)
    }
}

extension TerminalWindowController {
    /// What `AgentShow.placement` decides by, for `tab`'s pane now.
    package func agentShowScene(tab: Tab) -> AgentShow.Scene {
        AgentShow.Scene(
            windowInFront: window.map { MCPApprovals.shared.isInFront($0) } ?? false,
            tabShown: store.selected?.id == tab.id,
            pageOver: store.reviewShowing != nil || store.showingOverlay != nil || overviewView?.isHidden == false || peek.isOpen,
            typingInEditor: editor?.hasKeyboard ?? false)
    }

    /// Opened beside the terminal, the keyboard left where it was: a file
    /// in the editor (never zoomed, never focused), a review a tab in the
    /// strip, unshown.
    package func showBeside(_ show: AgentShow) {
        switch show.target {
        case .file(let path, _, let line):
            guard let editor, let editorItem else { return }
            let responder = window?.firstResponder
            editor.open(URL(fileURLWithPath: path)) { [weak self] opened in
                guard opened else { return }
                if editorItem.isCollapsed { Motion.shared.setCollapsed(editorItem, false) }
                if let line { editor.go(toLine: line) }
                if let responder, self?.window?.firstResponder !== responder { self?.window?.makeFirstResponder(responder) }
            }
        case .review(let source):
            addReview(source, in: URL(fileURLWithPath: show.checkout, isDirectory: true))
        }
    }

    /// A review tab in the strip, unshown — or the one already open for it.
    @discardableResult
    package func addReview(_ source: ReviewSource, in root: URL) -> ReviewModel {
        let resolved = root.resolvingSymlinksInPath().path
        if let open = store.reviews.first(where: { $0.source == source && $0.root.resolvingSymlinksInPath().path == resolved }) { return open }
        let review = ReviewModel(root: root, source: source)
        store.reviews.append(review)
        watchTerraformReview(review)
        Task { await review.load() }
        return review
    }
}
