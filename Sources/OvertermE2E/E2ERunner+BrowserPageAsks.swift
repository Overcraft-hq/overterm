#if E2E
import AppKit
import WebKit

/// BROW-G1: what a page asks of the person — `prompt()`, a sign-in, a file
/// to pick, where a download goes — reaches Overterm. The sheets are
/// answered by the session's stand-ins (no synthetic input); the pages are
/// the echo server's on 127.0.0.1, so nothing leaves the machine.
extension E2ERunner {
    func browserPageAsksChecks() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        server.serve(
            "/files.html", type: "text/html",
            body: Data("<html><body><input type=\"file\" id=\"f\" multiple></body></html>".utf8))
        var prompts: [String] = []
        var signIns: [String] = []
        var picks: [Bool] = []
        BrowserSession.promptStandIn = { message, given in
            prompts.append(message + "|" + (given ?? ""))
            return "Ada"
        }
        BrowserSession.signInStandIn = { site in
            signIns.append(site)
            return ("ada", "lovelace")
        }
        let picked = scratch.appendingPathComponent("picked.txt")
        try? "picked".write(to: picked, atomically: true, encoding: .utf8)
        BrowserSession.filesStandIn = { multiple, _ in
            picks.append(multiple)
            return [picked]
        }
        let saved = scratch.appendingPathComponent("saved-report.csv")
        try? FileManager.default.removeItem(at: saved)
        var offered: [String] = []
        BrowserSession.downloadStandIn = { name in
            offered.append(name)
            return saved
        }
        defer {
            BrowserSession.promptStandIn = nil
            BrowserSession.signInStandIn = nil
            BrowserSession.filesStandIn = nil
            BrowserSession.downloadStandIn = nil
        }

        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        app.openInBrowser(URL(string: server.baseURL + "/files.html")!, for: tab)
        guard let session = app.browserWorkspaces[tab.id]?.active else { return check("the tab has a browser", false) }
        check("the page loads", await eventually(5) { session.url?.path == "/files.html" && !session.isLoading })

        // prompt(): asked, its default text with it; the answer is the page's.
        let answer = (try? await session.evaluate("prompt('Your name?', 'nobody')")) ?? "-"
        check("prompt() is asked, and its answer reaches the page", answer == "Ada" && prompts == ["Your name?|nobody"], "\(answer) \(prompts)")
        check("…and the console says what it asked", session.console.contains { $0.message == "prompt: Your name?" })

        // <input type=file>: the picker, its multiple flag; the file reaches the page.
        _ = try? await session.evaluate("document.getElementById('f').click(); 1")
        let files = await eventually(5) {
            picks == [true]
        }
        var count = "0"
        for _ in 0..<30 {
            count = (try? await session.evaluate("String(document.getElementById('f').files.length)")) ?? "0"
            if count == "1" { break }
            await pause(0.1)
        }
        check("a file input opens the picker, and the file picked reaches the page", files && count == "1", "\(picks) \(count)")

        // HTTP Basic: asked for the site, signed in.
        session.load(URL(string: server.baseURL + "/basic-auth")!)
        var body = ""
        for _ in 0..<50 {
            body = (try? await session.evaluate("document.body ? document.body.innerText : ''")) ?? ""
            if body.contains("signed in") { break }
            await pause(0.1)
        }
        check(
            "a server's sign-in is asked, naming the site, and signs in", body.contains("signed in") && signIns == ["127.0.0.1:\(server.port)"],
            "\(body) \(signIns)")

        // An attachment: saved where the person said, not shown.
        session.load(URL(string: server.baseURL + "/attachment/report.csv")!)
        let downloaded = await eventually(10) { session.lastDownload == saved }
        let text = (try? String(contentsOf: saved, encoding: .utf8)) ?? ""
        check(
            "an attachment is saved where asked, under the server's name", downloaded && offered == ["report.csv"] && text.contains("1,Ada"),
            "\(offered) \(text)")
    }
}
#endif
