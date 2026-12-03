import XCTest

/// A11Y-U7: a string literal with an interpolation given to SwiftUI as a
/// title is a `LocalizedStringKey`, and a key formats its numbers for the
/// user's locale — Redis's "stops after 2000 commands" read "2.000" in
/// Turkish, a port 8080 "8.080", a pull request #1234 "#1.234". Overterm has
/// no translations, so such a literal is said as written: `Text(verbatim:)`,
/// or `"…" as String` where the call has no `verbatim:`. This scans the
/// sources so a new one breaks `make test`.
final class VerbatimTextTests: XCTestCase {
    private let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    func testNoInterpolatedLiteralIsALocalizedKey() throws {
        let sources = root.appendingPathComponent("Sources")
        let files = try XCTUnwrap(FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil))
        var found: [String] = []
        var scanned = 0
        for case let url as URL in files where url.pathExtension == "swift" {
            let text = try String(contentsOf: url, encoding: .utf8)
            scanned += 1
            for line in LocalizedInterpolation.lines(in: text) {
                found.append("\(url.path.replacingOccurrences(of: root.path + "/", with: "")):\(line)")
            }
        }
        XCTAssertGreaterThan(scanned, 100, "the sources were found")
        XCTAssertEqual(found, [], "an interpolated title is localized — numbers grouped by locale; use Text(verbatim:) or `\"…\" as String`")
    }

    func testTheScannerFindsWhatIsLocalized() {
        XCTAssertEqual(LocalizedInterpolation.lines(in: #"Text("stops after \(keep) commands")"#), [1])
        XCTAssertEqual(LocalizedInterpolation.lines(in: "x\n  .help(\"#\\(pr.number) \\(pr.title)\")"), [2])
        XCTAssertEqual(LocalizedInterpolation.lines(in: #"Button("Show \(n == 1 ? "one" : "all") (\(count))") {}"#), [1], "a literal inside the interpolation is skipped over")
        XCTAssertEqual(LocalizedInterpolation.lines(in: #"Label("\(card.panes)", systemImage: "x")"#), [1])
    }

    func testWhatIsSaidAsWrittenPasses() {
        XCTAssertEqual(LocalizedInterpolation.lines(in: #"Text(verbatim: "after \(keep) commands")"#), [])
        XCTAssertEqual(LocalizedInterpolation.lines(in: #"Button("Show \(count) More" as String) {}"#), [])
        XCTAssertEqual(LocalizedInterpolation.lines(in: #"Text("Plain words")"#), [], "no interpolation, nothing formatted")
        XCTAssertEqual(LocalizedInterpolation.lines(in: #"RichText("a \(b)"); KeyHints.helpful("a \(b)")"#), [], "only SwiftUI's own titles")
        XCTAssertEqual(LocalizedInterpolation.lines(in: #"Text("a \\(b)")"#), [], "an escaped backslash is no interpolation")
    }
}

/// The scan: SwiftUI's titled views and modifiers given a literal with `\(`.
enum LocalizedInterpolation {
    static let calls = ["Text", "Button", "Label", "Toggle", "Section", "Menu", "Picker", "LabeledContent", "TextField", "Link", "DisclosureGroup", "GroupBox", "Stepper"]
    static let modifiers = ["navigationTitle", "navigationSubtitle", "help", "accessibilityLabel", "accessibilityValue", "accessibilityHint", "alert", "confirmationDialog", "badge"]

    /// The 1-based lines where such a literal starts.
    static func lines(in source: String) -> [Int] {
        let s = Array(source.unicodeScalars)
        var lines: [Int] = []
        var line = 1
        var i = 0
        func isWord(_ c: Unicode.Scalar) -> Bool {
            let v = c.value
            return (v >= 48 && v <= 57) || ((v | 32) >= 97 && (v | 32) <= 122) || v == 95 || v > 127
        }
        while i < s.count {
            if s[i] == "\n" { line += 1 }
            guard isWord(s[i]), i == 0 || !isWord(s[i - 1]) else {
                i += 1
                continue
            }
            var j = i
            while j < s.count, isWord(s[j]) { j += 1 }
            guard j + 1 < s.count, s[j] == "(", s[j + 1] == "\"", !(j + 3 < s.count && s[j + 2] == "\"" && s[j + 3] == "\"") else {
                i = j
                continue
            }
            let name = String(String.UnicodeScalarView(s[i..<j]))
            let dotted = i > 0 && s[i - 1] == "."
            guard dotted ? modifiers.contains(name) : calls.contains(name) else {
                i = j
                continue
            }
            guard let (end, interpolated) = literalEnd(s, j + 1), interpolated else {
                i = j
                continue
            }
            var k = end
            while k < s.count, s[k] == " " { k += 1 }
            let after = String(String.UnicodeScalarView(s[k..<min(s.count, k + 9)]))
            if after != "as String" { lines.append(line) }
            i = j
        }
        return lines
    }

    /// From an opening quote: the index past the closing one, and whether an
    /// interpolation came between.
    static func literalEnd(_ s: [Unicode.Scalar], _ start: Int) -> (Int, Bool)? {
        var j = start + 1
        var interpolated = false
        while j < s.count {
            switch s[j] {
            case "\\":
                guard j + 1 < s.count else { return nil }
                if s[j + 1] == "(" {
                    interpolated = true
                    var depth = 1
                    j += 2
                    while depth > 0, j < s.count {
                        if s[j] == "\"" {
                            guard let (end, _) = literalEnd(s, j) else { return nil }
                            j = end
                            continue
                        }
                        if s[j] == "(" { depth += 1 } else if s[j] == ")" { depth -= 1 }
                        j += 1
                    }
                } else {
                    j += 2
                }
            case "\"": return (j + 1, interpolated)
            case "\n": return nil
            default: j += 1
            }
        }
        return nil
    }
}
