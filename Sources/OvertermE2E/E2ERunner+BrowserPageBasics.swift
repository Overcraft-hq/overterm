#if E2E
import AppKit
import Security
import WebKit

/// Browser plan, Stage 2 — a page's basics, against servers of the
/// scenario's own on 127.0.0.1 (plain and TLS with a self-signed
/// certificate): `alert`/`confirm`/`prompt` as sheets on the browser's own
/// window, an agent's tool told a dialog is open, the file chooser, HTTP
/// Basic auth (nothing kept unless Remember is ticked, nothing on disk),
/// downloads (Downloads folder, quarantined, unique names; an agent's
/// asked first), the certificate page and Proceed for a local address,
/// and the camera question. Every sheet is answered the way its button
/// answers (`BrowserSession.answer`) — never synthetic input.
extension E2ERunner {
    func browserPageBasicsChecks(tab: Tab, tool: (String, [String: Any]) async -> [String: Any]?) async {
        func text(_ result: [String: Any]?) -> String { ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }
        let usage = ["NSCameraUsageDescription", "NSMicrophoneUsageDescription"]
        check(
            "pages may ask for the camera and the microphone (Info.plist)",
            usage.allSatisfy { (Bundle.main.object(forInfoDictionaryKey: $0) as? String)?.isEmpty == false },
            "missing: \(usage.filter { Bundle.main.object(forInfoDictionaryKey: $0) == nil })")

        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the page server starts", false, "\(error)") }
        defer { server.stop() }
        server.serve(
            "/basics.html", type: "text/html",
            body: Data(
                """
                <html><head><title>Basics</title></head><body>
                <button id="ask" onclick="document.title = 'C:' + confirm('Delete it?')">Delete</button>
                <input type="file" id="f" onchange="document.title = 'F:' + this.files[0].name">
                <a id="dl" href="/download">Get the report</a>
                </body></html>
                """.utf8))
        guard let workspace = app.browserWorkspaces[tab.id] else { return check("the tab has a browser", false) }
        app.openInBrowser(URL(string: "\(server.baseURL)/basics.html")!, for: tab, newPage: true)
        guard let session = workspace.active,
            await eventually(5, { session.url?.path == "/basics.html" && !session.isLoading && session.title == "Basics" })
        else { return check("the basics page loads", false, "\(workspace.active?.url as Any)") }
        let window = session.webView.window
        func run(_ script: String) { session.webView.evaluateJavaScript("setTimeout(() => { \(script) }, 0); 0", completionHandler: nil) }
        func waitDialog() async -> BrowserSession.PendingDialog? {
            guard await eventually(5, { !session.dialogs.isEmpty }) else { return nil }
            return session.dialogs.first
        }

        // JavaScript's dialogs: a sheet on the browser's own window.
        run("document.title = 'C:' + confirm('Delete it?')")
        let confirm = await waitDialog()
        check("confirm() asks", confirm?.dialog.kind == .confirm && confirm?.dialog.message == "Delete it?", "\(confirm?.dialog as Any)")
        check(
            "…as a sheet on the browser's own window, never app-modal",
            await eventually(3) { session.shownDialog == confirm?.id && window?.attachedSheet != nil } && NSApp.modalWindow == nil,
            "shown \(session.shownDialog as Any), sheet \(window?.attachedSheet as Any)")
        // An agent's tool meets it: told, not left waiting.
        let started = Date()
        let read = text(await tool("browser_snapshot", [:]))
        check(
            "an agent's tool is told a dialog waits, and that browser_dialog answers it",
            read.contains("browser_dialog") && read.contains("Delete it?") && Date().timeIntervalSince(started) < 5, read)
        if let confirm { session.answer(confirm.id, .cancel) }
        check("Cancel answers false", await eventually(3) { session.title == "C:false" }, session.title)
        check("…and the sheet comes down", await eventually(3) { window?.attachedSheet == nil })
        run("document.title = 'P:' + prompt('Your name?', 'nobody')")
        let prompt = await waitDialog()
        check("prompt() asks, its default text given", prompt?.dialog.kind == .prompt(defaultText: "nobody"), "\(prompt?.dialog as Any)")
        if let prompt { session.answer(prompt.id, .text("Ada")) }
        check("…and the page gets what was typed", await eventually(3) { session.title == "P:Ada" }, session.title)
        run("alert('Saved'); document.title = 'A:done'")
        let alert = await waitDialog()
        check("alert() asks", alert?.dialog.kind == .alert && alert?.dialog.title.contains("127.0.0.1") == true, "\(alert?.dialog as Any)")
        if let alert { session.answer(alert.id, .ok) }
        check("…and the page goes on once answered", await eventually(3) { session.title == "A:done" }, session.title)
        // An agent's click that opens one comes back at once, the page paused.
        let snapshot = text(await tool("browser_snapshot", [:]))
        let ref =
            snapshot.components(separatedBy: "\n").first { $0.contains("“Delete”") }?.components(separatedBy: "[").dropFirst().first?
            .components(separatedBy: "]").first ?? ""
        let clicked = text(await tool("browser_click", ["ref": ref]))
        check(
            "an agent's click that opens confirm() is told so, and how to answer it",
            clicked.contains("asks to confirm: “Delete it?”") && clicked.contains("browser_dialog"), "ref \(ref): \(clicked)")
        if let open = session.dialogs.first { session.answer(open.id, .ok) }
        check("…and the person's OK answers it", await eventually(3) { session.title == "C:true" }, session.title)

        // The file chooser.
        let picked = scratch.appendingPathComponent("pick.txt")
        try? "picked".write(to: picked, atomically: true, encoding: .utf8)
        // Clicked within the script itself, not a timer: a file input opens only for a click it counts as the person's.
        session.webView.evaluateJavaScript("document.getElementById('f').click(); 0", completionHandler: nil)
        let files = await waitDialog()
        check("a file input opens the chooser", files?.dialog.kind == .files(multiple: false, folders: false), "\(files?.dialog as Any)")
        if let files { session.answer(files.id, .files([picked])) }
        check("…and the page gets the file picked", await eventually(3) { session.title == "F:pick.txt" }, session.title)

        await browserAuthChecks(session: session, server: server)
        await browserDownloadChecks(session: session, server: server, tool: tool)
        await browserTrustChecks(session: session)
        await browserClientCertificateChecks(session: session)
        await browserMediaChecks(session: session, server: server)
        if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
        let sheetGone = await eventually(3) { self.window.attachedSheet == nil }
        check("closed, the page leaves no question and no sheet behind", session.dialogs.isEmpty && sheetGone, "\(window?.attachedSheet as Any)")
    }

