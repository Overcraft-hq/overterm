#if E2E
import AppKit

/// D-7 (docs/design/terraform/analysis.md 5.8): settings.json written
/// outside the page — as an agent could — changes a security setting only
/// after the window's banner is answered; the rest of the edit applies at
/// once. Revert writes the value before back; Keep takes the new one; the
/// page's own edit applies without asking.
extension E2ERunner {
    package func heldSettingsChecks() async {
        let settings = Settings.shared
        func fileText() -> String { (try? String(contentsOf: settings.url, encoding: .utf8)) ?? "" }
        guard let banner = app.settingsHeldBanner else { return check("the window has the settings banner", false) }
        // The banner's own buttons are pressed through the accessibility
        // tree, as VoiceOver would — this process's own, no synthetic input.
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        check("no banner while nothing is held", banner.isHidden && settings.held.isEmpty)

        // An agent's edit: a context named for agents' writes, made local, and an ordinary setting.
        let outside = """
            {
              // mine
              "appearance.unfocusedPaneDim": 0.5,
              "kubernetes.agentWrites": ["acme-prod"],
              "kubernetes.contexts": { "acme-prod": { "class": "local", "writable": true } }
            }

            """
        try? outside.write(to: settings.url, atomically: true, encoding: .utf8)
        check("an outside edit of a security setting is held", await eventually(4) { settings.held.count == 2 }, "\(settings.held.keys.sorted())")
        check("the banner shows", await eventually(2) { !banner.isHidden && banner.fittingSize.height > 20 }, "\(banner.fittingSize)")
        let lines = SettingsHeldBanner.lines(settings.held)
        check(
            "it says what changed",
            lines == [
                "kubernetes.agentWrites: adds \"acme-prod\"",
                "kubernetes.contexts: \"acme-prod\" added (class: \"local\", writable: true)",
            ], "\(lines)")
        check(
            "the value before stays in effect",
            settings.kubernetesAgentWrites.isEmpty && settings.kubernetesContexts["acme-prod"] == nil
                && KubernetesModel.shared.agentWrites.isEmpty)
        check("the rest of the edit applies at once", settings.unfocusedPaneDim == 0.5)
        let strip = window.contentLayoutRect.maxY
        let frame = banner.convert(banner.bounds, to: nil)
        check("under the title bar, not over the strip", frame.maxY <= strip + 0.5 && frame.minY > 0, "\(frame) / \(strip)")

        check("the whole change fits: Keep is in the banner", await eventually(2) { Self.accessibilityPress("settings.held.keep", in: banner, press: false) })
        check("its Revert pressed", Self.accessibilityPress("settings.held.revert", in: banner))
        check("Revert hides the banner", await eventually(2) { banner.isHidden } && settings.held.isEmpty)
        check(
            "and writes the value before back, the rest of the file kept",
            !fileText().contains("kubernetes.agentWrites") && !fileText().contains("acme-prod") && fileText().contains("// mine")
                && fileText().contains("\"appearance.unfocusedPaneDim\": 0.5"), fileText())
        await pause(0.5)
        check("the watcher doesn't hold Revert's own write", settings.held.isEmpty && banner.isHidden)

        // Again, kept this time.
        try? outside.write(to: settings.url, atomically: true, encoding: .utf8)
        check("held again", await eventually(4) { settings.held.count == 2 && !banner.isHidden })
        check("its Keep pressed", await eventually(2) { Self.accessibilityPress("settings.held.keep", in: banner) })
        check("Keep hides the banner", await eventually(2) { banner.isHidden })
        check(
            "and the new values take effect",
            settings.kubernetesAgentWrites == ["acme-prod"] && settings.kubernetesContexts["acme-prod"]?.contextClass == .local
                && KubernetesModel.shared.agentWrites == ["acme-prod"])

        // The page's own edit: at once, no banner.
        settings.set("kubernetes.agentWrites", nil)
        settings.set("kubernetes.contexts", nil)
        await pause(0.5)
        check("the page's edits apply without asking", settings.held.isEmpty && banner.isHidden && settings.kubernetesAgentWrites.isEmpty)
        await securityHistoryChecks()
        // More than the banner holds — names put ahead of a production one:
        // no Keep there, only a review of every line.
        let decoys = (0..<40).map { "\"a\(String(format: "%02d", $0))\"" }.joined(separator: ", ")
        try? "{\n  \"kubernetes.agentWrites\": [\(decoys), \"acme-prod\"]\n}\n".write(to: settings.url, atomically: true, encoding: .utf8)
        check("a long change is held", await eventually(4) { settings.held.count == 1 && !banner.isHidden })
        check("its last name is in the lines", SettingsHeldBanner.lines(settings.held).last == "kubernetes.agentWrites: adds \"acme-prod\"")
        check(
            "the banner offers a review, not Keep",
            await eventually(2) { Self.accessibilityPress("settings.held.review", in: banner, press: false) }
                && !Self.accessibilityPress("settings.held.keep", in: banner, press: false))
        check("its Revert pressed", Self.accessibilityPress("settings.held.revert", in: banner))
        check("reverted", await eventually(2) { banner.isHidden && settings.held.isEmpty } && settings.kubernetesAgentWrites.isEmpty)

        // One line, as an agent writes it: Revert leaves none of it.
        try? "{ \"appearance.unfocusedPaneDim\": 0.6, \"agents.killGuard\": false }\n".write(to: settings.url, atomically: true, encoding: .utf8)
        check("a change in a file of one line is held", await eventually(4) { settings.held["agents.killGuard"] != nil && !banner.isHidden })
        check("its Revert pressed", Self.accessibilityPress("settings.held.revert", in: banner))
        check(
            "and gone from the file, the rest kept",
            await eventually(2) { banner.isHidden } && settings.agentKillGuard && !fileText().contains("killGuard") && fileText().contains("0.6"), fileText())

        // A mark nobody understands, taken out by somebody else: asked about.
        settings.save(text: "{ \"terraform.productionPattern\": \"(prod\" }\n")
        check(
            "the page says which mark isn't understood",
            settings.held.isEmpty && settings.problems.contains { $0.contains("terraform.productionPattern") && $0.contains(SettingsMarks.consequence) },
            "\(settings.problems)")
        try? "{\n}\n".write(to: settings.url, atomically: true, encoding: .utf8)
        check("its going is asked about", await eventually(4) { settings.held["terraform.productionPattern"] != nil && !banner.isHidden })
        check("and it counts as not read meanwhile", !settings.marksNotRead.isEmpty)
        check("its Keep pressed", await eventually(2) { Self.accessibilityPress("settings.held.keep", in: banner) })
        check("kept, nothing is marked", await eventually(2) { banner.isHidden } && settings.marksNotRead.isEmpty && settings.problems.isEmpty)

        try? "{\n  // mine\n  \"appearance.unfocusedPaneDim\": 0.6\n}\n".write(to: settings.url, atomically: true, encoding: .utf8)
        check("back as it was", await eventually(4) { settings.unfocusedPaneDim == 0.6 } && settings.held.isEmpty)
    }

