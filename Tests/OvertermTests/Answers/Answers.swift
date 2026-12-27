import Foundation
import XCTest

/// Shared answers (docs/rust-answers.md): a Swift test's inputs and what
/// Overterm answered to each, kept in `Tests/Answers/<area>/<name>.jsonl`, so
/// that the Rust tests (`core/crates/answers`) ask the new code the same
/// questions and expect the same answers.
///
/// One call writes a file's every case. The file is checked in: when the
/// answers it holds are no longer what Swift says, the Swift test fails, and
/// `OVERTERM_ANSWERS=write` writes them again for the pull request to show.
/// The Rust test then fails until the Rust side answers the same, or the
/// difference is written beside the file with its reason.
///
/// A line a case: `{"answer":…,"input":…}`, keys sorted, no space, in the
/// order the cases were given. Inputs are unique in a file: the Rust side
/// finds a written difference by its input.
enum SharedAnswers {
    /// One question and its answer, each anything JSON can say: strings,
    /// numbers, booleans, arrays, dictionaries, `NSNull()` for none.
    struct Case {
        let input: Any
        let answer: Any

        init(_ input: Any, _ answer: Any) {
            self.input = input
            self.answer = answer
        }
    }

    /// The checkout's `Tests/Answers`, from this file's place in it.
    static let folder: URL = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()  // Answers
        .deletingLastPathComponent()  // OvertermTests
        .deletingLastPathComponent()  // Tests
        .appendingPathComponent("Answers")

    /// Whether this run writes the files instead of checking them.
    static var writing: Bool { ProcessInfo.processInfo.environment["OVERTERM_ANSWERS"] == "write" }

    /// Checks — or, writing, writes — `Tests/Answers/<area>/<name>.jsonl`.
    static func check(_ area: String, _ name: String, _ cases: [Case], file: StaticString = #filePath, line: UInt = #line) {
        let path = "\(area)/\(name).jsonl"
        for part in [area, name] where !isName(part) {
            return XCTFail(Problem.badName(part).description, file: file, line: line)
        }
        let text: String
        do {
            text = try lines(cases)
        } catch {
            return XCTFail("\(path): \(error)", file: file, line: line)
        }
        if let reason = personal(in: text) {
            return XCTFail("\(path): \(reason)", file: file, line: line)
        }
        let url = folder.appendingPathComponent(path)
        let written = try? String(contentsOf: url, encoding: .utf8)
        guard let problem = compare(written: written, now: text) else { return }
        if writing {
            do {
                try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try text.write(to: url, atomically: true, encoding: .utf8)
            } catch {
                XCTFail("\(path): not written: \(error)", file: file, line: line)
            }
            return
        }
        XCTFail("Tests/Answers/\(path): \(problem). If the new answer is right, run the test with OVERTERM_ANSWERS=write and commit the file.", file: file, line: line)
    }

    enum Problem: Error, CustomStringConvertible {
        case badName(String)
        case notJSON(Int)
        case twice(Int, String)

        var description: String {
            switch self {
            case .badName(let name): "\(name): an area and a name are lowercase letters, digits and dashes"
            case .notJSON(let index): "case \(index + 1) isn't JSON"
            case .twice(let index, let input): "case \(index + 1) asks \(input) again: inputs are unique in a file"
            }
        }
    }

    /// The file's text for `cases`. Pure.
    static func lines(_ cases: [Case]) throws -> String {
        // By their bytes: Swift's strings compare canonically, `é` and `e\u{301}`
        // alike, which are two inputs to the Rust side.
        var seen: Set<[UInt8]> = []
        var out = ""
        for (index, item) in cases.enumerated() {
            let input = try json(item.input, index)
            guard seen.insert(Array(input.utf8)).inserted else { throw Problem.twice(index, input) }
            out += "{\"answer\":\(try json(item.answer, index)),\"input\":\(input)}\n"
        }
        return out
    }

    private static func json(_ value: Any, _ index: Int) throws -> String {
        let options: JSONSerialization.WritingOptions = [.sortedKeys, .withoutEscapingSlashes, .fragmentsAllowed]
        guard JSONSerialization.isValidJSONObject([value]), let data = try? JSONSerialization.data(withJSONObject: value, options: options) else {
            throw Problem.notJSON(index)
        }
        return String(decoding: data, as: UTF8.self)
    }

    /// What is wrong with the file as written, if anything: missing, or its
    /// first line that differs. Pure.
    static func compare(written: String?, now: String) -> String? {
        guard let written else { return "not written yet" }
        guard written != now else { return nil }
        let old = written.split(separator: "\n", omittingEmptySubsequences: false)
        let new = now.split(separator: "\n", omittingEmptySubsequences: false)
        for index in 0..<max(old.count, new.count) {
            let before = index < old.count ? String(old[index]) : "(nothing)"
            let after = index < new.count ? String(new[index]) : "(nothing)"
            if before != after { return "line \(index + 1) was \(before), now \(after)" }
        }
        return "the files differ"
    }

    /// Why `text` names this Mac or its person, if it does: the home folder,
    /// the account's name, the computer's. A file is read by anybody who
    /// clones the repository. Pure but for what it asks the system.
    static func personal(in text: String) -> String? {
        let home = NSHomeDirectory()
        if home.count > 1, text.contains(home) { return "it names this Mac's home folder" }
        let account = NSUserName()
        if account.count >= 4, !["root", "runner", "user"].contains(account), text.range(of: account, options: .caseInsensitive) != nil {
            return "it names this Mac's account"
        }
        let computer = Host.current().localizedName ?? ""
        if computer.count >= 6, text.range(of: computer, options: .caseInsensitive) != nil { return "it names this Mac" }
        return nil
    }
}

extension SharedAnswers {
    /// A name, `^[a-z0-9-]+$`.
    static func isName(_ text: String) -> Bool {
        !text.isEmpty && text.allSatisfy { ("a"..."z").contains($0) || ("0"..."9").contains($0) || $0 == "-" }
    }
}
