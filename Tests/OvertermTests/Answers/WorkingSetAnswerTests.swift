import XCTest

@testable import Overterm

/// A checkout's working set, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a page's address as it is kept — nothing secret
/// in it —, a local address following the stack's moved port, the sheet's
/// lines, the connection it names, and `working-sets.json` read and written
/// by `WorkingSetStore` itself. Every address and name here is made up.
final class WorkingSetAnswerTests: XCTestCase {
    static let addresses = [
        "http://me:pw@localhost:3000/orders?token=abc#top", "https://app.example.com/orders/42/token-abc", "http://localhost:3000/",
        "http://localhost:3000", "file:///etc/hosts", "about:blank", "HTTP://Example.COM/A/b", "https://[::1]:8443/x/y", "http://localhost:0/a",
        "https:///nohost", "ftp://example.com/x", "http://example.com//double/slash", "http://example.com/%20space/x", "http://xn--caf-dma.example/menu",
        "http://example.com:80", "http://example.com?q=1", "http://example.com#frag", "http://127.0.0.1:65535/a;b/c", "mailto:a@example.com",
        "http://example.com/a%2Fb/c", "localhost:3000", "//example.com/path",
    ]

    func testKeptAndFollowed() {
        SharedAnswers.check(
            "working-sets", "kept",
            Self.addresses.map { text in .init(text, URL(string: text).map { WorkingSet.kept($0) as Any? ?? NSNull() } ?? "no URL") })
        let moves = [8080: 18080, 5432: 15432, 3000: 3000]
        let values = [
            "http://localhost:8080/v1", "http://127.0.0.1:8080", "https://api.example.test:8080/v1", "http://localhost:3000", "{{host}}/v1",
            " http://localhost:5432/db ", "http://LOCALHOST:8080/x?y=1#z", "http://[::1]:8080/a", "http://0.0.0.0:8080", "http://localhost/x",
            "postgres://user:pw@localhost:5432/shop", "http://localhost:9999", "", "localhost:8080", "http://localhost:8080/path with space",
        ]
        SharedAnswers.check(
            "working-sets", "followed",
            values.map { value in
                .init(["value": value, "moves": ["8080": 18080, "5432": 15432, "3000": 3000]], WorkingSet.followed(value, moves: moves) as Any? ?? NSNull())
            })
    }

    static let kept = "00000000-0000-0000-0000-00000000000A"
    static let other = "00000000-0000-0000-0000-00000000000B"

    static func made(_ input: [String: Any]) -> WorkingSet {
        WorkingSet(
            checkout: "/repo/shop", pages: (input["pages"] as! [String]).compactMap(URL.init(string:)), apiEnvironment: input["api"] as? String,
            database: (input["database"] as? String).flatMap(UUID.init(uuidString:)), databaseName: input["databaseName"] as? String,
            composeProject: input["compose"] as? String, saved: Date(timeIntervalSince1970: 1_800_000_000))
    }

    func testMadeAndShown() {
        let inputs: [[String: Any]] = [
            ["pages": [String]()], ["pages": [String](), "api": "local", "compose": "shop"],
            ["pages": (0..<12).map { "http://localhost:3000/p\($0 % 10)" }], ["pages": ["about:blank", "http://a.test/x?t=1", "http://a.test/x/y"], "databaseName": "shop"],
            ["pages": [String](), "database": Self.kept, "databaseName": "shop renamed"], ["pages": [String](), "databaseName": "only a name"],
            ["pages": [String](), "database": Self.other],
        ]
        SharedAnswers.check(
            "working-sets", "made",
            inputs.map { input in
                let set = Self.made(input)
                return .init(input, ["pages": set.pages, "isEmpty": set.isEmpty, "lines": set.lines])
            })
        let connections = [[Self.other, "shop"], [Self.kept, "shop renamed"]]
        let among = connections.map { (id: UUID(uuidString: $0[0])!, name: $0[1]) }
        let finds: [[String: Any]] = [
            ["database": Self.kept, "databaseName": "shop"], ["database": "00000000-0000-0000-0000-0000000000FF", "databaseName": "shop"],
            ["databaseName": "shop"], ["databaseName": "nobody"], [:], ["database": Self.other],
        ]
        SharedAnswers.check(
            "working-sets", "connection",
            finds.map { input in
                var full = input
                full["pages"] = [String]()
                let found = Self.made(full).databaseConnection(among: among)
                return .init(["set": input, "connections": connections], found?.uuidString as Any? ?? NSNull())
            })
    }

    static let files = [
        "", "not json", "{}", "[]",
        #"{"\/repo\/shop":{"checkout":"\/repo\/shop","pages":["http:\/\/localhost:3000"],"saved":"2027-01-15T08:00:00Z"}}"#,
        #"{"/repo/shop":{"checkout":"/repo/shop","apiEnvironment":"dev","database":"e621e1f8-c36c-495a-93fc-0c247a3e6e5f","databaseName":"db","composeProject":"shop","saved":"2027-01-15T08:00:00+03:00"}}"#,
        #"{"/repo/shop":{"checkout":"/repo/shop","saved":"2027-01-15T08:00:00.5Z"}}"#, #"{"/repo/shop":{"checkout":"/repo/shop"}}"#,
        #"{"/repo/shop":{"checkout":"/repo/shop","pages":null,"saved":"2027-01-15T08:00:00Z"}}"#,
        #"{"/repo/other":{"checkout":"/repo/other","pages":[],"saved":"2027-01-15T08:00:00Z","extra":1},"/repo/shop":{"checkout":"/repo/shop","pages":[],"database":"bad","saved":"2027-01-15T08:00:00Z"}}"#,
        #"{"/repo/other":{"checkout":"/repo/other","pages":["x"],"saved":"2027-01-15T08:00:00Z","database":null}}"#,
    ]

    @MainActor
    func testTheFile() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-working-sets-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let checkout = URL(fileURLWithPath: "/repo/shop")
        var cases: [SharedAnswers.Case] = []
        for text in Self.files {
            let file = folder.appendingPathComponent("working-sets.json")
            try Data(text.utf8).write(to: file)
            let store = WorkingSetStore(url: file)
            let read = store.workingSet(for: checkout).map { set -> [String: Any] in
                [
                    "checkout": set.checkout, "pages": set.pages, "api": set.apiEnvironment as Any? ?? NSNull(),
                    "database": set.database?.uuidString as Any? ?? NSNull(), "databaseName": set.databaseName as Any? ?? NSNull(),
                    "compose": set.composeProject as Any? ?? NSNull(), "saved": set.saved.timeIntervalSince1970,
                ]
            }
            store.remember(
                WorkingSet(
                    checkout: "/repo/shop", pages: [URL(string: "http://localhost:8080/orders/1?t=x")!], apiEnvironment: "local",
                    database: UUID(uuidString: Self.kept), databaseName: "shop/db", composeProject: "shop", saved: Date(timeIntervalSince1970: 1_800_000_000)),
                for: checkout)
            let written = try String(contentsOf: file, encoding: .utf8)
            cases.append(.init(text, ["read": read as Any? ?? NSNull(), "written": written]))
        }
        SharedAnswers.check("working-sets", "file", cases)
    }
}
