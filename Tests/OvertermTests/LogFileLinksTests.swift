import XCTest

@testable import OvertermCore

/// FLOW-G9: a log line's `file:line` — found in the line, a container's
/// path mapped through its mounts, else looked for in the checkout (its
/// tail at the top, then a bounded walk down), never outside it.
final class LogFileLinksTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("logfilelinks-\(UUID().uuidString)").resolvingSymlinksInPath()
        for path in ["shop/src/orders/handler.ts", "shop/lib/util.py", "shop/node_modules/x/handler.ts", "mounted/app.rb"] {
            let url = root.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data("x\n".utf8).write(to: url)
        }
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    func testTheLinksALineNames() {
        XCTAssertEqual(LogFileLinks.tokens(in: "Error at src/orders/handler.ts:42:7 (thrown)"), ["src/orders/handler.ts:42"])
        XCTAssertEqual(LogFileLinks.tokens(in: #"  File "/app/lib/util.py", line 9, in run"#), ["/app/lib/util.py:9"])
        XCTAssertEqual(LogFileLinks.tokens(in: "GET https://acme.test:8443/v1 from 10.0.0.1:5432 at 12:30:45"), [], "a URL's host, an address, a time")
        XCTAssertEqual(LogFileLinks.tokens(in: "a.go:1 b.go:2 c.go:3 d.go:4 a.go:1").count, LogFileLinks.perLine)
        let line = "at handler (/app/src/orders/handler.ts:42:7)"
        let offset = (line as NSString).range(of: "orders").location
        XCTAssertEqual(LogFileLinks.token(at: offset, in: line), "/app/src/orders/handler.ts:42")
        XCTAssertNil(LogFileLinks.token(at: 1, in: line))
    }

    func testAContainersPathThroughItsMounts() {
        let mounts = [LogLinkPlace.Mount(destination: "/app", source: "/Users/me/shop"), .init(destination: "/app/vendor", source: "/Users/me/vendor")]
        XCTAssertEqual(LogFileLinks.mapped("/app/src/a.ts", mounts: mounts), "/Users/me/shop/src/a.ts")
        XCTAssertEqual(LogFileLinks.mapped("/app/vendor/x.rb", mounts: mounts), "/Users/me/vendor/x.rb", "the longest destination")
        XCTAssertNil(LogFileLinks.mapped("/application/a.ts", mounts: mounts), "a prefix of a name isn't its folder")
        XCTAssertNil(LogFileLinks.mapped("src/a.ts", mounts: mounts))
    }

    func testOnlyTheCheckoutAndTheMountsAreOpened() {
        let place = LogLinkPlace(checkout: "/Users/me/shop", mounts: [.init(destination: "/data", source: "/Users/me/data")])
        XCTAssertTrue(LogFileLinks.allowed("/Users/me/shop/src/a.ts", place: place))
        XCTAssertTrue(LogFileLinks.allowed("/Users/me/data/x.csv", place: place))
        XCTAssertFalse(LogFileLinks.allowed("/Users/me/shop/../secrets.txt", place: place))
        XCTAssertFalse(LogFileLinks.allowed("/etc/passwd", place: place))
        XCTAssertFalse(LogFileLinks.allowed("/x", place: LogLinkPlace(checkout: nil, mounts: [.init(destination: "/", source: "/")])), "never the whole disk")
        XCTAssertEqual(
            LogFileLinks.candidates("/app/src/a.ts", place: LogLinkPlace(checkout: "/c")), ["/app/src/a.ts", "/c/app/src/a.ts", "/c/src/a.ts", "/c/a.ts"])
        XCTAssertEqual(LogFileLinks.matchingTail("/c/src/orders/handler.ts", ["app", "src", "orders", "handler.ts"]), 3)
    }

    private func real(_ url: URL?) -> String? { url?.resolvingSymlinksInPath().path }

    func testResolvedThroughAMountTheTailOrTheWalk() throws {
        let shop = root.appendingPathComponent("shop").path
        let mounted = LogLinkPlace(checkout: shop, mounts: [.init(destination: "/srv", source: root.appendingPathComponent("mounted").path)])
        XCTAssertEqual(real(LogFileLinks.resolve("/srv/app.rb:3", place: mounted)?.url), real(root.appendingPathComponent("mounted/app.rb")))
        XCTAssertEqual(LogFileLinks.resolve("/srv/app.rb:3", place: mounted)?.line, 3)
        let place = LogLinkPlace(checkout: shop)
        // The tail at the checkout's top: /app/src/... is src/... here.
        XCTAssertEqual(real(LogFileLinks.resolve("/app/src/orders/handler.ts:42", place: place)?.url), real(URL(fileURLWithPath: shop + "/src/orders/handler.ts")))
        // The walk: only the name and one folder match; node_modules never.
        XCTAssertEqual(real(LogFileLinks.resolve("/build/orders/handler.ts:1", place: place)?.url), real(URL(fileURLWithPath: shop + "/src/orders/handler.ts")))
        XCTAssertEqual(real(LogFileLinks.resolve("util.py:9", place: place)?.url), real(URL(fileURLWithPath: shop + "/lib/util.py")))
        XCTAssertNil(LogFileLinks.resolve("missing.ts:1", place: place))
        XCTAssertNil(LogFileLinks.resolve("util.py:9", place: LogLinkPlace(checkout: nil)), "nowhere to look")
        XCTAssertNil(LogFileLinks.search("handler.ts", in: shop, limit: 1), "bounded")
    }

    /// A bind's source as this Mac's — `/host_mnt` unwrapped —, never the
    /// home folder, a volume or above.
    func testMountsUnwrappedAndNeverHomeOrAbove() {
        let home = "/Users/me"
        let place = LogLinkPlace(
            checkout: nil,
            mounts: [
                .init(destination: "/app", source: "/host_mnt/Users/me/shop"), .init(destination: "/h", source: "/Users/me"),
                .init(destination: "/u", source: "/Users"), .init(destination: "/v", source: "/Volumes/Data"),
                .init(destination: "/r", source: "/"),
            ], home: home)
        XCTAssertEqual(place.mounts, [.init(destination: "/app", source: "/Users/me/shop")])
    }

    /// A container's working-folder label is looked in only inside a git
    /// checkout, never the home folder; a known checkout as it is.
    func testAContainersLabelOnlyInsideAGitCheckout() throws {
        let shop = root.appendingPathComponent("shop").path
        let home = root.path
        XCTAssertNil(LogFileLinks.usableCheckout(LogLinkPlace(checkout: shop, checkoutKnown: false), home: home), "no .git")
        XCTAssertEqual(LogFileLinks.usableCheckout(LogLinkPlace(checkout: shop), home: home), shop, "a known checkout")
        XCTAssertNil(LogFileLinks.resolve("util.py:9", place: LogLinkPlace(checkout: shop, checkoutKnown: false), home: home))
        try FileManager.default.createDirectory(at: root.appendingPathComponent("shop/.git"), withIntermediateDirectories: true)
        XCTAssertEqual(LogFileLinks.usableCheckout(LogLinkPlace(checkout: shop + "/src", checkoutKnown: false), home: home), shop + "/src")
        XCTAssertNotNil(LogFileLinks.resolve("util.py:9", place: LogLinkPlace(checkout: shop, checkoutKnown: false), home: home))
        XCTAssertNil(LogFileLinks.usableCheckout(LogLinkPlace(checkout: home), home: home), "never home itself")
        XCTAssertNil(LogFileLinks.usableCheckout(LogLinkPlace(checkout: "/"), home: home))
    }

    /// Only a regular file whose real path is inside a root: a link out of
    /// the checkout, or a folder, is never opened.
    func testALinkOutOfTheCheckoutIsNotOpened() throws {
        let shop = root.appendingPathComponent("shop")
        let outside = root.appendingPathComponent("secret.txt")
        try Data("s\n".utf8).write(to: outside)
        try FileManager.default.createSymbolicLink(at: shop.appendingPathComponent("leak.txt"), withDestinationURL: outside)
        let place = LogLinkPlace(checkout: shop.path)
        XCTAssertNil(LogFileLinks.resolve("leak.txt:1", place: place))
        XCTAssertNil(LogFileLinks.resolve("lib:1", place: place), "a folder")
        try FileManager.default.createSymbolicLink(at: shop.appendingPathComponent("util-link.py"), withDestinationURL: shop.appendingPathComponent("lib/util.py"))
        XCTAssertEqual(LogFileLinks.resolve("util-link.py:2", place: place)?.url.path, LogFileLinks.realPath(shop.appendingPathComponent("lib/util.py").path), "a link inside it, opened as its target")
    }
}
