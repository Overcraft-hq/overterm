import CoreGraphics
import Foundation

/// The ordered tabs of one window and which one is selected. Pure state; the
/// window controller turns changes into view changes.
@MainActor
package final class TabStore: ObservableObject {
    package init() {}

    @Published package private(set) var tabs: [Tab] = []
    @Published package private(set) var selectedID: Tab.ID?
    /// Closed a moment ago and still running, oldest first (`ClosingTab`).
    @Published package private(set) var closing: [ClosingTab] = []
    /// The tab whose name is being edited in the strip, if any.
    @Published package var renamingID: Tab.ID?

    /// The islands (TabStore+Groups). Their order in the strip comes from
    /// the tabs, not from this list.
    @Published package var groups: [TabGroup] = []
    /// Focus on one group: only its island is in the strip. Set it through
    /// `setFocused`, which moves the selection with it.
    @Published package var focusedGroupID: TabGroup.ID?
    /// The group whose name is being edited in its chip, if any.
    @Published package var renamingGroupID: TabGroup.ID?
    /// Where the arrows are in the group switcher (⌃⌘G).
    @Published package var switcherHighlight: TabGroup.ID?
    /// What has been typed into the switcher: it filters the islands (GRP-U1).
    @Published package var switcherQuery = ""
    /// The tab the arrows are on in the switcher's tab column (→ in, ← out);
    /// nil while they walk the islands.
    @Published package var switcherTab: Tab.ID?

    /// ⌘-clicked tabs, for "Add 2 Tabs to New Group". The selected tab is
    /// not in here: `selectedTabs` adds it.
    @Published package private(set) var multiSelection: Set<Tab.ID> = []

    /// What a group command acts on: the ⌘-clicked tabs in strip order,
    /// with the selected one, or just the selected one.
    package var selectedTabs: [Tab] {
        let marked = tabs.filter { multiSelection.contains($0.id) || $0.id == selectedID }
        return marked.isEmpty ? [selected].compactMap { $0 } : marked
    }

    /// ⌘-click: add or remove a tab from the marked set. The selected tab
    /// can't be unmarked — it is always part of the command.
    package func toggleMultiSelection(_ tab: Tab) {
        guard tab.id != selectedID else { return }
        if multiSelection.contains(tab.id) { multiSelection.remove(tab.id) } else { multiSelection.insert(tab.id) }
    }

    package func clearMultiSelection() {
        guard !multiSelection.isEmpty else { return }
        multiSelection = []
    }

    package func isMarked(_ tab: Tab) -> Bool { multiSelection.contains(tab.id) }
    /// Pages, not terminals, after the terminal tabs while open (Warp's
    /// Settings tab), in the order they were opened. Selecting one covers
    /// the window's body; the selected terminal tab stays selected
    /// underneath. One shows at a time.
    @Published package private(set) var openOverlays: [WorkspaceOverlay] = []
    @Published package private(set) var showingOverlay: WorkspaceOverlay?

    package var settingsOpen: Bool { openOverlays.contains(.settings) }
    package var settingsShowing: Bool { showingOverlay == .settings }

    /// In the strip (if it wasn't) and over the body, in place of any other
    /// page or review.
    package func showOverlay(_ overlay: WorkspaceOverlay) {
        if !openOverlays.contains(overlay) { openOverlays.append(overlay) }
        if showingOverlay != overlay { showingOverlay = overlay }
        if reviewShowing != nil { reviewShowing = nil }
    }

    /// In the strip, not shown: a page a session left there (the Browser
    /// Page's), opened by its press.
    package func addOverlay(_ overlay: WorkspaceOverlay) {
        if !openOverlays.contains(overlay) { openOverlays.append(overlay) }
    }

    /// The selected terminal tab uncovered; the pages stay in the strip.
    package func hideOverlay() {
        if showingOverlay != nil { showingOverlay = nil }
    }

    /// Out of the strip, and uncovering the terminal tab if it showed.
    package func closeOverlay(_ overlay: WorkspaceOverlay) {
        if showingOverlay == overlay { showingOverlay = nil }
        openOverlays.removeAll { $0 == overlay }
    }

    /// Review tabs: pages too, after the terminal tabs (before the other
    /// pages), each a review of its own. `reviewShowing` is the one covering
    /// the window — the selected terminal tab stays selected under it.
    @Published package var reviews: [ReviewModel] = []
    @Published package var reviewShowing: UUID?

    /// A page — Settings, Docker or a review — covers the terminal tabs.
    package var pageShowing: Bool { showingOverlay != nil || reviewShowing != nil }

    package var selected: Tab? { tabs.first { $0.id == selectedID } }
    package var selectedIndex: Int? { tabs.firstIndex { $0.id == selectedID } }

    package func index(of tab: Tab) -> Int? { tabs.firstIndex { $0.id == tab.id } }

    /// Invariant: pinned tabs come first. Index of the first unpinned tab.
    private var pinnedCount: Int { tabs.prefix { $0.isPinned }.count }

    /// Chrome's rule for the position: a new tab goes right after the current
    /// one — or, from a pinned tab, first among the unpinned ones.
    ///
    /// Which island it joins is `joining`, decided by `NewTabGroup` and
    /// never inherited from the anchor: once an island held every tab, an
    /// inherited group swallowed every new tab silently. A tab that joins
    /// nothing is inserted after the anchor all the same and `normalize`
    /// then slides it past the anchor's island, which keeps its run whole.
    package func insert(_ tab: Tab, after anchor: Tab?, joining group: TabGroup.ID? = nil) {
        if let group { tab.groupID = group }
        if let anchor, let i = index(of: anchor) {
            tabs.insert(tab, at: max(i + 1, pinnedCount))
        } else {
            tabs.append(tab)
        }
        selectedID = tab.id
        normalize()
    }

    /// Reorders the whole list. Only the group layer (TabStore+Groups) uses
    /// it, and only to restore the invariants it documents.
    package func replaceTabs(_ newTabs: [Tab]) { tabs = newTabs }

    package func setPinned(_ tab: Tab, _ pinned: Bool) {
        guard tab.isPinned != pinned, let i = index(of: tab) else { return }
        tabs.remove(at: i)
        tab.isPinned = pinned
        // Pinning appends to the pinned group; unpinning puts it first after.
        tabs.insert(tab, at: pinnedCount)
    }

    /// Removes the tab. If it was selected, selection moves to its right
    /// neighbour, else the left one (Chrome's rule).
    package func remove(_ tab: Tab) {
        guard let i = index(of: tab) else { return }
        tabs.remove(at: i)
        if selectedID == tab.id {
            selectedID = tabs.isEmpty ? nil : tabs[min(i, tabs.count - 1)].id
        }
        pruneEmptyGroups()
    }

    /// `entry`'s tab from the strip to the closing ones.
    package func withdraw(_ entry: ClosingTab) {
        // First there, then gone here: whoever asks in between finds it.
        closing.append(entry)
        remove(entry.tab)
    }

    /// A closing tab from a window that goes.
    package func adoptClosing(_ entry: ClosingTab) { closing.append(entry) }

    /// No longer closing: ended, back in the strip, or another window's.
    package func leaveClosing(_ id: Tab.ID) { closing.removeAll { $0.id == id } }

    /// What the close sheets said of what outlives the closing tabs, dropped:
    /// a later question asked about it again.
    package func forgetClosingAnswers() {
        guard closing.contains(where: { !$0.stop.isEmpty || !$0.keep.isEmpty }) else { return }
        for i in closing.indices {
            closing[i].stop = []
            closing[i].keep = []
        }
    }

    package func select(_ tab: Tab) {
        // A plain click starts a new command: the ⌘-clicked set goes.
        clearMultiSelection()
        // Re-selecting would still publish, and the window answers a
        // selection by focusing the terminal — which ended an in-place
        // rename the moment it began (menu and double-click select first).
        // Nor one closed a moment ago: it is in no strip.
        guard selectedID != tab.id, index(of: tab) != nil else { return }
        selectedID = tab.id
    }

    package func select(index: Int) {
        guard tabs.indices.contains(index) else { return }
        selectedID = tabs[index].id
    }

    /// Where each tab is drawn in the strip (top-left origin), so the window
    /// can tell which tab a right-click landed on.
    package var tabFrames: [Tab.ID: CGRect] = [:]

    /// The same for the islands' chips.
    package var groupChipFrames: [TabGroup.ID: CGRect] = [:]

    /// The island a dragged tab would land in, while it is being dragged —
    /// so the strip can say which one will take it before you let go.
    @Published package var dropGroupID: TabGroup.ID?

    /// Where the dragged tab's copy is drawn, its left edge in the strip:
    /// it follows the pointer. Nil when no tab is being dragged.
    @Published package var dragX: CGFloat?

    package func group(at point: CGPoint) -> TabGroup? {
        groups.first { groupChipFrames[$0.id]?.contains(point) == true }
    }

    package func tab(at point: CGPoint) -> Tab? {
        tabs.first { tabFrames[$0.id]?.contains(point) == true }
    }

    /// Where each open page's tab is drawn (Settings, the Browser Page…).
    package var overlayFrames: [WorkspaceOverlay: CGRect] = [:]

    /// The open page whose tab is under `point`, if any.
    package func overlay(at point: CGPoint) -> WorkspaceOverlay? {
        openOverlays.first { overlayFrames[$0]?.contains(point) == true }
    }

    /// Where the strip's end and its buttons are drawn (`StripButton`).
    package var stripEndFrames: [StripEnd: CGRect] = [:]

    /// The button at the strip's end under `point`, or the end itself.
    package func stripEnd(at point: CGPoint) -> StripEnd? {
        for button in StripButton.allCases where stripEndFrames[.button(button)]?.contains(point) == true { return .button(button) }
        return stripEndFrames[.whole]?.contains(point) == true ? .whole : nil
    }

    /// A session is being rebuilt: islands without their tabs yet are kept.
    package var restoring = false

    /// The tab being dragged in the strip, if any (drawn slightly faded).
    @Published package var draggingID: Tab.ID?

    /// Where a dragged tab belongs for a pointer at `x`: after every other tab
    /// of its group whose middle is left of the pointer.
    ///
    /// Idempotent under stale geometry, which is the point: the strip reports
    /// frames a moment after a move, and a swap-with-the-tab-under-the-pointer
    /// rule then saw the tab it had just swapped with still "under" the
    /// pointer and swapped back — 30 flip-flops in one drag.
    package func dragMove(_ tab: Tab, toPointerX x: CGFloat) {
        let others = tabs.filter { $0.isPinned == tab.isPinned && $0.id != tab.id }
        let position = others.filter { (tabFrames[$0.id]?.midX ?? .infinity) < x }.count
        let groupStart = tab.isPinned ? 0 : pinnedCount
        guard let from = index(of: tab) else { return }
        let to = groupStart + position
        guard to != from else { return }
        var reordered = tabs
        reordered.remove(at: from)
        reordered.insert(tab, at: to)
        tabs = reordered
    }

    /// Moves `tab` to where `target` is, if both are in the same group.
    package func move(_ tab: Tab, to target: Tab) {
        guard tab.id != target.id, tab.isPinned == target.isPinned,
            let from = index(of: tab), let to = index(of: target)
        else { return }
        tabs.move(fromOffsets: IndexSet(integer: from), toOffset: to > from ? to + 1 : to)
    }

    /// Moves a tab by `offset` places, clamped to its group (pinned or not).
    package func move(_ tab: Tab, by offset: Int) {
        guard let from = index(of: tab) else { return }
        let group = tab.isPinned ? 0..<pinnedCount : pinnedCount..<tabs.count
        let to = max(group.lowerBound, min(group.upperBound - 1, from + offset))
        guard to != from else { return }
        tabs.move(fromOffsets: IndexSet(integer: from), toOffset: to > from ? to + 1 : to)
    }
}
