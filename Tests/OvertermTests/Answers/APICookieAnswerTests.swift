import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// The API client's cookies (a session's `HTTPCookieStorage`, as
/// `APIClient` keeps them): what each response's `Set-Cookie` leaves, and
/// the `Cookie` header a request then carries — for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class APICookieAnswerTests: XCTestCase {
    /// Responses in order, each its URL and Set-Cookie lines; then the URLs asked.
    static let sessions: [([(String, [String])], [String])] = [
        (
            [
                ("https://api.shop.test/login", ["session=abc; Path=/; HttpOnly", "theme=dark", "pref=1; Path=/account"]),
                ("https://api.shop.test/account/settings", ["pref=2", "deep=x; Path=/account/settings"]),
            ],
            [
                "https://api.shop.test/", "https://api.shop.test/account", "https://api.shop.test/account/settings/more", "https://api.shop.test/accountx",
                "http://api.shop.test/login", "https://other.test/",
            ]
        ),
        (
            [
                ("https://www.shop.test/", ["wide=1; Domain=shop.test", "dotted=2; Domain=.shop.test", "host=3", "bad=4; Domain=evil.test"]),
                ("https://shop.test/", ["root=5"]),
            ],
            ["https://shop.test/", "https://www.shop.test/x", "https://a.b.shop.test/", "https://evil.test/", "https://notshop.test/"]
        ),
        (
            [
                ("https://s.test/", ["secure=1; Secure", "plain=2", "gone=3; Max-Age=0", "later=4; Max-Age=3600", "old=5; Expires=Wed, 21 Oct 2015 07:28:00 GMT"]),
                ("https://s.test/", ["plain=replaced", "later=; Max-Age=-1"]),
            ],
            ["https://s.test/", "http://s.test/"]
        ),
        (
            [("http://localhost:3000/api/v1/items", ["a=1", "b=2; Path=/api", "c=3; Path=/api/v1/"]), ("http://localhost:3000/", ["empty=", "spaced = v ; Path = / "])],
            ["http://localhost:3000/", "http://localhost:3000/api", "http://localhost:3000/api/v1/items/9", "http://localhost:4000/api/v1/items"]
        ),
    ]

    func testCookiesKeptAndSent() {
        SharedAnswers.check(
            "api", "cookies",
            Self.sessions.map { responses, asked in
                let storage = URLSessionConfiguration.ephemeral.httpCookieStorage!
                storage.cookieAcceptPolicy = .always
                for (address, lines) in responses {
                    let url = URL(string: address)!
                    for line in lines {
                        storage.setCookies(HTTPCookie.cookies(withResponseHeaderFields: ["Set-Cookie": line], for: url), for: url, mainDocumentURL: nil)
                    }
                }
                let sent = asked.map { address -> Any in
                    let cookies = storage.cookies(for: URL(string: address)!) ?? []
                    return cookies.isEmpty ? NSNull() : (HTTPCookie.requestHeaderFields(with: cookies)["Cookie"] ?? "")
                }
                return SharedAnswers.Case(
                    ["responses": responses.map { [$0.0, $0.1] as [Any] }, "asked": asked], ["sent": sent, "kept": (storage.cookies ?? []).count])
            })
    }
}
