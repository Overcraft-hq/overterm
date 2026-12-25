import AppKit
import SwiftUI

/// The Activity page (⌥⌘A; docs/design/activity/analysis.md, 6.2, 6.4, 7.9),
/// as the window wires it: a page over the body like Docker's, read only
/// while it is the page on screen in a window that shows.
extension TerminalWindowController {
    package func activityWorkspacePage() -> WorkspacePage {
        var page = WorkspacePage(.activity)
        // Made the first time it opens.
        page.makeView = { [weak self] in
            guard let self, let theme = self.theme else { return nil }
            return NSHostingView(
                rootView: ActivityPageView(
                    page: self.activityPage, theme: theme,
                    copy: { lines in
                        guard !lines.isEmpty else { return }
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(lines.joined(separator: "\n"), forType: .string)
                    },
                    focusList: { [weak self] in self?.focusPageList(.activity) }))
        }
        // The emitted value: `showingOverlay` isn't set yet.
        page.visibilityChanged = { [weak self] visible in self?.activityPage.visible = visible }
        page.closed = { [weak self] in self?.activityPage.close() }
        page.hasList = true
        page.press = { [weak self] characters in self?.activityPage.press(characters) ?? false }
        page.askAboutSelection = { [weak self] in self?.activityPage.askAboutSelection() ?? false }
        page.optionPress = { [weak self] characters in self?.activityPage.pressOption(characters) ?? false }
        page.paletteItems = { [weak self] in self?.activityPaletteItems() ?? [] }
        page.selectedVerbs = { [weak self] in
            self?.activityPage.selectedVerbs { lines in
                guard !lines.isEmpty else { return }
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(lines.joined(separator: "\n"), forType: .string)
            }
        }
        page.occlusionChanged = { [weak self] in self?.updateActivityWindowVisible() }
        page.windowClosing = { [weak self] in self?.activityPage.close() }
        return page
    }