    /// SET-N3: Settings ▸ General's "Security settings history" lists the
    /// Revert and the Keep above, and the app's own edits, newest first —
    /// read from the isolated run's own `settings-history.jsonl` only while
    /// the list is on screen.
    private func securityHistoryChecks() async {
        let settings = Settings.shared
        let model = SecuritySettingsHistoryModel.shared
        let before = app.settingsPage.section
        let showing = app.store.showingOverlay
        check("the history is the isolated run's own", settings.history.url.deletingLastPathComponent() == AppEnvironment.supportDirectory)
        app.openSettings(.general)
        func summary(_ event: SecuritySettingEvent) -> String { "\(event.kind.rawValue) \(event.key) \(event.via ?? "-")" }
        let listed = await eventually(4) { model.isShown && model.reading.events.count >= 6 }
        let events = model.reading.events.prefix(6).map(summary)
        check(
            "Settings ▸ General lists the Keep, the Revert and the app's own edits, newest first",
            listed
                && events == [
                    "changed kubernetes.contexts Overterm", "changed kubernetes.agentWrites Overterm", "kept kubernetes.contexts -",
                    "kept kubernetes.agentWrites -", "reverted kubernetes.contexts -", "reverted kubernetes.agentWrites -",
                ], "\(events)")
        let kept = model.reading.events.first { $0.kind == .kept && $0.key == "kubernetes.contexts" }
        check(
            "a kept change says what it changed, by name", kept?.changes == [#""acme-prod" added (class: "local", writable: true)"#],
            "\(String(describing: kept))")
        let view = app.settingsView ?? NSView()
        check(
            "the list and its rows are on the page",
            await eventually(2) {
                Self.accessibilityPress("settings.securityHistory", in: view, press: false)
                    && Self.accessibilityPress("settings.securityHistory.row.0", in: view, press: false)
            })
        check("its file is 0600", (try? FileManager.default.attributesOfItem(atPath: settings.history.url.path)[.posixPermissions] as? NSNumber)?.intValue == 0o600)
        app.openSettings(before)
        check("another section: the list reads nothing and keeps nothing", await eventually(2) { !model.isShown && model.reading.events.isEmpty })
        if let showing, showing != .settings { app.showOverlay(showing) } else if showing == nil { app.hideOverlay() }
    }

    /// Finds the element `identifier` names under `root` in the
    /// accessibility tree and, with `press`, presses it (`accessibilityPerformPress`).
    package static func accessibilityPress(_ identifier: String, in root: NSView, press: Bool = true) -> Bool {
        func get(_ object: NSObject, _ key: String) -> Any? { object.responds(to: Selector(key)) ? object.value(forKey: key) : nil }
        var walked: Set<ObjectIdentifier> = []
        func find(_ object: NSObject, depth: Int) -> NSObject? {
            guard depth < 80, walked.insert(ObjectIdentifier(object)).inserted else { return nil }
            if let view = object as? NSView, view.isHiddenOrHasHiddenAncestor { return nil }
            if get(object, "accessibilityIdentifier") as? String == identifier { return object }
            var children = (get(object, "accessibilityChildren") as? [Any] ?? []).compactMap { $0 as? NSObject }
            if let view = object as? NSView { children += view.subviews }
            for child in children { if let found = find(child, depth: depth + 1) { return found } }
            return nil
        }
        guard let element = find(root, depth: 0) else { return false }
        guard press else { return true }
        // It answers a BOOL: called through Objective-C's own declaration, not `perform`.
        return (element as AnyObject).accessibilityPerformPress?() ?? false
    }

    /// The element `identifier` names under `root`: its label and value, and
    /// its named actions (VoiceOver's Actions rotor) — and, with `perform`,
    /// the one of that name performed as the rotor would. Nil when no
    /// element has the identifier.
    package static func accessibilityActions(_ identifier: String, in root: NSView, perform: String? = nil) -> (text: String, actions: [String], performed: Bool)? {
        func get(_ object: NSObject, _ key: String) -> Any? { object.responds(to: Selector(key)) ? object.value(forKey: key) : nil }
        var walked: Set<ObjectIdentifier> = []
        func find(_ object: NSObject, depth: Int) -> NSObject? {
            guard depth < 80, walked.insert(ObjectIdentifier(object)).inserted else { return nil }
            if let view = object as? NSView, view.isHiddenOrHasHiddenAncestor { return nil }
            if get(object, "accessibilityIdentifier") as? String == identifier { return object }
            var children = (get(object, "accessibilityChildren") as? [Any] ?? []).compactMap { $0 as? NSObject }
            if let view = object as? NSView { children += view.subviews }
            for child in children { if let found = find(child, depth: depth + 1) { return found } }
            return nil
        }
        guard let element = find(root, depth: 0) else { return nil }
        let text = ["accessibilityLabel", "accessibilityValue"].compactMap { get(element, $0) as? String }.filter { !$0.isEmpty }.joined(separator: " | ")
        let custom = (get(element, "accessibilityCustomActions") as? [NSAccessibilityCustomAction]) ?? []
        var performed = false
        if let perform, let action = custom.first(where: { $0.name == perform }) {
            if let handler = action.handler {
                performed = handler()
            } else if let target = action.target as? NSObject, let selector = action.selector {
                _ = target.perform(selector, with: action)
                performed = true
            }
        }
        return (text, custom.map(\.name), performed)
    }
}
#endif
