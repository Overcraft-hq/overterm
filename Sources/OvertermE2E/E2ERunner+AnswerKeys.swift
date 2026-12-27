#if E2E
import AppKit

/// How an agent's question is answered, against a program that takes its
/// keys as Codex's list does: a paste is dropped, a digit's key takes the
/// choice at once and the next approval opens, Return takes the marked
/// choice. Typing the digit as text and pressing Return, as was done,
/// allowed the command that Deny was pressed for.
extension E2ERunner {
    /// The question in `file` printed on `pane`'s screen again. The one
    /// before it may be the same: a mark under it says when this one is
    /// there, spelled so that the typed line doesn't hold it.
    func printAgain(_ file: URL, in pane: TerminalView) async {
        printed += 1
        let mark = "printed-\(printed)"
        pane.insertText("clear; cat '\(file.path)'; printf '\\nprinted-%s\\n' \(printed)")
        pane.pressReturn()
        let there = await eventually(10) { (pane.visibleText ?? "").contains(mark) }
        check("the question is on the screen again", there, String((pane.visibleText ?? "").suffix(120)).debugDescription)
    }

    /// `digit` comes to `pane`'s shell, under a question that was only
    /// `cat`ed, and no Return after it. Its line is cleared again.
    func digitArrives(_ digit: Character, in pane: TerminalView, _ name: String, when answer: () -> Void) async {
        func digits() -> Int {
            let lines = (pane.visibleText ?? "").components(separatedBy: "\n")
            return lines.last { !$0.trimmingCharacters(in: .whitespaces).isEmpty }?.filter { $0 == digit }.count ?? 0
        }
        let before = digits()
        answer()
        let there = await eventually(8) { digits() > before }
        // Longer than a list is given to move its mark there.
        await pause(1.2)
        check(name, there && digits() > before, String((pane.visibleText ?? "").suffix(80)).debugDescription)
        pane.pressControlC()
        _ = await eventually(5) { digits() <= before }
    }

    func answerKeysChecks(agent: Tab, shell: Tab) async {
        // Bash, not zsh: every Mac's own. `takes`: a digit answers.
        // `moves`: it only moves the mark, and Return answers.
        let list = """
            stty -echo -icanon -icrnl min 1 time 0
            printf '\\033[?2004h'
            draw() {
                printf '\\033[2J\\033[H'
                echo 'Would you like to run the following command?'; echo; echo "  \\$ $1"; echo
                n=1
                for label in 'Yes, proceed (y)' "Yes, and don't ask again (p)" 'No, and tell Codex what to do differently (esc)'; do
                    if [ $n = $marked ]; then echo "› $n. $label"; else echo "  $n. $label"; fi
                    n=$((n + 1))
                done
            }
            for command in 'make first' 'make second'; do
                marked=1
                draw "$command"
                while IFS= read -rsn1 key; do
                    case "$key" in
                        $'\\033')
                            sequence=''
                            while IFS= read -rsn1 more; do sequence="$sequence$more"; [ "$more" = '~' ] && break; done
                            if [ "$sequence" = '[200~' ]; then while IFS= read -rsn1 more; do [ "$more" = '~' ] && break; done; fi ;;
                        [1-3])
                            if [ "$1" = takes ]; then echo "$command: $key" >> "$2"; break; fi
                            marked=$key; draw "$command" ;;
                        ''|$'\\r') echo "$command: $marked" >> "$2"; break ;;
                    esac
                done
            done
            printf '\\033[?2004l\\033[2J\\033[H'; stty sane
            echo 'all answered'
            """
        let script = out("list.sh")
        try? list.write(to: script, atomically: true, encoding: .utf8)
        let pane = agent.askingTerminal

        /// The question of `command` on the screen, the tab waiting: its card's.
        func asked(_ command: String) async -> AgentPrompt? {
            let shown = await eventually(10) { AgentPrompt.question(in: pane.visibleText ?? "")?.preview == ["$ \(command)"] }
            guard shown else { return nil }
            agent.activity.seen()
            agent.activity.handle(.notification(title: "Codex", body: "Approval requested"), visible: false)
            app.refreshInbox()
            return app.inbox.entries.first { $0.id == agent.id }?.prompt
        }
        for kind in ["takes", "moves"] {
            let record = out("answers-\(kind).txt")
            func answers() -> [String] { ((try? String(contentsOf: record, encoding: .utf8)) ?? "").split(separator: "\n").map(String.init) }
            pane.insertText("clear; /bin/bash '\(script.path)' \(kind) '\(record.path)'")
            pane.pressReturn()
            guard let first = await asked("make first"), let deny = first.deny else {
                return check("a list that \(kind) the digit asks", false, String((pane.visibleText ?? "").suffix(200)).debugDescription)
            }
            check("Deny is pressed at a list that \(kind) the digit", app.answer(deny, in: agent.id))
            check(
                "and it is the No that arrives", await eventually(8) { !answers().isEmpty } && answers() == ["make first: 3"],
                answers().joined(separator: " | "))
            // The next approval has opened: nothing pressed for the first may answer it.
            await pause(2)
            check("the next approval is still asked", answers().count == 1, answers().joined(separator: " | "))
            guard let second = await asked("make second"), let yes = second.default else {
                return check("the second approval is read", false, String((pane.visibleText ?? "").suffix(200)).debugDescription)
            }
            check("the marked choice is pressed", app.answer(yes, in: agent.id))
            check(
                "and answers once", await eventually(8) { answers().count == 2 } && answers().last == "make second: 1",
                answers().joined(separator: " | "))
            check("the list ends", await eventually(8) { (pane.visibleText ?? "").contains("all answered") })
        }
        agent.activity.seen()
        app.refreshInbox()
    }
}
#endif
