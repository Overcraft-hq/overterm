import AppKit
import Combine
import Foundation

/// The rail's Browser panel's model (browser Stage 4): its sections, built
/// from what the window gives it (`gather`) only while it is the panel on
/// screen — hidden, a change only marks it stale, and nothing is gathered
/// or built (CLAUDE.md: a sidebar panel reads nothing while it is not the
/// panel on screen). `builds` counts what it built, for the scenario that
/// proves it.
@MainActor
package final class BrowserPanelModel: ObservableObject {
    @Published package private(set) var sections: [BrowserPanel.Section] = []
    /// History in the panel's place (⌘Y, its clock).
    @Published package var showingHistory = false
    /// The vertical tab the keyboard stands on (↑↓, ↩ selects, ⌫ closes): its row's id.
    @Published package var tabKey: String?
    /// The sidebar open on this panel, the browser on: set by the window.
    package var panelVisible = false {
        didSet {
            guard panelVisible != oldValue else { return }
            if panelVisible { rebuild() }
        }
    }
    /// What the window holds now; asked only while the panel shows.
    package var gather: (() -> BrowserPanel.Inputs)?
    /// How many times the sections were built.
    package private(set) var builds = 0
    private var scheduled = false

    package init() {}

    /// Something it lists changed: built again on the next turn while it
    /// shows, else left until it does.
    package func setNeedsRebuild() {
        guard panelVisible, !scheduled else { return }
        scheduled = true
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.scheduled = false
                if self.panelVisible { self.rebuild() }
            }
        }
    }

    /// Built now, if it shows.
    package func rebuild() {
        guard panelVisible, let gather else { return }
        builds += 1
        let built = BrowserPanel.sections(gather())
        if built != sections { sections = built }
    }

    /// The rows of one section, for the scenarios.
    package func rows(_ id: BrowserPanel.SectionID) -> [BrowserPanel.Row] { sections.first { $0.id == id }?.rows ?? [] }
}

/// What the panel's rows and header ask the window to do.
@MainActor
package struct BrowserPanelActions {
    /// A row pressed: where `browser.opensIn` says; `true`, ⌥ held — the other size.
    package var open: (BrowserPanel.Row, Bool) -> Void = { _, _ in }
    /// A row's menu: Open Full Size, Open Beside.
    package var openIn: (BrowserPanel.Row, BrowserOpening.Size) -> Void = { _, _ in }
    /// The header's ⋯ ▸ Browser Opens: `browser.opensIn` set, the browser showing moved to it.
    package var chooseSize: (BrowserOpening.Size) -> Void = { _ in }
    package var openInSafari: (URL) -> Void = { _ in }
    /// Save Address and Remove from Saved, in the row's profile.
    package var pin: (URL, String, String) -> Void = { _, _, _ in }
    package var unpin: (URL, String) -> Void = { _, _ in }
    /// A row's Open in <profile>: a new page of that profile.
    package var openInProfile: (BrowserPanel.Row, String) -> Void = { _, _ in }
    /// A History row: its address, its profile, a size asked for (nil: as
    /// `browser.opensIn` says), ⌥ held.
    package var openHistory: (URL, String, BrowserOpening.Size?, Bool) -> Void = { _, _, _, _ in }
    /// Delete All from <site>, in its profile.
    package var deleteHistorySite: (String, String) -> Void = { _, _ in }
    /// The header's profile menu: a profile's id, or nil for All Profiles.
    package var chooseProfile: (String?) -> Void = { _ in }
    /// A page row's Close.
    package var close: (BrowserPanel.Row) -> Void = { _ in }
    /// A page row's Move (browser Stage 5): its words — what it means for
    /// the tab's agents — or nil where it can't move (another tab's page);
    /// and the move.
    package var moveTitle: (BrowserPanel.Row) -> String? = { _ in nil }
    package var move: (BrowserPanel.Row) -> Void = { _ in }
    /// The header's +; `true`, ⌥ held — the other size.
    package var newPage: (Bool) -> Void = { _ in }
    package var newPrivatePage: () -> Void = {}
    /// The header's ⋯ ▸ Browser Settings….
    package var openSettings: () -> Void = {}
    /// The header's address field, ↩: as `browser.opensIn` says; `true`, ⌥ held — the other size.
    package var openTyped: (String, Bool) -> Void = { _, _ in }
    /// A vertical tab's right click: the row's page-tab menu and more.
    package var tabMenu: (BrowserPanel.Row) -> NSMenu? = { _ in nil }
    /// A vertical tab dropped at an index of the list.
    package var moveTab: (BrowserPanel.Row, Int) -> Void = { _, _ in }
    /// A vertical tab's ×, middle-click, ⌫.
    package var closeTab: (BrowserPanel.Row) -> Void = { _ in }
    /// A vertical tab's ✦ / 🔒.
    package var toggleLock: (BrowserPanel.Row) -> Void = { _ in }

    package init() {}
}