    /// The page declared; the Where column's titles from every window.
    package func wireActivityPage() {
        declarePage(activityWorkspacePage())
        activityPage.tabTitles = { Self.activityTabTitles() }
        activityPage.tabFacts = { Self.activityTabFacts() }
        activityPage.currentTab = { [weak self] in self?.store.selected?.id }
        activityPage.runningApps = { Self.activityRunningApps() }
        activityPage.voiceOverInList = { [weak self] in
            NSWorkspace.shared.isVoiceOverEnabled && self?.pageListHasKeyboard(.activity) == true
        }
        activityPage.actions = ActivityPageActions(
            goTo: { [weak self] id, pane in self?.activityGoTo(tab: id, pane: pane) },
            open: { [weak self] url, id, external in self?.activityOpen(url, tab: id, defaultBrowser: external) },
            tabInfo: { [weak self] id in
                guard let self, let (window, tab) = Self.activityWindow(of: id) else { return }
                self.activityGoTo(tab: id)
                window.showInfo(for: tab)
            },
            overgit: { [weak self] id in
                guard let self, let (window, _) = Self.activityWindow(of: id) else { return }
                self.activityGoTo(tab: id)
                window.showOvergit(nil)
            },
            sample: { [weak self] pid in self?.activitySample(pid) },
            free: { [weak self] row in self?.activityFree(row) },
            terminal: { [weak self] request in self?.activityTerminal(request) },
            act: { [weak self] verb, identity in self?.activityAct(verb, identity) },
            chooseSignal: { [weak self] identity in self?.activityChooseSignal(identity) },
            stop: { [weak self] identity in self?.activityStop(identity) },
            lower: { [weak self] identity, step in self?.activityLower(identity, step) },
            chooseLower: { [weak self] identity in self?.activityChooseLower(identity) },
            resumeAll: { [weak self] in self?.activityResumeAll() },
            ask: { [weak self] brief, tab in self?.presentActivityBrief(brief, tab: tab) },
            keep: { identity in LeftBehindLedger.shared.keep([identity]) },
            stopAll: { [weak self] rows, group in self?.leftBehindStopAll(rows, group: group) })
        // A key whose verb can't be done now: beeped, its reason said (6.3).
        activityPage.actions.beep = { NSSound.beep() }
        // Several rows: one sheet listing each (6.10).
        activityPage.actions.actOnSelection = { [weak self] verb, rows in self?.activityActOnSelection(verb, rows) }
        // A listener's New API Request (API-N4), while the API client is on.
        activityPage.actions.newRequest = { [weak self] url in
            guard Settings.shared.apiEnabled else { return NSSound.beep() }
            self?.newAPIRequest(to: url)
        }
        // FLOW-U7: a port's owner on its own page — only shown.
        activityPage.actions.showOwner = { [weak self] owner in self?.showActivityPortOwner(owner) }
        // Save This Filter… (ACT-N8): its name asked.
        activityPage.actions.nameFilter = { [weak self] filter, section in self?.activityNameFilter(filter, section: section) }
        activityPage.actions.save = { [weak self] name, text in
            self?.saveListFile(name, text) { [weak self] problem in self?.activityPage.exportProblem = problem }
        }
        activityPage.known = { Self.activityKnown() }
        // How an ended process ended (ACT-N6): its pane's commands as its
        // shell said them; nil for a pane no window has now.
        activityPage.paneCommands = { tag in
            guard let (controller, _, pane) = Self.activityPane(tag: tag) else { return nil }
            return controller.blocks(of: pane).ledger.blocks.compactMap { block in
                guard let finished = block.finishedAt, let seconds = block.seconds, let code = block.exit else { return nil }
                return ActivityEnding.Finished(code: code, began: finished.addingTimeInterval(-seconds), finished: finished)
            }
        }
        activityPage.containers = { Self.activityContainers() }
        activityPage.contextFacts = { context in Self.activityContextFacts(&context) }
        let docker = ActivityDockerHold()
        activityPage.wantContainers = { wanted in
            // While the page shows: Docker's model watched — its running
            // containers' published ports Listening's owners (6.8), listed
            // under their checkouts in Processes (6.5) —; while Processes
            // shows, the usage monitor's own cost too, one Engine call a
            // container a round; nothing otherwise.
            if wanted == .usage {
                DockerModel.shared.usage.want()
            } else if docker.usage {
                DockerModel.shared.usage.unwant()
            }
            docker.usage = wanted == .usage
            if wanted != .none, Settings.shared.dockerEnabled, !docker.shown {
                docker.shown = true
                DockerModel.shared.show()
            } else if wanted == .none, docker.shown {
                docker.shown = false
                DockerModel.shared.hide()
            }
        }
        activitySwitcher.tabTitles = { Self.activityTabTitles() }
        activitySwitcher.stocked = { [weak self] in self?.restockPalette() }
        // The switcher holds while the palette shows its tab, however it got
        // there — ⌃⌘A or ⇥ — and lets go when ⇥ leaves it. The emitted
        // value: `scope` isn't set yet.
        palette.$scope
            .dropFirst()
            .sink { [weak self] scope in self?.activityScopeChanged(scope) }
            .store(in: &cancellables)
        activityPage.$focusList
            .dropFirst()
            .sink { [weak self] _ in self?.focusPageList(.activity) }
            .store(in: &cancellables)
        // The watches poll faster while an Activity page shows.
        ActivityWatches.shared.pageShown = {
            NSApp.windows.contains { ($0.windowController as? TerminalWindowController)?.activityPage.isShown == true }
        }
        // A watch came true (ACT-N2): the window holding its tab says so.
        ActivityWatches.shared.fired
            .sink { [weak self] watch, said in self?.activityWatchFired(watch, said) }
            .store(in: &cancellables)
        // `4`, the sidebar's Disk and the meters' line: the Disk page (D-1).
        activityPage.actions.showDisk = { [weak self] in
            guard let self else { return }
            self.showDiskPage()
            if Settings.shared.diskEnabled { self.diskPage.setScope(.mac) }
        }
    }

