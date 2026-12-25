#if E2E
import AppKit
import WebKit

/// Stage 10: a web extension of the tests' own (written below, nothing
/// downloaded) against a page on the echo server at 127.0.0.1. Its
/// content script marks the page; its background answers with what
/// `storage.local` holds and sets the action's badge; its popup reads the
/// tab. Asked before it reads the site, refused, then allowed; its storage
/// kept across the host made again; off in a Private Page; removed. What
/// it stores goes in this run's support folder. Questions are answered by
/// a recorder: no sheet, no synthetic input.
extension E2ERunner {
    func browserExtensionChecks(agentTools: [String]) async {
        let extensions = BrowserExtensions.shared
        check(
            "no agent tool lists, adds or grants an extension",
            !agentTools.isEmpty && !agentTools.contains { $0.lowercased().contains("extension") }, "\(agentTools)")
        check("the list is this run's, in its own folder", extensions.store.file.path.hasPrefix(AppEnvironment.supportDirectory.path))
        check("…and starts empty", extensions.store.records.isEmpty)

        let server = E2EEchoServer()
        server.serve(
            "/ext.html", type: "text/html",
            body: Data("<html><head><title>Extension page</title></head><body><h1>Extension page</h1></body></html>".utf8))
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let pageURL = URL(string: server.baseURL + "/ext.html")!

        let folder = scratch.appendingPathComponent("test-extension", isDirectory: true)
        Self.writeTestExtension(to: folder)
        var asked: [BrowserExtensions.Question] = []
        var answer = BrowserSiteChoice.deny
        let savedAsker = extensions.asker
        extensions.asker = { question in
            asked.append(question)
            return answer
        }
        defer { extensions.asker = savedAsker }

        let added = await extensions.add(folder, turnOn: true)
        guard case .success(let record) = added else { return check("the test extension is added", false, "\(added)") }
        check("it is added from its folder, on", extensions.store.record(record.id)?.enabled == true)
        check("…with the permissions its manifest asks for", Set(record.permissions) == ["storage", "tabs", "scripting"], "\(record.permissions)")
        check("…and no site granted", record.grants.isEmpty)
        check(
            "the list shows it, running", await eventually(10) { extensions.entries.first?.running == true && extensions.entries.first?.problem == nil },
            "\(extensions.entries)")

        // A tab of its own, its browser made now: the page carries the controller.
        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        if !(app.browserItem?.isCollapsed == false) { app.toggleBrowser(nil) }
        app.openInBrowser(pageURL, for: tab)
        guard let workspace = app.browserWorkspaces[tab.id], let page = workspace.active else { return check("the tab has a browser", false) }
        check("the page loads", await eventually(10) { page.url == pageURL && !page.isLoading })
        check("…made with the extension controller", page.webView.configuration.webExtensionController != nil)
        func mark(_ name: String) async -> String {
            let value = try? await page.evaluate("document.documentElement.getAttribute('data-overterm-\(name)') || ''")
            return (value ?? "").trimmingCharacters(in: CharacterSet(charactersIn: "\""))
        }
        await pause(1.5)
        check("without a grant its content script doesn't run here", await mark("extension").isEmpty)
        let bar = app.browser?.extensionBar
        check(
            "its button is in the browser's toolbar, saying it asks for this site",
            await eventually(10) { bar?.shown.first?.id == record.id && bar?.shown.first?.needsAccess == true }, "\(bar?.shown ?? [])")
        check("…as a drawn button", bar?.button(for: record.id)?.window != nil)

        // Pressed: asked for the site, and refused.
        answer = .deny
        bar?.press(record.id)
        check("the press asks for this site first", await eventually(5) { asked.contains(.site(extension: record.id, name: record.name, url: pageURL)) })
        check("…a no is kept", await eventually(5) { extensions.store.record(record.id)?.denied == ["127.0.0.1"] })
        extensions.lastPopover?.performClose(nil)
        page.reload()
        _ = await eventually(5) { !page.isLoading }
        await pause(1)
        check("refused, it still doesn't run here", await mark("extension").isEmpty)

        // Allowed, always: the person's answer, from the list.
        extensions.answer(record.id, .always, for: pageURL)
        check("…allowed, the grant is the site's", extensions.store.record(record.id)?.grants == [BrowserSiteGrant(pattern: "*://127.0.0.1/*")])
        page.reload()
        check("allowed, its content script marks the page", await eventuallyAsync(10) { await mark("extension") == "ran" })
        // A message to a service worker WebKit is still starting is
        // sometimes not answered; the page loaded again asks again.
        var answered = false
        for _ in 0..<3 where !answered {
            answered = await eventuallyAsync(8) { await mark("launches") == "1" }
            if !answered {
                page.reload()
                _ = await eventuallyAsync(10) { await mark("extension") == "ran" }
            }
        }
        let error = await mark("error")
        check("…its background answers with its storage", answered, "\(error) \(extensions.diagnostics(record.id))")
        let installed = await mark("installed")
        check("runtime.onInstalled fires for an extension added here", installed == "install", installed)
        check(
            "…and its badge is in the toolbar",
            await eventually(10) { bar?.shown.first(where: { $0.id == record.id })?.badge == "ok" && bar?.shown.first?.needsAccess == false },
            "\(bar?.shown ?? [])")

        // The popup, from its button.
        bar?.press(record.id)
        check(
            "the press shows its popup from the button", await eventually(10) { extensions.lastPopover != nil },
            extensions.traced.joined(separator: "; "))
        if let popup = extensions.lastPopupPage {
            check(
                "…its page read the tab",
                await eventuallyAsync(10) { ((try? await popup.evaluateJavaScript("document.getElementById('t').textContent")) as? String) == "Popup for Extension page" })
        } else {
            check("…its page read the tab", false, "no web view in the popover")
        }
        extensions.lastPopover?.performClose(nil)

        // Its options page, in the browser showing.
        let before = workspace.pages.count
        extensions.openOptions(record.id)
        check(
            "its options page opens as a page here",
            await eventually(10) { workspace.pages.count == before + 1 && workspace.active?.url?.scheme == "webkit-extension" },
            "\(workspace.active?.url?.absoluteString ?? "-")")
        if let index = workspace.pages.indices.last, workspace.pages.count > before { workspace.close(index) }

        // Full size (browser UX): the same browser — a page opened there is a
        // tab of the same host, the content script runs, its button is in the
        // toolbar — and its Private Page runs nothing unless allowed.
        app.showBrowserPage(pageURL)
        if let windowWorkspace = app.browserPageHost.controller?.workspace, let windowPage = windowWorkspace.active {
            let windowLoaded = await eventually(10) { windowPage.url == pageURL && !windowPage.isLoading }
            check(
                "a Browser Page page is made with the extension controller",
                windowLoaded && windowPage.webView.configuration.webExtensionController != nil)
            func windowMark(_ name: String) async -> String {
                let value = try? await windowPage.evaluate("document.documentElement.getAttribute('data-overterm-\(name)') || ''")
                return (value ?? "").trimmingCharacters(in: CharacterSet(charactersIn: "\""))
            }
            check("…its content script runs on the Browser Page", await eventuallyAsync(10) { await windowMark("extension") == "ran" })
            let windowAnswered = await eventuallyAsync(10) { !(await windowMark("launches")).isEmpty }
            let windowError = await windowMark("error")
            check("…and its background answers there too", windowAnswered, windowError)
            let pageBar = app.browserPageHost.controller?.extensionBar
            check(
                "…its button in the Browser Page's own toolbar",
                await eventually(10) { pageBar?.shown.first?.id == record.id && pageBar?.shown.first?.needsAccess == false }, "\(pageBar?.shown ?? [])")
            app.newPrivateBrowserPage(nil)
            let privateWindowPage = windowWorkspace.active
            check(
                "the Browser Page's Private Page gets no controller unless allowed",
                privateWindowPage?.isPrivate == true && privateWindowPage?.webView.configuration.webExtensionController == nil)
            for page in [windowPage, privateWindowPage].compactMap({ $0 }) {
                if let index = windowWorkspace.pages.firstIndex(where: { $0 === page }) { windowWorkspace.close(index) }
            }
        } else {
            check("full size opens the extension's page", false, "\(app.browserPageHost.controller?.workspace?.active?.url as Any)")
        }
        if app.store.showingOverlay == .browser { app.closeOverlay(.browser) }
        _ = await eventually(3) { self.app.store.showingOverlay != .browser }

        // The host made again, as at a launch: the grant from the list, the storage from WebKit's folder.
        workspace.closeAll()
        await pause(0.5)
        check("a closed page's view is let go, not parked", page.webView.window == nil && page.isClosed)
        await extensions.restartHost()
        app.openInBrowser(pageURL, for: tab, newPage: true)
        guard let again = workspace.active else { return check("a page after the host is made again", false) }
        func markAgain(_ name: String) async -> String {
            let value = try? await again.evaluate("document.documentElement.getAttribute('data-overterm-\(name)') || ''")
            return (value ?? "").trimmingCharacters(in: CharacterSet(charactersIn: "\""))
        }
        check("after a relaunch its grant still holds: the page is marked", await eventuallyAsync(15) { await markAgain("extension") == "ran" })
        let kept = await eventuallyAsync(10) { await markAgain("launches") == "2" }
        let launches = await markAgain("launches")
        check("…and storage.local kept its count across it", kept, launches)
        let storage = BrowserExtensionStore.folder.appendingPathComponent("Storage/\(record.id)")
        check("its storage is in this run's support folder", FileManager.default.fileExists(atPath: storage.path), storage.path)

        // A Private Page: nothing runs there unless allowed.
        let privatePage = BrowserSession(dataStore: .nonPersistent())
        check("a Private Page gets no controller", privatePage.webView.configuration.webExtensionController == nil)
        privatePage.close()

        // Off, then removed.
        await extensions.setEnabled(record.id, false)
        check("turned off, its button goes", await eventually(5) { bar?.shown.isEmpty == true }, "\(bar?.shown ?? [])")
        await extensions.remove(record.id)
        check("removed, it leaves the list", extensions.store.records.isEmpty && extensions.entries.isEmpty)
        check("…and its folder stays where it was", FileManager.default.fileExists(atPath: folder.appendingPathComponent("manifest.json").path))
    }

