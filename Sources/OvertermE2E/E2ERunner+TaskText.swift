#if E2E
import AppKit
import Foundation

/// New Task's text (P05, GIT-G11): typed into the task's agent once it is
/// up, then Return on its own — and never into a shell whose agent didn't
/// start. The agent is a stand-in: argv[0] claude, raw, writing what it
/// reads to a file; no real agent starts in a test run.
extension E2ERunner {
    func taskTextChecks() async {
        guard let tab = app.store.selected else { return check("the task's tab", false) }
        let pane = tab.terminal
        let folder = tab.workingDirectory.map { URL(fileURLWithPath: $0) } ?? scratch
        let task = "Sepete kupon kodu alanı ekle"

        // No agent comes up: the text waits, then is given up; the shell
        // gets nothing.
        var said: [TerminalWindowController.TaskTextOutcome] = []
        app.taskTextRecorder = { said.append($0) }
        let gaveUp = await app.sendTaskText(task, to: tab, branch: "feat/e2e-task", timeout: 2)
        check("with no agent up, the text isn't sent", gaveUp != .sent && said.count == 1, "\(gaveUp)")
        check("and the shell got nothing of it", pane.visibleText?.contains(task) != true)

        // A stand-in Claude Code, built as ImagePaste's is: named `node`,
        // run under argv[0] claude, reading raw into a file.
        let got = scratch.appendingPathComponent("task-text")
        let node = scratch.appendingPathComponent("task-node").path
        pane.insertText(
            "printf '#include <stdlib.h>\\nint main(int c, char **v) { return system(v[1]); }\\n' | cc -x c - -o \(node) && "
                + "(exec -a claude \(node) 'stty raw -echo; printf \"> \"; cat > \(got.path)')")
        pane.pressReturn()
        let sent = await app.sendTaskText(task, to: tab, branch: "feat/e2e-task", timeout: 30)
        check("once the agent is up, the text is sent", sent == .sent, "\(sent)")
        let read = await eventually(5) {
            (try? String(contentsOf: got, encoding: .utf8)).map { $0.contains(task) && $0.hasSuffix("\r") } == true
        }
        let bytes = (try? String(contentsOf: got, encoding: .utf8)) ?? "nothing"
        check("the agent reads it, then Return on its own", read, bytes.debugDescription)
        app.taskTextRecorder = nil
        // The stand-in goes with its tab.
        app.closeTabsWithoutAsking([tab])
        await taskTextAtAQuestionChecks(node: node, in: folder)
        await askAgentInANewTabChecks(node: node, in: folder)
    }

    /// Ask Agent's new tab: its question goes to the agent, not to the shell
    /// that is only starting, where the agent's line cleared it.
    private func askAgentInANewTabChecks(node: String, in folder: URL) async {
        let got = scratch.appendingPathComponent("ask-text")
        let line = "(exec -a claude \(node) 'stty raw -echo; printf \"> \"; cat > \(got.path)')"
        guard let tab = app.newTab(in: folder, environment: [:], kubePin: nil, running: line) else { return check("a tab for the question", false) }
        let question = "Bu hata neden oluyor?"
        let outcome = await app.typeOnceUp(AgentText(scrubbing: question), intoAgent: tab, timeout: 30)
        check("Ask Agent's question is typed into its new tab", outcome == .sent, "\(outcome)")
        func read() -> String { (try? String(contentsOf: got, encoding: .utf8)) ?? "" }
        check("once its agent is up, and not sent", await eventually(5) { read().contains(question) } && !read().hasSuffix("\r"), read().debugDescription)
        app.closeTabsWithoutAsking([tab])
    }

    /// An agent slow to draw that asks first whether the folder is trusted:
    /// the text goes neither into the still screen before the question nor
    /// into the question, whose Return would answer it.
    private func taskTextAtAQuestionChecks(node: String, in folder: URL) async {
        app.newTab(in: folder)
        guard let tab = app.store.selected else { return check("a tab for the slow agent", false) }
        let pane = tab.terminal
        let task = "Sepete kupon kodu alanı ekle"
        let answer = scratch.appendingPathComponent("task-answer")
        let got = scratch.appendingPathComponent("task-text-after")
        let script = scratch.appendingPathComponent("slow-agent.sh")
        try? """
        printf 'starting\\n'; sleep 5; stty raw -echo
        printf '\\033[2J\\033[HDo you trust the files in this folder?\\r\\n\\r\\n❯ 1. Yes, I trust this folder\\r\\n  2. No, exit\\r\\n'
        dd bs=1 count=1 of='\(answer.path)' 2>/dev/null
        printf '\\033[2J\\033[H> '; cat > '\(got.path)'
        """.write(to: script, atomically: true, encoding: .utf8)
        func read(_ file: URL) -> String { (try? String(contentsOf: file, encoding: .utf8)) ?? "" }

        pane.insertText("(exec -a claude \(node) \"/bin/sh '\(script.path)'\")")
        pane.pressReturn()
        var outcome: TerminalWindowController.TaskTextOutcome?
        let sending = Task { @MainActor in outcome = await app.sendTaskText(task, to: tab, branch: "feat/e2e-slow", timeout: 30) }
        let asked = await eventually(15) { pane.visibleText?.contains("I trust this folder") == true }
        check("the slow agent asks whether the folder is trusted", asked, String((pane.visibleText ?? "").suffix(200)).debugDescription)
        // Longer than a screen that takes words has to stay as it is.
        await pause(3)
        check("the task doesn't answer the question", read(answer).isEmpty && outcome == nil, "\(read(answer).debugDescription), \(String(describing: outcome))")
        pane.pressReturn()
        check("the person does", await eventually(5) { read(answer) == "\r" }, read(answer).debugDescription)
        let there = await eventually(15) { read(got).contains(task) && read(got).hasSuffix("\r") }
        check("then the task goes to the agent, once", there && read(got).components(separatedBy: task).count == 2, read(got).debugDescription)
        await sending.value
        check("and is said as sent", outcome == .sent, String(describing: outcome))
        app.closeTabsWithoutAsking([tab])
    }
}
#endif