    /// Every window's tabs' titles, by id.
    package static func activityTabTitles() -> [UUID: String] {
        var titles: [UUID: String] = [:]
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            for tab in controller.store.liveTabs { titles[tab.id] = tab.title }
        }
        return titles
    }

    /// What every window says of its tabs (6.5): title, the checkout its
    /// sidebar shows, its branch and repository from the window's
    /// worktrees, its place in the strips; and every checkout known.
    package static func activityTabFacts() -> (tabs: [UUID: ActivityTabFacts], checkouts: [String]) {
        var tabs: [UUID: ActivityTabFacts] = [:]
        var checkouts: Set<String> = []
        var order = 0
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            let worktrees = controller.worktrees.worktrees
            let repository = worktrees.first(where: \.isMain).map { $0.path.lastPathComponent }
            for worktree in worktrees where !worktree.isPrunable { checkouts.insert(worktree.path.standardizedFileURL.path) }
            for tab in controller.store.liveTabs {
                let checkout = activityCheckout(of: tab)
                if let checkout { checkouts.insert(checkout) }
                let worktree = checkout.flatMap { path in worktrees.first { $0.path.standardizedFileURL.path == path } }
                var facts = ActivityTabFacts(id: tab.id, title: tab.title, checkout: checkout, branch: worktree?.branch, order: order, agent: tab.agent)
                if worktree != nil { facts.repository = repository }
                // The agent's own waiting mark: a bell or its notification,
                // not a cluster's, a Terraform ask's or Left Behind's.
                let activity = tab.activity
                facts.waiting =
                    tab.agent != nil && activity.mark == .waiting && !activity.fromCluster && !activity.fromTerraform && !activity.fromLeftBehind
                if facts.waiting { facts.waitingSince = activity.waitingSince }
                tabs[tab.id] = facts
                order += 1
            }
        }
        return (tabs, checkouts.sorted())
    }

    /// The checkout a tab's sidebar shows, kept by what it is made of: the
    /// lookup asks the disk for `.git` up the folders, and the page's rows
    /// are made every tick.
    package static func activityCheckout(of tab: Tab) -> String? {
        let key = [tab.attachedCheckout?.path, tab.agentDirectory, tab.workingDirectory].map { $0 ?? "" }.joined(separator: "\u{0}")
        if let known = activityCheckouts[key] { return known.isEmpty ? nil : known }
        let checkout = tab.checkoutSource?.root.standardizedFileURL.path
        if activityCheckouts.count > 256 { activityCheckouts = [:] }
        activityCheckouts[key] = checkout ?? ""
        return checkout
    }

    @MainActor private static var activityCheckouts: [String: String] = [:]

    /// The forwards Overterm keeps, what a local engine's running
    /// containers publish, the bridge's port: who holds what (6.5).
    package static func activityContextFacts(_ context: inout ActivityContext) {
        context.forwards = KubeForwards.shared.forwards.compactMap { forward in
            forward.pid.map {
                ActivityContext.Forward(
                    pid: $0, port: UInt16(clamping: forward.spec.localPort), target: forward.spec.target.description, tab: forward.spec.tab,
                    https: forward.spec.https)
            }
        }
        context.tunnels = SSHTunnel.listed().map { ActivityContext.Tunnel(pid: $0.pid, port: $0.port, name: $0.name) }
        context.bridgePort = BrowserBridge.shared.port
        let docker = DockerModel.shared
        guard docker.endpoint?.remoteHost == nil else { return }
        context.published = docker.containers.filter { $0.State == "running" }.flatMap { container in
            (container.Ports ?? []).compactMap { port in
                port.PublicPort.map { published in
                    ActivityContext.PublishedPort(
                        container: (container.Names.first ?? container.Id).trimmingCharacters(in: CharacterSet(charactersIn: "/")),
                        project: container.Labels?["com.docker.compose.project"], address: port.IP ?? "", port: UInt16(clamping: published),
                        proto: port.Type)
                }
            }
        }
    }

    /// The apps running, their bundles by pid.
    package static func activityRunningApps() -> [pid_t: String] {
        var apps: [pid_t: String] = [:]
        for app in NSWorkspace.shared.runningApplications {
            if let bundle = app.bundleURL?.path { apps[app.processIdentifier] = bundle }
        }
        return apps
    }

    /// The running containers of a local engine, with what its usage
    /// monitor last read; none from a remote one, whose processes aren't
    /// this Mac's. A project's folder as Compose wrote it: its checkout's
    /// spelling is found off the main thread, with the rows
    /// (`ActivityFolderSpelling`) — a folder's real path asks the disk.
    package static func activityContainers() -> [ActivityContainer] {
        let docker = DockerModel.shared
        guard docker.endpoint?.remoteHost == nil else { return [] }
        var containers: [ActivityContainer] = []
        let folders = Dictionary(docker.projects.map { ($0.name, $0.workingDir) }, uniquingKeysWith: { first, _ in first })
        for container in docker.containers where container.State == "running" {
            let project = container.Labels?["com.docker.compose.project"]
            let usage = docker.usage.byContainer[container.Id]
            let name = (container.Names.first ?? container.Id).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            containers.append(
                ActivityContainer(
                    id: container.Id, name: name, project: project, folder: project.flatMap { folders[$0] ?? nil }, cpu: usage?.cpuPercent,
                    memory: usage.map { UInt64(max($0.memoryBytes, 0)) }))
        }
        return containers
    }

    /// View ▸ Activity (⌥⌘A): the page, or back to the terminal from it.
    /// With Activity off, its settings.
    @objc package func toggleActivityPage(_ sender: Any?) {
        guard Settings.shared.activityEnabled else { return openSettings(.activity, focus: "activity.enabled") }
        togglePage(.activity)
    }

    /// A button at the foot of the sidebar's rail: Activity's opens the
    /// page (shown, never toggled away — the strip's × closes it), the gear
    /// Settings, the last puts the sidebar away.
    package func performRailAction(_ action: SidebarRailAction) {
        switch action {
        // Under the low-disk threshold: the Disk page's Tools, with what
        // could go — nothing goes on its own.
        case .activity:
            if DiskSpaceGuard.shared.level == .ok || !Settings.shared.diskEnabled {
                showActivityPage()
            } else {
                showDiskPage(.tools)
            }
        case .settings: openSettings()
        case .hide: toggleFileTree(nil)
        }
    }

    /// The page, shown (a link's, the switcher's), on `section`.
    package func showActivityPage(_ section: ActivityPageModel.Section? = nil) {
        guard Settings.shared.activityEnabled else { return openSettings(.activity, focus: "activity.enabled") }
        if let section { activityPage.section = section }
        if store.showingOverlay != .activity { togglePage(.activity) }
    }

    /// Show in Activity (6.12): the page in this window at the link's row
    /// — a tab's scope, a process or a port selected and followed. With
    /// Activity off, its settings.
    package func showInActivity(_ link: ActivityLink) {
        guard Settings.shared.activityEnabled else { return openSettings(.activity, focus: "activity.enabled") }
        infoPopover?.close()
        if overviewView?.isHidden == false { hideAgentOverview() }
        showActivityPage()
        activityPage.show(link)
    }

    /// The page reads only while its window is on screen at all (7.9). An
    /// isolated run stays in the background, often under the user's own
    /// windows: there the window says nothing about the run, and counts as
    /// shown, as Docker's page does.
    package func updateActivityWindowVisible() {
        guard let window else { return }
        let shown = window.isVisible && !window.isMiniaturized && window.occlusionState.contains(.visible)
        // The low-disk guard reads while any window is on screen (design 6.9).
        DiskSpaceGuard.shared.window(self, visible: shown)
        guard !AppEnvironment.isIsolated else { return }
        if activityPage.windowVisible != shown { activityPage.windowVisible = shown }
        if diskPage.windowVisible != shown { diskPage.windowVisible = shown }
    }

    /// An `activity.` setting changed: off closes the page and stops its
    /// reading; the interval and everyone's are the page's want and rows.
    package func activitySettingsChanged() {
        // Agents' port_/proc_ tools come and go with `activity.enabled`
        // and `activity.agentAccess`: the bridge serves for them alone too.
        BrowserBridge.shared.update()
        if !Settings.shared.activityEnabled {
            closeOverlay(.activity)
            if paletteView?.isHidden == false, palette.scope == .activity { hidePalette() }
        }
        // `activity.appServices` is the census's to read (D-31).
        ActivityMonitor.shared.contextChanged()
        activityPage.settingsChanged()
    }

    /// ⌃⌘A: the palette, on the listening ports and the busiest processes.
    /// It holds the census's full level while it shows, so `:5000` finds
    /// AirPlay's listener with no page showing. With Activity off, its
    /// settings.
    @objc package func showActivitySwitcher(_ sender: Any?) {
        guard Settings.shared.activityEnabled else { return openSettings(.activity, focus: "activity.enabled") }
        togglePalette(scope: .activity)
        guard paletteView?.isHidden == false, palette.scope == .activity else { return }
        activitySwitcher.open()
    }

    /// The palette's tab changed to `scope`: the switcher held on
    /// Activity's while the palette shows, given back on any other.
    package func activityScopeChanged(_ scope: PaletteItem.Group?) {
        if scope == .activity {
            guard Settings.shared.activityEnabled, paletteView?.isHidden == false else { return }
            activitySwitcher.open()
        } else {
            activitySwitcher.close()
        }
    }

    /// The palette closed: the switcher's hold goes — after what was picked
    /// has opened the page, so the page's want comes first and the ticks
    /// run on rather than starting again.
    package func releaseActivitySwitcher() {
        guard activitySwitcher.holding else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self, self.paletteView?.isHidden != false else { return }
            self.activitySwitcher.close()
        }
    }

    /// A switcher row picked: ↩ shows it on the page; ⌥↩ opens a port where
    /// Settings ▸ Browser says, or goes to a process's tab.
    package func pickActivityRow(_ row: ActivitySwitcher.Row, run: Bool) {
        let section: ActivityPageModel.Section
        if case .port = row.target { section = .listening } else { section = .processes }
        if !run {
            let tab = row.tab.flatMap { id in store.tabs.first { $0.id == id } }
            if case .port(let url?) = row.target { return openLink(url, for: tab ?? store.selected) }
            if let id = row.tab, let (window, _) = Self.activityWindow(of: id) {
                if store.showingOverlay != nil { hideOverlay(focus: false) }
                return window.reveal(tabID: id)
            }
        }
        showActivityPage(section)
        activityPage.reveal(row.id, in: section)
    }

    /// A switcher row's Free… or Stop… (ACT-N7): the same sheet `f` and
    /// `k` ask on the page, its holder or process read again from a fresh
    /// census as it opens — the page itself never opened.
    package func actOnActivityRow(_ row: ActivitySwitcher.Row) {
        if let port = row.port {
            // The switcher's rows know less than the page's (no forwards,
            // containers or bridge): the row read again as the page reads
            // it, so its Free is the page's `f`.
            Task { @MainActor [weak self] in
                guard let self else { return }
                guard let now = await self.activityPage.portRowNow(port: port.port, proto: port.proto, holder: port.holder) else {
                    return self.tell("Not freed", ":\(port.port) isn't held as it was listed: nothing was asked, nothing done.")
                }
                self.activityFree(now)
            }
            return
        }
        if let process = row.process { return activityStop(process) }
        NSSound.beep()
    }

    /// ↩ on a row: its tab, in whichever window holds it, the page put
    /// away in this one, and the pane whose tag placed it given the
    /// keyboard (6.3, "its tab and pane").
    package func activityGoTo(tab id: UUID, pane: String? = nil) {
        guard let (window, tab) = Self.activityWindow(of: id) else { return }
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        window.reveal(tabID: id)
        guard let pane, let terminal = tab.terminals.first(where: { $0.processTag == pane }) else { return }
        tab.focus(terminal)
        window.window?.makeFirstResponder(terminal)
    }

    /// `o`: a listener's URL in the owner tab's browser column — in the
    /// window that holds the tab, brought forward — where Settings ▸
    /// Browser says; ⌥o, or no tab, the default browser or this window's.
    package func activityOpen(_ url: URL, tab id: UUID?, defaultBrowser: Bool) {
        if defaultBrowser {
            if let linkRecorder { return linkRecorder(url, false) }
            NSWorkspace.shared.open(url)
            return
        }
        guard let id, let (window, tab) = Self.activityWindow(of: id) else { return openLink(url, for: store.selected) }
        if BrowserLinks.opensInside(url, policy: Settings.shared.browserLinks) { activityGoTo(tab: id) }
        window.openLink(url, for: tab)
    }

    /// `s`: `sample <pid> 5` in a new tab (6.3) — it only reads, its
    /// report to the tab; the tab goes where `NewTabGroup.placement` puts
    /// it, the page put away (`activityTerminal`).
    package func activitySample(_ pid: pid_t) {
        guard pid > 0 else { return }
        activityTerminal(ActivityTerminalRequest(directory: NSHomeDirectory(), command: ActivityPageModel.sampleCommand(pid)))
    }

    /// The window holding tab `id`; with `live`, one closed a moment ago
    /// too — to say whose a process is, never to go to.
    package static func activityWindow(of id: UUID, live: Bool = false) -> (TerminalWindowController, Tab)? {
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            if let tab = (live ? controller.store.liveTabs : controller.store.tabs).first(where: { $0.id == id }) { return (controller, tab) }
        }
        return nil
    }

    /// Activity: Listening (`activity.listening`, no key by default): the
    /// page on the listening ports.
    @objc package func showActivityListening(_ sender: Any?) {
        showActivityPage(.listening)
    }

    /// Free a Port… (`activity.freePort`, no key by default; 6.3): ⌘K on
    /// its item, the port typed into its field.
    @objc package func showActivityFreePort(_ sender: Any?) {
        guard Settings.shared.activityEnabled else { return openSettings(.activity, focus: "activity.enabled") }
        if paletteView?.isHidden != false { openPalette(countingTip: false) }
        palette.scope = .action
        palette.query = "Free a Port"
        if let at = palette.results.firstIndex(where: { $0.id == "a.activity.freePort" }) { palette.selectedIndex = at }
    }

    /// Free a Port…'s item, run with `typed`: the page on Listening, the
    /// port's row selected, its Free asked.
    package func activityFreePort(typed: String?) {
        guard let typed, let (port, proto) = ActivityPageModel.typedPort(typed) else {
            return tell("Not freed", "“\(DockerMCP.displayed(typed ?? ""))” isn't a port: type a number from 1 to 65535, or one like 5353/udp.")
        }
        showActivityPage(.listening)
        activityPage.free(port: port, proto: proto)
    }

    /// What the palette offers of Activity: the page and its Listening, and
    /// while the switcher holds the census, its rows.
    package func activityPaletteItems() -> [PaletteItem] {
        guard Settings.shared.activityEnabled else { return [] }
        let rows = (activitySwitcher.rows ?? []).flatMap { row -> [PaletteItem] in
            var items = [
                PaletteItem(
                    id: "activity.\(row.id)", group: .activity, title: row.title, subtitle: row.subtitle,
                    symbol: { if case .port = row.target { return "dot.radiowaves.left.and.right" } else { return "cpu" } }()
                ) { [weak self] run, _ in self?.pickActivityRow(row, run: run) }
            ]
            // Its Free… or Stop… (ACT-N7): the page's own sheet, the page
            // left closed.
            if let second = ActivitySwitcher.secondary(row) {
                items.append(
                    PaletteItem(
                        id: "activity.act.\(row.id)", group: .activity, title: second.title, subtitle: second.subtitle,
                        symbol: row.port != nil ? "xmark.circle" : "stop.circle"
                    ) { [weak self] _, _ in self?.actOnActivityRow(row) })
            }
            return items
        }
        var tab: [PaletteItem] = []
        if let selected = store.selected {
            tab.append(
                PaletteItem(
                    id: "a.activity.tab", group: .action, title: "Activity: This Tab", subtitle: "“\(ActivityText.title(selected.title))”'s processes and ports",
                    symbol: "gauge.with.dots.needle.33percent"
                ) { [weak self, weak selected] _, _ in if let selected { self?.showInActivity(.tab(selected.id)) } })
        }
        return rows + tab + activitySavedFilterItems() + activityWatchItems() + [
            PaletteItem(id: "a.activity", group: .action, title: "Activity", subtitle: "Every process and port on this Mac", symbol: "cpu", command: "activity.page") {
                [weak self] _, _ in self?.showActivityPage(.processes)
            },
            PaletteItem(
                id: "a.activity.listening", group: .action, title: "Activity: Listening", subtitle: "Your processes' listening ports, and who holds each",
                symbol: "dot.radiowaves.left.and.right"
            ) { [weak self] _, _ in self?.showActivityListening(nil) },
            PaletteItem(
                id: "a.activity.freePort", group: .action, title: "Free a Port…", subtitle: "Who holds it, and its own way to let it go — asked first",
                symbol: "xmark.circle", placeholders: ["port"]
            ) { [weak self] _, values in self?.activityFreePort(typed: values["port"]) },
        ]
    }
}