    /// The tests' extension: manifest version 3, a content script on
    /// 127.0.0.1, a background service worker, an action with a popup,
    /// an options page and a command.
    static func writeTestExtension(to folder: URL) {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let files: [String: String] = [
            "manifest.json": """
            {
              "manifest_version": 3,
              "name": "Overterm Test Extension",
              "version": "1.0",
              "description": "Marks a page and counts its launches.",
              "permissions": ["storage", "tabs", "scripting"],
              "host_permissions": ["http://127.0.0.1/*"],
              "background": { "service_worker": "background.js" },
              "action": { "default_title": "Overterm Test", "default_popup": "popup.html", "default_icon": { "32": "icon.png" } },
              "options_ui": { "page": "options.html" },
              "commands": { "mark-again": { "suggested_key": { "default": "Alt+Shift+8" }, "description": "Mark the page again" } },
              "content_scripts": [{ "matches": ["http://127.0.0.1/*"], "js": ["content.js"], "run_at": "document_end" }]
            }
            """,
            "background.js": """
            browser.runtime.onInstalled.addListener(details => browser.storage.local.set({ installed: details.reason }));
            const launched = browser.storage.local.get('launches').then(v => browser.storage.local.set({ launches: (v.launches || 0) + 1 }));
            browser.runtime.onMessage.addListener((message, sender, reply) => {
              if (message.kind !== 'marked') return;
              launched.then(() => browser.storage.local.get(null)).then(stored => {
                if (sender.tab) browser.action.setBadgeText({ tabId: sender.tab.id, text: 'ok' });
                reply(stored);
              });
              return true;
            });
            browser.commands.onCommand.addListener(name => {
              browser.tabs.query({ active: true }).then(([tab]) => tab && browser.tabs.sendMessage(tab.id, { kind: 'command', name }));
            });
            """,
            "content.js": """
            document.documentElement.setAttribute('data-overterm-extension', 'ran');
            browser.runtime.sendMessage({ kind: 'marked' }).then(stored => {
              document.documentElement.setAttribute('data-overterm-launches', String(stored.launches));
              document.documentElement.setAttribute('data-overterm-installed', String(stored.installed || 'none'));
            }, error => document.documentElement.setAttribute('data-overterm-error', String(error)));
            browser.runtime.onMessage.addListener(message => {
              if (message.kind === 'command') document.documentElement.setAttribute('data-overterm-command', message.name);
            });
            """,
            "popup.html": "<html><body><h1 id=\"t\">Popup</h1><script src=\"popup.js\"></script></body></html>",
            "popup.js": "browser.tabs.query({ active: true }).then(([t]) => { document.getElementById('t').textContent = 'Popup for ' + (t ? t.title : '-'); });",
            "options.html": "<html><head><title>Test Extension Options</title></head><body><h1>Options</h1></body></html>",
        ]
        for (name, text) in files { try? text.write(to: folder.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        // A 32-pixel icon, drawn here.
        let image = NSImage(size: NSSize(width: 32, height: 32), flipped: false) { rect in
            NSColor.systemTeal.setFill()
            NSBezierPath(roundedRect: rect.insetBy(dx: 2, dy: 2), xRadius: 6, yRadius: 6).fill()
            return true
        }
        if let tiff = image.tiffRepresentation, let bitmap = NSBitmapImageRep(data: tiff), let png = bitmap.representation(using: .png, properties: [:]) {
            try? png.write(to: folder.appendingPathComponent("icon.png"))
        }
    }
}
#endif
