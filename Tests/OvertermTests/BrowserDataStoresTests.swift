import WebKit
import XCTest

@testable import Overterm

/// BROW-G8: which store a page's cookies go to, and what clearing takes.
@MainActor
final class BrowserDataStoresTests: XCTestCase {
    override func tearDown() {
        Settings.shared.set("browser.isolation", nil)
        super.tearDown()
    }

    func testACheckoutsIdentifierIsTheSameEveryTimeAndItsOwn() {
        let a = BrowserDataStores.identifier(forCheckout: "/src/app", namespace: "user")
        XCTAssertEqual(a, BrowserDataStores.identifier(forCheckout: "/src/app", namespace: "user"))
        XCTAssertNotEqual(a, BrowserDataStores.identifier(forCheckout: "/src/app-2", namespace: "user"))
        // An isolated run's namespace never names the user's store.
        XCTAssertNotEqual(a, BrowserDataStores.identifier(forCheckout: "/src/app", namespace: "isolated-1"))
        // A name-based UUID: version 5, RFC 4122's variant.
        let text = a.uuidString
        XCTAssertEqual(Array(text)[14], "5", text)
        XCTAssertTrue("89AB".contains(Array(text)[19]), text)
    }

    func testIsolatedRunsHaveTheirOwnNamespace() {
        XCTAssertTrue(AppEnvironment.isIsolated)
        XCTAssertNotEqual(AppEnvironment.browserDataStoreNamespace, "user")
        XCTAssertTrue(AppEnvironment.browserDataStoreNamespace.hasPrefix("isolated-"))
    }

    func testTheSharedStoreUnlessEachCheckoutHasItsOwn() {
        let shared = BrowserDataStores.shared
        XCTAssertFalse(shared.isPersistent, "an isolated run keeps none of the user's")
        XCTAssertTrue(BrowserDataStores.store(forCheckout: "/src/app", isolation: .shared) === shared)
        XCTAssertTrue(BrowserDataStores.store(forCheckout: nil, isolation: .checkout) === shared)
        XCTAssertTrue(BrowserDataStores.store(forCheckout: "", isolation: .checkout) === shared)
        let app = BrowserDataStores.store(forCheckout: "/src/app", isolation: .checkout)
        let other = BrowserDataStores.store(forCheckout: "/src/app-2", isolation: .checkout)
        XCTAssertFalse(app === shared)
        XCTAssertFalse(app === other)
        XCTAssertTrue(app === BrowserDataStores.store(forCheckout: "/src/app", isolation: .checkout), "one store a checkout")
        XCTAssertFalse(app.isPersistent, "a scenario's stores stay in memory")
        XCTAssertEqual(BrowserDataStores.checkout(of: app), "/src/app")
        XCTAssertNil(BrowserDataStores.checkout(of: shared))
    }

    func testTheSettingDefaultsToTodaysSharedStore() {
        XCTAssertEqual(Settings.shared.browserIsolation, .shared)
        Settings.shared.set("browser.isolation", .string("checkout"))
        XCTAssertEqual(Settings.shared.browserIsolation, .checkout)
        Settings.shared.set("browser.isolation", .string("nonsense"))
        XCTAssertEqual(Settings.shared.browserIsolation, .shared)
    }

    func testAWorkspacesPagesUseTheStoreItIsGiven() {
        let store = BrowserDataStores.store(forCheckout: "/src/workspace-test", isolation: .checkout)
        let workspace = BrowserWorkspace()
        workspace.dataStore = { store }
        let page = workspace.newPage()
        XCTAssertTrue(page.webView.configuration.websiteDataStore === store)
        XCTAssertTrue(workspace.activeDataStore === store)
        // A plain workspace: the shared store, as before.
        XCTAssertTrue(BrowserWorkspace().newPage().webView.configuration.websiteDataStore === BrowserDataStores.shared)
        workspace.closeAll()
    }

    func testARecordHoldsItsSiteAndItsSubdomains() {
        XCTAssertTrue(BrowserDataStores.record("example.com", holds: "example.com"))
        XCTAssertTrue(BrowserDataStores.record("example.com", holds: "app.example.com"))
        XCTAssertTrue(BrowserDataStores.record("Example.com", holds: "APP.example.com."))
        XCTAssertTrue(BrowserDataStores.record("localhost", holds: "localhost"))
        XCTAssertTrue(BrowserDataStores.record("127.0.0.1", holds: "127.0.0.1"))
        XCTAssertFalse(BrowserDataStores.record("example.com", holds: "notexample.com"))
        XCTAssertFalse(BrowserDataStores.record("app.example.com", holds: "example.com"))
        XCTAssertFalse(BrowserDataStores.record("", holds: "example.com"))
    }

    func testTheQuestionSaysWhoseStoreItClears() {
        let shared = BrowserDataStores.clearAllQuestion(checkout: nil)
        XCTAssertEqual(shared.title, "Clear All Browser Data?")
        XCTAssertTrue(shared.detail.contains("every tab's browser shares"), shared.detail)
        XCTAssertTrue(shared.detail.contains("can't be undone"), shared.detail)
        let checkout = BrowserDataStores.clearAllQuestion(checkout: "/src/shop-feature")
        XCTAssertTrue(checkout.detail.contains("(shop-feature)") && checkout.detail.contains("Other checkouts"), checkout.detail)
    }

    func testClearingASiteTakesItsCookiesAndLeavesOthers() async {
        let store = BrowserDataStores.store(forCheckout: "/src/clear-test", isolation: .checkout)
        func cookie(_ domain: String) -> HTTPCookie {
            HTTPCookie(properties: [.domain: domain, .path: "/", .name: "session", .value: "1", .expires: Date().addingTimeInterval(3600)])!
        }
        await store.httpCookieStore.setCookie(cookie("app.example.com"))
        await store.httpCookieStore.setCookie(cookie("other.test"))
        let removed = await BrowserDataStores.clearSite("app.example.com", in: store)
        XCTAssertGreaterThan(removed, 0)
        let left = await store.httpCookieStore.allCookies().map(\.domain)
        XCTAssertEqual(left, ["other.test"])
        await store.httpCookieStore.setCookie(cookie("127.0.0.1"))
        await BrowserDataStores.clearSite("127.0.0.1", in: store)
        let addressLeft = await store.httpCookieStore.allCookies().map(\.domain)
        XCTAssertEqual(addressLeft, ["other.test"], "an address's cookies go too")
        await BrowserDataStores.clearAll(in: store)
        let none = await store.httpCookieStore.allCookies()
        XCTAssertTrue(none.isEmpty)
    }
}
