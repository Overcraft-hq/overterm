#if E2E
import AppKit

extension E2ERunner {
    /// GIT-U9: past the setting's count, "Older commits…" closes the list;
    /// its press reads the next page and lays the graph out again.
    func olderCommitsChecks(_ repo: URL) async {
        let saved = Settings.shared.value("general.overgitCommits")
        Settings.shared.set("general.overgitCommits", .int(50))
        defer { Settings.shared.set("general.overgitCommits", saved) }
        let script = "for i in $(seq 1 60); do git -c user.email=e2e@overterm -c user.name=E2E commit -q --allow-empty -m \"Older $i\"; done"
        _ = try? await Git.run(URL(fileURLWithPath: "/bin/sh"), ["-c", script], in: repo)
        if !app.overgit.isExpanded(.commits) { app.overgit.toggle(.commits) }
        await app.overgit.refresh([.commits])
        check(
            "the list stops at the setting's count, with Older commits… under it",
            await eventually(10) { self.app.overgit.commits.count == 50 && self.app.overgit.hasOlderCommits },
            "\(app.overgit.commits.count) commits")
        // Stood on, it is scrolled into view: the list draws only what shows.
        app.overgit.keyFocus = .olderCommits
        if let sidebar = app.sidebarItem?.viewController.view {
            Self.accessibilityTree(true)
            check(
                "the row is drawn, a button that says what it reads",
                await eventually(5) { Self.accessibilityElementTexts(sidebar).contains("Older commits, the next 50") },
                Self.accessibilityElementTexts(sidebar).filter { $0.contains("Older") }.joined(separator: " | "))
            Self.accessibilityTree(false)
        }
        let enter = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: app.window?.windowNumber ?? 0, context: nil,
            characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)
        check("↩ on it reads the next page", enter.map { app.sidebarKey($0) } == true)
        check(
            "the rest of the history follows, the graph over all of it",
            await eventually(10) { self.app.overgit.commits.count == 63 && self.app.overgit.graph.count == 63 },
            "\(app.overgit.commits.count) commits, \(app.overgit.graph.count) graph rows")
        check("its oldest commit is the first one", app.overgit.commits.last?.subject == "Add a", app.overgit.commits.last?.subject ?? "")
        check("nothing older: the row goes", !app.overgit.hasOlderCommits)
        check(
            "the keyboard went on to the first commit it brought",
            app.overgit.keyCommit?.subject == "Older 10", app.overgit.keyCommit?.subject ?? "none")
        await app.overgit.refresh([.commits])
        check("a refresh keeps the page read", app.overgit.commits.count == 63, "\(app.overgit.commits.count)")
    }
}
#endif
