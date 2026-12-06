import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell
@testable import OvertermSimulator

/// The browser column's and the simulator's UX items (issue-tracker#78):
/// their pure halves, and what the menu says.
@MainActor
final class BrowserUXTests: XCTestCase {
    private func items(of menu: NSMenu) -> [NSMenuItem] {
        menu.items.flatMap { [$0] + ($0.submenu.map(items(of:)) ?? []) }
    }

    /// BROW-U3: Focus the Browser's Address is a command in the menu, with
    /// no key by default (D-21) — bindable.
    func testFocusTheAddressIsACommandWithNoKey() throws {
        let command = try XCTUnwrap(KeyCommands.byID["browser.focusAddress"])
        XCTAssertNil(command.defaultKey)
        let item = try XCTUnwrap(items(of: MainMenu.build()).first { $0.identifier?.rawValue == "browser.focusAddress" })
        XCTAssertEqual(item.action, #selector(TerminalWindowController.focusBrowserAddress(_:)))
        XCTAssertEqual(item.keyEquivalent, "")
    }

    /// BROW-U4: the empty column's list follows the tab's ports while it
    /// shows — a server started with the column open is offered at once.
    func testTheEmptyColumnsPortsFollowTheTab() {
        let browser = BrowserViewController(chrome: ChromeTheme(background: .black, foreground: .white), background: .black)
        browser.show(nil, ports: [])
        XCTAssertEqual(browser.offeredPorts, [])
        let server = ListeningPort(pid: 4242, process: "acme-server", port: 3000, address: "127.0.0.1", host: "127.0.0.1")
        browser.updatePorts([server])
        XCTAssertEqual(browser.offeredPorts, [3000])
        browser.updatePorts([])
        XCTAssertEqual(browser.offeredPorts, [], "a server gone leaves the list")
    }

    /// BROW-U5: a link from the terminal takes the page showing only when
    /// it is on the link's site; else that site's page, else a new one.
    func testALinkKeepsThePageShowingUnlessItIsTheSameSite() {
        let app = URL(string: "http://localhost:3000/dashboard")!
        let docs = URL(string: "https://docs.example.com/guide")!
        func at(_ text: String) -> URL { URL(string: text)! }
        XCTAssertEqual(BrowserLinks.placement(for: at("http://localhost:3000/settings"), pages: [app], active: 0), .load(0), "the same site: the page showing")
        XCTAssertEqual(BrowserLinks.placement(for: docs, pages: [app], active: 0), .new, "another site: a page of its own")
        XCTAssertEqual(BrowserLinks.placement(for: at("http://localhost:3001/"), pages: [app], active: 0), .new, "another port is another site")
        XCTAssertEqual(BrowserLinks.placement(for: at("https://docs.example.com/api"), pages: [app, docs], active: 0), .load(1), "that site's page, open already")
        XCTAssertEqual(BrowserLinks.placement(for: docs, pages: [app, docs], active: 0), .show(1), "at that very address: shown as it is")
        XCTAssertEqual(BrowserLinks.placement(for: docs, pages: [nil], active: 0), .load(0), "a blank page takes it")
        XCTAssertEqual(BrowserLinks.placement(for: docs, pages: [], active: 0), .new, "no pages: a new one")
        XCTAssertEqual(BrowserLinks.placement(for: at("http://localhost:80/x"), pages: [at("http://LOCALHOST/")], active: 0), .load(0), "a scheme's own port, and case, aside")
        XCTAssertEqual(BrowserLinks.placement(for: at("https://localhost:3000/"), pages: [app], active: 0), .new, "https is another site")
    }

    /// BROW-U9: the picked device holds across the picker's reads while it
    /// is up or booting; else the first booted, else the picked, else the
    /// first listed.
    func testThePickedDeviceHoldsAcrossReads() {
        func device(_ udid: String, booted: Bool) -> SimulatorDevice { SimulatorDevice(udid: udid, name: udid, runtime: "iOS 26.2", isBooted: booted) }
        let twoUp = [device("A", booted: true), device("B", booted: true), device("C", booted: false)]
        XCTAssertEqual(SimulatorList.shown(in: twoUp, picked: "B", booting: nil)?.udid, "B", "two booted: the second, picked, stays")
        XCTAssertEqual(SimulatorList.shown(in: twoUp, picked: "C", booting: "C")?.udid, "C", "booting: the one asked for")
        XCTAssertEqual(SimulatorList.shown(in: twoUp, picked: "C", booting: nil)?.udid, "A", "picked but down: the first booted")
        XCTAssertEqual(SimulatorList.shown(in: twoUp, picked: nil, booting: nil)?.udid, "A", "nothing picked: the first booted")
        let noneUp = [device("A", booted: false), device("B", booted: false)]
        XCTAssertEqual(SimulatorList.shown(in: noneUp, picked: "B", booting: nil)?.udid, "B", "none booted: the one picked")
        XCTAssertEqual(SimulatorList.shown(in: noneUp, picked: "GONE", booting: nil)?.udid, "A", "a pick no longer listed: the first")
        XCTAssertNil(SimulatorList.shown(in: [], picked: "B", booting: nil))
    }

    /// BROW-U12: ⌘+ ⌘− walk Safari's steps, held at the ends, ⌘0 is 100%;
    /// a level is kept per site (any port), 100% as no entry.
    func testZoomStepsAndIsKeptPerSite() throws {
        XCTAssertEqual(BrowserZoom.step(1, by: 1), 1.15)
        XCTAssertEqual(BrowserZoom.step(1, by: -1), 0.85)
        XCTAssertEqual(BrowserZoom.step(3, by: 1), 3, "held at the top")
        XCTAssertEqual(BrowserZoom.step(0.5, by: -1), 0.5, "held at the bottom")
        XCTAssertEqual(BrowserZoom.step(1.2, by: 1), 1.25, "between steps: the next one up")
        XCTAssertEqual(BrowserZoom.step(2.5, by: 0), 1)
        XCTAssertEqual(BrowserZoom.site(of: URL(string: "http://LocalHost:3000/x")), "localhost")
        XCTAssertEqual(BrowserZoom.site(of: URL(fileURLWithPath: "/tmp/page.html")), "file:")
        XCTAssertNil(BrowserZoom.site(of: URL(string: "about:blank")))
        XCTAssertEqual(BrowserZoom.percent(1.25), "125%")

        let name = "BrowserUXTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        XCTAssertEqual(BrowserZoom.zoom(for: "localhost", in: defaults), 1)
        BrowserZoom.remember(1.5, for: "localhost", in: defaults)
        XCTAssertEqual(BrowserZoom.zoom(for: "localhost", in: defaults), 1.5)
        XCTAssertEqual(BrowserZoom.zoom(for: "example.com", in: defaults), 1, "another site keeps its own")
        BrowserZoom.remember(1, for: "localhost", in: defaults)
        XCTAssertNil(defaults.dictionary(forKey: BrowserZoom.key)?["localhost"], "100% is no entry")
    }
}
