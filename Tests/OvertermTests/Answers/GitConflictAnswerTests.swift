import XCTest

@testable import OvertermCore

/// What Overterm reads and says of a merge's conflicts, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): a conflicted path by status's
/// two letters, the markers left in a file, `MERGE_MSG`'s list, the
/// Conflicts group's words, the agent's brief, and whether two branches
/// would conflict (`merge-tree`). Every path and branch here is made up.
final class GitConflictAnswerTests: XCTestCase {
    func testMergeConflict() {
        let codes: [Any] = ["UU", "AA", "DD", "AU", "UA", "DU", "UD", "XY", "U", "UUU", NSNull()]
        let titles = (ours: "Keep main’s Version", theirs: "Take the Merged Branch’s Version")
        SharedAnswers.check(
            "git", "merge-conflict",
            codes.map { code in
                let conflict = MergeConflict(code: code as? String)
                let answer: Any =
                    conflict.map {
                        [
                            "oursMissing": $0.oursMissing, "theirsMissing": $0.theirsMissing, "hasMarkers": $0.hasMarkers, "summary": $0.summary,
                            "takeOurs": $0.arguments(taking: .ours, path: "src/a b.swift"), "takeTheirs": $0.arguments(taking: .theirs, path: "-x"),
                            "titleOurs": MergeConflict.takeTitle(.ours, $0, titles), "titleTheirs": MergeConflict.takeTitle(.theirs, $0, titles),
                        ] as [String: Any]
                    } ?? ["titleOurs": MergeConflict.takeTitle(.ours, nil, titles), "titleTheirs": MergeConflict.takeTitle(.theirs, nil, titles)]
                return SharedAnswers.Case(["code": code], answer)
            })
    }

    func testMarkers() {
        let texts = [
            "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feat\nb\n<<<<<<<\nx\n>>>>>>>\n",
            "<<<<<<< HEAD\nunclosed\n",
            ">>>>>>> close only\n",
            "<<<<<<< one\n<<<<<<< two\n>>>>>>> end\n",
            "<<<<<<<< eight\n>>>>>>> x\n",
            "<<<<<<<x\n>>>>>>>\n",
            "text\r\n<<<<<<< HEAD\r\nx\r\n>>>>>>> b\r\n",
            "",
            "no markers at all",
            "  <<<<<<< indented\n>>>>>>>\n",
            "<<<<<<< a\u{2028}>>>>>>> b\n",
        ]
        SharedAnswers.check(
            "git", "conflict-markers",
            texts.map { text in
                let count = ConflictMarkers.count(in: text)
                return SharedAnswers.Case(["text": text], ["conflicts": count.conflicts, "firstLine": count.firstLine.map { $0 as Any } ?? NSNull()])
            })
        let messages = [
            "Merge branch 'feat'\n\n# Conflicts:\n#\tsrc/a.swift\n#\tb c.txt\n",
            "Merge\n# Conflicts:\n#\n#\ta.swift\n#\n#\tb.swift\n",
            "Revert\n\n  # Conflicts:  \n#\tx\n# It looks like you may be committing a merge.\n#\ty\n",
            "No list here\n#\tsrc/a.swift\n",
            "# Conflicts:\n#\t\n#\tz\n",
            "",
        ]
        SharedAnswers.check(
            "git", "conflict-list", messages.map { SharedAnswers.Case(["text": $0], MergeConflictList.parse(mergeMessage: $0)) })
    }

