import AppKit
import WebKit

/// Stage 8 of docs/design/browser/analysis.md, the links only a browser in
/// this window can make: a console stack frame to the checkout's file at
/// its line (a), a network request to the API client (b), a page's errors
/// and failed requests to the tab's attention and Ask Why (c), an element
/// to an agent (d).
extension TerminalWindowController {
    package func wireBrowserLinks() {
        guard let browser else { return }
        browser.onOpenFrame = { [weak self] page, frame in
            Task { @MainActor [weak self] in _ = await self?.openBrowserFrame(frame, of: page) }
        }
        browser.onAskWhy = { [weak self] page, focus in self?.askWhy(aboutPage: page, focus: focus) }
        browser.onOpenRequestInAPI = { [weak self] page, request, credentials in
            guard Settings.shared.apiEnabled else { return NSSound.beep() }
            Task { @MainActor [weak self] in _ = await self?.openBrowserRequestInAPI(request, of: page, withCredentials: credentials) }
        }
    }

    /// A tab's new browser: its pages' problems mark the tab, their
    /// right-click asks about an element.
    package func wireBrowserLinks(_ workspace: BrowserWorkspace, of tab: Tab) {
        workspace.onProblem = { [weak self, weak tab] page, note in
            guard let self, let tab else { return }
            self.markPageFailure(note, of: page, on: tab)
        }
        workspace.onAskAboutElement = { [weak self] page in
            Task { @MainActor [weak self] in await self?.askAboutElement(of: page) }
        }
        wireElementPicker(workspace)
    }

    /// A workspace's pages' picks open Ask an Agent.
    package func wireElementPicker(_ workspace: BrowserWorkspace) {
        workspace.onElementPicked = { [weak self] page, pick in
            Task { @MainActor [weak self] in await self?.askAboutPicked(pick, of: page) }
        }
    }

    /// The terminal tab whose browser holds `page`.
    package func tab(owningPage page: BrowserSession) -> Tab? {
        store.liveTabs.first { tab in browserWorkspaces[tab.id]?.pages.contains { $0 === page } == true }
    }

    /// Where a tab's page's files are: the checkout the sidebar shows for it.
    func browserRoot(of tab: Tab?) -> URL? {
        tab.flatMap { $0.checkoutSource?.root ?? $0.workingDirectory.map(URL.init(fileURLWithPath:)) }
    }

    // MARK: (a) A stack frame → the editor

    /// How the Web Inspector's Sources is opened when a frame isn't placed
    /// in the checkout: the browser's own inspector, docked as its key
    /// docks it; a scenario's stand-in.
    package static var showSources: @MainActor (TerminalWindowController, BrowserSession) -> Void = { window, _ in
        window.browser?.showInspectorSources()
    }

    /// The frame followed by `BrowserSourceLink`'s rule: the file opened at
    /// its line, or the Web Inspector with why said.
    @discardableResult
    package func openBrowserFrame(_ frame: BrowserSourceLink.Frame, of page: BrowserSession) async -> BrowserSourceLinker.Outcome {
        let root = browserRoot(of: tab(owningPage: page))
        // A `SourceMap` header the script came with, as the log has it.
        let header = page.network.log.requests.last { $0.url == frame.url }?.responseHeaders.first {
            ["sourcemap", "x-sourcemap"].contains($0.name.lowercased())
        }?.value
        let outcome = await BrowserSourceLinker.resolve(frame, root: root, sourceMapHeader: header)
        switch outcome {
        case .file(let url, let line, let column, _):
            openInEditor(url, line: line, column: column)
        case .inspector(let reason):
            browser?.say(reason + " The Web Inspector's Sources shows it.")
            Self.showSources(self, page)
        }
        return outcome
    }

    // MARK: (b) A request → the API client

