#if E2E
import AppKit

/// Reduce Motion (A11Y-U4), set through `Motion.override` since the system's
/// can't be: Tab Peek opens and closes in one step. Run at the end of the
/// `peek` scenario, with its tabs. (A column collapsing at once is
/// `MotionTests`': the isolated window lays its split out on its own time.)
extension E2ERunner {
    package func reduceMotionChecks() async {
        Motion.shared.override = true
        defer { Motion.shared.override = nil }
        check("the override stands in for the system", Motion.shared.reduced)

        if app.peek.isOpen { app.peek.close() }
        _ = await eventually(2) { !self.app.peek.isSettling }
        app.peek.open(.overview)
        let hosts = app.store.tabs.compactMap { app.host(of: $0)?.layer }
        check("Tab Peek opens", app.peek.isOpen && app.peek.model.progress == TabPeek.Stage.overview.progress, "\(app.peek.model.progress)")
        check(
            "in one step: no host is animating to its card",
            !hosts.isEmpty && hosts.allSatisfy { $0.animation(forKey: "transform") == nil },
            hosts.map { $0.animationKeys()?.joined(separator: ",") ?? "-" }.joined(separator: " "))
        check(
            "every host already in its card",
            app.store.tabs.allSatisfy { !CATransform3DIsIdentity(app.host(of: $0)?.layer?.transform ?? CATransform3DIdentity) })

        app.peek.close()
        check("and closes in one step: nothing left settling", !app.peek.isSettling)
        check(
            "every host back where it was at once",
            app.store.tabs.allSatisfy { CATransform3DIsIdentity(app.host(of: $0)?.layer?.transform ?? CATransform3DIdentity) })
        check(
            "with no animation left on them",
            hosts.allSatisfy { $0.animation(forKey: "transform") == nil })
    }
}
#endif
