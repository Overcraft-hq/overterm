import XCTest

@testable import Overterm
@testable import OvertermCore

/// Masking, stage 3: a terminal's text on its way off the pane —
/// `Secrets.maskTokens`, which the agent gate, saved scrollback, Save
/// Output, a note and a notification all call — each token shape masked
/// whole, ordinary output left as it was.
@MainActor
final class PaneTokenMaskTests: XCTestCase {
    private let mask = Secrets.credentialMask

    private func masked(_ text: String) -> String { Secrets.maskTokens(in: text).text }

    func testEachShapeIsMaskedWhole() {
        let tokens = [
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "gho_ABCDEFGHIJKLMNOPQRSTUVWXYZ012345",
            "github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
            "sk-proj-abcdefghijklmnopqrstuvwx",
            "sk-ant-api03-abcdefghijklmnopqrstuvwxyz",
            "sk-svcacct-abcdefghijklmnopqrstuvwxyz",
            // Put together here: a whole one in the source trips secret scanning.
            "sk_" + "live_Quokka0Quokka0Quokka0Quok",
            "sk_" + "test_quokkaquokkaquokkaquokka",
            "sk-" + "Quokka0Quokka0Quokka0Quokka0",
            "AKIAIOSFODNN7EXAMPLE",
            "ASIAIOSFODNN7EXAMPLE",
            "xoxb-1234567890-abcdefghij",
            "glpat-abcdefghijklmnopqrst",
        ]
        for token in tokens {
            let out = Secrets.maskTokens(in: "the key: \(token) (keep it)")
            XCTAssertEqual(out.text, "the key: \(mask) (keep it)", token)
            XCTAssertEqual(out.count, 1, token)
        }
        let two = Secrets.maskTokens(in: "a=ghp_abcdefghijklmnopqrstuvwxyz0123456789\nb=AKIAIOSFODNN7EXAMPLE")
        XCTAssertEqual(two.text, "a=\(mask)\nb=\(mask)")
        XCTAssertEqual(two.count, 2)
    }

    func testAPrivateKeyKeepsItsArmour() {
        let pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----"
        XCTAssertEqual(masked("a\n\(pem)\nb"), "a\n-----BEGIN RSA PRIVATE KEY----- \(mask) -----END RSA PRIVATE KEY-----\nb")
        XCTAssertEqual(
            masked("$ cat id\n-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA"), "$ cat id\n-----BEGIN OPENSSH PRIVATE KEY----- \(mask)",
            "one cut short by the scrollback runs to the end")
        XCTAssertEqual(masked("-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----"), "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----")
    }

    /// Saved scrollback is styled: a token right after a colour is found,
    /// and the escapes stay.
    func testStyledText() {
        let token = "ghp_abcdefghijklmnopqrstuvwxyz0123456789"
        XCTAssertEqual(masked("\u{1B}[1;31m\(token)\u{1B}[0m ok"), "\u{1B}[1;31m\(mask)\u{1B}[0m ok")
        let link = "\u{1B}]8;;https://x.test/?t=\(token)\u{1B}\\open\u{1B}]8;;\u{1B}\\"
        XCTAssertEqual(masked(link), "\u{1B}]8;;https://x.test/?t=\(mask)\u{1B}\\open\u{1B}]8;;\u{1B}\\", "in a hyperlink's URL too")
        XCTAssertEqual(masked("\u{1B}[32mcommit 9fceb02d0ae598e95dc970b74767f19372d61af8\u{1B}[0m"), "\u{1B}[32mcommit 9fceb02d0ae598e95dc970b74767f19372d61af8\u{1B}[0m")
    }

    /// Ordinary output: nothing in it is a token's shape.
    func testOrdinaryOutputIsLeftAsItWas() {
        let plain = [
            "commit 9fceb02d0ae598e95dc970b74767f19372d61af8",
            "HEAD is now at 9fceb02 Fix the build",
            "id 3f2504e0-4f89-11d3-9a0c-0305e82c3301 ready",
            "digest: sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "SGVsbG8gV29ybGQhIFRoaXMgaXMgYmFzZTY0IGRhdGEgMTIz==",
            "integrity sha512-Z7p9H5QOm3nL0G8dGbJ7hOjSHsB4yXk2mXcV1zNqLq0Fw2w3vY8F9eXtQ5n6p1ZqA==",
            "pod/sk-payments-worker-deployment-7d9f8b6c5-x2x4z Running",
            "risk-assessment-documents-2026-12-06.pdf",
            "disk-usage-report-for-the-quarter-2026",
            "pip install sk-learn-extensions-for-testing",
            "AKIAIOSFODNN7EXAMPL is one short",
            "myghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "eyJ alone, eyJhbGciOiJIUzI1NiJ9 without its dots",
            "xoxb- with nothing after",
            "-----BEGIN PUBLIC KEY-----\nMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE\n-----END PUBLIC KEY-----",
            "",
        ]
        for text in plain {
            let out = Secrets.maskTokens(in: text)
            XCTAssertEqual(out.text, text, text)
            XCTAssertEqual(out.count, 0, text)
        }
    }

    func testMaskedTextStaysAsItWas() {
        let once = masked("ghp_abcdefghijklmnopqrstuvwxyz0123456789 and -----BEGIN PRIVATE KEY-----\nMIIE\n-----END PRIVATE KEY-----")
        XCTAssertEqual(Secrets.maskTokens(in: once).text, once)
        XCTAssertEqual(Secrets.maskTokens(in: once).count, 0)
    }

    /// The gate: a key only its shape finds is masked in what goes to the
    /// agent, and counted in the sheet.
    func testTheAskAgentSheetCountsIt() {
        let key = "sk-ant-api03-quokkaquokkaquokkaquokka"
        XCTAssertFalse(AgentText(scrubbing: "key \(key)").text.contains("quokka"))
        let model = AskAgentModel()
        model.begin(selection: "your key: \(key)\nghp_abcdefghijklmnopqrstuvwxyz0123456789", command: nil, folder: nil, targets: [], diff: false)
        let prompt = model.prompt(diff: nil)
        XCTAssertFalse(prompt.contains("quokka"), prompt)
        XCTAssertFalse(prompt.contains("abcdefghijklmnop"), prompt)
        XCTAssertEqual(model.maskedCount(diff: nil), 2)
        XCTAssertEqual(AskAgentView.maskedNote(model.maskedCount(diff: nil), unmasked: false), "2 values masked as \(mask)")
        model.sendsUnmasked = true
        XCTAssertTrue(model.prompt(diff: nil).contains(key), "at the person's word, as it was")
    }

    /// Save Output's decision, as the window hands it the scrub.
    func testSaveOutput() {
        let decision = PaneOutputExport.decide(text: "ok\nkey sk-proj-abcdefghijklmnopqrstuvwx\n", terraformSensitive: false) {
            Secrets.maskTokens(in: $0).text
        }
        XCTAssertEqual(decision, .text("ok\nkey \(mask)\n"))
    }
}
