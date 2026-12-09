import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// The pages over the body as declared (`WorkspacePage`) and made
/// (`WorkspacePages`): no window, plain views.
@MainActor
final class WorkspacePagesTests: XCTestCase {
    private func content() -> NSView { NSView(frame: NSRect(x: 0, y: 0, width: 400, height: 300)) }

    func testAPageWithoutAViewMadeLaterIsNotMade() {
        let pages = WorkspacePages()
        pages.declare(WorkspacePage(.settings))
        XCTAssertNil(pages.made(.settings), "nothing made, nowhere to put it")
        let view = NSView()
        let content = content()
        pages.add(.settings, view, in: content, below: content.topAnchor)
        XCTAssertTrue(pages.made(.settings) === view)
        XCTAssertTrue(view.isHidden, "added hidden, until shown")
        XCTAssertFalse(view.translatesAutoresizingMaskIntoConstraints)
    }

    func testAViewIsMadeOnceTheFirstTimeItIsAskedFor() {
        let pages = WorkspacePages()
        var made = 0
        var docker = WorkspacePage(.docker)
        docker.makeView = {
            made += 1
            return NSView()
        }
        pages.declare(docker)
        XCTAssertNil(pages.made(.docker), "no page added yet: no where")
        XCTAssertEqual(made, 0)

        let content = content()
        let settings = NSView()
        pages.add(.settings, settings, in: content, below: content.topAnchor)
        // Something floating over the pages (the palette) stays over a page made later.
        let palette = NSView()
        content.addSubview(palette)
        let view = pages.made(.docker)
        XCTAssertNotNil(view)
        XCTAssertTrue(pages.made(.docker) === view)
        XCTAssertEqual(made, 1)
        XCTAssertTrue(view?.superview === content)
        XCTAssertTrue(pages.view(.docker) === view)
        let order = content.subviews
        XCTAssertLessThan(order.firstIndex(of: view!)!, order.firstIndex(of: palette)!, "beside the pages, under what floats")
    }

    func testAPageThatCantBeMadeYetIsAskedAgain() {
        let pages = WorkspacePages()
        // A box, not a captured var: the closure is main-actor, so Sendable.
        let ready = Flag()
        var docker = WorkspacePage(.docker)
        docker.makeView = { ready.value ? NSView() : nil }
        pages.declare(docker)
        let content = content()
        pages.add(.settings, NSView(), in: content, below: content.topAnchor)
        XCTAssertNil(pages.made(.docker))
        ready.value = true
        XCTAssertNotNil(pages.made(.docker))
    }

    func testTheDeclaredPagesComeInTheOverlaysOrder() {
        let pages = WorkspacePages()
        pages.declare(WorkspacePage(.docker))
        pages.declare(WorkspacePage(.settings))
        XCTAssertEqual(pages.all.map(\.overlay), [.settings, .docker])
        XCTAssertNotNil(pages[.docker])
    }

    func testTheListIsThePagesFirstTableAndOnlyAListPagesOwn() {
        let pages = WorkspacePages()
        let page = NSView()
        let list = NSTableView()
        let detail = NSView()
        let steps = NSTableView()
        let side = NSView()
        side.addSubview(list)
        detail.addSubview(steps)
        page.addSubview(side)
        page.addSubview(detail)
        let content = content()
        pages.declare(WorkspacePage(.docker))
        pages.add(.docker, page, in: content, below: content.topAnchor)
        XCTAssertNil(pages.list(.docker), "a page without a list has none")

        var docker = WorkspacePage(.docker)
        docker.hasList = true
        pages.declare(docker)
        XCTAssertTrue(pages.list(.docker) === list, "depth first: the list, not a detail's steps")
        XCTAssertTrue(WorkspacePages.firstTable(in: detail) === steps)
        XCTAssertNil(WorkspacePages.firstTable(in: NSView()))
    }

    private func table(_ identifier: String) -> ResourceTableView {
        let table = ResourceTableView(frame: NSRect(x: 0, y: 0, width: 200, height: 100))
        table.setAccessibilityIdentifier(identifier)
        // Without a column a table takes no keyboard.
        table.addTableColumn(NSTableColumn(identifier: NSUserInterfaceItemIdentifier("name")))
        return table
    }

    func testTheListIsTheTableThePageNamesNotTheFirst() {
        let pages = WorkspacePages()
        let page = NSView()
        let kinds = table("kubernetes.list")
        let gitOps = table("kubernetes.gitops")
        page.addSubview(kinds)
        page.addSubview(gitOps)
        let content = content()
        var shown = "kubernetes.gitops"
        var kubernetes = WorkspacePage(.kubernetes)
        kubernetes.hasList = true
        kubernetes.listIdentifier = { shown }
        pages.declare(kubernetes)
        pages.add(.kubernetes, page, in: content, below: content.topAnchor)
        XCTAssertTrue(pages.list(.kubernetes) === gitOps, "the section's table, though the one before is still there, first")
        shown = "kubernetes.list"
        XCTAssertTrue(pages.list(.kubernetes) === kinds)
        shown = "kubernetes.allPinned.list"
        XCTAssertNil(pages.list(.kubernetes), "not there yet: no list, never another table")
    }

