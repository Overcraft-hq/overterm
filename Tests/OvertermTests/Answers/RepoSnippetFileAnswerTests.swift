import XCTest

@testable import Overterm
@testable import OvertermCore

/// A repository's `.overterm/snippets.json` on disk, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): read and added to in a folder of
/// the test's own, laid out every way it can be — never followed through a
/// link. Every command here is made up.
@MainActor
final class RepoSnippetFileAnswerTests: XCTestCase {

    // MARK: A repository's file on disk

    /// The ways the folder and the file can be laid out.
    static let layouts = ["none", "folder", "file", "file-0600", "folder-link", "file-link", "folder-is-file", "file-is-folder", "large", "exact"]

    static let texts = [
        "", #"{"snippets": []}"#, "{ broken", "[]",
        "{\n  \"snippets\": [\n    {\n      \"name\": \"Lint\",\n      \"command\": \"swiftlint --strict\"\n    }\n  ]\n}\n",
        "{\n  \"snippets\": [\n    { \"name\": \"a\", \"command\": \"echo a\" }\n  ]\n}\n",
    ]

    static let snippet = RepoSnippet(name: "Lint", command: "swiftlint --strict", description: nil, group: "Checks")

    /// `root` laid out as `layout` says, `text` the file's where there is one.
    static func lay(_ layout: String, _ text: String, in root: URL, outside: URL) throws {
        let manager = FileManager.default
        let folder = root.appendingPathComponent(".overterm")
        let file = folder.appendingPathComponent("snippets.json")
        switch layout {
        case "none": break
        case "folder": try manager.createDirectory(at: folder, withIntermediateDirectories: true)
        case "file", "file-0600", "large", "exact":
            try manager.createDirectory(at: folder, withIntermediateDirectories: true)
            var bytes = text
            if layout == "large" { bytes += String(repeating: " ", count: RepoSnippetFile.maxBytes + 1 - text.utf8.count) }
            if layout == "exact" { bytes += String(repeating: " ", count: RepoSnippetFile.maxBytes - text.utf8.count) }
            try Data(bytes.utf8).write(to: file)
            try manager.setAttributes([.posixPermissions: layout == "file-0600" ? 0o600 : 0o644], ofItemAtPath: file.path)
        case "folder-link":
            let elsewhere = outside.appendingPathComponent("elsewhere")
            try manager.createDirectory(at: elsewhere, withIntermediateDirectories: true)
            try Data(text.utf8).write(to: elsewhere.appendingPathComponent("snippets.json"))
            try manager.createSymbolicLink(at: folder, withDestinationURL: elsewhere)
        case "file-link":
            try manager.createDirectory(at: folder, withIntermediateDirectories: true)
            let target = outside.appendingPathComponent("theirs.json")
            try Data(text.utf8).write(to: target)
            try manager.createSymbolicLink(at: file, withDestinationURL: target)
        case "folder-is-file": try Data(text.utf8).write(to: folder)
        case "file-is-folder": try manager.createDirectory(at: file, withIntermediateDirectories: true)
        default: XCTFail("no layout \(layout)")
        }
    }

    static func cases() -> [(String, String)] {
        var out: [(String, String)] = []
        for layout in layouts {
            let laidTexts = ["file", "file-0600"].contains(layout) ? texts : [texts[4]]
            for text in laidTexts { out.append((layout, text)) }
        }
        return out
    }

    static func problem(_ problem: RepoSnippetFile.Problem) -> String {
        problem.line == nil ? problem.message : "the JSON parser's"
    }

    func testReadingAndAddingOnDisk() throws {
        let manager = FileManager.default
        let base = manager.temporaryDirectory.appendingPathComponent("overterm-repo-snippets-\(UUID().uuidString)")
        defer { try? manager.removeItem(at: base) }
        var reads: [SharedAnswers.Case] = []
        var adds: [SharedAnswers.Case] = []
        for (layout, text) in Self.cases() {
            for adding in [false, true] {
                try? manager.removeItem(at: base)
                let root = base.appendingPathComponent("repo")
                let outside = base.appendingPathComponent("outside")
                try manager.createDirectory(at: root, withIntermediateDirectories: true)
                try manager.createDirectory(at: outside, withIntermediateDirectories: true)
                try Self.lay(layout, text, in: root, outside: outside)
                let input: [String: Any] = ["layout": layout, "text": text]
                if !adding {
                    let answer: Any
                    switch RepoSnippetFile.read(in: root) {
                    case .missing: answer = "missing"
                    case .contents(let contents):
                        answer = ["contents": ["snippets": contents.snippets.map(SnippetsAnswerTests.json), "skipped": contents.skipped]]
                    case .broken(let problem): answer = ["broken": Self.problem(problem)]
                    case .refused(let why): answer = ["refused": why]
                    }
                    reads.append(.init(input, answer))
                    continue
                }
                let result: String
                switch RepoSnippetFile.add(Self.snippet, in: root) {
                case .success: result = "added"
                case .failure(.broken(let problem)) where problem.line != nil: result = "broken: the JSON parser's"
                case .failure(let error): result = error.sentence
                }
                let file = root.appendingPathComponent(".overterm/snippets.json")
                var isFolder: ObjCBool = false
                let plain = manager.fileExists(atPath: file.path, isDirectory: &isFolder) && !isFolder.boolValue
                let link = (try? manager.destinationOfSymbolicLink(atPath: file.path)) != nil
                let written = plain && !link ? (try? String(contentsOf: file, encoding: .utf8)) : nil
                let mode = plain && !link ? (try? manager.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int) ?? nil : nil
                let folder = root.appendingPathComponent(".overterm")
                let left = (try? manager.contentsOfDirectory(atPath: folder.path))?.sorted() ?? []
                let theirs = try? String(contentsOf: outside.appendingPathComponent("theirs.json"), encoding: .utf8)
                adds.append(
                    .init(
                        input,
                        [
                            "result": result, "file": written as Any? ?? NSNull(), "mode": mode as Any? ?? NSNull(), "left": left,
                            "theirs": theirs as Any? ?? NSNull(),
                        ]))
            }
        }
        SharedAnswers.check("snippets", "repo-read", reads)
        SharedAnswers.check("snippets", "repo-add", adds)
    }
}
