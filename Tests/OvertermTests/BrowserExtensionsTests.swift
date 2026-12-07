import WebKit
import XCTest

@testable import Overterm

/// Stage 10: the list of web extensions, its seal, the sites each may
/// read, the manifest read before WebKit is asked, and the setting.
@MainActor
final class BrowserExtensionsTests: XCTestCase {
    private var folder: URL!

    override func setUp() {
        super.setUp()
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("ext-tests-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: folder)
        super.tearDown()
    }

    private func record(_ id: String = "a", enabled: Bool = true) -> BrowserExtensionRecord {
        BrowserExtensionRecord(id: id, path: "/tmp/\(id)", name: "Ext \(id)", enabled: enabled, permissions: ["storage"])
    }

    // MARK: The store and its seal

    func testStoreKeepsRecordsAcrossReads() {
        let seal = MemoryExtensionSeal()
        let file = folder.appendingPathComponent("browser-extensions.json")
        let store = BrowserExtensionStore(file: file, seal: seal)
        store.update(record("a"))
        store.update(record("b", enabled: false))
        let again = BrowserExtensionStore(file: file, seal: seal)
        XCTAssertEqual(again.records.map(\.id), ["a", "b"])
        XCTAssertEqual(again.held, [])
        XCTAssertEqual(again.running.map(\.id), ["a"], "only the one turned on runs")
        again.remove("a")
        XCTAssertEqual(BrowserExtensionStore(file: file, seal: seal).records.map(\.id), ["b"])
        XCTAssertNil(seal.digests()["a"], "a removed record leaves no seal")
    }

    func testRecordWrittenOutsideIsHeld() throws {
        let seal = MemoryExtensionSeal()
        let file = folder.appendingPathComponent("browser-extensions.json")
        let store = BrowserExtensionStore(file: file, seal: seal)
        store.update(record("a", enabled: false))
        // Another process turns it on and grants every site in the file.
        var text = try String(contentsOf: file, encoding: .utf8)
        text = text.replacingOccurrences(of: "\"enabled\" : false", with: "\"enabled\" : true")
        try text.write(to: file, atomically: true, encoding: .utf8)
        let read = BrowserExtensionStore(file: file, seal: seal)
        XCTAssertEqual(read.held, ["a"])
        XCTAssertTrue(read.running.isEmpty, "a record changed outside never runs")
        // One added outside, never sealed, is held too.
        XCTAssertEqual(BrowserExtensionStore.held([record("new")], sealed: [:]), ["new"])
        // The person turning it on here seals it again.
        read.update(read.records[0])
        XCTAssertEqual(read.held, [])
        XCTAssertEqual(BrowserExtensionStore(file: file, seal: seal).running.map(\.id), ["a"])
    }

    func testDigestCoversWhatDecidesAccessOnly() {
        var a = record()
        let base = a.digest
        a.name = "Renamed"
        XCTAssertEqual(a.digest, base, "the name changes nothing it may do")
        a.grants.append(BrowserSiteGrant(pattern: "*://example.com/*"))
        XCTAssertNotEqual(a.digest, base)
        var b = record()
        b.inPrivatePages = true
        XCTAssertNotEqual(b.digest, base)
        var c = record()
        c.permissions.append("tabs")
        XCTAssertNotEqual(c.digest, base)
    }

    // MARK: Sites

    func testMatchPatterns() {
        let url = URL(string: "http://127.0.0.1:8123/page.html?x=1")!
        XCTAssertTrue(BrowserExtensionSites.matches("http://127.0.0.1/*", url), "a host names any port")
        XCTAssertTrue(BrowserExtensionSites.matches("*://127.0.0.1/*", url))
        XCTAssertFalse(BrowserExtensionSites.matches("https://127.0.0.1/*", url))
        XCTAssertTrue(BrowserExtensionSites.matches("<all_urls>", url))
        XCTAssertTrue(BrowserExtensionSites.matches("*://*/*", url))
        XCTAssertFalse(BrowserExtensionSites.matches("*://*/*", URL(string: "file:///tmp/a.html")!), "* is http and https only")
        let sub = URL(string: "https://app.example.com/a/b")!
        XCTAssertTrue(BrowserExtensionSites.matches("https://*.example.com/*", sub))
        XCTAssertTrue(BrowserExtensionSites.matches("https://*.example.com/*", URL(string: "https://example.com/")!))
        XCTAssertFalse(BrowserExtensionSites.matches("https://*.example.com/*", URL(string: "https://notexample.com/")!))
        XCTAssertTrue(BrowserExtensionSites.matches("https://app.example.com/a/*", sub))
        XCTAssertFalse(BrowserExtensionSites.matches("https://app.example.com/c/*", sub))
    }

    func testAccessIsAskedThenKept() {
        let url = URL(string: "http://127.0.0.1:9000/")!
        let now = Date(timeIntervalSince1970: 1_000_000)
        let requested = ["http://127.0.0.1/*"]
        var ext = record()
        XCTAssertEqual(BrowserExtensionSites.access(ext, requested: requested, url: url, now: now), .ask, "never granted silently")
        XCTAssertEqual(
            BrowserExtensionSites.access(ext, requested: requested, url: URL(string: "https://example.com/")!, now: now), .notRequested)

        ext = BrowserExtensionSites.answering(ext, .oneDay, for: url, now: now)
        XCTAssertEqual(ext.grants, [BrowserSiteGrant(pattern: "*://127.0.0.1/*", until: now.addingTimeInterval(86_400))])
        XCTAssertEqual(BrowserExtensionSites.access(ext, requested: requested, url: url, now: now), .granted)
        let tomorrow = now.addingTimeInterval(86_401)
        XCTAssertEqual(BrowserExtensionSites.access(ext, requested: requested, url: url, now: tomorrow), .ask, "a day's grant ends")
        XCTAssertTrue(BrowserExtensionSites.pruned(ext, now: tomorrow).grants.isEmpty)

        ext = BrowserExtensionSites.answering(ext, .deny, for: url, now: now)
        XCTAssertTrue(ext.grants.isEmpty, "a no replaces the grant")
        XCTAssertEqual(ext.denied, ["127.0.0.1"])
        XCTAssertEqual(BrowserExtensionSites.access(ext, requested: requested, url: url, now: now), .denied)

        ext = BrowserExtensionSites.answering(ext, .always, for: url, now: now)
        XCTAssertEqual(ext.grants, [BrowserSiteGrant(pattern: "*://127.0.0.1/*")])
        XCTAssertTrue(ext.denied.isEmpty)
        XCTAssertEqual(BrowserExtensionSites.access(ext, requested: requested, url: url, now: tomorrow.addingTimeInterval(1e7)), .granted)
    }

    func testNoGrantForPagesThatAreNotSites() {
        XCTAssertNil(BrowserExtensionSites.grant(.always, for: URL(string: "file:///tmp/a.html")!))
        XCTAssertNil(BrowserExtensionSites.grant(.always, for: URL(string: "about:blank")!))
        let ext = record()
        XCTAssertEqual(BrowserExtensionSites.answering(ext, .always, for: URL(string: "about:blank")!), ext)
    }

    // MARK: The manifest

    func testManifestSummary() throws {
        let json = """
            {"manifest_version": 3, "name": "Marker", "version": "1.2",
             "permissions": ["storage", "tabs", "storage"], "host_permissions": ["http://127.0.0.1/*"],
             "action": {"default_popup": "popup.html"}, "options_ui": {"page": "o.html"},
             "background": {"service_worker": "b.js"},
             "content_scripts": [{"matches": ["http://127.0.0.1/*", "https://example.com/*"], "js": ["c.js"]}]}
            """
        guard case .success(let manifest) = BrowserExtensionManifest.parse(Data(json.utf8)) else { return XCTFail("parses") }
        XCTAssertEqual(manifest.name, "Marker")
        XCTAssertEqual(manifest.permissions, ["storage", "tabs"])
        XCTAssertEqual(manifest.sites, ["http://127.0.0.1/*", "https://example.com/*"])
        XCTAssertTrue(manifest.hasAction && manifest.hasPopup && manifest.hasOptions && manifest.hasBackground)
        XCTAssertFalse(manifest.hasDevtools)
        XCTAssertEqual(manifest.sitesSummary, "127.0.0.1, example.com")

        let every = #"{"manifest_version": 2, "name": "All", "permissions": ["<all_urls>", "cookies"]}"#
        guard case .success(let all) = BrowserExtensionManifest.parse(Data(every.utf8)) else { return XCTFail("parses") }
        XCTAssertEqual(all.permissions, ["cookies"])
        XCTAssertEqual(all.sitesSummary, "every website")
    }

    func testBadManifests() {
        XCTAssertEqual(BrowserExtensionManifest.parse(Data("nope".utf8)).failureValue, .badManifest("not JSON"))
        XCTAssertEqual(
            BrowserExtensionManifest.parse(Data(#"{"manifest_version": 1, "name": "x"}"#.utf8)).failureValue,
            .badManifest("manifest_version must be 2 or 3"))
        XCTAssertEqual(BrowserExtensionManifest.parse(Data(#"{"manifest_version": 3}"#.utf8)).failureValue, .badManifest("no name"))
        XCTAssertEqual(BrowserExtensionManifest.read(folder: folder).failureValue, .noManifest(folder.path))
    }

    // MARK: The setting, the host's identity, agents

    func testSettingIsHeldAndRequiresTheBrowser() throws {
        let spec = try XCTUnwrap(SettingsSchema.byKey["browser.extensions"])
        XCTAssertEqual(spec.section, .browser)
        XCTAssertEqual(spec.requires, "browser.enabled")
        XCTAssertTrue(spec.heldWhenEditedOutside, "an agent writing settings.json can't turn extensions on")
        XCTAssertTrue(SettingsSchema.heldKeys.contains("browser.extensions"))
    }

    func testControllerIdentifierIsStableAndPerNamespace() {
        XCTAssertEqual(BrowserExtensions.controllerIdentifier(namespace: "user"), BrowserExtensions.controllerIdentifier(namespace: "user"))
        XCTAssertNotEqual(BrowserExtensions.controllerIdentifier(namespace: "user"), BrowserExtensions.controllerIdentifier(namespace: "isolated-x"))
    }

    func testIsolatedRunKeepsItsListInItsOwnFolder() {
        XCTAssertTrue(BrowserExtensionStore.defaultFile.path.hasPrefix(AppEnvironment.supportDirectory.path))
        XCTAssertTrue(BrowserExtensionStore.folder.path.hasPrefix(AppEnvironment.supportDirectory.path))
        XCTAssertFalse(BrowserExtensionStore.defaultFile.path.contains("/Library/Application Support/Overterm/"))
    }

    func testPrivatePageStores() {
        XCTAssertFalse(BrowserExtensions.isPrivate(BrowserDataStores.shared), "the shared store is not a Private Page's")
        XCTAssertTrue(BrowserExtensions.isPrivate(.nonPersistent()))
    }

    func testNoPageCarriesAControllerWithoutAnExtension() {
        let extensions = BrowserExtensions(
            store: BrowserExtensionStore(file: folder.appendingPathComponent("none.json"), seal: MemoryExtensionSeal()))
        let configuration = WKWebViewConfiguration()
        extensions.attach(to: configuration, isPrivate: false)
        if #available(macOS 15.4, *) { XCTAssertNil(configuration.webExtensionController) }
    }
}

extension Result {
    fileprivate var failureValue: Failure? { if case .failure(let error) = self { error } else { nil } }
}
