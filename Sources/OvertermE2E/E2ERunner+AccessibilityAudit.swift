#if E2E
import AppKit

/// A11Y-N2: the window's accessibility tree, walked as VoiceOver would meet
/// it, on each page and sidebar panel of the isolated app — every pressable
/// element says what it is, a list's rows say what they hold, and what takes
/// a click is a button (`AccessibilityAudit`). Read through each element's
/// own accessibility methods: nothing is pressed, posted or typed. Labels
/// first; the full VoiceOver target is decision D-16 (#38), not this.
extension E2ERunner {
    package func accessibilityAuditScenario() async {
        guard let window = app.window, let frame = window.contentView?.superview else { return check("the window", false) }
        let repo = scratch.appendingPathComponent("a11y-repo")
        try? FileManager.default.removeItem(at: repo)
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("src"), withIntermediateDirectories: true)
        try? "print(1)\n".write(to: repo.appendingPathComponent("src/main.swift"), atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "First"], in: repo)
        app.newTab(in: repo)
        _ = await eventually(8) { self.app.tree.root?.standardizedFileURL.path == repo.standardizedFileURL.path }
        if app.sidebarItem?.isCollapsed == true { app.toggleFileTree(nil) }

        var reached: [String] = []
        var empty: [String] = []
        var notJudged = 0
        func audit(_ place: String) {
            let elements = Self.accessibilityElements(under: frame)
            let report = AccessibilityAudit.audit(elements)
            note("a11y \(place): \(report.elements) elements, \(report.pressables) pressable, \(report.rows) rows")
            if report.pressables == 0 { empty.append(place) } else { reached.append(place) }
            check("\(place): every pressable element is labelled", report.unlabeled.isEmpty, AccessibilityAudit.detail(report.unlabeled, limit: 40))
            check("\(place): every list row is labelled", report.unlabeledRows.isEmpty, AccessibilityAudit.detail(report.unlabeledRows))
            check("\(place): what takes a click is a button", report.clickableNotButtons.isEmpty, AccessibilityAudit.detail(report.clickableNotButtons))
            if !report.unverified.isEmpty {
                notJudged += report.unverified.count
                note("a11y \(place): \(report.unverified.count) SwiftUI control(s) whose label this walk can't reach")
            }
        }

        // The terminal window, then each sidebar panel in turn.
        await pause(0.5)
        audit("the window")
        for panel in SidebarPanel.allCases where panel.isEnabled {
            app.sidebarPanel.panel = panel
            await pause(0.6)
            audit("the \(panel.title) panel")
        }
        app.sidebarPanel.panel = .files

        // The pages over the body.
        app.openSettings()
        await pause(0.6)
        audit("Settings")
        app.closeOverlay(.settings)
        let pages: [(String, WorkspaceOverlay, () -> Void)] = [
            ("Docker", .docker, { self.app.toggleDockerPage(nil) }),
            ("Kubernetes", .kubernetes, { self.app.toggleKubernetesPage(nil) }),
            ("Activity", .activity, { self.app.toggleActivityPage(nil) }),
            ("Disk", .disk, { self.app.toggleDiskPage(nil) }),
            ("Terraform's roots", .terraform, { self.app.toggleTerraformPage(nil) }),
        ]
        for (name, overlay, toggle) in pages {
            toggle()
            guard await eventually(3, { self.app.store.showingOverlay == overlay }) else {
                note("a11y \(name): the page didn't show, not audited")
                continue
            }
            await pause(0.8)
            audit(name)
            app.closeOverlay(overlay)
        }
        // SwiftUI hosted in a window that is never key (an E2E run's) may
        // answer with no children: said, so a place passing empty is seen.
        note("a11y reached: \(reached.joined(separator: ", "))")
        if !empty.isEmpty { note("a11y no pressable element reached (not audited): \(empty.joined(separator: ", "))") }
        note("a11y SwiftUI controls not judged (label on a node a never-key window doesn't build): \(notJudged)")
        check("the audit reaches the window's own controls", reached.contains("the window"), "reached: \(reached)")
    }

    /// Every accessibility element under `root`, in the tree's order:
    /// each object's `accessibilityChildren` and a view's visible subviews,
    /// each object once.
    package static func accessibilityElements(under root: NSView) -> [AccessibilityAudit.Element] {
        func get(_ object: NSObject, _ key: String) -> Any? { object.responds(to: Selector(key)) ? object.value(forKey: key) : nil }
        func text(_ object: NSObject, _ key: String) -> String? {
            if let string = get(object, key) as? String { return string }
            if let attributed = get(object, key) as? NSAttributedString { return attributed.string }
            return nil
        }
        // What VoiceOver reads as the description when the label property
        // is empty: the attribute itself, as a cell answers it.
        func described(_ object: NSObject) -> String? {
            guard object.responds(to: #selector(NSObject.accessibilityAttributeValue(_:))) else { return nil }
            let value = object.accessibilityAttributeValue(.description)
            return (value as? String).flatMap { $0.isEmpty ? nil : $0 }
        }
        // AppKit controls SwiftUI draws: a Toggle's switch, a Menu's popup
        // cell, a Menu with a primary action's segment.
        func isSwiftUIControl(_ object: NSObject, views: String?) -> Bool {
            let name = String(describing: type(of: object))
            if name.contains("PlatformSwitch") || name.contains("SwiftUIPopupButtonCell") { return true }
            return name == "NSAccessibilitySegment" && (views ?? "").contains("AppKitPlatformViewHost")
        }
        var elements: [AccessibilityAudit.Element] = []
        var walked: Set<ObjectIdentifier> = []
        func walk(_ object: NSObject, depth: Int, within: String?, parent: String?, parentRole: String?, views: String?) {
            guard depth < 80, walked.insert(ObjectIdentifier(object)).inserted else { return }
            let identifier = text(object, "accessibilityIdentifier").flatMap { $0.isEmpty ? nil : $0 }
            if let view = object as? NSView, view.isHiddenOrHasHiddenAncestor || view.alphaValue == 0 { return }
            if (get(object, "isAccessibilityElement") as? Bool) == true, let role = text(object, "accessibilityRole") {
                let actions = (get(object, "accessibilityActionNames") as? [String]) ?? []
                elements.append(
                    AccessibilityAudit.Element(
                        role: role, subrole: text(object, "accessibilitySubrole"), label: text(object, "accessibilityLabel") ?? described(object),
                        title: text(object, "accessibilityTitle"), value: get(object, "accessibilityValue").map { "\($0)" }, help: text(object, "accessibilityHelp"),
                        identifier: identifier, pressable: actions.contains("AXPress"),
                        context: [within, views, parent, String(describing: type(of: object))].compactMap { $0 }.joined(separator: " › "), parentRole: parentRole,
                        swiftUIControl: isSwiftUIControl(object, views: views)))
            }
            var children = (get(object, "accessibilityChildren") as? [Any] ?? []).compactMap { $0 as? NSObject }
            if let view = object as? NSView { children += view.subviews }
            let isElement = (get(object, "isAccessibilityElement") as? Bool) == true
            let here = isElement ? "\(text(object, "accessibilityRole") ?? "?")[\(text(object, "accessibilityLabel") ?? text(object, "accessibilityTitle") ?? "")]" : parent
            // A table's rows as VoiceOver lists them: the row views it shows.
            if let table = object as? NSTableView {
                let visible = table.rows(in: table.visibleRect)
                for index in visible.location..<NSMaxRange(visible) {
                    guard let row = table.rowView(atRow: index, makeIfNecessary: false), !(row.isGroupRowStyle) else { continue }
                    walked.insert(ObjectIdentifier(row))
                    elements.append(AccessibilityAudit.Element(role: "AXRow", label: row.accessibilityLabel(), identifier: table.accessibilityIdentifier(), context: within))
                }
            }
            let chain = (object as? NSView).map { view in [views?.split(separator: "/").last.map(String.init), String(describing: type(of: view))].compactMap { $0 }.joined(separator: "/") } ?? views
            let role = isElement ? text(object, "accessibilityRole") : parentRole
            for child in children { walk(child, depth: depth + 1, within: identifier ?? within, parent: here, parentRole: role, views: chain) }
        }
        walk(root, depth: 0, within: nil, parent: nil, parentRole: nil, views: nil)
        return elements
    }
}
#endif