    /// The race the nightly hit (#89): the section picked, the keyboard asked
    /// for while the table before is still the only one there; the
    /// section's table comes later. It takes the keyboard when it comes —
    /// however late, with nothing timed.
    func testAListAskedForBeforeItsTableCameTakesTheKeyboardWhenItComes() {
        let pages = WorkspacePages()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let content = content()
        window.contentView = content
        let page = NSView()
        let before = table("kubernetes.list")
        page.addSubview(before)
        var kubernetes = WorkspacePage(.kubernetes)
        kubernetes.hasList = true
        kubernetes.listIdentifier = { "kubernetes.gitops" }
        pages.declare(kubernetes)
        pages.add(.kubernetes, page, in: content, below: content.topAnchor)
        page.isHidden = false
        window.makeFirstResponder(before)
        XCTAssertTrue(window.firstResponder === before)

        XCTAssertFalse(pages.focusList(.kubernetes, in: window), "the section's table isn't there yet")
        XCTAssertTrue(window.firstResponder === before, "and the table before isn't given it: \(String(describing: window.firstResponder))")
        XCTAssertEqual(pages.pendingListFocus, .kubernetes)
        before.removeFromSuperview()
        let gitOps = table("kubernetes.gitops")
        page.addSubview(gitOps)
        for _ in 0..<50 where window.firstResponder !== gitOps { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
        XCTAssertTrue(window.firstResponder === gitOps, "\(String(describing: window.firstResponder))")
        XCTAssertNil(pages.pendingListFocus)
    }

    /// The page just opened: its own view holds the keyboard while its list
    /// loads. That is no one typing — the list takes it when it comes.
    func testThePagesOwnViewGivesTheKeyboardToItsListWhenItComes() {
        let pages = WorkspacePages()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let content = content()
        window.contentView = content
        let page = FocusableView()
        var kubernetes = WorkspacePage(.kubernetes)
        kubernetes.hasList = true
        kubernetes.listIdentifier = { "kubernetes.list" }
        pages.declare(kubernetes)
        pages.add(.kubernetes, page, in: content, below: content.topAnchor)
        page.isHidden = false
        XCTAssertFalse(pages.focusList(.kubernetes, in: window))
        window.makeFirstResponder(page)
        XCTAssertTrue(window.firstResponder === page)
        let list = table("kubernetes.list")
        page.addSubview(list)
        for _ in 0..<50 where window.firstResponder !== list { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
        XCTAssertTrue(window.firstResponder === list, "\(String(describing: window.firstResponder))")
        XCTAssertNil(pages.pendingListFocus)
    }

    private final class FocusableView: NSView {
        override var acceptsFirstResponder: Bool { true }
    }

    func testAFieldBeingTypedInKeepsTheKeyboardWhenTheTableComes() {
        let pages = WorkspacePages()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let content = content()
        window.contentView = content
        let page = NSView()
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 100, height: 20))
        page.addSubview(field)
        var kubernetes = WorkspacePage(.kubernetes)
        kubernetes.hasList = true
        kubernetes.listIdentifier = { "kubernetes.gitops" }
        pages.declare(kubernetes)
        pages.add(.kubernetes, page, in: content, below: content.topAnchor)
        page.isHidden = false
        XCTAssertFalse(pages.focusList(.kubernetes, in: window))
        window.makeFirstResponder(field)
        let typing = window.firstResponder
        page.addSubview(table("kubernetes.gitops"))
        for _ in 0..<10 { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
        XCTAssertTrue(window.firstResponder === typing, "\(String(describing: window.firstResponder))")
        XCTAssertNil(pages.pendingListFocus, "and nothing waits any more")
    }

    /// Picking GitOps (or leaving it) asks for the keyboard at once, for the
    /// table that section shows — no delay guessed at for its layout.
    private func kubernetesPage() -> KubernetesPageModel {
        let model = KubernetesModel(proxies: KubeProxies())
        model.load = { _ in KubeContextList() }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        return KubernetesPageModel(model: model)
    }

    func testPickingGitOpsAsksForTheKeyboardAtOnce() {
        let page = kubernetesPage()
        let asked = page.focusList
        page.showSection(.gitops)
        XCTAssertEqual(page.section, .gitops)
        XCTAssertEqual(page.focusList, asked + 1, "asked now, not after a delay")
        page.showSection(.workloads)
        XCTAssertEqual(page.focusList, asked + 2, "and leaving it")
    }

    func testTheKubernetesListIsTheTableItsSectionShows() {
        let page = kubernetesPage()
        XCTAssertEqual(page.listIdentifier, KubernetesPageModel.kindTable)
        page.showSection(.gitops)
        XCTAssertEqual(page.listIdentifier, KubernetesPageModel.gitOpsTable)
        page.showSection(.workloads)
        XCTAssertEqual(page.listIdentifier, KubernetesPageModel.kindTable)
    }

    func testOnlyAKeyWithoutCommandControlOrOptionIsTheLists() {
        XCTAssertTrue(WorkspacePage.isListKey([]))
        XCTAssertTrue(WorkspacePage.isListKey(.shift), "D is compose down")
        XCTAssertFalse(WorkspacePage.isListKey(.command))
        XCTAssertFalse(WorkspacePage.isListKey(.control))
        XCTAssertFalse(WorkspacePage.isListKey([.option, .shift]))
    }

    func testEveryOverlayIsListed() {
        XCTAssertEqual(WorkspaceOverlay.allCases, [.settings, .docker, .kubernetes, .terraform, .activity, .disk, .setup, .browser, .pullRequests])
    }
}

/// A value a main-actor closure reads after the test changes it.
@MainActor
private final class Flag {
    var value = false
}