    func testProgress() {
        func file(_ path: String, _ code: String) -> ChangedFile {
            GitStatus.parse(porcelainZ: "\(code) \(path)\0").first!
        }
        let unresolved = [file("src/b.swift", "UU"), file("file10.txt", "AA"), file("gone.swift", "DU"), file("x.swift", "UU")]
        let markers: [String: ConflictMarkers.Count] = [
            "src/b.swift": .init(conflicts: 2, firstLine: 4), "file10.txt": .init(conflicts: 1, firstLine: 1), "x.swift": .init(conflicts: 0, firstLine: nil),
        ]
        let cases: [(Any, [ChangedFile], [String])] = [
            ("merge", unresolved, ["file2.txt", "src/b.swift", "a.swift"]),
            ("rebase", [], ["a.swift"]),
            (NSNull(), unresolved.prefix(1).map { $0 }, []),
            ("cherryPick", [], []),
        ]
        SharedAnswers.check(
            "git", "conflict-progress",
            cases.map { operation, files, known in
                let progress = ConflictProgress(
                    operation: (operation as? String).flatMap(GitInProgress.init(rawValue:)), unresolved: files, known: Set(known), markers: markers)
                return SharedAnswers.Case(
                    ["operation": operation, "unresolved": files.map { ["path": $0.path, "code": $0.unmerged ?? NSNull()] as [String: Any] }, "known": known.sorted()],
                    [
                        "all": progress.all, "resolved": progress.resolved, "resolvedCount": progress.resolvedCount, "isEmpty": progress.isEmpty,
                        "counter": progress.counter, "details": files.map(progress.detail(of:)),
                        "brief": ConflictBrief.text(progress, branch: "feat/a"), "briefDetached": ConflictBrief.text(progress, branch: nil),
                    ])
            })
    }

    func testWorktreeConflicts() {
        let versions = [
            "git version 2.39.3 (Apple Git-146)", "git version 2.38.0", "git version 2.37.9", "git version 3.0", "git version 10.1.2.windows.1",
            "git version abc", "", "2.45.1", "git version 2",
        ]
        SharedAnswers.check(
            "git", "merge-tree-version",
            versions.map { output in
                SharedAnswers.Case(
                    ["output": output],
                    [
                        "version": WorktreeConflicts.version(output).map { [$0.major, $0.minor] } ?? NSNull(),
                        "supported": WorktreeConflicts.supported(output).map { $0 as Any } ?? NSNull(), "unsupported": WorktreeConflicts.unsupported(version: output),
                    ] as [String: Any])
            })
        let tree = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
        let outputs = [
            "\(tree)\0src/a.swift\0b.swift\0src/a.swift\0",
            "\(tree)\n\0",
            "\(tree)\0\nc.swift\n\0",
            "\(tree.prefix(39))\0a\0",
            "fatal: not something we can merge\n",
            "",
            "\(tree)zz\0a\0",
            "\0\(tree)\0a\0",
        ]
        SharedAnswers.check(
            "git", "merge-tree",
            outputs.map { SharedAnswers.Case(["output": $0], WorktreeConflicts.parse($0) ?? NSNull()) })
        SharedAnswers.check(
            "git", "merge-tree-pairs",
            [(["main", "a", "b", "c"], 10), (["main", "a", "b", "c"], 4), (["x"], 5), ([String](), 5), (["a", "b"], 0)].map { branches, limit in
                SharedAnswers.Case(
                    ["branches": branches, "limit": limit], WorktreeConflicts.pairs(branches, limit: limit).map { [$0.0, $0.1] })
            })
        SharedAnswers.check(
            "git", "merge-tree-key",
            [("a1", "b2"), ("b2", "a1"), ("x", "x")].map { SharedAnswers.Case(["a": $0, "b": $1], WorktreeConflicts.key($0, $1)) })
        SharedAnswers.check(
            "git", "merge-tree-arguments", [("feat/a", "main")].map { SharedAnswers.Case(["ours": $0, "theirs": $1], WorktreeConflicts.arguments($0, $1)) })
        let lists: [[WorktreeConflict]] = [
            [WorktreeConflict(other: "origin/main", files: ["src/auth.swift"], isBase: true)],
            [WorktreeConflict(other: "main", files: ["src/auth.swift", "b.swift", "c.swift"], isBase: true)],
            [WorktreeConflict(other: "feat/login", files: [], isBase: false)],
            [
                WorktreeConflict(other: "feat/login", files: ["a.swift"], isBase: false),
                WorktreeConflict(other: "origin/main", files: (1...10).map { "f\($0).swift" }, isBase: true),
            ],
            [],
        ]
        SharedAnswers.check(
            "git", "worktree-conflict",
            lists.map { list in
                SharedAnswers.Case(
                    ["conflicts": list.map { ["other": $0.other, "files": $0.files, "isBase": $0.isBase] as [String: Any] }],
                    ["summary": WorktreeConflict.summary(list).map { $0 as Any } ?? NSNull(), "help": WorktreeConflict.help(list)])
            })
    }
}