    /// The request as a new, unsaved request of the API client, opened in
    /// the editor; nil when it couldn't be (said).
    @discardableResult
    package func openBrowserRequestInAPI(_ request: BrowserNetworkLog.Request, of page: BrowserSession, withCredentials: Bool) async -> URL? {
        guard Settings.shared.apiEnabled else { return nil }
        await apiWorkspace.loadIfNeeded()
        let values = browserWorkspaces.values.first { $0.pages.contains { $0 === page } }?.secretValues() ?? []
        do {
            let draft = try apiWorkspace.openBrowserRequest(request, withCredentials: withCredentials, secretValues: values)
            openInEditor(draft)
            return draft
        } catch {
            reportAPIError(error)
            return nil
        }
    }

    // MARK: (c) Errors → the tab's attention, and Ask Why

    /// A page of `tab`'s browser threw an error nobody caught, a request of
    /// its failed or its own load did (BROW-N3; `BrowserErrorAttention` says each once a
    /// load): the tab marked failed while you are elsewhere — a page on
    /// this machine only (a site's own noise isn't news), behind Settings
    /// ▸ Browser, and no notification: the mark and its note say it, with
    /// how many since the tab was looked at; Ask Why is in the console
    /// strip. The count goes when the tab is looked at (`markSelectedSeen`).
    package func markPageFailure(_ note: String, of page: BrowserSession, on tab: Tab) {
        guard Settings.shared.browserErrorAttention, let url = page.failedLoad ?? page.url, url.isFileURL || BrowserLinks.isLocal(url) else { return }
        guard !isVisible(tab) else { return }
        page.problemUnseen()
        let unseen = pageProblems(of: tab)
        if tab.activity.pageFailed(BrowserErrorAttention.note(note, unseen: unseen), visible: false) { updateAttentionBadge() }
        browserPanel.setNeedsRebuild()
    }

    /// Problems of `tab`'s pages said since it was last looked at.
    package func pageProblems(of tab: Tab) -> Int {
        browserWorkspaces[tab.id]?.pages.reduce(0) { $0 + $1.unseenProblems } ?? 0
    }

    /// `tab` is looked at: its pages' problems are seen.
    package func pageProblemsSeen(of tab: Tab) {
        guard pageProblems(of: tab) > 0 else { return }
        browserWorkspaces[tab.id]?.pages.forEach { $0.problemsSeen() }
        browserPanel.setNeedsRebuild()
    }

    /// Ask Why: the page's errors, their stacks and its failed requests —
    /// `focus` first —, masked and bounded (`BrowserAgentBrief.why`), to
    /// the page's tab's agent first.
    package func askWhy(aboutPage page: BrowserSession, focus: BrowserAgentBrief.Focus?) {
        guard window?.attachedSheet == nil else { return NSSound.beep() }
        guard !refusesKeptPage(page) else { return }
        let owner = tab(owningPage: page)
        let values = owner.flatMap { browserWorkspaces[$0.id]?.secretValues() } ?? []
        let brief = BrowserAgentBrief.why(page: page.url, title: page.title, console: page.console, log: page.network.log, focus: focus, secretValues: values)
        presentAskAgent(
            text: brief.text, command: nil, folder: browserRoot(of: owner)?.path ?? store.selected?.workingDirectory, targets: agentTabs(first: owner),
            message: brief.message, subject: brief.subject)
    }

    /// Every tab with an agent to ask, `first` (and then the selected one) first.
    func agentTabs(first: Tab?) -> [Tab] {
        let agents = store.tabs.filter { $0.askableAgent != nil }
        let lead = [first, store.selected].compactMap { $0 }
        var ordered: [Tab] = []
        for tab in lead where agents.contains(where: { $0 === tab }) && !ordered.contains(where: { $0 === tab }) { ordered.append(tab) }
        return ordered + agents.filter { agent in !ordered.contains { $0 === agent } }
    }

    // MARK: (d) An element → an agent