// MARK: Watches (ACT-N2)

extension TerminalWindowController {
    /// A watch came true: its tab marked done — in the window holding it;
    /// a tab closed since, or none, the front window's selected one —
    /// the Inbox and a notification with it, and a listening port's
    /// address opened when that was asked.
    package func activityWatchFired(_ watch: ActivityWatch, _ said: String) {
        let own = watch.tab.flatMap { id in store.tabs.first { $0.id == id } }
        let held = own != nil || Self.windowHolding(tab: watch.tab) != nil
        let front =
            (NSApp.keyWindow?.windowController as? TerminalWindowController)
            ?? NSApp.windows.lazy.compactMap { $0.windowController as? TerminalWindowController }.first
        guard let tab = own ?? (!held && front === self ? store.selected : nil) else { return }
        tab.activity.watchCameTrue(said, visible: isVisible(tab))
        notifyUnlessHeld(tab, note: said, mark: .done)
        updateAttentionBadge()
        if let url = watch.opens { openLink(url, for: tab) }
    }

    /// ⌘K's watches: a port typed, and each watch waiting, stopped.
    package func activityWatchItems() -> [PaletteItem] {
        func typed(_ value: String?, _ make: (Int, String) -> ActivityWatch.Kind) {
            guard let value, let (port, proto) = ActivityPageModel.typedPort(value) else {
                return tell("Not watched", "“\(DockerMCP.displayed(value ?? ""))” isn't a port: type a number from 1 to 65535, or one like 5353/udp.")
            }
            if let refused = ActivityWatches.shared.add(make(port, proto), tab: store.selected?.id) { tell("Not watched", refused) }
        }
        var items = [
            PaletteItem(
                id: "a.activity.watchListens", group: .action, title: "Tell Me When a Port Listens…",
                subtitle: "Your own processes' ports only — said on this tab, the Inbox and a notification once it does", symbol: "bell",
                placeholders: ["port"]
            ) { _, values in typed(values["port"]) { .listens(port: $0, proto: $1, open: false) } },
            PaletteItem(
                id: "a.activity.watchOpens", group: .action, title: "Open a Port When It Listens…",
                subtitle: "Its address opened in this tab's browser once a process of yours listens, and said", symbol: "safari", placeholders: ["port"]
            ) { _, values in typed(values["port"]) { .listens(port: $0, proto: $1, open: true) } },
            PaletteItem(
                id: "a.activity.watchFrees", group: .action, title: "Tell Me When a Port Is Free…",
                subtitle: "A port a process of yours holds: said once it lets it go — watched, never bound", symbol: "bell", placeholders: ["port"]
            ) { [weak self] _, values in
                guard let value = values["port"], let (port, proto) = ActivityPageModel.typedPort(value) else {
                    return typed(values["port"]) { .frees(port: $0, proto: $1) }
                }
                let tab = self?.store.selected?.id
                Task { @MainActor [weak self] in
                    if let refused = await ActivityWatches.shared.addFree(port: port, proto: proto, tab: tab) { self?.tell("Not watched", refused) }
                }
            },
        ]
        for watch in ActivityWatches.shared.watches {
            items.append(
                PaletteItem(
                    id: "a.activity.unwatch.\(watch.id)", group: .action, title: "Stop Waiting for \(watch.said)",
                    subtitle: "Asked at \(ActivityRows.clock(watch.since))", symbol: "bell.slash"
                ) { _, _ in ActivityWatches.shared.cancel(watch.id) })
        }
        return items
    }
}

