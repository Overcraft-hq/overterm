import XCTest

@testable import Overterm

/// What the agents' browser tools say of a page's dialogs, cookies and
/// stored values, and what `browser_evaluate` masks (`BrowserAgentTools`),
/// for the Rust side (`SharedAnswers`, docs/rust-answers.md).
@MainActor
final class BrowserAgentDataAnswerTests: XCTestCase {
    func testDialogs() {
        let given: [(String, String, String?, String)] = [
            ("alert", "Saved.", nil, ""), ("alert", "Saved.", nil, "localhost"), ("confirm", "Delete it?", nil, "shop.test"),
            ("prompt", "Your name?", nil, ""), ("prompt", "Your name?", "", "a.test"), ("prompt", "Your name?", "Ada", "a.test"),
            ("personOnly", "The page asks for a file: only the person can choose one.", nil, "a.test"),
            ("alert", String(repeating: "é", count: 1003), String(repeating: "x", count: 600), ""),
        ]
        SharedAnswers.check(
            "browser", "agent-dialog",
            given.map { kind, message, text, host in
                let dialog = BrowserAgentTools.Dialog(
                    kind: BrowserAgentTools.Dialog.Kind(rawValue: kind)!, message: message, defaultText: text, host: host)
                return SharedAnswers.Case(
                    ["kind": kind, "message": message, "default": text ?? NSNull(), "host": host] as [String: Any],
                    ["described": dialog.described, "blocking": dialog.blocking])
            })
    }

    private func cookie(_ input: [String: Any]) -> BrowserAgentTools.Cookie {
        BrowserAgentTools.Cookie(
            name: input["name"] as? String ?? "c", domain: input["domain"] as! String, path: input["path"] as! String,
            secure: input["secure"] as? Bool ?? false, httpOnly: input["httpOnly"] as? Bool ?? false, sameSite: input["sameSite"] as? String,
            expires: (input["expires"] as? Double).map { Date(timeIntervalSince1970: $0) })
    }

    func testCookieApplies() {
        let given: [(String, String, String)] = [
            ("a.test", "/", "https://a.test/"), ("a.test", "/", "https://www.a.test/x"), (".a.test", "/", "https://a.test/"),
            (".a.test", "/", "https://b.a.test/"), ("a.test", "/", "https://ba.test/"), ("A.Test", "/", "https://a.test/"),
            ("a.test", "/shop", "https://a.test/shop"), ("a.test", "/shop", "https://a.test/shop/cart"), ("a.test", "/shop", "https://a.test/shopping"),
            ("a.test", "/shop/", "https://a.test/shop/x"), ("a.test", "/shop/", "https://a.test/shop/"), ("a.test", "", "https://a.test/x"),
            ("a.test", "/x", "https://a.test"), ("", "/", "https://a.test/"), ("localhost", "/", "http://localhost:3000/"), ("a.test", "/", "file:///tmp/a"),
        ]
        SharedAnswers.check(
            "browser", "agent-cookie-applies",
            given.map { domain, path, url in
                SharedAnswers.Case(
                    ["domain": domain, "path": path, "url": url],
                    BrowserAgentTools.cookie(cookie(["domain": domain, "path": path]), appliesTo: URL(string: url)!))
            })
    }

    func testCookiesText() {
        let now: Double = 1_798_416_000
        let sets: [[[String: Any]]] = [
            [],
            [["name": "sid", "domain": "a.test", "path": "/", "httpOnly": true]],
            [
                ["name": "theme", "domain": "a.test", "path": "/", "sameSite": "Lax"],
                ["name": "b", "domain": ".a.test", "path": "/shop", "secure": true, "expires": now + 86_400 * 30 + 3_725],
                ["name": "old", "domain": "a.test", "path": "/", "expires": now - 1],
                ["name": "sid", "domain": "a.test", "path": "/", "httpOnly": true, "secure": true],
                ["name": "a", "domain": "a.test", "path": "/", "sameSite": ""],
            ],
            (0..<203).map { ["name": String(format: "c%03d", $0), "domain": "a.test", "path": "/"] },
        ]
        SharedAnswers.check(
            "browser", "agent-cookies-text",
            sets.map { set in
                SharedAnswers.Case(
                    ["cookies": set, "page": "https://a.test/", "now": now],
                    BrowserAgentTools.cookiesText(set.map(cookie), page: "https://a.test/", now: Date(timeIntervalSince1970: now)))
            })
    }

