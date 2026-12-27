import XCTest

@testable import Overterm
@testable import OvertermCore

/// Run… on a file, for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// `FileSnippets`' `{{file}}`, `{{line}}` and `{{selection}}` filled and
/// quoted, and the line typed into a shell elsewhere. Every path and command
/// here is made up.
@MainActor
final class FileSnippetsAnswerTests: XCTestCase {
    // MARK: FileSnippets

    static let commands = [
        "", "vim +{{line}} {{file}}", "echo {{ selection }}", "deploy {{service}}", "echo file", "{{file}} {{file}} {{line}}",
        "go test {{file}} -run {{selection}} {{count}}", "{{ file }}:{{line}}", "{{bad name}} {{file}}", "{{}} {{x}", "{{é}} {{file}}",
    ]

    func testFileSnippets() {
        SharedAnswers.check(
            "snippets", "file-placeholders",
            Self.commands.map { .init($0, ["placeholders": FileSnippets.placeholders(in: $0), "aboutAFile": FileSnippets.isAboutAFile($0)]) })

        let values: [(String, String?, Int?, String?)] = [
            ("/repo/acme/src/my file.swift", "/repo/acme", 12, "it's"), ("/repo/acme/a.go", "/repo/acme", nil, ""),
            ("/repo/acme/x\ny", "/repo/acme", nil, nil), ("/repo/acme/a.go", nil, 0, "plain"), ("/repo/acme", "/repo/acme", -1, nil),
            ("/repo/acme/./b/../c.txt", "/repo/acme/", 3, "two\nlines"), ("/repo/other/c.txt", "/repo/acme", 7, "$(rm -rf ~)"),
            ("/repo/acme/café.md", "/repo/acme", 1, "naïve"), ("/repo/acme/a b'c", "/repo/acme", 2, "é\u{202E}"),
            ("/repo/acme-2/x", "/repo/acme", nil, nil),
        ]
        SharedAnswers.check(
            "snippets", "file-values",
            values.map { file, root, line, selection in
                .init(
                    ["file": file, "root": root as Any? ?? NSNull(), "line": line as Any? ?? NSNull(), "selection": selection as Any? ?? NSNull()],
                    FileSnippets.values(
                        file: URL(fileURLWithPath: file), root: root.map { URL(fileURLWithPath: $0) }, line: line, selection: selection))
            })

        let fills: [(String, [String: String])] = [
            ("swift test --filter {{ selection }} {{file}}:{{line}}", ["file": "'src/my file.swift'", "line": "12", "selection": #"'it'\''s'"#]),
            ("cat {{file}} {{other}}", ["file": "'{{other}}'"]), ("go test {{file}} -run {{selection}} {{count}}", ["file": "a.go"]),
            ("{{x}}{{x}}", ["x": "1"]), ("no fields", ["file": "a"]), ("{{ bad name }} {{file}}", ["bad name": "no", "file": "f"]),
            ("{{file}", ["file": "f"]), ("", [:]),
        ]
        SharedAnswers.check(
            "snippets", "file-fill",
            fills.map { .init(["command": $0.0, "values": $0.1], ["filled": FileSnippets.fill($0.0, values: $0.1), "unfilled": FileSnippets.unfilled($0.0, values: $0.1)]) }
        )

        let typed: [(String, String, String?)] = [
            ("make build", "/repo/my repo", "/repo/my repo"), ("make build", "/repo/my repo", "/repo"), ("make build", "/repo/my repo", nil),
            ("ls", "/repo/acme/", "/repo/acme"), ("ls", "/repo/acme/./x/..", "/repo/acme"), ("ls", "/repo/acme", "/repo/acme/sub/.."),
            ("ls", "/repo/it's", "/elsewhere"),
        ]
        SharedAnswers.check(
            "snippets", "file-typed",
            typed.map { command, root, cwd in
                .init(
                    ["command": command, "root": root, "cwd": cwd as Any? ?? NSNull()],
                    FileSnippets.typed(command, root: URL(fileURLWithPath: root), cwd: cwd))
            })
    }
}
