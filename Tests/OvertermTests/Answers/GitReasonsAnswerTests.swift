import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore

/// By Reason and the composer's Draft, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a checkout's diff cut into files, hunks under the
/// reason of the edit that made them, a group's patch, a reason as a
/// subject; the recent log read, the repository's style and area, and the
/// draft written from them. Every edit and commit is made up.
final class GitReasonsAnswerTests: XCTestCase {
    /// `{"reason", "agent", "time", "hunks": [[oldStart, oldLines, newStart, newLines]]}`.
    private static func edit(_ item: [String: Any]) -> AgentEdit {
        let hunks = (item["hunks"] as? [[Int]] ?? []).map { AgentEdit.Hunk(oldStart: $0[0], oldLines: $0[1], newStart: $0[2], newLines: $0[3]) }
        let reason = (item["reason"] as? String).map {
            AgentEdit.Reason(text: $0, source: .said, agent: Agent(rawValue: item["agent"] as? String ?? "claude") ?? .claude)
        }
        return AgentEdit(
            path: "/r/x", tool: "Edit", time: (item["time"] as? Int).map { Date(timeIntervalSince1970: TimeInterval($0)) }, session: "s", hunks: hunks,
            created: false, reason: reason)
    }

    private static let diff = """
        diff --git a/a b.txt b/a b.txt
        index 1..2 100644
        --- a/a b.txt
        +++ b/a b.txt
        @@ -1 +1 @@
        -x
        +y
        diff --git a/c.txt b/c.txt
        index 1..2 100644
        --- a/c.txt
        +++ b/c.txt
        @@ -1,3 +1,3 @@
         one
        -two
        +TWO
        @@ -10 +10,2 @@
         ten
        +eleven
        diff --cc conflicted.txt
        @@@ -1 -1 +1 @@@
        diff --git a/mode.sh b/mode.sh
        old mode 100644
        new mode 100755
        diff --git a/gone.txt b/gone.txt
        deleted file mode 100644
        --- a/gone.txt
        +++ /dev/null
        @@ -1 +0,0 @@
        -bye

        """

    func testFiles() {
        let cases: [(String, [String])] = [
            (Self.diff, ["a b.txt", "c.txt", "conflicted.txt", "mode.sh", "gone.txt"]), (Self.diff, ["c.txt"]), ("", ["a"]),
            ("diff --git a/x b/y\n--- a/x\n+++ b/y\n@@ -1 +1 @@\n-a\n+b\n", ["x", "y"]),
            ("prefix\ndiff --git a/p.txt b/p.txt\n--- a/p.txt\n+++ b/p.txt\n@@ -1 +1 @@\n-a\n+b", ["p.txt"]),
            ("diff --git a/é.txt b/é.txt\n--- a/é.txt\n+++ b/é.txt\n@@ -1 +1 @@\n-a\n+b\n", ["é.txt"]),
        ]
        SharedAnswers.check(
            "git", "reasons-files",
            cases.map { diff, paths in
                SharedAnswers.Case(
                    ["diff": diff, "paths": paths],
                    ReasonGroups.files(diff: diff, paths: paths).map { ["path": $0.path, "header": $0.header, "hunks": $0.hunks, "untracked": $0.untracked] })
            })
    }

    func testNewLines() {
        let hunks = [
            "@@ -10 +10,2 @@\n", "@@ -4,2 +3,0 @@ func\n", "@@ -1 +1 @@\n", "@@ -0,0 +0,0 @@\n", "@@ -1 +x @@", "@@ -1,2 +5,x @@", "@ -1 +1 @", "@@ -1\n", "@@ -3 +7,1",
            "", "@@ -1,1 +2,3,4 @@",
        ]
        SharedAnswers.check(
            "git", "reasons-new-lines",
            hunks.map { SharedAnswers.Case(["hunk": $0], ReasonGroups.newLines(ofHunk: $0).map { [$0.lowerBound, $0.upperBound] } ?? NSNull()) })
    }

