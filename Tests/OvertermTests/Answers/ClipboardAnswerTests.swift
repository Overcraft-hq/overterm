import XCTest

@testable import Overterm

/// The clipboard history's rules, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): what a copy is, whether it looks like a
/// credential, whether it is kept and how, and how an item is said. Every
/// token here is made up or a vendor's documented example.
final class ClipboardAnswerTests: XCTestCase {
    /// A size as English writes it: `ByteCountFormatter` uses the Mac's
    /// decimal separator, the Rust side a point everywhere.
    static func english(_ text: String) -> String {
        let separator = Locale.current.decimalSeparator ?? "."
        guard separator != "." else { return text }
        return text.replacingOccurrences(of: "([0-9])\\\(separator)([0-9])", with: "$1.$2", options: .regularExpression)
    }

    /// A component to nine places: Foundation writes a double in 15 digits,
    /// which isn't always the double it was.
    static func short(_ value: Double) -> Double { (value * 1e9).rounded() / 1e9 }

    static let texts: [String] = [
        "", " ", "hello", "https://example.com/a?b=c", "HTTPS://EXAMPLE.COM", " http://x.test \n", "https://a b", "mailto:someone@example.com",
        "ftp://x", "#fff", "#FFF", "#ffff", "#a1b2c3", "#a1b2c3d4", "#a1b2c3d", "  #abc  ", "#abc\n", "rgb(255, 0, 10)", "rgba(1,2,3,0.5)",
        "rgba(1,2,3, 1.5)", "rgb(300,300,300)", "RGB(1,2,3)", "rgb(1,2)", "rgba(1,2,3,.)", "rgba(1,2,3,1.2.3)", "rgb( 1,2,3)",
        "let token = try decoder.decode(Token.self)", "ghp_1234567890abcdefghij", "github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
        "sk-ant-api03-abcdefghijklmnop", "sk-abcdefghijklmnopqrst", "xoxb-1234567890-abcdef", "AKIAIOSFODNN7EXAMPLE", "ASIAIOSFODNN7EXAMPLE",
        "AIzaSyA-made-up-key-0123456789abcdefghi", "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
        "Authorization: Bearer abcdefghijklmnopqrstuvwxyz", "bearer short", "api_key = 'abcdef123456789'", "password: hunter2",
        "password: \"made-up-pw-1234\"", "DB_PASSWORD=made-up-pw", "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----",
        "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "Q2xhdWRlIGlzIGEgZ29vZCBmcmllbmQgb2Yx",
        "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", "Deployment/acme-web-7d9f8c", "{\\\"password\\\":\\\"made-up pw\\\"}", "https://x.test/cb?code=abc123",
        "line one\nline two\ttabbed", "\u{1B}[31mghp_1234567890abcdefghij\u{1B}[0m", "café ☕️ 👍🏽",
        String(repeating: "word ", count: 900) + "password: \"made-up-pw-1234\"", String(repeating: "word ", count: 900) + "ghp_1234567890abcdefghij",
        String(repeating: "a", count: 3_999) + " api_key=abcdef123456789", "a\r\nb",
    ]

    func testKinds() {
        var cases: [SharedAnswers.Case] = []
        for text in Self.texts {
            for isFileURL in [false, true] {
                cases.append(.init(["text": text, "isFileURL": isFileURL], ClipKind.detect(text, isFileURL: isFileURL).rawValue))
            }
        }
        SharedAnswers.check("clipboard", "kind", cases)
        SharedAnswers.check(
            "clipboard", "color",
            Self.texts.map { text in
                let parts = ClipKind.components(text)
                return .init(
                    text,
                    [
                        "isColor": ClipKind.isColorString(text),
                        "components": parts.map { [Self.short($0.red), Self.short($0.green), Self.short($0.blue), Self.short($0.alpha)] } ?? NSNull(),
                    ] as [String: Any])
            })
        SharedAnswers.check(
            "clipboard", "words", ClipKind.allCases.map { .init($0.rawValue, ["symbol": $0.symbol, "label": $0.label]) })
    }

    func testSecrets() {
        SharedAnswers.check("clipboard", "secret", Self.texts.map { .init($0, ClipboardPrivacy.looksLikeSecret($0)) })
    }

    /// A copy as the inputs say it: its types, its text (or `repeat`'s
    /// text, a long one), an image's size, its app.
    static func snapshot(_ input: [String: Any]) -> ClipboardSnapshot {
        var text = input["text"] as? String
        if let repeated = input["repeat"] as? [Any] { text = String(repeating: repeated[0] as! String, count: repeated[1] as! Int) }
        let image = (input["imageBytes"] as? Int).map { Data(count: $0) }
        return ClipboardSnapshot(types: Set(input["types"] as! [String]), text: text, image: image, app: input["app"] as! String)
    }

