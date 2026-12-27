import AppKit

/// AGT-U9: a tab out of sight that starts waiting while Overterm is in
/// front gets a notice in the window's corner — the system's notification
/// goes only while Overterm is in the background.
extension TerminalWindowController {
    /// The notice's host, over the body in the top right corner, under the
    /// title bar: it resizes nothing and never takes the keyboard.
    func installInAppNotice(in content: NSView, top: NSLayoutYAxisAnchor, theme: ChromeTheme) {
        let host = InAppNoticeHostingView(
            rootView: InAppNoticeView(model: inAppNotice, theme: theme) { [weak self] id in self?.openInAppNotice(id) })
        host.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(host)
        NSLayoutConstraint.activate([
            host.topAnchor.constraint(equalTo: top, constant: 14),
            host.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -20),
        ])
        inAppNoticeView = host
        // Its tab on screen: nothing left to say. The emitted value decides.
        store.$selectedID
            .sink { [weak self] id in
                guard let id else { return }
                self?.inAppNotice.seen(id)
            }
            .store(in: &cancellables)
    }

    /// Whether `tab` is the one on screen in this window: selected, with
    /// no page over the tabs, the window not in the Dock.
    package func isOnScreen(_ tab: Tab) -> Bool {
        store.selectedID == tab.id && store.showingOverlay == nil && window?.isMiniaturized != true
    }

    /// A mark raised on `tab` (`notifyUnlessHeld`, so already past a
    /// group's focus): the notice, when `InAppNotice.shows` says so.
    package func noticeInApp(_ tab: Tab, note: String? = nil, mark: TabActivity.Mark? = nil) {
        let mark = mark ?? tab.activity.mark
        guard InAppNotice.shows(enabled: Settings.shared.inAppNotices, appActive: appIsActive(), mark: mark, onScreen: isOnScreen(tab)) else {
            return
        }
        inAppNotice.show(
            InAppNotice.make(
                tab: tab.id, title: tab.title, agent: tab.askableAgent?.agent, question: askedChoices(tab)?.shownQuestion,
                note: note ?? tab.activity.note))
    }

    /// Open: its tab, with the keyboard.
    package func openInAppNotice(_ id: Tab.ID) {
        guard let tab = store.tabs.first(where: { $0.id == id }) else { return }
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        store.reveal(tab)
        focusSelectedTerminal()
    }
}
