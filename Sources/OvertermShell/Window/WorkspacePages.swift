import AppKit
import Combine

/// A page over the window's body (`WorkspaceOverlay`), as the window wires
/// it: what it makes, what it does when it shows or goes, what of the window
/// it answers for while it shows. Declared once (`declarePage`) — Settings
/// and Docker are; a new page is a declaration, not a copy of Docker's
/// wiring. Every hook is optional: a page that leaves one out has nothing
/// to say there, and the window does what it does without a page.
@MainActor
package struct WorkspacePage {
    package let overlay: WorkspaceOverlay
    /// Its view, made the first time it opens; nil for a page whose view is
    /// made with the window (Settings), or one that can't be yet.
    package var makeView: (@MainActor () -> NSView?)?
    /// It began or stopped showing over the body. The emitted value of
    /// `TabStore.$showingOverlay`: reading the store back gives the old one.
    package var visibilityChanged: (@MainActor (Bool) -> Void)?
    /// Its ✕ (or ⌘W while it shows): what it forgets.
    package var closed: (@MainActor () -> Void)?
    /// Asked before its ✕ closes it (edits not saved): calls `close` when
    /// it may go, never when the question was cancelled. Nil: it just closes.
    package var mayClose: (@MainActor (_ close: @escaping @MainActor () -> Void) -> Void)?
    /// Whether it has a list — its first table — that takes the keyboard
    /// when it opens from the menu and when a sheet over it closes.
    package var hasList = false
    /// The accessibility identifier of the table that is its list now, for
    /// a page whose sections show different tables (Kubernetes' GitOps
    /// section has its own): while another table is still on screen — the
    /// section before's, on its way out — that one isn't the list. Nil: its
    /// first table.
    package var listIdentifier: (@MainActor () -> String?)?
    /// A key down while its list has the keyboard, with no ⌘, ⌃ or ⌥ (those
    /// are menus'): true when the key meant something there. A page reads
    /// it by its own table (`ResourceKey.press`); false lets it go on to
    /// the list, never to the terminal under the page.
    package var press: (@MainActor (String) -> Bool)?
    /// A key with ⌘ alone (⌘[, ⌘]) while it shows and no text is being
    /// typed: true when the page took it, before the menus do — false
    /// leaves it to them.
    package var commandPress: (@MainActor (String) -> Bool)?
    /// A key with ⌥ alone while its list has the keyboard, by the key's own
    /// character (⌥o is `o`, not `ø`): true when the page took it — false
    /// lets it go on.
    package var optionPress: (@MainActor (String) -> Bool)?
    /// ⌘L while it shows: its own answer (false beeps), never the terminal
    /// hidden under it.
    package var askAboutSelection: (@MainActor () -> Bool)?
    /// What it offers the palette, after the snippets and before history.
    package var paletteItems: (@MainActor () -> [PaletteItem])?
    /// The row selected in its list and that row's verbs, as its
    /// right-click menu has them: ⌘K lists them first while the page shows
    /// (`PaletteItem.verbs(of:page:)`). Nil, or nothing selected: none.
    package var selectedVerbs: (@MainActor () -> ResourceSelection?)?
    /// The window was covered, uncovered, minimized or brought back.
    package var occlusionChanged: (@MainActor () -> Void)?
    /// The window is closing: what it holds goes with it.
    package var windowClosing: (@MainActor () -> Void)?
    /// Its tab in the strip, right-clicked: what it offers above the Close
    /// every page's tab has (`TerminalWindowController.menu(for:)`). Nil:
    /// Close alone.
    package var chipMenuItems: (@MainActor () -> [NSMenuItem])?
    /// The page's name in its tab's Close ("Close Browser Page"); nil, its title.
    package var closeName: String?

    package init(_ overlay: WorkspaceOverlay) { self.overlay = overlay }

    /// Whether a key with these modifiers is the list's at all.
    package static func isListKey(_ modifiers: NSEvent.ModifierFlags) -> Bool {
        modifiers.intersection([.command, .control, .option]).isEmpty
    }
}

