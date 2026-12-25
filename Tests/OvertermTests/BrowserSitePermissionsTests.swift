import XCTest

@testable import Overterm
@testable import OvertermCore

/// Daily driver: site permissions — the decisions per site and profile,
/// what a page's request gets, agents refused whatever was decided, the
/// store's file, the notifications' shim and the site menu's words.
@MainActor
final class BrowserSitePermissionsTests: XCTestCase {
    func testASiteIsItsOriginWithAPortOnlyWhenNotTheSchemes() {
        XCTAssertEqual(BrowserSitePermissions.site(of: URL(string: "https://Meet.Example/room?x=1")), "https://meet.example")
        XCTAssertEqual(BrowserSitePermissions.site(of: URL(string: "http://127.0.0.1:5173/")), "http://127.0.0.1:5173")
        XCTAssertEqual(BrowserSitePermissions.site(of: URL(string: "https://a.example:443/")), "https://a.example")
        XCTAssertNil(BrowserSitePermissions.site(of: URL(string: "file:///tmp/a.html")))
        XCTAssertNil(BrowserSitePermissions.site(of: URL(string: "about:blank")))
        XCTAssertEqual(BrowserSitePermissions.site(scheme: "HTTP", host: "Example.com", port: 80), "http://example.com")
    }

    func testDecisionsArePerSiteKindAndProfileAndAskIsNoEntry() {
        var book = BrowserSitePermissions.Book()
        XCTAssertEqual(book.decision(.camera, site: "https://meet.example", profile: "default"), .ask)
        book.set(.allow, .camera, site: "https://meet.example", profile: "default")
        book.set(.block, .notifications, site: "https://news.example", profile: "default")
        book.set(.allow, .camera, site: "https://meet.example", profile: "work")
        XCTAssertEqual(book.decision(.camera, site: "https://meet.example", profile: "default"), .allow)
        XCTAssertEqual(book.decision(.microphone, site: "https://meet.example", profile: "default"), .ask, "per kind")
        XCTAssertEqual(book.decision(.camera, site: "https://meet.example", profile: "personal"), .ask, "per profile")
        XCTAssertEqual(book.sites(profile: "default").map(\.site), ["https://meet.example", "https://news.example"])
        book.set(.ask, .camera, site: "https://meet.example", profile: "default")
        XCTAssertEqual(book.entries(profile: "default").map(\.kind), [.notifications], "Ask removes the entry")
        book.forget(site: "https://news.example", profile: "default")
        XCTAssertTrue(book.entries(profile: "default").isEmpty)
        book.forget(profile: "work")
        XCTAssertTrue(book.profiles.isEmpty)
    }

    func testWhatARequestGetsAndThatAgentsNeverGrant() {
        XCTAssertEqual(BrowserSitePermissions.outcome([.allow], agentDriving: false), .grant)
        XCTAssertEqual(BrowserSitePermissions.outcome([.block], agentDriving: false), .deny)
        XCTAssertEqual(BrowserSitePermissions.outcome([.ask], agentDriving: false), .ask)
        XCTAssertEqual(BrowserSitePermissions.outcome([.allow, .ask], agentDriving: false), .ask, "camera and microphone: both allowed, else asked")
        XCTAssertEqual(BrowserSitePermissions.outcome([.allow, .block], agentDriving: false), .deny)
        XCTAssertEqual(BrowserSitePermissions.outcome([], agentDriving: false), .ask, "a Private Page keeps nothing: asked")
        for decisions: [BrowserSitePermissions.Decision] in [[.allow], [.ask], [.block], []] {
            XCTAssertEqual(BrowserSitePermissions.outcome(decisions, agentDriving: true), .refusedForAgent, "\(decisions)")
        }
        let words = BrowserSitePermissions.agentRefusal(.camera, site: "https://meet.example")
        XCTAssertTrue(words.contains("https://meet.example") && words.contains("camera") && words.contains("agents can never grant"))
    }

    func testTheShimStartsFromTheProfilesDecisions() {
        var book = BrowserSitePermissions.Book()
        book.set(.allow, .notifications, site: "https://chat.example", profile: "default")
        book.set(.block, .notifications, site: "https://spam.example", profile: "default")
        book.set(.block, .screen, site: "https://meet.example", profile: "default")
        book.set(.allow, .camera, site: "https://meet.example", profile: "default")
        XCTAssertEqual(book.notificationStates(profile: "default"), ["https://chat.example": "granted", "https://spam.example": "denied"])
        XCTAssertEqual(book.screenBlocked(profile: "default"), ["https://meet.example"])
        let script = BrowserWebNotifications.script(states: book.notificationStates(profile: "default"), screenBlocked: ["https://meet.example"])
        XCTAssertTrue(script.contains("\"https://chat.example\":\"granted\""))
        XCTAssertTrue(script.contains(BrowserWebNotifications.handler))
        XCTAssertTrue(script.contains("getDisplayMedia"))
        XCTAssertEqual(BrowserSitePermissions.notificationState(.ask), "default")
    }

    func testTheStoreKeepsItsFileReadableByItsOwnerOnly() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("site-permissions-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("browser-site-permissions.json")
        let store = BrowserSitePermissionStore(file: file)
        store.set(.allow, .microphone, site: "https://meet.example", profile: "default")
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)
        let again = BrowserSitePermissionStore(file: file)
        XCTAssertEqual(again.decision(.microphone, site: "https://meet.example", profile: "default"), .allow, "read back as the next launch would")
        again.forget(profile: "default")
        XCTAssertNil(BrowserSitePermissionStore.load(file)?.profiles["default"])
    }

    func testThePagesQuestionsSayWhatIsKept() {
        let notify = BrowserPageDialog(kind: .permission(.notifications, site: "https://chat.example"), host: "chat.example")
        XCTAssertEqual(notify.title, "Allow “chat.example” to send notifications?")
        XCTAssertTrue(notify.detail.contains("Site Permissions"))
        XCTAssertEqual(notify.buttons, ["Allow", "Don't Allow"])
        XCTAssertTrue(notify.agentSentence.contains("agents can't answer it"))
        let location = BrowserPageDialog(kind: .permission(.location, site: "https://maps.example"), host: "maps.example")
        XCTAssertEqual(location.title, "Allow “maps.example” to use your location?")
        XCTAssertEqual(BrowserMediaRequest(scheme: "https", host: "m", port: 443, device: .both).kinds, [.camera, .microphone])
    }

    func testTheSiteMenuSaysTheConnection() {
        let secure = BrowserSiteSecurity(url: URL(string: "https://bank.example/"), certificateOwner: "bank.example", mixedContent: false)
        XCTAssertEqual(secure.kind, .secure)
        XCTAssertEqual(secure.symbol, "lock.fill")
        XCTAssertTrue(secure.details.contains("Certificate issued to bank.example"))
        let mixed = BrowserSiteSecurity(url: URL(string: "https://shop.example/"), certificateOwner: nil, mixedContent: true)
        XCTAssertTrue(mixed.title.contains("isn't"))
        let plain = BrowserSiteSecurity(url: URL(string: "http://news.example/"), certificateOwner: nil, mixedContent: false)
        XCTAssertEqual(plain.kind, .insecure)
        XCTAssertEqual(plain.symbol, "lock.open")
        XCTAssertEqual(BrowserSiteSecurity(url: URL(string: "http://localhost:3000/"), certificateOwner: nil, mixedContent: false).kind, .local)
        XCTAssertEqual(BrowserSiteSecurity(url: nil, certificateOwner: nil, mixedContent: false).kind, .none)
        XCTAssertTrue(BrowserSiteSecurity.offers(.camera))
    }
}
