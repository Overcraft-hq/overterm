#if E2E
import AppKit

/// AGT-U9: a tab out of sight that starts waiting while Overterm is in
/// front says so in the window (the `groups` scenario). This window is
/// never key and the app may not be in front, so "in front" is said by hand
/// (`appIsActive`).
extension E2ERunner {
    func inAppNoticeChecks(out hidden: Tab, on shown: Tab) async {
        check("the window has the notice's place", app.inAppNoticeView != nil)
        check("on by default", Settings.shared.inAppNotices && Settings.shared.notificationSound)
        let before = app.appIsActive
        defer { app.appIsActive = before }
        app.appIsActive = { true }

        app.notifyUnlessHeld(hidden, note: "needs your permission", mark: .waiting)
        check(
            "a tab out of sight that starts waiting gets a notice",
            app.inAppNotice.notice?.tab == hidden.id && app.inAppNotice.notice?.text == "needs your permission",
            "\(app.inAppNotice.notice.map { "\($0.title): \($0.text)" } ?? "none")")
        app.notifyUnlessHeld(shown, note: "finished", mark: .waiting)
        check("the tab on screen gets none", app.inAppNotice.notice?.tab == hidden.id)
        app.notifyUnlessHeld(hidden, note: "done", mark: .done)
        check("nor does a finished one", app.inAppNotice.notice?.text == "needs your permission")

        app.openInAppNotice(hidden.id)
        check("Open goes to its tab", app.store.selectedID == hidden.id)
        check("and the notice goes with it", app.inAppNotice.notice == nil)

        app.store.select(shown)
        app.appIsActive = { false }
        app.notifyUnlessHeld(hidden, mark: .waiting)
        check("in the background it is the system's to say", app.inAppNotice.notice == nil)
    }
}
#endif