    nonisolated(unsafe) private static let editLists: [[[String: Any]]] = [
        [["reason": "first", "time": 1, "hunks": [[50, 3, 50, 3]]], ["reason": "second", "time": 2, "hunks": [[5, 1, 5, 11]]]],
        [["reason": "b", "time": 5, "hunks": [[1, 0, 1, 2]]], ["reason": "a", "time": 1, "hunks": [[10, 2, 10, 0], [20, 1, 20, 1]]]],
        [["reason": "same time a", "time": 3, "hunks": [[1, 1, 1, 1]]], ["reason": "same time b", "time": 3, "hunks": [[1, 1, 1, 3]]]],
        [["reason": "no time", "hunks": [[4, 1, 4, 2]]], ["reason": "timed", "time": 1, "hunks": [[1, 1, 1, 1]]]], [],
    ]

    func testCurrentLines() {
        SharedAnswers.check(
            "git", "reasons-current-lines",
            Self.editLists.map { list in
                SharedAnswers.Case(list, ReasonGroups.currentLines(list.map(Self.edit)).map { $0.map { [$0.lowerBound, $0.upperBound] } })
            })
    }

    func testGroups() {
        let f =
            ["path": "f.txt", "header": "diff --git a/f.txt b/f.txt\n--- a/f.txt\n+++ b/f.txt\n", "hunks": ["@@ -2 +2 @@\n-a\n+A\n", "@@ -40 +40 @@\n-b\n+B\n", "@@ -90 +90 @@\n-c\n+C\n"]]
            as [String: Any]
        let s = ["path": "s.txt", "header": "h\n", "hunks": ["@@ -1 +1 @@\n-a\n+b\n", "@@ -9 +9 @@\n-c\n+d\n"]] as [String: Any]
        let n = ["path": "n.txt", "untracked": true] as [String: Any]
        let o = ["path": "o.txt", "untracked": true] as [String: Any]
        let m = ["path": "m.txt", "header": "h2", "hunks": ["@@ -1 +1 @@\n-a\n+b"]] as [String: Any]
        let cases: [([[String: Any]], [String: [[String: Any]]])] = [
            (
                [f],
                [
                    "f.txt": [
                        ["reason": "Fix the parser.", "time": 1, "hunks": [[1, 5, 1, 5]]], ["reason": "Rename the flag", "time": 2, "hunks": [[38, 5, 38, 5]]],
                        ["reason": "Let me tidy the header. Then more.", "time": 3, "hunks": [[1, 4, 1, 4]]],
                    ]
                ]
            ),
            (
                [s, n, o],
                ["s.txt": [["reason": "a subagent's", "time": 1]], "n.txt": [["reason": "old", "time": 1], ["reason": "Add the file", "time": 5]]]
            ),
            ([["path": "f.txt", "header": "h\n", "hunks": ["@@ -50 +61 @@\n-x\n+y\n"]]], ["f.txt": Self.editLists[0]]),
            (
                [f, m],
                [
                    "f.txt": [["reason": "Same words", "agent": "claude", "time": 2, "hunks": [[1, 3, 1, 3]]], ["reason": "Same words", "agent": "codex", "time": 4, "hunks": [[39, 2, 39, 2]]]],
                    "m.txt": [["reason": "Same words", "agent": "claude", "time": 9, "hunks": [[1, 1, 1, 1]]], ["time": 10, "hunks": [[1, 1, 1, 1]]]],
                ]
            ),
            ([f], [:]), ([n], ["n.txt": [["time": 4]]]), ([s], ["s.txt": [["reason": "untimed", "hunks": [[1, 1, 1, 1]]], ["reason": "timed", "time": 1, "hunks": [[9, 1, 9, 1]]]]]),
        ]
        SharedAnswers.check(
            "git", "reasons-groups",
            cases.map { files, edits in
                let made = files.map {
                    ReasonGroups.FileChanges(
                        path: $0["path"] as! String, header: $0["header"] as? String ?? "", hunks: $0["hunks"] as? [String] ?? [], untracked: $0["untracked"] as? Bool ?? false)
                }
                let groups = ReasonGroups.groups(made, edits: edits.mapValues { $0.map(Self.edit) })
                let answer = groups.map { group -> [String: Any] in
                    let patch = ReasonGroups.patch(for: group, in: made)
                    return [
                        "id": group.id, "reason": group.reason.map { ["text": $0.text, "agent": $0.agent.rawValue] } ?? NSNull(),
                        "time": group.time.map { Int($0.timeIntervalSince1970) } ?? NSNull(), "summary": group.summary, "message": group.message,
                        "items": group.items.map {
                            ["id": $0.id, "label": $0.label, "hunk": $0.hunk ?? NSNull(), "lines": $0.lines.map { [$0.lowerBound, $0.upperBound] } ?? NSNull()] as [String: Any]
                        },
                        "patch": patch.patch, "untracked": patch.untracked,
                    ]
                }
                return SharedAnswers.Case(["files": files, "edits": edits], answer)
            })
    }

