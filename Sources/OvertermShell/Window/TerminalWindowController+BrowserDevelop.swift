import AppKit
import UniformTypeIdentifiers
import WebKit

/// View ▸ Develop: Safari's Develop menu for the selected tab's page
/// (docs/design/browser/analysis.md, Stage 7; `BrowserDevelop.swift`).
/// Device Mode is Overterm's own (decision 8, reversed): Safari's Responsive
/// Design Mode can't take another app's page (`BrowserDeviceMode.swift`).
extension TerminalWindowController {
    /// The page Develop acts on: the Browser Page's showing page while that
    /// page is over the body; else the selected tab's showing page, with the
    /// browser on — whether or not its column is open.
    package var developPage: BrowserSession? {
        guard Settings.shared.browserEnabled else { return nil }
        if store.showingOverlay == .browser { return browserPageHost.workspace?.active }
        guard let tab = store.selected else { return nil }
        return browserWorkspace(for: tab, create: false)?.active
    }

    private static var developSelectors: Set<Selector> {
        [
            #selector(setBrowserUserAgent(_:)), #selector(setOtherBrowserUserAgent(_:)), #selector(toggleBrowserDeviceMode(_:)), #selector(toggleBrowserJavaScript(_:)),
            #selector(setBrowserColorScheme(_:)), #selector(captureBrowserSizes(_:)),
            #selector(toggleBrowserImages(_:)), #selector(emptyBrowserCaches(_:)), #selector(saveBrowserWebArchive(_:)),
            #selector(saveBrowserPDF(_:)), #selector(printBrowserPage(_:)), #selector(openBrowserPageInSafari(_:)),
            #selector(openBrowserPageInTechnologyPreview(_:)), #selector(openBrowserPageInSimulator(_:)),
        ]
    }

    /// Develop's items: enabled with a page, ticked as the page's switches
    /// are; Technology Preview's row hidden unless installed. nil for any
    /// other item.
    package func validateDevelopMenuItem(_ item: NSMenuItem) -> Bool? {
        if item.action == #selector(pickBrowserElement(_:)) { return validatePickElementItem(item) }
        guard let action = item.action, Self.developSelectors.contains(action) else { return nil }
        let page = developPage
        let loaded = page?.webView.url != nil
        switch action {
        case #selector(setBrowserUserAgent(_:)):
            item.state = loaded && page?.develop.userAgent == item.representedObject as? String ? .on : .off
        case #selector(setOtherBrowserUserAgent(_:)):
            let agent = page?.develop.userAgent
            let custom = agent != nil && BrowserUserAgents.preset(matching: agent, safariVersion: BrowserUserAgents.installedSafariVersion) == nil
            item.state = loaded && custom ? .on : .off
        case #selector(toggleBrowserDeviceMode(_:)):
            item.state = loaded && page?.device != nil ? .on : .off
        case #selector(setBrowserColorScheme(_:)):
            item.state = loaded && page?.colorScheme.rawValue == item.representedObject as? String ? .on : .off
        case #selector(captureBrowserSizes(_:)):
            return loaded && BrowserSizeCapture.canCapture(page?.webView.url) && !BrowserSizeCapture.isRunning
        case #selector(toggleBrowserJavaScript(_:)):
            item.state = loaded && page?.develop.javaScriptDisabled == true ? .on : .off
        case #selector(toggleBrowserImages(_:)):
            item.state = loaded && page?.develop.imagesDisabled == true ? .on : .off
        case #selector(openBrowserPageInSafari(_:)):
            return BrowserOpenIn.canOpen(page?.url)
        case #selector(openBrowserPageInTechnologyPreview(_:)):
            let installed = BrowserOpenIn.installed().contains(.technologyPreview)
            item.isHidden = !installed
            return installed && BrowserOpenIn.canOpen(page?.url)
        case #selector(openBrowserPageInSimulator(_:)):
            let web = ["http", "https"].contains(page?.url?.scheme?.lowercased() ?? "")
            return Settings.shared.simulatorEnabled && web
        default: break
        }
        return loaded
    }

    // MARK: User agent, JavaScript, images, caches

    @objc package func setBrowserUserAgent(_ sender: Any?) {
        guard let page = developPage else { return NSSound.beep() }
        page.setUserAgent((sender as? NSMenuItem)?.representedObject as? String)
    }

