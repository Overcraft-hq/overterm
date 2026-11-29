#if E2E
import AppKit

extension E2ERunner {
    /// TERM-U1: a pane's right-click menu. Asked of the pane as AppKit
    /// asks it — a right press, a ⌃-click — never posted as input.
    func paneMenuChecks(_ tab: Tab, menuPane pane: TerminalView, back: TerminalView) async {
        func press(_ type: NSEvent.EventType, _ flags: NSEvent.ModifierFlags = []) -> NSEvent? {
            NSEvent.mouseEvent(
                with: type, location: pane.convert(NSPoint(x: pane.bounds.midX, y: pane.bounds.midY), to: nil), modifierFlags: flags,
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1,
                pressure: 1)
        }
        check("a plain click opens no menu", press(.leftMouseDown).flatMap { pane.menu(for: $0) } == nil)
        guard let event = press(.rightMouseDown), let menu = pane.menu(for: event) else { return check("a right press opens the pane's menu", false) }
        let titles = menu.items.map { $0.isSeparatorItem ? "—" : $0.title }
        check(
            "a right press opens the pane's menu", titles.first == "Copy" && titles.contains("Split Right") && titles.last == "Close Pane",
            titles.joined(separator: ", "))
        check("the pane under the pointer takes the keyboard", window.firstResponder === pane && tab.terminal === pane)
        check(
            "Copy is greyed with nothing selected, Zoom is offered in a split",
            menu.item(withTitle: "Copy")?.isEnabled == false && menu.item(withTitle: "Zoom Pane")?.isEnabled == true)
        check("a ⌃-click opens it too", press(.leftMouseDown, .control).flatMap { pane.menu(for: $0) } != nil)
        if let zoom = menu.item(withTitle: "Zoom Pane") {
            menu.performActionForItem(at: menu.index(of: zoom))
            check("its Zoom Pane zooms the pane it was opened on", await eventually(2) { tab.zoomed === pane })
            app.toggleSplitZoom(pane)
            check("and unzooms", await eventually(2) { tab.zoomed == nil })
        }
        window.makeFirstResponder(back)
        await eventually(2) { tab.terminal === back }
    }
}
#endif
