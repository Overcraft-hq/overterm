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

    /// BROW-U3: Focus the Browser's Address is a command in the menu; the
    /// browser UX gives it ⌃⌘L by default (⌥⌘O, proposed, is New opencode Tab's).
    func testFocusTheAddressIsACommandWithItsKey() throws {
        let command = try XCTUnwrap(KeyCommands.byID["browser.focusAddress"])
        XCTAssertEqual(command.defaultKey, "ctrl+cmd+l")
        XCTAssertEqual(KeyCommands.byID["tabs.newOpencode"]?.defaultKey, "alt+cmd+o", "why not ⌥⌘O")
        let item = try XCTUnwrap(items(of: MainMenu.build()).first { $0.identifier?.rawValue == "browser.focusAddress" })
        XCTAssertEqual(item.action, #selector(TerminalWindowController.focusBrowserAddress(_:)))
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

    /// BROW-U6: the console's chips and filter, and new lines added rather
    /// than the text built again.
    func testTheConsoleFiltersAndOnlyAddsWhatIsNew() {
        func entry(_ id: Int, _ level: String, _ message: String) -> BrowserSession.ConsoleEntry {
            BrowserSession.ConsoleEntry(id: id, level: level, message: message, time: Date(timeIntervalSince1970: 0))
        }
        let boom = entry(1, "error", "Boom on load"), note = entry(2, "log", "ready"), slow = entry(3, "warn", "slow request")
        let line = entry(4, BrowserSession.navigationLevel, "Navigated to http://localhost:3000/")
        var filter = BrowserConsoleFilter()
        XCTAssertTrue([boom, note, slow, line].allSatisfy(filter.passes), "everything, by default")
        filter.levels = [.warnings]
        XCTAssertEqual([boom, note, slow, line].filter(filter.passes).map(\.id), [3, 4], "a chip, and the line between pages always")
        filter = BrowserConsoleFilter(text: "BOOM")
        XCTAssertEqual([boom, note, slow].filter(filter.passes).map(\.id), [1], "the text, case aside")
        XCTAssertEqual(BrowserConsoleFilter.level(of: entry(5, "info", "")), .info)
        XCTAssertEqual(BrowserConsoleFilter.level(of: entry(6, "debug", "")), .debug)

        let all = BrowserConsoleFilter()
        XCTAssertEqual(all.update(shown: [], entries: [boom, note]), .rebuild([boom, note]), "nothing shown: built")
        XCTAssertEqual(all.update(shown: [1, 2], entries: [boom, note, slow]), .edit(dropFirst: 0, append: [slow]), "a new line: added at the end")
        XCTAssertEqual(all.update(shown: [1, 2, 3], entries: [note, slow]), .edit(dropFirst: 1, append: []), "the log let its oldest go: off the top")
        XCTAssertEqual(all.update(shown: [1, 2], entries: []), .rebuild([]), "cleared")
        XCTAssertEqual(all.update(shown: [1, 2], entries: [slow]), .edit(dropFirst: 2, append: [slow]), "a new page's log: the old lines go")
        XCTAssertEqual(
            BrowserConsoleFilter(levels: [.errors]).update(shown: [1], entries: [boom, note, slow]), .edit(dropFirst: 0, append: []),
            "a new line the chips hide: nothing added")
    }

    /// BROW-U11: Device ▸ has Lock, App Switcher and Appearance — the
    /// buttons only while the device takes input, Appearance for any booted
    /// one, never Rotate or Shake —, then BROW-G11's apps, and the screen
    /// is one element for VoiceOver.
    func testTheDeviceMenuAndTheScreensAccessibility() throws {
        XCTAssertEqual(SimulatorControl.appearanceArguments("CCC", dark: true), ["simctl", "ui", "CCC", "appearance", "dark"])
        XCTAssertEqual(SimulatorControl.appearanceArguments("CCC", dark: false), ["simctl", "ui", "CCC", "appearance", "light"])
        let simulator = SimulatorViewController(chrome: ChromeTheme(background: .black, foreground: .white), background: .black)
        let menu = simulator.deviceMenu()
        let titles = menu.items.filter { !$0.isSeparatorItem }.map(\.title)
        XCTAssertEqual(
            titles,
            [
                "Home", "Lock", "App Switcher", "Light Appearance", "Dark Appearance", "Content Size", "Increase Contrast",
                "Override Status Bar — 9:41, Full Bars", "Clear Status Bar Overrides",
                "Open URL…", "Push Notification…", "Install App…", "Launch App…", "Terminate App",
                "Set Location…", "Clear Location", "Privacy…", "Shut Down…", "Erase All Content and Settings…",
            ], "BROW-G11's apps after the device's own buttons, BROW-N6's settings among them")
        XCTAssertTrue(menu.items.allSatisfy { !$0.isEnabled || $0.isSeparatorItem }, "no device: nothing to do")
        XCTAssertFalse(titles.contains { $0.contains("Rotate") || $0.contains("Shake") })
        XCTAssertTrue(simulator.display.isAccessibilityElement())
        XCTAssertEqual(simulator.display.accessibilityRoleDescription(), "simulator screen")
    }

    /// BROW-U8: ↗'s tip says taps go to Simulator.app only when the pane
    /// can't send them itself.
    func testTheOpenSimulatorTipFollowsInput() {
        XCTAssertEqual(SimulatorViewController.openTip(takesInput: false), "Open Simulator.app — taps go there")
        XCTAssertFalse(SimulatorViewController.openTip(takesInput: true).contains("taps go there"))
        let simulator = SimulatorViewController(chrome: ChromeTheme(background: .black, foreground: .white), background: .black)
        _ = simulator.view
        XCTAssertEqual(simulator.openButton.toolTip, SimulatorViewController.openTip(takesInput: false), "no device: no input")
    }

    /// BROW-U10: a failed boot is said in the note line, in simctl's words,
    /// on one line.
    func testAFailedBootIsSaidInSimctlsWords() {
        let said = "An error was encountered processing the command (domain=com.apple.CoreSimulator.SimError, code=405):\n  Unable to boot device in current state: Creating\n"
        XCTAssertEqual(
            SimulatorViewController.bootFailure("iPhone 17 Pro", said: said),
            "Couldn't boot iPhone 17 Pro: An error was encountered processing the command (domain=com.apple.CoreSimulator.SimError, code=405): Unable to boot device in current state: Creating"
        )
        XCTAssertEqual(SimulatorViewController.bootFailure("iPad", said: "  "), "Couldn't boot iPad: simctl gave no reason")
        XCTAssertLessThanOrEqual(SimulatorViewController.bootFailure("iPad", said: String(repeating: "x", count: 500)).count, "Couldn't boot iPad: ".count + 200)
    }

    /// BROW-U7: Close Other Tabs keeps the one asked for; with nothing
    /// closed, there is nothing to reopen; a page with no address isn't
    /// duplicated; a tab's menu has Safari's verbs.
    func testATabsMenuAndClosedPages() throws {
        let workspace = BrowserWorkspace()
        defer { workspace.closeAll() }
        XCTAssertNil(workspace.reopenClosed(), "nothing closed yet")
        let kept = workspace.newPage()
        workspace.newPage()
        workspace.newPage()
        XCTAssertNil(workspace.duplicate(0), "a page with no address isn't duplicated")
        workspace.closeOthers(workspace.pages.firstIndex { $0 === kept } ?? -1)
        XCTAssertEqual(workspace.pages.count, 1)
        XCTAssertTrue(workspace.active === kept)
        XCTAssertTrue(workspace.closedPages.isEmpty, "blank pages leave nothing to reopen")

        let browser = BrowserViewController(chrome: ChromeTheme(background: .black, foreground: .white), background: .black)
        browser.show(workspace, ports: [])
        let menu = try XCTUnwrap(browser.tabMenu(for: 0))
        XCTAssertEqual(
            menu.items.filter { !$0.isSeparatorItem }.map(\.title),
            [
                "Reload", "Reload When Files Are Saved", "Rename Tab…", "Duplicate", "Copy Address", "Open in Your Browser", "Pin Tab", "Suspend Tab",
                "Suspend Other Tabs", "Close Tab", "Close Other Tabs", "Reopen Closed Tab",
            ])
        XCTAssertNil(browser.tabMenu(for: 5), "no such tab: no menu")
    }

    /// BROW-U5: a page has its address the moment its load is asked for —
    /// WebKit's own reaches it a turn later — so a second link opened in
    /// that turn, to another site, gets a page of its own.
    func testAPageHasItsAddressAsSoonAsItLoads() {
        let workspace = BrowserWorkspace()
        defer { workspace.closeAll() }
        // Ports nothing listens on: nothing leaves the machine.
        let first = URL(string: "http://localhost:9/echo?a=1")!
        let page = workspace.newPage(first)
        XCTAssertEqual(page.url, first)
        XCTAssertTrue(page.isLoading, "at its address and loading, never at it and done before it began")
        let other = URL(string: "http://127.0.0.1:9/echo?docs=1")!
        XCTAssertEqual(BrowserLinks.placement(for: other, pages: workspace.pages.map(\.url), active: workspace.activeIndex), .new)
        let same = URL(string: "http://localhost:9/echo?b=2")!
        XCTAssertEqual(BrowserLinks.placement(for: same, pages: workspace.pages.map(\.url), active: workspace.activeIndex), .load(0))
        page.load(same)
        XCTAssertEqual(page.url, same)
        XCTAssertTrue(page.isLoading)
    }
}