// MARK: Saved filters (ACT-N8)

extension TerminalWindowController {
    /// Each saved filter, Overterm's and the person's: the page on its
    /// section, its text the filter; the person's removable too.
    package func activitySavedFilterItems() -> [PaletteItem] {
        ActivitySavedFilters.shared.all.flatMap { saved -> [PaletteItem] in
            var items = [
                PaletteItem(
                    id: "a.activity.filter.\(saved.id)", group: .action, title: "Activity Filter: \(saved.name)", subtitle: saved.said,
                    symbol: "line.3.horizontal.decrease.circle"
                ) { [weak self] _, _ in
                    guard let self else { return }
                    self.showActivityPage(saved.pageSection)
                    self.activityPage.applySavedFilter(saved)
                }
            ]
            if !saved.builtIn {
                items.append(
                    PaletteItem(
                        id: "a.activity.filter.remove.\(saved.id)", group: .action, title: "Activity: Remove Saved Filter \(saved.name)",
                        subtitle: saved.said, symbol: "bookmark.slash"
                    ) { _, _ in ActivitySavedFilters.shared.remove(saved.id) })
            }
            return items
        }
    }

    /// Save This Filter…: its name asked, the filter's text offered.
    package func activityNameFilter(_ filter: String, section: ActivityPageModel.Section) {
        guard let window, window.attachedSheet == nil else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = "Save this filter"
        alert.informativeText = "“\(filter)” on \(section.title), kept by name: the bookmark beside the filter field and the palette offer it again."
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
        field.stringValue = filter
        field.placeholderString = "Name"
        field.setAccessibilityIdentifier("activity.filterName")
        alert.accessoryView = field
        alert.addButton(withTitle: "Save")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated {
                if ActivitySavedFilters.shared.save(name: field.stringValue, section: section, filter: filter) == nil {
                    self?.tell("Not saved", "A saved filter needs a name, and not one of Overterm's own.")
                }
            }
        }
    }
}