    /// Ask an Agent About This Element…: the right-clicked element — or
    /// `selector`'s, the Web Inspector's selection — its selector, text,
    /// box, HTML and a masked picture of it, to the tab's agent first.
    package func askAboutElement(of page: BrowserSession, selector: String? = nil) async {
        guard window?.attachedSheet == nil else { return NSSound.beep() }
        guard !refusesKeptPage(page) else { return }
        guard let element = try? await page.describeElement(selector: selector) else {
            browser?.say("That element isn't on the page any more.")
            return NSSound.beep()
        }
        let owner = tab(owningPage: page)
        let values = owner.flatMap { browserWorkspaces[$0.id]?.secretValues() } ?? []
        var picture: String?
        // For an agent: masked as its own browser_screenshot is.
        let masking = Settings.shared.browserAgentScreenshotMasking ? values : nil
        if let shot = try? await page.screenshot(masking: masking),
            let cut = BrowserElementPick.crop(
                shot.png, to: CGRect(x: element.x, y: element.y, width: element.width, height: element.height), viewport: page.webView.bounds.size)
        {
            // This run's screenshots folder, removed at quit.
            let folder = AppEnvironment.screenshotsDirectory
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let file = folder.appendingPathComponent("element-\(Int(Date().timeIntervalSince1970 * 1000)).png")
            if (try? cut.write(to: file)) != nil { picture = file.path }
        }
        let brief = BrowserAgentBrief.element(element, page: page.url, title: page.title, picture: picture, secretValues: values)
        presentAskAgent(
            text: brief.text, command: nil, folder: browserRoot(of: owner)?.path ?? store.selected?.workingDirectory, targets: agentTabs(first: owner),
            subject: brief.subject)
    }

    // MARK: The element picker (BROW-N2)

    /// The page pick mode acts on: the one showing in the Browser Page or
    /// the column — the one a person can point at.
    private var pickablePage: BrowserSession? {
        guard Settings.shared.browserEnabled else { return nil }
        if store.showingOverlay == .browser { return browserPageHost.controller?.session }
        guard browserItem?.isCollapsed == false else { return nil }
        return browser?.session
    }

    /// View ▸ Develop ▸ Pick an Element, the toolbar's button and ⌘K's row:
    /// pick mode on for the page showing, or off again.
    @objc package func pickBrowserElement(_ sender: Any?) {
        guard let page = pickablePage, page.webView.url != nil else { return NSSound.beep() }
        let controller = store.showingOverlay == .browser ? browserPageHost.controller : browser
        controller?.toggleElementPick()
    }

    /// The menu item: enabled with a page on screen, ticked in pick mode.
    package func validatePickElementItem(_ item: NSMenuItem) -> Bool {
        let page = pickablePage
        item.state = page?.isPickingElement == true ? .on : .off
        return page?.webView.url != nil
    }

    /// A pick: what its script read, as `BrowserAgentBrief.picked` says it
    /// — through `Secrets` —, with a picture of the page cut to the element
    /// and masked as an agent's own screenshot is, to the page's tab's
    /// agent first. The pick's file, when there was a picture.
    @discardableResult
    package func askAboutPicked(_ pick: BrowserElementPicker.Pick, of page: BrowserSession) async -> URL? {
        guard window?.attachedSheet == nil else {
            NSSound.beep()
            return nil
        }
        guard !refusesKeptPage(page) else { return nil }
        let owner = tab(owningPage: page)
        let values = browserWorkspace(holding: page)?.secretValues() ?? []
        var picture: URL?
        // For an agent: masked as its own browser_screenshot is.
        let masking = Settings.shared.browserAgentScreenshotMasking ? values : nil
        if let shot = try? await page.screenshot(masking: masking),
            let cut = BrowserElementPick.crop(shot.png, to: pick.box, viewport: page.viewport(of: pick), margin: BrowserElementPicker.padding)
        {
            // This run's screenshots folder, removed at quit.
            let folder = AppEnvironment.screenshotsDirectory
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let file = folder.appendingPathComponent("element-\(Int(Date().timeIntervalSince1970 * 1000)).png")
            if (try? cut.write(to: file)) != nil { picture = file }
        }
        // Somebody's sheet came up while the picture was taken.
        guard window?.attachedSheet == nil else {
            NSSound.beep()
            return nil
        }
        let brief = BrowserAgentBrief.picked(pick, page: page.url, title: page.title, picture: picture?.path, secretValues: values)
        presentAskAgent(
            text: brief.text, command: nil, folder: browserRoot(of: owner)?.path ?? store.selected?.workingDirectory, targets: agentTabs(first: owner ?? store.selected),
            subject: brief.subject)
        return picture
    }
}
