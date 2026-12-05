#if E2E
import AppKit
import Foundation

/// GIT-N9 in the real app: the MCP server's own dispatch from the feature
/// tab's pane — its task's state, the pull request's threads and a failed
/// check's log, all from the scenario's stand-in gh, answered for that
/// pane's checkout and masked; a pane no window has gets nothing, and the
/// switch takes the tools away.
extension E2ERunner {
    func gitAgentReadChecks(feature: URL) async {
        guard let tab = app.store.tabs.first(where: { $0.workingDirectory == feature.path || app.branch(of: $0) == "feat/pr" }) else {
            return check("the feature's tab", false)
        }
        let pane = tab.terminal.processTag
        func call(_ name: String, _ arguments: [String: Any] = [:], from: String? = nil) async -> (text: String, isError: Bool) {
            let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]
            let answer = await BrowserMCP.handle(message, browser: { nil }, pane: from ?? pane)
            let result = answer?["result"] as? [String: Any]
            let text = ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
            return (text, answer?["error"] != nil || result?["isError"] as? Bool == true)
        }
        func listed() async -> [String] {
            let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil })
            return ((answer?["result"] as? [String: Any])?["tools"] as? [[String: Any]])?.compactMap { $0["name"] as? String } ?? []
        }
        GitMCP.forget()
        check("agents are offered git's and GitHub's three reads", GitMCP.names.allSatisfy((await listed()).contains))

        let status = await call("git_task_status")
        check(
            "git_task_status: the pane's branch and its pull request, with CI and reviews",
            !status.isError && status.text.contains("Branch: feat/pr") && status.text.contains("Pull request: #7")
                && status.text.contains("failed: Lint (CI)") && status.text.contains("review changes requested"),
            String(status.text.prefix(600)))
        check("and the review thread", status.text.contains("Review threads: 1") && status.text.contains("app.swift:2"))

        let threads = await call("pr_threads")
        check(
            "pr_threads: the conversation and threads, quoted as data",
            !threads.isError && threads.text.contains("> First look") && threads.text.contains("> Why b?")
                && threads.text.contains(GitAgentText.dataNote), String(threads.text.prefix(600)))

        let failed = await call("ci_failed_log", ["check": "Lint"])
        check(
            "ci_failed_log: the failed step's tail, never the token it printed",
            !failed.isError && failed.text.contains("error: lint failed in app.swift:2") && !failed.text.contains("ghp_e2eFakeTokenValue"),
            String(failed.text.prefix(600)))

        await gitWorktreesChecks(pane: pane)

        let lost = await call("git_task_status", from: "pane-\(UUID().uuidString)")
        check("a pane no window has gets nothing", lost.isError)

        Settings.shared.set("agents.gitAccess", .bool(false))
        let off = await listed()
        check("switched off, the tools go", GitMCP.names.allSatisfy { !off.contains($0) })
        check("and a call is refused", (await call("git_task_status")).isError)
        Settings.shared.set("agents.gitAccess", nil)
    }
}
#endif
