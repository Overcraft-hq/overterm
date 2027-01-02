import XCTest

@testable import OvertermCore

/// What Overgit does to history for the person, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): an earlier commit edited, and
/// the way back from the last move. Every branch and hash here is made up.
final class GitHistoryAnswerTests: XCTestCase {
    static func commit(_ sha: String, parents: [String], subject: String = "Subject", head: Bool = false) -> Commit {
        Commit(
            sha: sha, shortSHA: String(sha.prefix(7)), parents: parents, author: "", authorEmail: "", date: Date(timeIntervalSince1970: 0),
            relative: "", subject: subject, body: "", refs: head ? [CommitRef(kind: .branch, name: "main", isHead: true)] : [])
    }

    func testHistoryEdit() {
        let a = "aaaaaaaaaa", b = "bbbbbbbbbb", c = "cccccccccc", d = "dddddddddd"
        let edits: [(String, OvergitHistoryEdit)] = [("reword", .reword), ("squash", .squashIntoParent), ("fixup", .fixup(into: b)), ("drop", .drop)]
        var cases: [SharedAnswers.Case] = []
        for (name, edit) in edits {
            for target in [a, c, d] {
                let commit = Self.commit(target, parents: target == a ? [] : [target == c ? b : c], subject: "Do \(target.prefix(1))")
                let question = edit.question(commit, branch: "feat/x", rewritten: target == d ? 1 : 3, pushed: target == c ? 2 : target == a ? 1 : 0)
                cases.append(
                    SharedAnswers.Case(
                        ["edit": name, "commit": target],
                        [
                            "title": edit.title(commit), "oldest": edit.oldest(commit) ?? NSNull(),
                            "todo": edit.todo(commit: target, commits: [a, b, c, d], amend: "git commit --amend -F '/tmp/m'") ?? NSNull(),
                            "todoNoAmend": edit.todo(commit: target, commits: [a, b, c, d], amend: nil) ?? NSNull(),
                            "question": [question.title, question.detail],
                        ] as [String: Any]))
            }
        }
        cases.append(
            SharedAnswers.Case(
                ["edit": "missing", "commit": "zzz"], OvergitHistoryEdit.drop.todo(commit: "zzz", commits: [a], amend: nil) ?? NSNull()))
        SharedAnswers.check("git", "history-edit", cases)
        SharedAnswers.check(
            "git", "history-edit-arguments",
            [b, NSNull()].map { (base: Any) in
                let base = base as? String
                return SharedAnswers.Case(
                    ["base": base ?? NSNull()] as [String: Any],
                    [
                        "range": OvergitHistoryEdit.rangeArguments(base: base), "unpushed": OvergitHistoryEdit.unpushedArguments(base: base),
                        "rebase": OvergitHistoryEdit.rebaseArguments(base: base), "parent": OvergitHistoryEdit.parentArguments(a),
                        "message": OvergitHistoryEdit.messageArguments(a),
                        "environment": OvergitHistoryEdit.environment(todo: URL(fileURLWithPath: "/tmp/it's todo")),
                        "amend": OvergitHistoryEdit.amendCommand(message: URL(fileURLWithPath: "/tmp/msg file")),
                    ] as [String: Any])
            })
        SharedAnswers.check(
            "git", "history-edit-linear",
            ["a\nb a\nc b\n", "a\nm a x\n", "", "\n\na\n"].map { SharedAnswers.Case(["output": $0], OvergitHistoryEdit.linear($0) ?? NSNull()) })
        SharedAnswers.check(
            "git", "history-edit-squashed",
            [("Parent\n\nBody\n", " Child \n"), ("", "Only"), ("", "")].map {
                SharedAnswers.Case(["parent": $0, "commit": $1], OvergitHistoryEdit.squashedMessage(parent: $0, commit: $1))
            })
        let loaded = [
            Self.commit("x1", parents: ["x0"]), Self.commit("h3", parents: ["h2", "s9"], head: true), Self.commit("h2", parents: ["h1"]),
            Self.commit("s9", parents: ["h1"]), Self.commit("h1", parents: ["gone"]),
        ]
        SharedAnswers.check(
            "git", "history-edit-branch-line",
            [
                SharedAnswers.Case(["case": "loaded"], OvergitHistoryEdit.branchLine(loaded).map(\.sha)),
                SharedAnswers.Case(["case": "no head"], OvergitHistoryEdit.branchLine([Self.commit("x", parents: [])]).map(\.sha)),
            ])
    }

    func testUndo() {
        let undos: [(String, OvergitUndo)] = [
            ("moved", OvergitUndo(.moved(branch: "main", from: "0123456789", to: "fedcba9876"), what: "Reset to fedcba9")),
            ("detached", OvergitUndo(.moved(branch: nil, from: "0123456789", to: "fedcba9876"), what: "Pull")),
            ("branch", OvergitUndo(.deletedBranch(name: "feat/x", sha: "abc"), what: "Delete of feat/x")),
            ("stash", OvergitUndo(.droppedStash(sha: "def", message: "On main: wip"), what: "Drop of stash")),
        ]
        SharedAnswers.check(
            "git", "undo",
            undos.map { name, undo in
                let question = undo.question(branch: name == "detached" ? nil : "main")
                return SharedAnswers.Case(
                    ["case": name],
                    [
                        "title": undo.title, "arguments": undo.arguments, "question": [question.title, question.detail],
                        "applies": [
                            undo.stillApplies(branch: "main", head: "fedcba9876"), undo.stillApplies(branch: nil, head: "fedcba9876"),
                            undo.stillApplies(branch: "main", head: "0123456789"),
                        ],
                    ] as [String: Any])
            })
        let commit = Self.commit("0123456789abcdef", parents: [])
        let commands: [(String, OvergitCommand)] = [
            ("pull", .pull(rebase: true)), ("merge", .merge("feat/x")), ("rebase", .rebase(onto: "origin/main")), ("cherry", .cherryPick(commit)),
            ("revert", .revert(commit)), ("reset", .reset(commit, .hard)), ("here", .resetHere("fedcba9876543")), ("edit", .editHistory(commit, .drop)),
            ("continue", .continueOperation), ("fetch", .fetch), ("push", .push),
        ]
        SharedAnswers.check(
            "git", "undo-what", commands.map { name, command in SharedAnswers.Case(["command": name], OvergitUndo.what(command) ?? NSNull()) })
        let outputs = [
            "0123456789abcdef\00123456\0HEAD@{0}\0reset: moving to HEAD~1\02 minutes ago\nfedcba9876543210\0fedcba9\0HEAD@{1}\0commit: Fix\0an hour ago\n",
            "short\0s\0HEAD@{0}\0x\0now\n", "0123456789\0a\0b\0c\n", "",
        ]
        SharedAnswers.check(
            "git", "reflog",
            outputs.map { output in
                SharedAnswers.Case(
                    ["output": output],
                    ReflogEntry.parse(output).map { [$0.sha, $0.shortSHA, $0.selector, $0.subject, $0.relative] })
            } + [SharedAnswers.Case(["output": "arguments"], [ReflogEntry.arguments(), ReflogEntry.arguments(limit: 5), OvergitUndo.headArguments])])
    }
}
