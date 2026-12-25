import AppKit

/// The column beside the terminal holds two things, one at a time: the
/// tab's browser and the simulator. One card, and a button each way —
/// rather than a sixth column, which would cost every window the width and
/// the saved divider positions (`OvertermColumns`).
@MainActor
package final class BrowserColumnController: NSViewController {
    package enum Mode: String {
        case web, simulator
    }

    package let browser: BrowserViewController
    package let simulator: SimulatorViewController
    package private(set) var mode: Mode = .web
    /// Whether the column itself is on screen; the simulator is mirrored
    /// only while it is (a stream costs, shut it costs nothing).
    package private(set) var isColumnOpen = false

    package init(browser: BrowserViewController, simulator: SimulatorViewController) {
        self.browser = browser
        self.simulator = simulator
        super.init(nibName: nil, bundle: nil)
        addChild(browser)
        addChild(simulator)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    /// Browser UX stage 5: the browser's view lent to the full size — the
    /// same controller, pages and web views, over the body — and given back.
    package private(set) var isLent = false

    package func lend(to container: NSView) {
        guard !isLent else { return }
        _ = view
        isLent = true
        place(browser.view, in: container)
        browser.view.isHidden = false
    }

    package func takeBack() {
        guard isLent else { return }
        isLent = false
        place(browser.view, in: view)
        apply()
    }

    private func place(_ child: NSView, in root: NSView) {
        child.removeFromSuperview()
        child.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(child, positioned: .below, relativeTo: nil)
        NSLayoutConstraint.activate([
            child.topAnchor.constraint(equalTo: root.topAnchor),
            child.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            child.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            child.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
    }

    package override func loadView() {
        let root = NSView()
        for child in [browser.view, simulator.view] {
            child.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(child)
            NSLayoutConstraint.activate([
                child.topAnchor.constraint(equalTo: root.topAnchor),
                child.leadingAnchor.constraint(equalTo: root.leadingAnchor),
                child.trailingAnchor.constraint(equalTo: root.trailingAnchor),
                child.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            ])
        }
        view = root
        apply()
    }

    /// Switches what the column shows; the one going away stops working.
    package func show(_ mode: Mode) {
        self.mode = mode
        apply()
    }

    /// The column was opened or collapsed.
    package func setColumnOpen(_ open: Bool) {
        isColumnOpen = open
        apply()
    }

    private func apply() {
        guard isViewLoaded, !isLent else { return }
        // The simulator taking the column, or the column shutting: the
        // page's inspector closed first; back on the page, opened again.
        if mode != .web || !isColumnOpen { browser.inspectorPlaceWillChange() }
        browser.view.isHidden = mode != .web
        if mode == .web, isColumnOpen { browser.inspectorPlaceDidChange() }
        simulator.view.isHidden = mode != .simulator
        if mode == .simulator && isColumnOpen {
            simulator.activate()
        } else {
            simulator.deactivate()
        }
    }
}
