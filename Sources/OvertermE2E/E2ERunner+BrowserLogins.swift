#if E2E
import AppKit
import WebKit

/// Saved passwords (browser daily driver, R3), against a login page of the
/// scenario's own on 127.0.0.1: a submitted login offered on the bar under
/// the address, saved into the run's in-memory store (never a file), not
/// offered again unchanged; the key on the page's form, a pick filling it
/// once unlocked (the run's stand-in for Touch ID); nothing filled or
/// offered while an agent is on the page; and no agent's tool sees it —
/// none listed, its script held once the page is filled, its snapshot
/// saying only that the field is filled. The page's fields are set and
/// sent by its own script, never synthetic input.
extension E2ERunner {
    func browserLoginChecks(tab: Tab, tool: (String, [String: Any]) async -> [String: Any]?) async {
        func text(_ result: [String: Any]?) -> String { ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }
        let secret = "e2e-login-s3cret"
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the login server starts", false, "\(error)") }
        defer { server.stop() }
        server.serve(
            "/login.html", type: "text/html",
            body: Data(
                """
                <html><head><title>Login</title></head><body>
                <form id="f" action="/login.html" onsubmit="event.preventDefault(); document.title = 'Sent'">
                <input id="u" type="text" autocomplete="username"><input id="p" type="password" autocomplete="current-password">
                <button id="go" type="submit">Sign in</button></form>
                </body></html>
                """.utf8))
        guard let workspace = app.browserWorkspaces[tab.id], let browser = app.browser else { return check("the tab has a browser", false) }
        let store = BrowserLogins.shared
        let lock = BrowserLoginLock.shared
        let asks = lock.authenticate
        defer {
            lock.authenticate = asks
            lock.lock()
        }
        check("an isolated run's saved passwords are in memory", store.secrets is BrowserMemoryLoginSecrets)
        app.openInBrowser(URL(string: "\(server.baseURL)/login.html")!, for: tab, newPage: true)
        guard let session = workspace.active, await eventually(5, { session.title == "Login" && !session.isLoading }) else {
            return check("the login page loads", false, "\(workspace.active?.url as Any)")
        }
        let page = BrowserLoginOrigin(url: session.url)!
        func run(_ script: String) { session.webView.evaluateJavaScript("\(script); 0", completionHandler: nil) }

        check("the page's login form is found", await eventually(5) { session.logins.hasForm }, "\(session.logins.hasForm)")
        check("…and the key shows in the address field", await eventually(3) { browser.loginControls.isKeyShown })

        // Sent: the bar asks to save it.
        run("document.getElementById('u').value = 'ada'; document.getElementById('p').value = '\(secret)'; document.getElementById('f').requestSubmit()")
        check("a submitted login is offered to save", await eventually(5) { session.logins.offer != nil && session.title == "Sent" }, session.title)
        check(
            "…on the bar under the address, naming the site",
            await eventually(3) { browser.loginControls.saveQuestion == "Save the password for “ada” for \(page.shown)?" },
            browser.loginControls.saveQuestion ?? "no bar")
        browser.loginControls.saveButton.performClick(nil)
        let saved = store.find(origin: page, username: "ada", profile: session.profile)
        check("Save keeps it, in the run's in-memory store", saved.map { store.password(for: $0) == secret } == true, "\(saved as Any)")
        check("…and the bar comes down", await eventually(3) { browser.loginControls.saveQuestion == nil })
        let onDisk = Self.filesContaining(secret, under: AppEnvironment.supportDirectory)
        check("no file of the run holds the password", onDisk.isEmpty, onDisk.joined(separator: ", "))
        check("…nor a console line", !session.console.contains { $0.message.contains(secret) })

        // The same login sent again: nothing new to save.
        run("document.getElementById('f').requestSubmit()")
        try? await Task.sleep(nanoseconds: 600_000_000)
        check("the same password sent again isn't offered again", session.logins.offer == nil)

        // An agent on the page: no save bar, no fill.
        let acting = session.agentActing
        session.agentActing = { true }
        run("document.getElementById('p').value = 'agent-typed'; document.getElementById('f').requestSubmit()")
        try? await Task.sleep(nanoseconds: 600_000_000)
        check("nothing is offered while an agent is on the page", session.logins.offer == nil && browser.loginControls.saveQuestion == nil)
        check("…nor the key offered", !BrowserLoginPolicy.showsKey(session.loginPolicyPage, hasForm: true))
        if let saved {
            let refused = await session.fillLogin(saved.id, picked: true)
            check("…nor a fill, even picked", { if case .refused = refused { return true } else { return false } }(), "\(refused)")
        }
        session.agentActing = acting

        // Filled from the key: the person unlocks (the run's stand-in), then the fields.
        session.reload()
        guard await eventually(5, { session.title == "Login" && !session.isLoading && session.logins.hasForm }) else {
            return check("the login page loads again", false, session.title)
        }
        let offered = session.offeredLogins
        check("the key offers the site's login", offered.count == 1 && offered.first?.match == .exact, "\(offered.map(\.login.username))")
        lock.lock()
        lock.authenticate = { _ in false }
        if let saved { await browser.loginControls.fill(saved.id) }
        check("not unlocked, nothing is filled", browser.loginControls.lastFill == .locked, "\(browser.loginControls.lastFill as Any)")
        // Nobody touches the keyboard while scenarios run: a Mac left alone
        // past the limit is locked again as soon as it is unlocked.
        let systemIdle = lock.systemIdle
        lock.systemIdle = { 0 }
        defer { lock.systemIdle = systemIdle }
        var asked = 0
        lock.authenticate = { _ in
            asked += 1
            return true
        }
        if let saved { await browser.loginControls.fill(saved.id) }
        check("unlocked, the pick fills the page", browser.loginControls.lastFill == .filled, "\(browser.loginControls.lastFill as Any)")
        let fields = try? await session.webView.evaluateJavaScript("document.getElementById('u').value + '|' + document.getElementById('p').value") as? String
        check("…its name and password in the fields", fields == "ada|\(secret)", "filled: \(fields?.hasPrefix("ada|") == true)")
        if let saved { await browser.loginControls.fill(saved.id) }
        check("…and a second fill doesn't ask again", asked == 1, "\(asked)")

        // Agents see none of it.
        let names = BrowserMCP.tools.compactMap { $0["name"] as? String }
        check("no agent tool reads, lists or fills saved passwords", !names.contains { $0.contains("password") || $0.contains("login") }, names.joined(separator: " "))
        let evaluated = await tool("browser_evaluate", ["script": "document.getElementById('p').value"])
        check(
            "an agent's script is held on the filled page",
            text(evaluated) == BrowserLoginPolicy.refusalAfterFill && !text(evaluated).contains(secret), text(evaluated))
        let snapshot = text(await tool("browser_snapshot", [:]))
        check("…and its snapshot never carries the password", !snapshot.isEmpty && !snapshot.contains(secret), snapshot)

        if let saved { store.delete(saved.id) }
        if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
    }
}
#endif
