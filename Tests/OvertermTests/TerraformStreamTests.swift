import XCTest

@testable import OvertermCore
@testable import OvertermTerraform

/// The `-json` stream where it isn't as it should be: a line cut off, one
/// that never ends, a value cut or printed a line at a time.
final class TerraformStreamTests: XCTestCase {
    private let secret = "acme-hunter2-SECRET"
    private func mask(_ values: String...) -> TerraformValueMask { TerraformValueMask(TerraformSensitiveValues(Set(values))) }

    /// A line that breaks off, as when terraform is killed: nobody can say
    /// what of it is a snippet's value or an object's ID, so none is shown.
    func testABrokenLineShowsNothingOfItself() {
        for line in [
            #"{"type":"diagnostic","diagnostic":{"severity":"error","summary":"x","detail":"","snippet":{"code":"a = var.b","values":[{"traversal":"var.b","statement":"is \"acme-hunter2-SECRET\""}]"#,
            #"{"type":"apply_complete","hook":{"resource":{"addr":"a.b"},"id_key":"id","id_value":"acme-hunter2-SECRET""#,
        ] {
            XCTAssertEqual(TerraformUIMessage.decode(line), .raw("(a line of \(line.utf8.count) bytes that can't be read)"))
        }
        let long = #"{"type":"log","@message":"\#(secret)\#(String(repeating: "x", count: 1 << 20))"}"#
        XCTAssertEqual(TerraformUIMessage.decode(long), .raw("(a line of \(long.utf8.count) bytes, too long to read)"))
        XCTAssertEqual(TerraformUIMessage.decode("panic: runtime error"), .raw("panic: runtime error"), "a panic is read as it was")
    }

    /// Nor is the rest of a line that was given up a text of its own.
    func testTheEndOfALineTooLongIsNotShown() {
        var lines = TerraformUILines()
        var messages = lines.take(Array(#"{"@message":""#.utf8) + [UInt8](repeating: 0x78, count: TerraformUILines.maxPending))
        messages += lines.take([UInt8](repeating: 0x78, count: TerraformUILines.maxPending + 1))
        messages += lines.take(Array("\(secret)\"}\nnext".utf8))
        messages += lines.take(Array(" one\n{\"type\":\"log\",\"@message\":\"last\"}".utf8))
        messages += lines.finish()
        XCTAssertEqual(messages, [.raw("(a line too long to keep)"), .raw("next one"), .message(type: "log", level: "info", text: "last")])
        var ended = TerraformUILines()
        _ = ended.take([UInt8](repeating: 0x78, count: TerraformUILines.maxPending + 1))
        XCTAssertEqual(ended.take(Array(secret.utf8)) + ended.finish(), [], "given up, and no newline came")
    }

    /// Masked, then cut: half a secret is one that nobody finds.
    func testATextIsMaskedBeforeItIsCut() throws {
        let output = String(repeating: "x", count: 4_086) + secret
        let line = #"{"type":"provision_progress","hook":{"resource":{"addr":"a.b"},"provisioner":"local-exec","output":"\#(output)"}}"#
        guard case .provision(_, _, _, let shown?) = TerraformUIMessage.decode(line, scrub: mask(secret).scrub) else { return XCTFail() }
        XCTAssertFalse(shown.contains("acme"), String(shown.suffix(30)))
        XCTAssertLessThanOrEqual(shown.count, 4_096)
        let address = #"{"severity":"error","summary":"x","detail":"","address":"\#(String(repeating: "x", count: 1_014))\#(secret)"}"#
        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(address.utf8)) as? [String: Any])
        XCTAssertFalse(TerraformValidation.decodeDiagnostic(object, scrub: mask(secret).scrub).address!.contains("acme"))
    }

    /// A key is marked whole, and a provisioner prints it a line at a time.
    func testAValueOfSeveralLinesIsHiddenLineByLine() throws {
        let key = "-----BEGIN KEY-----\r\nabcdefgh12345678\n  ijklmnop87654321\nshort\n-----END KEY-----\n"
        for mask in [mask(key, "pw-1234"), TerraformValueMask(hashed: mask(key, "pw-1234").digests())] {
            XCTAssertEqual(mask.scrub("abcdefgh12345678"), TerraformPlan.redaction)
            XCTAssertEqual(mask.scrub("a.b (local-exec): ijklmnop87654321\r"), "a.b (local-exec): \(TerraformPlan.redaction)\r")
            XCTAssertEqual(mask.scrub("a short line"), "a short line", "a word hides nothing")
            XCTAssertEqual(mask.scrub("uses pw-1234"), "uses \(TerraformPlan.redaction)")
        }
        XCTAssertEqual("\(mask(key, "pw-1234"))", "TerraformValueMask(2 values)")
        // The lines take no place of the values' among the lengths looked for.
        let many = (8..<80).map { String(repeating: "k", count: $0) }.joined(separator: "\n")
        let digests = mask(many, "pw-1234").digests()
        XCTAssertEqual(digests.byLength.count, TerraformHashedValues.maxLengths)
        XCTAssertEqual(digests.redact("uses pw-1234"), "uses \(TerraformPlan.redaction)")
    }

    /// An apply found again looks through a text's first part only; a value
    /// that begins in it and ends after it is hidden whole.
    func testAValueAcrossTheCutIsHidden() {
        let digests = mask(secret).digests()
        let text = String(repeating: "x", count: TerraformHashedValues.maxHunted - 5) + secret + " and more"
        let shown = digests.redact(text)
        XCTAssertFalse(shown.contains("acme"), String(shown.suffix(60)))
        XCTAssertTrue(shown.hasSuffix(TerraformPlan.redaction + " (cut: too long to check)"), String(shown.suffix(60)))
    }

    /// Standard error's end, from a line's start.
    func testTheLastLinesBeginWithAWholeOne() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tf-stderr-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: file) }
        // The last 16 KB begin inside the secret.
        let rest = "\nError: it failed\n" + String(repeating: "y", count: 16_384 - 6 - 18)
        try Data((String(repeating: "x", count: 5_000) + secret + rest).utf8).write(to: file)
        let shown = TerraformApplyTail.lastLines(of: file, scrub: mask(secret).scrub)
        XCTAssertTrue(shown.hasPrefix("Error: it failed\n"), String(shown.prefix(40)))
        try Data("one\ntwo".utf8).write(to: file)
        XCTAssertEqual(TerraformApplyTail.lastLines(of: file), "one\ntwo")
    }

    /// OpenTofu says its version under its own name.
    func testOpenTofusVersion() {
        XCTAssertEqual(TerraformUIMessage.decode(#"{"type":"version","tofu":"1.9.0","ui":"1.2"}"#), .version(terraform: "1.9.0", ui: "1.2"))
    }
}