    /// HTTP Basic: the sheet, a wrong answer asked again, Remember only
    /// when ticked, and the password on no disk and in no console line.
    private func browserAuthChecks(session: BrowserSession, server: E2EEchoServer) async {
        let store = BrowserPasswords.store as? BrowserMemoryPasswords
        session.load(URL(string: "\(server.baseURL)/basic-auth")!)
        guard await eventually(5, { !session.dialogs.isEmpty }), let first = session.dialogs.first,
            case .password(let request) = first.dialog.kind
        else { return check("a password-protected page asks for one", false, "\(session.dialogs.first?.dialog as Any)") }
        check(
            "a password-protected page asks, naming the realm and that it isn't encrypted",
            request.realm == "Overterm test" && request.warning?.contains("isn't encrypted") == true && first.dialog.title == "Log in to 127.0.0.1:\(server.port)",
            "\(request)")
        session.answer(first.id, .credential(user: "ada", password: "wrong-one", remember: false))
        guard await eventually(5, { session.dialogs.first.map { $0.id != first.id } ?? false }), let again = session.dialogs.first,
            case .password(let retry) = again.dialog.kind
        else { return check("a wrong password is asked again", false) }
        check("a wrong password is asked again, said", retry.failures == 1 && retry.warning?.contains("wrong") == true, "\(retry)")
        session.answer(again.id, .credential(user: "ada", password: "lovelace", remember: false))
        check("the right one signs in", await eventually(5) { session.title == "Signed in" }, session.title)
        check("…kept nowhere unless Remember is ticked", store?.saved.isEmpty == true, "\(store?.saved.keys.sorted() ?? [])")

        session.load(URL(string: "\(server.baseURL)/basic-auth-saved")!)
        guard await eventually(5, { !session.dialogs.isEmpty }), let saved = session.dialogs.first else {
            return check("another realm asks", false)
        }
        session.answer(saved.id, .credential(user: "ada", password: "babbage", remember: true))
        check("ticked, it goes to the keychain (memory in a scenario)", await eventually(5) { session.title == "Signed in" } && store?.saved.count == 1)
        check(
            "no console line carries the password",
            !session.console.contains { $0.message.contains("lovelace") || $0.message.contains("babbage") || $0.message.contains("wrong-one") })
        let onDisk = Self.filesContaining("lovelace", under: AppEnvironment.supportDirectory) + Self.filesContaining("babbage", under: AppEnvironment.supportDirectory)
        check("…and no file of the run does", onDisk.isEmpty, onDisk.joined(separator: ", "))
    }

