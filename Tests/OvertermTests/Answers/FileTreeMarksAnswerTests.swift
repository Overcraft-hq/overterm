import XCTest

@testable import Overterm
@testable import OvertermCore

/// What the file tree marks of a checkout's changes, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): each changed file's mark, each
/// folder above it with the worst under it. Every path here is made up.
final class FileTreeMarksAnswerTests: XCTestCase {
    private static let kinds: [String: ChangedFile.Kind] = [
        "modified": .modified, "added": .added, "deleted": .deleted, "renamed": .renamed,
        "untracked": .untracked, "conflicted": .conflicted, "typeChanged": .typeChanged,
    ]

    private static func name(_ mark: FileMark) -> String {
        switch mark {
        case .untracked: "untracked"
        case .added: "added"
        case .modified: "modified"
        case .conflicted: "conflicted"
        }
    }

    func testMarks() {
        let cases: [[[String]]] = [
            [],
            [["a.rs", "modified"]],
            [["src/a.rs", "untracked"], ["src/b.rs", "modified"]],
            [["src/deep/x/y.rs", "added"], ["src/z.rs", "untracked"]],
            [["gone/old.rs", "deleted"]],
            [["gone/old.rs", "deleted"], ["gone/new.rs", "untracked"]],
            [["a/b.rs", "conflicted"], ["a/c.rs", "modified"], ["a/d/e.rs", "added"]],
            [["new/", "untracked"]],
            [["r/n.rs", "renamed"], ["t/k", "typeChanged"]],
            [["x.rs", "added"], ["x.rs", "modified"]],
            [["", "modified"], ["/", "untracked"]],
            [["sp ace/é.rs", "modified"]],
        ]
        SharedAnswers.check(
            "git", "tree-marks",
            cases.map { pairs in
                let changed = pairs.map { pair in
                    ChangedFile(path: pair[0], originalPath: nil, kind: Self.kinds[pair[1]]!, isStaged: false, hasUnstaged: true)
                }
                let marks = FileTreeMarks(root: URL(fileURLWithPath: "/w/shop"), changed: changed)
                return SharedAnswers.Case(
                    ["changed": pairs],
                    ["files": marks.files.mapValues(Self.name), "folders": marks.folders.mapValues(Self.name)])
            })
    }
}
