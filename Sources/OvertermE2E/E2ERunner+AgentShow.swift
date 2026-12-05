#if E2E
import AppKit

/// MCP-G13 in the real app, through the bridge's own dispatch from a pane:
/// `ui_open_file` and `ui_open_review` beside the terminal with the keyboard
/// and the selected tab left as they were when the person looks at the
/// pane's tab; an Inbox card with the tab marked — never a sheet — when
/// they don't, whose Open does it; a newer offer in the older's place; a
/// path out of the checkout refused; six a minute; off in Settings.
extension E2ERunner {
    private func showCall(_ name: String, _ arguments: [String: Any], pane: String) async -> (text: String, isError: Bool) {
        let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]
        let answer = await BrowserMCP.handle(message, browser: { nil }, pane: pane)
        let result = answer?["result"] as? [String: Any]
        let text = ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ((answer?["error"] as? [String: Any])?["message"] as? String) ?? ""
        return (text, answer?["error"] != nil || result?["isError"] as? Bool == true)
    }

    func agentShowChecks(repo: URL, terminalTab: UUID?) async {
        guard let tab = app.store.tabs.first(where: { $0.id == terminalTab }) else { return check("a tab in the checkout to show from", false) }
        app.store.select(tab)
        let pane = tab.terminal.processTag
        let approvals = MCPApprovals.shared
        AgentShowMCP.rate = AgentShow.Rate()
        defer {
            approvals.inFront = nil
            for request in approvals.pending where request.show != nil { approvals.answer(request.id, typed: nil) }
            for open in app.store.reviews { app.closeReview(open) }
            AgentShowMCP.rate = AgentShow.Rate()
        }
        let listed = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil })
        let names = ((listed?["result"] as? [String: Any])?["tools"] as? [[String: Any]])?.compactMap { $0["name"] as? String } ?? []
        check("agents are offered ui_open_file and ui_open_review", AgentShowMCP.names.allSatisfy(names.contains), "\(names)")
        _ = await eventually(8) { tab.checkoutSource?.root != nil }

        // Only the checkout's own files.
        let outside = scratch.appendingPathComponent("show-outside.txt")
        try? "not yours\n".write(to: outside, atomically: true, encoding: .utf8)
        let link = repo.appendingPathComponent("show-link")
        try? FileManager.default.removeItem(at: link)
        try? FileManager.default.createSymbolicLink(at: link, withDestinationURL: outside)
        defer { try? FileManager.default.removeItem(at: link) }
        let out = await showCall("ui_open_file", ["path": "show-link"], pane: pane)
        check("a symlink out of the checkout is refused", out.isError && out.text.contains("outside your checkout"), out.text)
        let up = await showCall("ui_open_file", ["path": "../show-outside.txt"], pane: pane)
        check("a path up out of it is refused", up.isError, up.text)

        // Looking at the pane's tab: beside the terminal, the keyboard left alone.
        approvals.inFront = { _ in true }
        let responder = window.firstResponder
        let file = await showCall("ui_open_file", ["path": "Sources/app.swift", "line": 5], pane: pane)
        let appFile = repo.appendingPathComponent("Sources/app.swift").resolvingSymlinksInPath().path
        check("in front, the file opens beside the terminal", !file.isError && file.text.hasPrefix("Opened Sources/app.swift at line 5"), file.text)
        check(
            "in the editor, its column open",
            await eventually(3) {
                self.app.editor?.active?.url?.resolvingSymlinksInPath().path == appFile && self.app.editorItem?.isCollapsed == false
            }, "\(String(describing: app.editor?.active?.url))")
        check("the keyboard stays where it was", window.firstResponder === responder, "\(String(describing: window.firstResponder))")
        check("the selected tab stays", app.store.selectedID == tab.id && app.store.reviewShowing == nil)
        check("nothing waits in the Inbox", approvals.showing(pane: pane) == nil)

        let range = await showCall("ui_open_review", ["kind": "range", "base": "main", "head": "feat/review"], pane: pane)
        let added = app.store.reviews.last
        check("a review joins the strip unshown", !range.isError && added?.source == .range(base: "main", head: "feat/review") && app.store.reviewShowing == nil, range.text)
        check("and reads its files", await eventually(8) { added?.phase == .loaded && added?.files.map(\.path) == ["Sources/app.swift"] }, "\(added?.files.map(\.path) ?? [])")
        check("the keyboard still the terminal's", window.firstResponder === responder && app.store.selectedID == tab.id)
        let bad = await showCall("ui_open_review", ["kind": "range", "base": "no-such-branch"], pane: pane)
        check("a ref that names no commit is refused", bad.isError && bad.text.contains("names no commit"), bad.text)

        // Not looking: an offer — the card, the tab marked, no sheet.
        approvals.inFront = { _ in false }
        let offered = await showCall("ui_open_file", ["path": "README.md"], pane: pane)
        check("not in front, it is offered", !offered.isError && offered.text.contains("Inbox"), offered.text)
        let card = approvals.showing(pane: pane)
        check(
            "the card is Overterm's words, naming its asker",
            card?.confirmation.title == "An agent wants to show you a file" && card?.confirmation.button == "Open File"
                && card?.confirmation.detail.hasPrefix("README.md in ") == true && card?.confirmation.asker?.contains("Asked through MCP by") == true,
            "\(String(describing: card?.confirmation))")
        check("its tab is marked", await eventually(3) { tab.activity.mark == .waiting && tab.activity.fromMCP }, "\(tab.activity)")
        check("never a sheet", window.attachedSheet == nil)
        check("nothing opened yet", app.editor?.active?.url?.lastPathComponent != "README.md")

        let second = await showCall("ui_open_review", ["kind": "uncommitted"], pane: pane)
        check("a newer offer takes the older's place", !second.isError && approvals.pending.filter { $0.pane == pane && $0.show != nil }.count == 1)
        guard let review = approvals.showing(pane: pane), case .review(let source)? = review.show?.target else {
            return check("the newer offer is the review", false)
        }
        check("it is the review", source == .uncommitted(branch: "main"), "\(source)")
        approvals.answer(review.id, typed: "")
        check(
            "Open shows it, its tab selected",
            await eventually(8) {
                let shown = self.app.store.reviews.first { $0.id == self.app.store.reviewShowing }
                return shown?.source == .uncommitted(branch: "main") && self.app.store.selectedID == tab.id
            })
        check("answered, the mark goes", await eventually(3) { !tab.activity.fromMCP })
        app.hideReviewPage()

        // Six a minute from a pane.
        AgentShowMCP.rate = AgentShow.Rate()
        for _ in 0..<AgentShow.Rate.limit { _ = await showCall("ui_open_file", ["path": "README.md"], pane: pane) }
        let seventh = await showCall("ui_open_file", ["path": "README.md"], pane: pane)
        check("the seventh in a minute is refused", seventh.isError && seventh.text == AgentShow.Rate.refused, seventh.text)

        Settings.shared.set("agents.openInFront", .bool(false))
        let off = await showCall("ui_open_file", ["path": "README.md"], pane: pane)
        check("switched off, a call is refused", off.isError, off.text)
        Settings.shared.set("agents.openInFront", nil)
    }
}
#endif