    func testMessage() {
        let reasons = [
            "Now let me fix the off-by-one in the pager.\nMore here.", "I'll add a test: it fails first", "a.txt stops at two; the count goes on to three.",
            String(repeating: "word ", count: 30), "", "\n\nLet me", "Okay, ship it", "fooBar is renamed", "über alles", "ßharp start", "  leading spaces. ok",
            "Now Now let me twice", "trailing,;:.", String(repeating: "x", count: 100), "émile écrit", "Next, the end: really", "ǆungla",
            "a\r\nb", "Wörd. More", "Now let me ",
        ]
        SharedAnswers.check("git", "reasons-message", reasons.map { SharedAnswers.Case(["reason": $0], ReasonGroups.message($0)) })
    }

    func testLog() {
        let texts = [
            "\u{1E}diff: one\u{0}\nSources/a.swift\u{0}Sources/b \"ç\".swift\u{0}\u{0}\u{1E}Second subject\u{0}\nREADME.md\u{0}", "", "\u{1E}\u{0}\n",
            "\u{1E}  spaced subject  \u{0}\na\u{0}b\u{0}", "\u{1E}no files\u{0}", "\u{1E}many\u{0}\n" + (0..<60).map { "f\($0)" }.joined(separator: "\u{0}") + "\u{0}",
            "garbage before\u{1E}s\u{0}\nx\u{0}",
        ]
        SharedAnswers.check(
            "git", "draft-log",
            texts.map { text in
                SharedAnswers.Case(["text": text], CommitDraftWriter.parseLog(text).map { ["subject": $0.subject, "files": $0.files] as [String: Any] })
            })
        SharedAnswers.check("git", "draft-log-arguments", [SharedAnswers.Case([:] as [String: Any], CommitDraftWriter.logArguments)])
    }

    func testArea() {
        let subjects = [
            "diff: cards fold", "build/ci: pin it", "Fix the thing", "Note to self: this is a sentence", "diff: ", "a: b", ": nothing", "-dash: x", "_u: x",
            "1abc: x", String(repeating: "a", count: 30) + ": x", String(repeating: "a", count: 31) + ": x", "tab:no space", "ünï: code", "a b: c", "area:  ",
            "x: y: z",
        ]
        SharedAnswers.check("git", "draft-area", subjects.map { SharedAnswers.Case(["subject": $0], CommitDraftWriter.area(of: $0) ?? NSNull()) })
    }

    nonisolated(unsafe) private static let areaLog: [[String: Any]] = [
        ["subject": "diff: cards fold past eight files", "files": ["Sources/Overterm/Diff/DiffModel.swift"]],
        ["subject": "tabs: a new tab joins no island", "files": ["Sources/Overterm/Tabs/TabStore.swift"]],
        ["subject": "diff: the badge counts renames once", "files": ["Sources/Overterm/Diff/DiffPanelView.swift"]],
        ["subject": "docs: the changes pane", "files": ["docs/architecture.md"]],
    ]

    private static func recent(_ items: [[String: Any]]) -> [CommitDraftWriter.RecentCommit] {
        items.map { CommitDraftWriter.RecentCommit(subject: $0["subject"] as! String, files: $0["files"] as? [String] ?? []) }
    }

    func testStyle() {
        let lists = [
            Self.areaLog.map { $0["subject"] as! String }, ["Add the thing.", "Fix the other.", "Remove a third."], ["diff: one"], [], ["a: B", "b: C", "c: d."],
            ["x: y", "Plain one", "Another", "z: w", "q: r"], ["1 thing", "2 things", "Three"], ["ünï: émile", "ö: über", "a: Énorme"],
        ]
        SharedAnswers.check(
            "git", "draft-style",
            lists.map { subjects in
                let style = CommitDraftWriter.style(of: subjects)
                return SharedAnswers.Case(["subjects": subjects], ["areaPrefixed": style.areaPrefixed, "lowercase": style.lowercase, "period": style.period])
            })
    }