    /// The files under `folder` whose bytes contain `text`.
    static func filesContaining(_ text: String, under folder: URL) -> [String] {
        let needle = Data(text.utf8)
        var found: [String] = []
        let walker = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.isRegularFileKey, .fileSizeKey])
        while let url = walker?.nextObject() as? URL {
            guard (try? url.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true,
                ((try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0) < 50_000_000,
                let data = try? Data(contentsOf: url, options: .mappedIfSafe), data.range(of: needle) != nil
            else { continue }
            found.append(url.path)
        }
        return found
    }

    /// Downloads: the Downloads folder (the run's own), quarantined, a
    /// second the Finder's way, the bar; an agent's asked first.
    private func browserDownloadChecks(session: BrowserSession, server: E2EEchoServer, tool: (String, [String: Any]) async -> [String: Any]?) async {
        func text(_ result: [String: Any]?) -> String { ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }
        let downloads = BrowserDownloads.shared
        let folder = AppEnvironment.downloadsDirectory
        let before = downloads.items.count
        // The person's own load: after any agent's step has let go of the
        // page (its guard is held a moment past the call, `guardTail`).
        let actingBefore = session.agentActing()
        let released = await eventually(10) { !session.agentActing() }
        check("no agent's step holds the page before the person's download", released, "acting before the wait \(actingBefore)")
        session.load(URL(string: "\(server.baseURL)/download")!)
        check(
            "a download goes to the Downloads folder",
            await eventually(8) { downloads.items.last?.state == .done && downloads.items.count > before },
            "\(downloads.items.last as Any)")
        let first = downloads.items.last
        check(
            "…under the server's name, its bytes whole",
            first?.destination == folder.appendingPathComponent("report.csv")
                && (try? String(contentsOf: folder.appendingPathComponent("report.csv"), encoding: .utf8)) == "a,b\n1,2\n",
            "\(first?.destination?.path ?? "none")")
        let quarantine = (try? folder.appendingPathComponent("report.csv").resourceValues(forKeys: [.quarantinePropertiesKey]))?.quarantineProperties
        check(
            "…marked quarantined, as from the web",
            quarantine?[kLSQuarantineAgentNameKey as String] as? String == "Overterm"
                && quarantine?[kLSQuarantineTypeKey as String] as? String == kLSQuarantineTypeWebDownload as String, "\(quarantine as Any)")
        check(
            "…and shown in the browser's bar, Show in Finder lit",
            // The bar hears of it a turn of the main queue later.
            await eventually(3) { app.browser?.downloadBar.shown?.id == first?.id && app.browser?.downloadBar.isHidden == false })
        session.load(URL(string: "\(server.baseURL)/download")!)
        check(
            "a second one is named the Finder's way",
            await eventually(8) { downloads.items.last?.destination?.lastPathComponent == "report 2.csv" && downloads.items.last?.state == .done },
            "\(downloads.items.last as Any)")

        // An agent's click starting one: asked first; cancelled, no file.
        session.load(URL(string: "\(server.baseURL)/basics.html")!)
        guard await eventually(5, { session.title == "Basics" && !session.isLoading }) else { return check("the basics page again", false) }
        let snapshot = text(await tool("browser_snapshot", [:]))
        let ref =
            snapshot.components(separatedBy: "\n").first { $0.contains("Get the report") }?.components(separatedBy: "[").dropFirst().first?
            .components(separatedBy: "]").first ?? ""
        let said = text(await tool("browser_click", ["ref": ref]))
        check(
            "an agent's click that downloads is asked first",
            await eventually(5) {
                if case .agentDownload(let name) = session.dialogs.first?.dialog.kind { return name == "report.csv" }
                return false
            } && downloads.items.last?.fromAgent == true, "ref \(ref): \(said) \(session.dialogs.first?.dialog as Any)")
        if let ask = session.dialogs.first { session.answer(ask.id, .cancel) }
        check(
            "…and declined, nothing is written",
            await eventually(5) { downloads.items.last?.state == .cancelled }
                && !FileManager.default.fileExists(atPath: folder.appendingPathComponent("report 3.csv").path),
            "\(downloads.items.last as Any)")
    }

    /// A self-signed certificate on 127.0.0.1: the certificate page, then
    /// Proceed — asked on a sheet — for this run only.
    private func browserTrustChecks(session: BrowserSession) async {
        guard let identity = Self.selfSignedIdentity() else { return check("the test certificate imports (in memory)", false) }
        let tls = E2EEchoServer(identity: identity)
        do { try tls.start() } catch { return check("the TLS server starts", false, "\(error)") }
        defer { tls.stop() }
        tls.serve("/secure.html", type: "text/html", body: Data("<html><head><title>Secure</title></head><body>Over TLS</body></html>".utf8))
        let url = URL(string: "\(tls.baseURL)/secure.html")!
        BrowserTrustExceptions.shared.forgetAll()
        session.load(url)
        check(
            "an untrusted certificate shows the certificate page",
            await eventually(8) { session.trustPage?.target == BrowserTrust.Target(host: "127.0.0.1", port: Int(tls.port)) && session.title == "Certificate not trusted" },
            "\(session.title) \(session.trustPage?.target as Any)")
        let page = (try? await session.webView.evaluateJavaScript("document.body.innerText")) as? String ?? ""
        check("…with Show Certificate and Proceed for a local address", page.contains("Show Certificate") && page.contains("Proceed to 127.0.0.1"), page)
        check("…and nothing proceeded yet", BrowserTrustExceptions.shared.allowed.isEmpty)
        session.askToProceed()
        guard await eventually(3, { !session.dialogs.isEmpty }), let ask = session.dialogs.first, case .proceedTrust = ask.dialog.kind else {
            return check("Proceed is asked on a sheet", false, "\(session.dialogs.first?.dialog as Any)")
        }
        session.answer(ask.id, .ok)
        check("proceeded, the page loads", await eventually(8) { session.title == "Secure" }, session.title)
        check(
            "…for that host, port and certificate only",
            BrowserTrustExceptions.shared.allowed.keys.map(\.shown) == ["127.0.0.1:\(tls.port)"]
                && BrowserTrustExceptions.shared.allowed.values.first?.count == 1)
        BrowserTrustExceptions.shared.forgetAll()
    }

    /// A server asking for a client certificate: the identities offered
    /// are the scenario's own stand-in (its self-signed identity, imported
    /// in memory — `BrowserClientIdentities.isolatedIdentities`), never the
    /// keychain's; the person picks one on a sheet, the server gets it, and
    /// the choice is kept for that host and port for the run, in memory.
    private func browserClientCertificateChecks(session: BrowserSession) async {
        guard let identity = Self.selfSignedIdentity() else { return check("the test identity imports (in memory)", false) }
        let tls = E2EEchoServer(identity: identity, asksClientCertificate: true)
        do { try tls.start() } catch { return check("the client-certificate server starts", false, "\(error)") }
        defer { tls.stop() }
        tls.serve("/mtls.html", type: "text/html", body: Data("<html><head><title>Mutual TLS</title></head><body>Hello, client</body></html>".utf8))
        let url = URL(string: "\(tls.baseURL)/mtls.html")!
        let target = BrowserTrust.Target(host: "127.0.0.1", port: Int(tls.port))
        BrowserTrustExceptions.shared.forgetAll()
        BrowserClientIdentities.shared.forgetAll()
        let savedIdentities = BrowserClientIdentities.isolatedIdentities
        BrowserClientIdentities.isolatedIdentities = [identity]
        defer {
            BrowserClientIdentities.isolatedIdentities = savedIdentities
            BrowserClientIdentities.shared.forgetAll()
            BrowserTrustExceptions.shared.forgetAll()
        }
        // Its own certificate is self-signed too: proceeded first, as a person would.
        session.load(url)
        guard await eventually(8, { session.trustPage?.target == target }) else {
            return check("the client-certificate server's own certificate page", false, session.title)
        }
        session.askToProceed()
        guard await eventually(3, { !session.dialogs.isEmpty }), let proceed = session.dialogs.first, case .proceedTrust = proceed.dialog.kind else {
            return check("Proceed is asked for the client-certificate server", false, "\(session.dialogs.first?.dialog as Any)")
        }
        session.answer(proceed.id, .ok)
        let asked = await eventually(8) {
            if case .identity(let count) = session.dialogs.first?.dialog.kind { return count == 1 }
            return false
        }
        check(
            "a server asking for a client certificate asks the person, offering the run's identity",
            asked, "\(session.title) \(session.dialogs.first?.dialog as Any)")
        guard asked, let ask = session.dialogs.first else { return }
        check("…and nothing is chosen before the person picks", BrowserClientIdentities.shared.identity(for: target) == nil)
        session.answer(ask.id, .identity(0))
        // Answered from elsewhere, Security's own sheet came down once it
        // was the sheet ended, not its panel object.
        check(
            "…and Security's chooser sheet comes down", await eventually(3) { session.webView.window?.attachedSheet == nil },
            "\(session.webView.window?.attachedSheet as Any)")
        check("picked, the server gets the certificate and the page loads", await eventually(10) { session.title == "Mutual TLS" }, session.title)
        check("…the server saw a client certificate", tls.clientCertificatesSeen > 0, "\(tls.clientCertificatesSeen)")
        check("…the choice kept for that host and port, in memory", BrowserClientIdentities.shared.identity(for: target) != nil)
        session.load(URL(string: "about:blank")!)
        _ = await eventually(3) { !session.isLoading }
        session.load(url)
        check(
            "loaded again, it isn't asked twice this run",
            await eventually(10) { session.title == "Mutual TLS" } && session.dialogs.isEmpty, "\(session.title) \(session.dialogs.count)")
    }

    /// The camera and the microphone: asked per origin, the answer kept
    /// for the run. WebKit's mock capture devices stand in for the Mac's
    /// (`mockCaptureDevicesEnabled`, set on this page's preferences only):
    /// the permission decision is the real one, no real device is opened.
    private func browserMediaChecks(session: BrowserSession, server: E2EEchoServer) async {
        let preferences = session.webView.configuration.preferences
        let mockable = preferences.responds(to: NSSelectorFromString("_setMockCaptureDevicesEnabled:"))
        // Left on: the page is closed right after these checks.
        if mockable { preferences.setValue(true, forKey: "mockCaptureDevicesEnabled") }
        check("WebKit's mock capture devices stand in for the camera and microphone", mockable)
        // WebKit asks for a device only for a page it counts as visible, and
        // a page whose window other windows cover is hidden to it: the run's
        // window is rarely in front. Counted visible here, as a person's is.
        let webView = session.webView
        func detectOcclusion(_ on: Bool) {
            // A BOOL argument: called through its implementation, not `perform` (objects only) or KVC (no such key).
            let selector = NSSelectorFromString("_setWindowOcclusionDetectionEnabled:")
            guard webView.responds(to: selector) else { return }
            typealias Setter = @convention(c) (AnyObject, Selector, Bool) -> Void
            unsafeBitCast(webView.method(for: selector), to: Setter.self)(webView, selector, on)
        }
        detectOcclusion(false)
        defer { detectOcclusion(true) }
        func visibility() async -> String {
            await withCheckedContinuation { (done: CheckedContinuation<String, Never>) in
                webView.evaluateJavaScript("document.visibilityState") { value, _ in MainActor.assumeIsolated { done.resume(returning: (value as? String) ?? "unread") } }
            }
        }
        session.load(URL(string: "\(server.baseURL)/basics.html")!)
        guard await eventually(5, { session.title == "Basics" && !session.isLoading }) else { return check("the basics page again", false) }
        // Answers are kept per site and profile now (daily driver): this run's file, forgotten around the checks.
        BrowserSitePermissionStore.shared.forget(site: server.baseURL, profile: session.profile)
        defer { BrowserSitePermissionStore.shared.forget(site: server.baseURL, profile: session.profile) }
        func ask(_ constraints: String) {
            let call =
                "navigator.mediaDevices.getUserMedia(\(constraints)).then(s => { s.getTracks().forEach(t => t.stop()); document.title = 'M:ok' }, e => { document.title = 'M:' + e.name })"
            session.webView.evaluateJavaScript("document.title = 'asking'; setTimeout(() => { \(call) }, 0); 0", completionHandler: nil)
        }
        func asked(_ device: BrowserMediaRequest.Device) async -> BrowserSession.PendingDialog? {
            let found = await eventually(5) {
                if case .media(let request) = session.dialogs.first?.dialog.kind { return request.device == device && request.origin == server.baseURL }
                return false
            }
            return found ? session.dialogs.first : nil
        }

        // The camera: refused, then not asked again this run. Asked by the
        // page, not an agent's step (`agentActing` refuses those).
        let actingBefore = session.agentActing()
        // Nor its band, lingering after an agent's last call: a page an agent drives is refused any permission.
        check(
            "no agent's step holds the page before it asks for the camera", await eventually(10) { !session.agentActing() && session.driving == nil },
            "acting before the wait \(actingBefore), driving \(String(describing: session.driving))")
        // WebKit hears of the window's state on its own time: visible first.
        // Occlusion detection off changes nothing until WebKit looks at the
        // view's state again: a page already counted hidden stays so, so the
        // view is hidden and shown once — its state read again, occlusion left out.
        var visible = await visibility()
        for attempt in 0..<50 where visible != "visible" {
            if attempt % 10 == 0 {
                webView.isHidden = true
                webView.isHidden = false
            }
            await pause(0.1)
            visible = await visibility()
        }
        check("the page counts itself visible", visible == "visible", visible)
        ask("{video: true}")
        guard let camera = await asked(.camera) else {
            let view = session.webView
            let state = await withCheckedContinuation { (done: CheckedContinuation<String, Never>) in
                view.evaluateJavaScript("[document.visibilityState, document.hasFocus(), String(!!navigator.mediaDevices), window.isSecureContext].join(',')") { value, error in
                    MainActor.assumeIsolated { done.resume(returning: (value as? String) ?? "\(error.map { "\($0)" } ?? "nil")") }
                }
            }
            return check(
                "a page's camera request asks, naming the origin", false,
                "\(session.title) \(session.dialogs.first?.dialog as Any); refused \(session.permissionRefusal ?? "no"), driving \(String(describing: session.driving)), camera \(session.decision(.camera, site: server.baseURL)); page \(state); in a window \(view.window != nil), hidden \(view.isHiddenOrHasHiddenAncestor), visible \(view.visibleRect.size), mock \(preferences.value(forKey: "mockCaptureDevicesEnabled") as Any)"
            )
        }
        check("a page's camera request asks, naming the origin", true)
        session.answer(camera.id, .cancel)
        check("…Don't Allow refuses it", await eventually(5) { session.title == "M:NotAllowedError" }, session.title)
        ask("{video: true}")
        check(
            "…kept for the site, asking again isn't asked twice",
            await eventually(5) { session.title == "M:NotAllowedError" } && session.dialogs.isEmpty, session.title)

        // The microphone: allowed, the page gets its (mock) stream; kept.
        ask("{audio: true}")
        guard let microphone = await asked(.microphone) else {
            return check("a page's microphone request asks, naming the origin", false, "\(session.title) \(session.dialogs.first?.dialog as Any)")
        }
        check("a page's microphone request asks, naming the origin", true)
        session.answer(microphone.id, .ok)
        check("…Allow gives the page its stream", await eventually(5) { session.title == "M:ok" }, session.title)
        ask("{audio: true}")
        check("…and allowed, it is kept and not asked again", await eventually(5) { session.title == "M:ok" } && session.dialogs.isEmpty, session.title)
    }

    /// The scenario's self-signed certificate for 127.0.0.1 (made with
    /// `openssl req -x509 … -subj /CN=localhost`), imported in memory only:
    /// the keychain is never touched.
    static func selfSignedIdentity() -> SecIdentity? {
        guard let data = Data(base64Encoded: selfSignedP12, options: .ignoreUnknownCharacters) else { return nil }
        let options: [String: Any] = [kSecImportExportPassphrase as String: "overterm-e2e", kSecImportToMemoryOnly as String: true]
        var items: CFArray?
        guard SecPKCS12Import(data as CFData, options as CFDictionary, &items) == errSecSuccess,
            let first = (items as? [[String: Any]])?.first, let identity = first[kSecImportItemIdentity as String]
        else { return nil }
        return (identity as! SecIdentity)
    }

    private static let selfSignedP12 = """
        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
        """
}
#endif