/// A window's pages: their declarations and their views, each covering
/// everything under the tab strip, hidden until shown.
@MainActor
package final class WorkspacePages {
    private var declared: [WorkspaceOverlay: WorkspacePage] = [:]
    private var views: [WorkspaceOverlay: NSView] = [:]
    /// Where a page made later goes: the window's content, under the strip.
    private weak var content: NSView?
    private var top: NSLayoutYAxisAnchor?
    /// A page whose list was given the keyboard before its table was in the
    /// window: the keyboard goes to the table when it comes (`focusList`).
    package private(set) var pendingListFocus: WorkspaceOverlay?
    private weak var pendingWindow: NSWindow?
    private var tableObserver: AnyCancellable?

    package init() {
        tableObserver = Self.observeTables { [weak self] table in self?.tableEnteredWindow(table) }
    }

    /// Built outside the main actor: the subscription's block is the
    /// center's, so it can't be a main-actor closure (CLAUDE.md). Posted on
    /// the main thread, by a table moved into a window.
    private nonisolated static func observeTables(_ entered: @escaping @MainActor (NSTableView) -> Void) -> AnyCancellable {
        NotificationCenter.default.publisher(for: ResourceTableView.enteredWindow).sink { note in
            guard let table = note.object as? NSTableView, Thread.isMainThread else { return }
            MainActor.assumeIsolated { entered(table) }
        }
    }

    package func declare(_ page: WorkspacePage) { declared[page.overlay] = page }

    package subscript(_ overlay: WorkspaceOverlay) -> WorkspacePage? { declared[overlay] }

    /// The declared pages, in `WorkspaceOverlay`'s order.
    package var all: [WorkspacePage] { WorkspaceOverlay.allCases.compactMap { declared[$0] } }

    package func view(_ overlay: WorkspaceOverlay) -> NSView? { views[overlay] }

    /// A page's view, hidden, covering everything under the tab strip.
    package func add(_ overlay: WorkspaceOverlay, _ view: NSView, in content: NSView, below top: NSLayoutYAxisAnchor) {
        view.translatesAutoresizingMaskIntoConstraints = false
        view.isHidden = true
        // Beside the pages already there, under what floats over them (the
        // palette, the switcher) — a page made later must not cover those.
        if let sibling = views.values.first {
            content.addSubview(view, positioned: .above, relativeTo: sibling)
        } else {
            content.addSubview(view)
        }
        self.content = content
        self.top = top
        NSLayoutConstraint.activate([
            view.topAnchor.constraint(equalTo: top),
            view.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            view.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ])
        views[overlay] = view
    }

    /// A page's view, made (and added where the others are) the first time
    /// it is asked for — once a page has been added, so there is a where.
    package func made(_ overlay: WorkspaceOverlay) -> NSView? {
        if views[overlay] == nil, let content, let top, let view = declared[overlay]?.makeView?() {
            add(overlay, view, in: content, below: top)
        }
        return views[overlay]
    }

    /// A page's list: its first table, depth first — the one that takes the
    /// keyboard, not a table in a detail (a build's steps).
    package func list(_ overlay: WorkspaceOverlay) -> NSTableView? {
        guard let page = declared[overlay], page.hasList, let view = views[overlay] else { return nil }
        if let identifier = page.listIdentifier?() { return Self.firstTable(in: view, identifier: identifier) }
        return Self.firstTable(in: view)
    }

    package static func firstTable(in view: NSView, identifier: String? = nil) -> NSTableView? {
        if let table = view as? NSTableView, identifier == nil || table.accessibilityIdentifier() == identifier { return table }
        for subview in view.subviews {
            if let table = firstTable(in: subview, identifier: identifier) { return table }
        }
        return nil
    }

    /// Gives `overlay`'s list the keyboard in `window` — at once when its
    /// table is there; else as soon as the table comes into the window, on
    /// a slow machine well after the section that shows it was picked.
    /// True when it took the keyboard now.
    @discardableResult
    package func focusList(_ overlay: WorkspaceOverlay, in window: NSWindow?) -> Bool {
        guard let window, declared[overlay]?.hasList == true, views[overlay] != nil else {
            cancelListFocus(overlay)
            return false
        }
        if let table = list(overlay), table.window === window {
            pendingListFocus = nil
            return window.makeFirstResponder(table)
        }
        pendingListFocus = overlay
        pendingWindow = window
        return false
    }

    /// The keyboard no longer wanted for `overlay`'s list (it stopped showing).
    package func cancelListFocus(_ overlay: WorkspaceOverlay) {
        if pendingListFocus == overlay { pendingListFocus = nil }
    }

    /// A table came into a window: the waiting list's, if it is that page's
    /// list, on screen — unless a field is being typed in meanwhile (its
    /// editor, an NSText, has the keyboard): that keeps it.
    private func tableEnteredWindow(_ table: NSTableView) {
        guard let overlay = pendingListFocus, let window = pendingWindow, table.window === window, let view = views[overlay],
            table.isDescendant(of: view), !view.isHiddenOrHasHiddenAncestor
        else { return }
        guard !(window.firstResponder is NSText) else {
            pendingListFocus = nil
            return
        }
        // Laid out first: the table is put in the window in the middle of SwiftUI's update.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.pendingListFocus == overlay else { return }
            self.focusList(overlay, in: window)
        }
    }
}
