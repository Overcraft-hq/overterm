#if E2E
import AppKit

/// Docker's log tabs as Kubernetes' have theirs (DOCK-U1), against the
/// fake engine: older lines asked of it when the log is scrolled to its
/// top, the options kept for the window, ⌘F to the filter, Save As.
extension E2ERunner {
    func dockerLogsChecks(_ fake: FakeDockerEngine, page: DockerPageModel, web: String) async {
        let docker = DockerModel.shared
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let start = Date().addingTimeInterval(-3600)
        // A log longer than a tab first reads.
        let chatty = fake.add(name: "ot-chatty", image: "busybox:1.36")
        for index in 0..<600 { fake.log(chatty, "chatty \(index)", at: formatter.string(from: start.addingTimeInterval(Double(index)))) }
        _ = await eventually(5) { docker.container(chatty) != nil }
        page.selection = [chatty]
        page.detailTab = .logs
        check(
            "a long log's last lines are read", await eventually(5) { page.session?.lines.count == ContainerSession.tail },
            "\(page.session?.lines.count ?? -1)")
        func logView() -> NSTextView? { Self.find(NSTextView.self, in: app.dockerView) { $0.accessibilityIdentifier() == "docker.text" } }
        _ = await eventually(3) { (logView()?.string.contains("chatty 599")) == true }
        // Scrolled to the top as a person scrolls: what AppKit posts around it.
        if let scroll = logView()?.enclosingScrollView {
            NotificationCenter.default.post(name: NSScrollView.willStartLiveScrollNotification, object: scroll)
            scroll.contentView.scroll(to: .zero)
            scroll.reflectScrolledClipView(scroll.contentView)
            NotificationCenter.default.post(name: NSScrollView.didLiveScrollNotification, object: scroll)
            NotificationCenter.default.post(name: NSScrollView.didEndLiveScrollNotification, object: scroll)
        }
        check(
            "scrolled to its top, the engine's older lines come in front",
            await eventually(5) { page.session?.lines.count == 600 && page.session?.lines.first?.message == "chatty 0" },
            "\(page.session?.lines.count ?? -1) from \(page.session?.lines.first?.message ?? "nothing")")
        check(
            "asked of the engine by what is shown and what is wanted",
            fake.requests.contains { $0.contains("/containers/\(chatty)/logs") && $0.contains("tail=1500") && $0.contains("follow=0") },
            fake.requests.filter { $0.contains("/logs") }.suffix(3).joined(separator: " | "))
        check("and the log's start said, so nothing more is asked", page.session?.reachedStart == true)

        // The options are the page's, kept for the window: unwrapped here,
        // unwrapped in the next log shown.
        page.logOptions.wrap = false
        check(
            "the page's options are the log's", await eventually(3) { logView()?.textContainer?.widthTracksTextView == false },
            "\(String(describing: logView()?.textContainer?.widthTracksTextView))")
        page.selection = [web]
        check(
            "and another container's log keeps them", await eventually(3) { page.session?.id == web && logView()?.textContainer?.widthTracksTextView == false },
            "\(String(describing: logView()?.textContainer?.widthTracksTextView))")
        page.logOptions.wrap = true

        // ⌘F with a log in the detail: its filter, not the terminal's search.
        _ = await eventually(3) {
            if !self.app.dockerListHasKeyboard() { self.app.focusDockerList() }
            return self.app.dockerListHasKeyboard()
        }
        func filterField() -> NSTextField? {
            Self.find(NSTextField.self, in: app.dockerView) { $0.placeholderString == "Filter the log" && !$0.isHiddenOrHasHiddenAncestor }
        }
        let commandF = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, characters: "f", charactersIgnoringModifiers: "f", isARepeat: false, keyCode: 3)
        let taken = commandF.map { app.handleDockerKey($0) } == true
        let focused = await eventually(3) { filterField()?.currentEditor() != nil }
        check("⌘F with a log showing gives its filter the keyboard", taken && focused, "taken \(taken), \(String(describing: window.firstResponder))")
        page.detailTab = .overview
        _ = await eventually(3) {
            if !self.app.dockerListHasKeyboard() { self.app.focusDockerList() }
            return self.app.dockerListHasKeyboard()
        }
        check("with no log showing, ⌘F isn't the page's", commandF.map { !app.handleDockerKey($0) } == true)
        page.detailTab = .logs

        // Save As: the page's save — a test run's own folder, no panel.
        let name = page.session?.logFileName ?? "none.log"
        let saved = TerminalWindowController.kubernetesExportFolder.appendingPathComponent(name)
        page.saveLogs(name, "chatty 0\nchatty 1\n")
        check(
            "Save As writes the log where the page saves", (try? String(contentsOf: saved, encoding: .utf8)) == "chatty 0\nchatty 1\n" && page.exportProblem == nil,
            "\(saved.path) \(page.exportProblem ?? "")")
        check("under the container's name and the time", name.hasPrefix("ot-shop-web-1-") && name.hasSuffix(".log"), name)
        try? FileManager.default.removeItem(at: saved)

        try? await docker.remove(chatty, force: true)
        _ = await eventually(5) { docker.container(chatty) == nil }
    }
}
#endif