    static func options(_ input: [String: Any]) -> ClipboardOptions {
        var options = ClipboardOptions()
        options.recordSecrets = input["recordSecrets"] as! Bool
        if let bytes = input["maxImageBytes"] as? Int { options.maxImageBytes = bytes }
        if let apps = input["excludedApps"] as? [String] { options.excludedApps = Set(apps) }
        return options
    }

    func testCapture() {
        let concealed = PasteboardMarks.concealed
        let copies: [[String: Any]] = [
            ["types": ["public.utf8-plain-text"], "text": "hello", "app": "com.apple.Terminal"],
            ["types": ["public.utf8-plain-text"], "text": "   \n", "app": ""],
            ["types": ["public.utf8-plain-text"], "text": "https://example.com", "app": ""],
            ["types": ["public.utf8-plain-text", "public.file-url"], "text": "/repo/acme/README.md", "app": "com.apple.finder"],
            ["types": ["public.utf8-plain-text"], "text": "ghp_1234567890abcdefghij", "app": ""],
            ["types": ["public.utf8-plain-text", concealed], "text": "hello", "app": ""],
            ["types": ["public.utf8-plain-text", PasteboardMarks.transient], "text": "#abc", "app": ""],
            ["types": ["public.utf8-plain-text", PasteboardMarks.autoGenerated], "text": "x", "app": ""],
            ["types": ["public.utf8-plain-text", PasteboardMarks.overtermSecret], "text": "hello", "app": ""],
            ["types": ["public.utf8-plain-text"], "text": "hello", "app": "com.1password.1password"],
            ["types": ["public.utf8-plain-text"], "text": "hello", "app": "com.example.editor"],
            ["types": ["public.utf8-plain-text"], "repeat": ["x", 1_000_001], "app": ""],
            ["types": ["public.utf8-plain-text"], "repeat": ["é", 500_001], "app": ""],
            ["types": ["public.utf8-plain-text"], "repeat": ["x", 1_000_000], "app": ""],
            ["types": ["public.png"], "imageBytes": 1_500_000, "app": ""],
            ["types": ["public.png"], "imageBytes": 2_000_001, "app": ""],
            ["types": ["public.png", concealed], "imageBytes": 10, "app": ""],
            ["types": ["public.png"], "text": " ", "imageBytes": 10, "app": ""],
            ["types": [], "app": ""],
            ["types": ["public.png"], "imageBytes": 0, "app": ""],
        ]
        var cases: [SharedAnswers.Case] = []
        for copy in copies {
            for recordSecrets in [false, true] {
                var settings: [[String: Any]] = [["recordSecrets": recordSecrets]]
                if recordSecrets {
                    settings.append(["recordSecrets": recordSecrets, "maxImageBytes": 999, "excludedApps": ["com.example.editor"]])
                }
                for setting in settings {
                    let answer: Any =
                        switch ClipboardCapture.decide(Self.snapshot(copy), options: Self.options(setting)) {
                        case .text(let text, let kind, let secret):
                            ["text": text.count > 40 ? "\(text.prefix(1))×\(text.count)" : text, "kind": kind.rawValue, "secret": secret]
                        case .image(let data, let secret): ["image": data.count, "secret": secret]
                        case .skip(let note): ["skip": note.map { Self.english($0) as Any } ?? NSNull()]
                        }
                    cases.append(.init(["copy": copy, "options": setting], answer))
                }
            }
        }
        SharedAnswers.check("clipboard", "capture", cases)
    }

    func testFormat() {
        let sizes = [0, 1, 2, 999, 1_000, 1_499, 1_500, 999_499, 999_500, 1_000_000, 1_049_999, 1_050_000, 2_000_000, 123_456_789, 999_999_999, 1_000_000_000, 1_234_567_890_123]
        SharedAnswers.check("clipboard", "bytes", sizes.map { .init($0, Self.english(ClipboardFormat.bytes($0))) })
        var lines: [SharedAnswers.Case] = []
        for text in Self.texts + ["  a\nb\tc  ", String(repeating: "é", count: 250), "\t\tx"] {
            for limit in [200, 3] where !lines.contains(where: { ($0.input as! [String: Any])["text"] as! String == text && ($0.input as! [String: Any])["limit"] as! Int == limit }) {
                lines.append(.init(["text": text, "limit": limit], ClipboardFormat.line(text, limit: limit)))
            }
        }
        SharedAnswers.check("clipboard", "line", lines)
        let combos = ["cmd+c", "cmd+v", "alt+space", "cmd+shift+v", "CMD+C", "cmd+space", ""]
        SharedAnswers.check("clipboard", "refused-key", combos.map { .init($0, ClipboardOptions.refusedHotKeys.contains($0)) })
    }
}
