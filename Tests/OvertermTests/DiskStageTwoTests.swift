import Foundation
import XCTest

@testable import Overterm
@testable import OvertermDisk
@testable import OvertermShell
@testable import OvertermSimulator

/// Stage 2 of docs/design/disk/analysis.md: the page's filter, Checkouts'
/// rows — grouped, idle, a checkout inside another left out and Frees
/// never summed —, a feature's Tools rows checked, simctl's answers read,
/// and a hidden page that reads nothing. Temporary folders under the test
/// run's own home only.
@MainActor
final class DiskStageTwoTests: XCTestCase {
    private var trees: [DiskTreeBuilder] = []

    override func tearDown() async throws {
        trees.forEach { $0.remove() }
        trees = []
        for key in [DiskPageModel.sectionKey, DiskPageModel.scopeKey, DiskPageModel.groupingKey, DiskPageModel.extrasKey] {
            AppEnvironment.defaults.removeObject(forKey: key)
        }
    }

    private func tree(_ name: String) throws -> DiskTreeBuilder {
        let tree = try DiskTreeBuilder(name)
        trees.append(tree)
        return tree
    }

    private func eventually(_ seconds: Double = 10, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    // MARK: The filter

    func testTheFilterReadsNamesFlagsClassesAndSizes() {
        let subject = DiskFilter.Subject(name: "feature-x", path: "/w/app/.worktrees/feature-x", flags: ["idle", "merged"], classes: ["build"], size: 3_000_000_000)
        XCTAssertTrue(DiskFilter("").matches(subject))
        XCTAssertTrue(DiskFilter("feature").matches(subject))
        XCTAssertTrue(DiskFilter("is:idle is:merged").matches(subject))
        XCTAssertFalse(DiskFilter("is:running").matches(subject))
        XCTAssertTrue(DiskFilter("-is:running").matches(subject))
        XCTAssertTrue(DiskFilter("class:build").matches(subject))
        XCTAssertFalse(DiskFilter("class:deps").matches(subject))
        XCTAssertTrue(DiskFilter(">1gb").matches(subject))
        XCTAssertFalse(DiskFilter("<1gb").matches(subject))
        XCTAssertTrue(DiskFilter("nothing|feature").matches(subject), "a|b either")
        XCTAssertTrue(DiskFilter("name:feature").matches(subject))
        XCTAssertEqual(DiskFilter.size("1gb"), 1_000_000_000, "decimal, as Finder counts")
    }

    // MARK: Checkouts

    private func figures(size: Int64, frees: Int64?, build: Int64 = 0, used: Date? = nil) -> DiskCheckoutFigures {
        var made = DiskCheckoutFigures(size: size, frees: frees, partial: false)
        made.build = build
        made.used = used
        return made
    }

    func testCheckoutsAreGroupedByRepositoryAndAGroupNeverSumsFrees() {
        let main = DiskKnownCheckout(path: "/w/app", repository: "/w/app", branch: "main", isMain: true)
        var a = DiskKnownCheckout(path: "/x/app-a", repository: "/w/app", branch: "a", isMain: false)
        a.tabs = ["a"]
        let b = DiskKnownCheckout(path: "/x/app-b", repository: "/w/app", branch: "b", isMain: false)
        let other = DiskKnownCheckout(path: "/w/lib", repository: "/w/lib", branch: "main", isMain: true)
        let figures = [
            "/w/app": figures(size: 100, frees: 90),
            "/x/app-a": figures(size: 300, frees: 250, build: 200),
            "/x/app-b": figures(size: 50, frees: 50),
            "/w/lib": figures(size: 10, frees: 10),
        ]
        let rows = DiskCheckouts.rows(
            [main, a, b, other], figures: figures, reading: [], grouping: .repository, folded: [], filter: DiskFilter(""),
            sort: ResourceSort(column: "frees", ascending: false))
        XCTAssertEqual(rows.map(\.id), ["group:/w/app", "checkout:/x/app-a", "checkout:/w/app", "checkout:/x/app-b", "group:/w/lib", "checkout:/w/lib"])
        XCTAssertEqual(rows.first?.figures?.size, 450, "sizes add: each checkout's own")
        XCTAssertNil(rows.first?.figures?.frees, "Frees of a union, never the sum of Frees")
        XCTAssertEqual(rows.last?.figures?.frees, 10, "one member: its own")
        let folded = DiskCheckouts.rows(
            [main, a, b], figures: figures, reading: [], grouping: .repository, folded: ["group:/w/app"], filter: DiskFilter(""),
            sort: ResourceSort(column: "frees", ascending: false))
        XCTAssertEqual(folded.map(\.id), ["group:/w/app"])
        let byClass = DiskCheckouts.rows(
            [main, a, b], figures: figures, reading: [], grouping: .diskClass, folded: [], filter: DiskFilter(""), sort: ResourceSort(column: "frees", ascending: false))
        XCTAssertEqual(byClass.first?.summary, "Build output — \(DiskBytes.text(200)) in 1 checkout")
    }

    func testAMainCheckoutHoldingItsWorktreesSaysTheUnionsFrees() {
        var outer = figures(size: 100, frees: nil)
        outer.wholeSize = 400
        outer.wholeFrees = 380
        outer.covers = ["/w/app/.worktrees/a"]
        let inner = figures(size: 300, frees: 290)
        let together = DiskCheckouts.together(["/w/app", "/w/app/.worktrees/a"], figures: ["/w/app": outer, "/w/app/.worktrees/a": inner])
        XCTAssertEqual(together?.size, 400, "its whole tree, nothing counted twice")
        XCTAssertEqual(together?.frees, 380, "the one reading's Frees of the union")
    }

    func testIdleIsNoTabAndNothingChangedForThirtyDays() {
        let now = Date()
        let old = now.addingTimeInterval(-40 * 86_400)
        var checkout = DiskKnownCheckout(path: "/w/a", repository: "/w/a", branch: "a", isMain: false)
        XCTAssertTrue(DiskCheckouts.isIdle(checkout, figures(size: 1, frees: 1, used: old), now: now))
        XCTAssertFalse(DiskCheckouts.isIdle(checkout, figures(size: 1, frees: 1, used: now), now: now))
        XCTAssertFalse(DiskCheckouts.isIdle(checkout, nil, now: now), "not read: not said idle")
        checkout.tabs = ["a"]
        XCTAssertFalse(DiskCheckouts.isIdle(checkout, figures(size: 1, frees: 1, used: old), now: now), "a tab is in it")
    }

    func testRemoveWorktreeIsTheWindowsOwnAndGreyedWithWhy() {
        var checkout = DiskKnownCheckout(path: "/w/a", repository: "/w/app", branch: "a", isMain: false)
        XCTAssertNotNil(DiskPageModel.removeRefusal(checkout), "no window lists it")
        checkout.removable = true
        XCTAssertNil(DiskPageModel.removeRefusal(checkout))
        checkout.tabs = ["a"]
        XCTAssertEqual(DiskPageModel.removeRefusal(checkout), "Close its tab first: 1 open in “a”")
        let main = DiskKnownCheckout(path: "/w/app", repository: "/w/app", branch: "main", isMain: true)
        XCTAssertTrue(DiskPageModel.removeRefusal(main)?.contains("main checkout") == true)
    }

    func testACheckoutInsideAnotherIsLeftOutOfItsReport() async throws {
        let tree = try tree("nested")
        try tree.file("src/app.ts", bytes: 1_000_000)
        try ".worktrees\n".write(toFile: tree.path(".gitignore"), atomically: true, encoding: .utf8)
        func git(_ arguments: [String]) throws { _ = try Git.runBlocking(Git.executable, arguments, in: tree.base, success: [0], timeout: 20) }
        try git(["init", "-q", "-b", "main"])
        try git(["-c", "user.email=t@t", "-c", "user.name=t", "add", "."])
        try git(["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "init"])
        // A real worktree under an ignored `.worktrees/`, as New Task makes
        // one: its `.git` file has the rules class the folder above it.
        try git(["worktree", "add", "-q", "-b", "feature", ".worktrees/feature"])
        try tree.file(".worktrees/feature/build/out.bin", bytes: 2_000_000)
        let top = DiskCensus.standard(tree.base.path)
        let census = DiskCensus()
        census.want(top, as: .checkout(top: top), owner: self)
        let read = await eventually { census.reading(of: top)?.report != nil }
        XCTAssertTrue(read)
        guard let reading = census.reading(of: top), let whole = reading.report else { return XCTFail("read") }
        let nested = DiskCensus.standard(tree.path(".worktrees/feature"))
        let tracked = reading.classes.tracked
        let own = DiskClassReport(reading.result, classes: reading.classes.byPath, tracksInside: { tracked.contains($0) }, excluding: [nested])
        XCTAssertLessThanOrEqual(
            own.total + 2_000_000, whole.total, "the worktree's bytes are its own row's — classes \(reading.classes.byPath), root \(reading.result.root.path)")
        XCTAssertNil(own.frees, "something left out: its Frees isn't said")
        census.unwant(self)
    }

    // MARK: Tools' sources

    func testASourcesPathsAndCommandsAreChecked() {
        let roots = ["/h/Library/Developer"]
        let inside = DiskSourceCheck.checked(DiskSourceRow(id: "a", name: "a", bytes: 1, path: "/h/Library/Developer/CoreSimulator"), roots: roots, source: "simulators")
        XCTAssertEqual(inside.id, "simulators:a")
        XCTAssertEqual(inside.path, "/h/Library/Developer/CoreSimulator")
        XCTAssertNil(DiskSourceCheck.checked(DiskSourceRow(id: "b", name: "b", bytes: 1, path: "/h/Documents"), roots: roots, source: "s").path, "outside its roots")
        XCTAssertNil(
            DiskSourceCheck.checked(DiskSourceRow(id: "c", name: "c", bytes: 1, path: "/h/Library/Developer/../../Documents"), roots: roots, source: "s").path, "no /../")
        XCTAssertTrue(DiskSourceCheck.isAllowed("xcrun simctl delete unavailable"))
        XCTAssertTrue(DiskSourceCheck.isAllowed("xcrun simctl runtime delete 6F2A3E10-8C77-4E0B-9D5A-1B2C3D4E5F60"))
        XCTAssertFalse(DiskSourceCheck.isAllowed("xcrun simctl runtime delete all"))
        XCTAssertFalse(DiskSourceCheck.isAllowed("xcrun simctl delete unavailable; rm -rf ~"))
        let refused = DiskSourceCheck.checked(DiskSourceRow(id: "d", name: "d", bytes: 1, command: "rm -rf /h"), roots: roots, source: "s")
        XCTAssertNil(refused.command)
        XCTAssertTrue(refused.why.hasPrefix("Nothing to do here"))
        let row = DiskPageModel.row(refused)
        XCTAssertEqual(row.id, "source:s:d")
        if case .none = row.entry.clean {} else { XCTFail("no command: Reveal only") }
    }

    func testSimctlsAnswersAreReadDefensively() {
        let devices = Data(
            #"""
            {"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-17-2": [
              {"udid": "A", "name": "iPhone 15", "isAvailable": true, "dataPathSize": 1000000, "lastBootedAt": "2026-12-01T10:00:00Z"},
              {"udid": "B", "name": "iPhone 14", "isAvailable": false, "dataPathSize": 500000}
            ]}}
            """#.utf8)
        let runtimes = Data(
            #"""
            {"6F2A3E10-8C77-4E0B-9D5A-1B2C3D4E5F60": {"identifier": "6F2A3E10-8C77-4E0B-9D5A-1B2C3D4E5F60", "version": "17.2",
              "platformIdentifier": "com.apple.platform.iphonesimulator", "sizeBytes": 7000000000, "deletable": true},
             "X": {"identifier": "X", "version": "16.0", "platformIdentifier": "com.apple.platform.iphonesimulator", "sizeBytes": 6000000000, "deletable": true},
             "Y": {"version": "1.0"}}
            """#.utf8)
        let rows = SimulatorDiskSource.rows(devices: devices, runtimes: runtimes, home: "/h")
        XCTAssertEqual(rows.first { $0.id == "devices" }?.bytes, 1_500_000)
        XCTAssertEqual(rows.first { $0.id == "devices" }?.path, "/h/Library/Developer/CoreSimulator/Devices")
        XCTAssertEqual(rows.first { $0.id == "unavailable" }?.command, "xcrun simctl delete unavailable")
        let runtime = rows.first { $0.id == "runtime:6F2A3E10-8C77-4E0B-9D5A-1B2C3D4E5F60" }
        XCTAssertEqual(runtime?.name, "iOS 17.2 runtime")
        XCTAssertEqual(runtime?.command, "xcrun simctl runtime delete 6F2A3E10-8C77-4E0B-9D5A-1B2C3D4E5F60")
        XCTAssertNil(rows.first { $0.id == "runtime:X" }?.command, "not a UUID: no command")
        XCTAssertNil(rows.first { $0.id == "runtime:Y" }, "no size: left out, never a guess")
        XCTAssertTrue(SimulatorDiskSource.rows(devices: Data("nonsense".utf8), runtimes: Data(), home: "/h").isEmpty)
    }

    // MARK: The page

    func testAHiddenPageReadsNothing() async throws {
        let tree = try tree("hidden")
        try tree.file("a.bin", bytes: 100_000)
        let census = DiskCensus()
        let page = DiskPageModel()
        page.census = census
        let path = DiskCensus.standard(tree.base.path)
        var asked = 0
        page.actions.knownCheckouts = { done in
            asked += 1
            done([DiskKnownCheckout(path: path, repository: path, branch: "main", isMain: true)])
        }
        page.section = .checkouts
        page.windowVisible = true
        XCTAssertEqual(asked, 0, "not shown: nothing asked")
        XCTAssertTrue(census.wanted(by: page.checkoutsOwner).isEmpty)
        page.visible = true
        XCTAssertEqual(asked, 1)
        XCTAssertEqual(census.wanted(by: page.checkoutsOwner), [path])
        let read = await eventually { page.figures[path] != nil }
        XCTAssertTrue(read, "Checkouts read by the census")
        page.windowVisible = false
        XCTAssertTrue(census.wanted(by: page.checkoutsOwner).isEmpty, "its window hidden: given back")
        page.windowVisible = true
        page.section = .tools
        XCTAssertTrue(census.wanted(by: page.checkoutsOwner).isEmpty, "another section: given back")
        page.visible = false
        page.section = .checkouts
        XCTAssertEqual(asked, 2, "only the shown section asked again")
        XCTAssertTrue(census.wanted(by: page.checkoutsOwner).isEmpty)
    }

    func testTheLadderNarrowsAndWidens() {
        let page = DiskPageModel()
        page.actions.selectedCheckout = { "/w/app" }
        XCTAssertNil(page.narrower())
        XCTAssertEqual(page.scope, .checkout)
        XCTAssertEqual(page.scopeCheckout, "/w/app")
        XCTAssertNil(page.narrower())
        XCTAssertEqual(page.scope, .tab)
        page.selectedCheckoutChanged("/w/lib")
        XCTAssertEqual(page.scopeCheckout, "/w/lib", "the Tab rung follows the tab")
        XCTAssertNotNil(page.narrower(), "already the tab")
        XCTAssertNil(page.wider())
        XCTAssertEqual(page.scope, .checkout)
        XCTAssertEqual(page.scopeCheckout, "/w/app", "the Checkout rung held its checkout")
        XCTAssertNil(page.wider())
        XCTAssertEqual(page.scope, .mac)
        page.actions.selectedCheckout = { nil }
        XCTAssertEqual(page.narrower(), DiskPageModel.noCheckoutHere)
        page.show(.tool("npm"))
        XCTAssertEqual(page.section, .tools)
        XCTAssertEqual(page.selection, ["cache:npm"])
        page.show(.checkout("/w/app"))
        XCTAssertEqual(page.section, .checkouts)
        XCTAssertEqual(page.scope, .checkout)
    }
}
