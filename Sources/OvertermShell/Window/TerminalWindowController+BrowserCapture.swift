import AppKit
import WebKit

/// Capture All Sizes for an Agent (BROW-N4; `BrowserSizeCapture`): View ▸
/// Develop's item, Device Mode's bar and ⌘K. The page Develop acts on,
/// drawn off screen at Device Mode's iPhone, iPad, Laptop and Desktop,
/// light and dark, masked as an agent's screenshot is; the PNGs in a
/// folder of their own in this run's screenshots folder — removed with it
/// when the app quits —, offered to the page's tab's agent first through
/// Ask an Agent.
extension TerminalWindowController {
    @objc package func captureBrowserSizes(_ sender: Any?) {
        guard let page = developPage, page.webView.url != nil else { return NSSound.beep() }
        Task { @MainActor [weak self] in _ = await self?.captureSizes(of: page) }
    }

    /// Captures `page` and opens Ask an Agent with the brief; the report,
    /// or nil when nothing was started.
    @discardableResult
    package func captureSizes(of page: BrowserSession) async -> BrowserSizeCapture.Report? {
        let controller = browserController(showing: page)
        guard !refusesKeptPage(page) else { return nil }
        guard window?.attachedSheet == nil, !BrowserSizeCapture.isRunning else {
            NSSound.beep()
            return nil
        }
        guard let url = page.webView.url, BrowserSizeCapture.canCapture(url) else {
            controller?.say("Only a web page or a file can be pictured at every size.")
            NSSound.beep()
            return nil
        }
        let owner = tab(owningPage: page)
        let values = browserWorkspace(holding: page)?.secretValues() ?? []
        // For an agent: masked as its own browser_screenshot is.
        let masking = Settings.shared.browserAgentScreenshotMasking ? values : nil
        let count = BrowserSizeCapture.shots.count
        controller?.say("Picturing the page at \(BrowserSizeCapture.presets.count) sizes, light and dark, off screen…")
        let folder = AppEnvironment.screenshotsDirectory.appendingPathComponent(BrowserSizeCapture.folderName(at: Date()), isDirectory: true)
        let report = await BrowserSizeCapture.capture(
            url: url, store: page.webView.configuration.websiteDataStore, userAgent: page.webView.customUserAgent,
            javaScriptDisabled: page.develop.javaScriptDisabled, masking: masking, into: folder)
        if let problem = report.problem {
            controller?.say("Not pictured: \(problem)")
            NSSound.beep()
            return report
        }
        let taken = report.files.count
        controller?.say(taken == count ? "\(taken) pictures taken." : "\(taken) of \(count) pictures taken.")
        // Somebody's sheet came up while they were taken.
        guard window?.attachedSheet == nil, taken > 0 else {
            NSSound.beep()
            return report
        }
        let brief = BrowserAgentBrief.sizes(report, page: page.url, title: page.title, masked: masking != nil, secretValues: values)
        presentAskAgent(
            text: brief.text, command: nil, folder: browserRoot(of: owner)?.path ?? store.selected?.workingDirectory,
            targets: agentTabs(first: owner ?? store.selected), message: brief.message, subject: brief.subject)
        return report
    }

    /// The browser view showing `page`: the Browser Page's or the column's.
    private func browserController(showing page: BrowserSession) -> BrowserViewController? {
        if browserPageHost.controller?.session === page { return browserPageHost.controller }
        return browser?.session === page ? browser : nil
    }
}