/// Whether a window's Activity page holds Docker's model shown (`show`,
/// given back by `hide` once, whatever the setting did in between).
@MainActor
package final class ActivityDockerHold {
    package var shown = false
    /// It holds the usage monitor's want.
    package var usage = false
}

extension TerminalWindowController {
    /// Ask an Agent About It (8.6): the Ask Agent sheet, the whole brief
    /// shown before it is sent. Only the agents of the process's own tab
    /// and checkout are offered the whole brief, its own tab's first, and
    /// a new one opens in its tab's folder; a process in no tab every agent
    /// may be asked about, by `outside` alone — never another checkout's
    /// command (8.4, `ActivityBrief.audience`).
    package func presentActivityBrief(_ brief: ActivityBrief, tab id: UUID?) {
        guard window?.attachedSheet == nil else { return NSSound.beep() }
        let agents = store.tabs.filter { $0.askableAgent != nil }
        let processTab = id.flatMap { id in Self.activityWindow(of: id)?.1 }
        let checkout = processTab.flatMap { Self.activityCheckout(of: $0) }
        let audience = ActivityBrief.audience(
            tab: processTab?.id, checkout: checkout, agents: agents.map { (id: $0.id, checkout: Self.activityCheckout(of: $0)) })
        let targets = audience.targets.compactMap { id in agents.first { $0.id == id } }
        let shown = audience.inside ? brief : brief.outside
        let folder = processTab?.workingDirectory ?? store.selected?.workingDirectory
        presentAskAgent(
            text: shown.text, command: nil, folder: folder, targets: targets, message: shown.message, subject: shown.subject, parts: shown.parts,
            diff: false, showsBrief: true)
    }
}