    func testAreaFor() {
        let cases: [([String], [[String: Any]])] = [
            (["Sources/Overterm/Diff/DiffModel.swift"], Self.areaLog), (["Sources/Overterm/Tabs/Tab.swift"], Self.areaLog),
            (["Tools/Lint/a.sh", "Tools/Lint/b.sh"], []), (["a.txt"], []), (["docs/architecture.md", "Sources/Overterm/Diff/X.swift"], Self.areaLog),
            (["Sources/Overterm/Diff/X.swift", "Sources/Overterm/Tabs/Y.swift"], Self.areaLog), (["Lib/Deep/A/x", "Lib/Deep/B/y"], []),
            (["new/place.txt"], Self.areaLog), (["Sources/x.swift"], [["subject": "one: a", "files": ["Sources/y.swift"]], ["subject": "two: b", "files": ["Sources/z.swift"]]]),
        ]
        SharedAnswers.check(
            "git", "draft-area-for",
            cases.map { paths, recent in
                SharedAnswers.Case(["paths": paths, "recent": recent], CommitDraftWriter.area(for: paths, recent: Self.recent(recent)) ?? NSNull())
            })
    }

    func testDraft() {
        let plain = ["Add one.", "Fix two.", "Drop three."].map { ["subject": $0, "files": [String]()] as [String: Any] }
        let cases: [([String], [String: [[String: Any]]], [[String: Any]])] = [
            (
                ["Sources/Overterm/Diff/DiffModel.swift"],
                ["Sources/Overterm/Diff/DiffModel.swift": [["reason": "Now let me make the draft button fill the message. Then test.", "time": 1000]]], Self.areaLog
            ),
            (
                ["a.txt", "b.txt", "c.txt", "d.txt"],
                ["a.txt": [["reason": "Count to three.", "time": 1001]], "b.txt": [["reason": "Count to three.", "time": 1002]], "c.txt": [["reason": "Say hello.", "time": 1003]]],
                plain
            ),
            (["x/a.txt"], [:], []), (["a", "b", "c"], [:], []), ([], [:], []), (["x/a.txt", "y/b.txt"], [:], plain),
            (
                ["Sources/Overterm/Diff/DiffModel.swift"],
                ["Sources/Overterm/Diff/DiffModel.swift": [["reason": String(repeating: "word ", count: 30), "time": 1000]]], Self.areaLog
            ),
            (["p.txt", "q.txt"], ["p.txt": [["reason": "Older", "time": 1]], "q.txt": [["reason": "Newer", "time": 2]]], []),
            (["p.txt"], ["p.txt": [["reason": "", "time": 1]]], []), (["p.txt"], ["p.txt": [["time": 1]]], []),
            (["p.txt", "q.txt", "r.txt"], ["p.txt": [["reason": "README gets a line"]], "q.txt": [["reason": "Fix it"]], "r.txt": [["reason": "fix it"]]], Self.areaLog),
            (["a/b/"], [:], []),
        ]
        SharedAnswers.check(
            "git", "draft",
            cases.map { files, reasons, recent in
                SharedAnswers.Case(
                    ["files": files, "reasons": reasons, "recent": recent],
                    CommitDraftWriter.draft(files: files, reasons: reasons.mapValues { $0.map(Self.edit) }, recent: Self.recent(recent)))
            })
    }

    func testCased() {
        let texts = ["README gets a line", "Add it", "add it", "fooBar x", "a.txt y", "Émile", "émile", "", " leading", "ßtart", "X", "x", "ǅx", "Ab1 c"]
        var cases: [SharedAnswers.Case] = []
        for text in texts {
            cases.append(
                SharedAnswers.Case(
                    ["text": text], ["lower": CommitDraftWriter.cased(text, lowercase: true), "upper": CommitDraftWriter.cased(text, lowercase: false)]))
        }
        SharedAnswers.check("git", "draft-cased", cases)
    }
}