    /// Other…: a user agent typed; the page's current one shown to edit.
    @objc package func setOtherBrowserUserAgent(_ sender: Any?) {
        guard let window, let page = developPage else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = "User Agent for This Page"
        alert.informativeText = "What this page and its server are told the browser is, until the page closes. Empty is the default."
        let field = NSTextField(string: page.develop.userAgent ?? "")
        field.frame = NSRect(x: 0, y: 0, width: 420, height: 24)
        field.setAccessibilityIdentifier("browserUserAgentField")
        alert.accessoryView = field
        alert.addButton(withTitle: "Use")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self, weak page] response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated {
                switch BrowserUserAgents.custom(field.stringValue) {
                case .success(let value): page?.setUserAgent(value)
                case .failure(let error): self?.developAlert("That isn't a user agent", error.message)
                }
            }
        }
    }

    /// Device Mode on (an iPhone) or off for the page Develop acts on.
    @objc package func toggleBrowserDeviceMode(_ sender: Any?) {
        guard let page = developPage, page.webView.url != nil else { return NSSound.beep() }
        page.toggleDeviceMode()
    }

    /// View ▸ Develop ▸ Appearance: the page light, dark, or as Overterm is.
    @objc package func setBrowserColorScheme(_ sender: Any?) {
        guard let page = developPage, page.webView.url != nil,
            let scheme = ((sender as? NSMenuItem)?.representedObject as? String).flatMap(BrowserColorScheme.init(rawValue:))
        else { return NSSound.beep() }
        page.setColorScheme(scheme)
    }

    @objc package func toggleBrowserJavaScript(_ sender: Any?) {
        guard let page = developPage else { return NSSound.beep() }
        page.setJavaScriptDisabled(!page.develop.javaScriptDisabled)
    }

    @objc package func toggleBrowserImages(_ sender: Any?) {
        guard let page = developPage else { return NSSound.beep() }
        Task { await page.setImagesDisabled(!page.develop.imagesDisabled) }
    }

    /// Empty Caches: asked first, naming whose store it is; caches only.
    @objc package func emptyBrowserCaches(_ sender: Any?) {
        guard let window, let page = developPage else { return NSSound.beep() }
        let store = page.webView.configuration.websiteDataStore
        let question = BrowserCaches.question(checkout: BrowserDataStores.checkout(of: store))
        let alert = NSAlert()
        alert.messageText = question.title
        alert.informativeText = question.detail
        alert.addButton(withTitle: "Empty Caches")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated {
                Task { await BrowserCaches.empty(store) }
            }
        }
    }

    // MARK: Save, print

    @objc package func saveBrowserWebArchive(_ sender: Any?) {
        guard let page = developPage else { return NSSound.beep() }
        saveDevelop(page, type: .webArchive, ext: "webarchive") { try await page.webArchive() }
    }

    @objc package func saveBrowserPDF(_ sender: Any?) {
        guard let page = developPage else { return NSSound.beep() }
        saveDevelop(page, type: .pdf, ext: "pdf") { try await page.pdf() }
    }

    private func saveDevelop(_ page: BrowserSession, type: UTType, ext: String, make: @escaping @MainActor () async throws -> Data) {
        guard let window else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [type]
        panel.nameFieldStringValue = BrowserSession.saveName(title: page.title, url: page.url, extension: ext)
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated {
                Task {
                    do {
                        try await make().write(to: url, options: .atomic)
                    } catch {
                        self?.developAlert("The page wasn't saved", error.localizedDescription)
                    }
                }
            }
        }
    }

    @objc package func printBrowserPage(_ sender: Any?) {
        guard let window, let page = developPage else { return NSSound.beep() }
        let operation = page.webView.printOperation(with: NSPrintInfo.shared)
        // WebKit's print view has no size of its own until given one.
        operation.view?.frame = page.webView.bounds
        operation.runModal(for: window, delegate: nil, didRun: nil, contextInfo: nil)
    }

    // MARK: Open elsewhere

    @objc package func openBrowserPageInSafari(_ sender: Any?) { openDevelopPage(in: .safari) }
    @objc package func openBrowserPageInTechnologyPreview(_ sender: Any?) { openDevelopPage(in: .technologyPreview) }

    /// The address only — never a cookie or the session (decision 10).
    private func openDevelopPage(in target: BrowserOpenIn.Target) {
        guard let url = developPage?.url else { return NSSound.beep() }
        Task {
            if let problem = await BrowserOpenIn.open(url, in: target) { developAlert("Not opened in \(target.appName)", problem) }
        }
    }

    /// Open in Simulator: the address in the booted device's Safari — the
    /// column's device when it is booted, else whichever is.
    @objc package func openBrowserPageInSimulator(_ sender: Any?) {
        guard let url = developPage?.url, Settings.shared.simulatorEnabled else { return NSSound.beep() }
        if AppEnvironment.isIsolated { return BrowserOpenIn.recordSimulator(url) }
        let device = browserColumn?.simulator.selected.flatMap { $0.isBooted ? $0.udid : nil } ?? "booted"
        Task {
            if let problem = await SimulatorControl.openURL(device, url: url) {
                developAlert("Not opened in the simulator", "Is a simulator booted? simctl said: \(problem)")
            }
        }
    }

    package func developAlert(_ title: String, _ message: String) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.beginSheetModal(for: window)
    }
}