    func testShownValues() {
        let given: [(String, String)] = [
            ("theme", "dark"), ("authToken", "abc123"), ("api_key", "k"), ("password", ""), ("user", "{\"name\":\"Ada\"}"),
            ("db", "postgres://ada:hunter2@db.test/app"), ("note", "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJlLXNpZ25hdHVyZQ"),
            ("long", String(repeating: "ab", count: 300)), ("pin", "1234"), ("session", "s"), ("cart", "3 items"), ("otp_code", "999999"),
        ]
        SharedAnswers.check(
            "browser", "agent-storage-value",
            given.map { key, value in
                SharedAnswers.Case(
                    ["key": key, "value": value],
                    ["shown": BrowserAgentTools.shownValue(key: key, value: value), "secret": BrowserAgentTools.isSecretKey(key)])
            })
    }

    func testStorageText() {
        let local = BrowserAgentTools.Storage(
            kind: .local,
            items: [
                .init(key: "theme", value: "dark", length: 4), .init(key: "token", value: "abcdef123456", length: 12),
                .init(key: "cart", value: nil, length: 7),
            ], count: 205)
        let session = BrowserAgentTools.Storage(kind: .session, items: [], count: 0, error: "SecurityError: The operation is insecure.")
        let given: [(Bool, String?)] = [(false, nil), (true, nil), (true, "theme"), (true, "missing"), (false, "token")]
        SharedAnswers.check(
            "browser", "agent-storage-text",
            given.map { values, key in
                SharedAnswers.Case(
                    ["values": values, "key": key ?? NSNull()] as [String: Any],
                    BrowserAgentTools.storageText([local, session], origin: "http://localhost:3000", valuesRead: values, only: key))
            })
    }

    private func said(_ question: WriteConfirmation) -> [String: Any] {
        [
            "title": question.title, "scope": question.scope ?? NSNull(), "production": question.production, "detail": question.detail,
            "button": question.button, "cancel": question.cancel, "destroys": question.destroys,
        ]
    }

    func testStorageQuestions() {
        var cases: [SharedAnswers.Case] = []
        for production in [false, true] {
            cases.append(
                SharedAnswers.Case(
                    ["read": "read its stored values", "production": production],
                    said(BrowserAgentTools.readQuestion(origin: "http://localhost:3000", doing: "read its stored values", production: production))))
        }
        let writes: [(String, String, String?, Bool)] = [
            ("local", "theme", "dark", false), ("session", "token", "abcdef", true), ("local", "theme", nil, false),
            ("local", "note", "ghp_abcdefghijklmnopqrstuvwxyz0123456789", false),
        ]
        for (kind, key, value, production) in writes {
            cases.append(
                SharedAnswers.Case(
                    ["kind": kind, "key": key, "value": value ?? NSNull(), "production": production] as [String: Any],
                    said(
                        BrowserAgentTools.writeQuestion(
                            origin: "http://localhost:3000", kind: BrowserAgentTools.StorageKind(rawValue: kind)!, key: key, value: value,
                            production: production))))
        }
        cases.append(SharedAnswers.Case(["declined": "http://localhost:3000"], BrowserAgentTools.storageDeclined("http://localhost:3000")))
        SharedAnswers.check("browser", "agent-storage-questions", cases)
    }

    func testTouchesStorage() {
        let scripts = [
            "document.title", "document.cookie", "localStorage.getItem('a')", "window.sessionStorage", "indexedDB.open('x')", "caches.keys()",
            "cookieStore.getAll()", "Storage.prototype.getItem", "DOCUMENT.COOKIE", "cookies", "myCookie", "a.cookie_jar", "webkitStorageInfo",
        ]
        SharedAnswers.check("browser", "agent-touches-storage", scripts.map { SharedAnswers.Case($0, BrowserAgentTools.touchesStorage($0)) })
    }

    func testMasking() {
        let given: [(String, [String])] = [
            ("nothing here", ["secret-value"]), ("the sid is abcdef123 ok", ["abcdef123"]), ("short 12345", ["12345"]),
            ("\"a\\\"quoted\\\"b\"", ["a\"quoted\"b"]), ("xx abcdefgh yy abcdef", ["abcdef", "abcdefgh"]), ("twice: tok123 tok123", ["tok123", "tok123"]),
            ("", ["abcdef"]),
        ]
        SharedAnswers.check(
            "browser", "agent-masking",
            given.map { text, values in
                let (out, count) = BrowserAgentTools.masking(text, values: values)
                return SharedAnswers.Case(["text": text, "values": values], ["text": out, "count": count, "note": BrowserAgentTools.maskedNote(count)])
            })
    }

    func testOrigins() {
        let given = [
            "http://localhost:3000/a?b", "https://Shop.Test/x", "https://a.test:443/", "file:///tmp/a", "about:blank", "http://[::1]:8080/",
            "HTTP://A.TEST", "data:text/html,hi",
        ]
        SharedAnswers.check(
            "browser", "agent-origin", given.map { SharedAnswers.Case($0, BrowserAgentTools.origin(of: URL(string: $0)) ?? NSNull()) })
    }
}
