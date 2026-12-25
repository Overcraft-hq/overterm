#if E2E
import AppKit

/// Stage 6, the network log: a page of the echo server's (127.0.0.1, the
/// scenario's own) that loads a stylesheet, fetches a 404 and a 500, and
/// POSTs with an Authorization header, a token in its address and a
/// password in its body. Its requests are in the page's log and the
/// Network tab, the failed ones counted on the strip, the POST's body in
/// its detail; Copy as cURL masks the credentials unless the question is
/// answered; `browser_network` lists them with nothing secret in it.
extension E2ERunner {
    func browserNetworkChecks(workspace: BrowserWorkspace, tool: (String, [String: Any]) async -> String) async {
        guard let browser = app.browser else { return check("a browser", false) }
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let bearer = "net-bearer-value-7731"
        let queryToken = "net-query-token-4410"
        let password = "net-password-value-9902"
        let page = """
            <html><head><title>Net</title><link rel="stylesheet" href="/net.css"></head><body><h1>Network</h1><script>
            fetch('/status/404'); fetch('/status/500');
            fetch('/echo?access_token=\(queryToken)', {method: 'POST', headers: {'Authorization': 'Bearer \(bearer)', 'Content-Type': 'application/json'},
              body: JSON.stringify({name: 'Ada', password: '\(password)'})});
            </script></body></html>
            """
        server.serve("/net.html", type: "text/html", body: Data(page.utf8))
        server.serve("/net.css", type: "text/css", body: Data("h1 { color: teal }".utf8))
        let shownBefore = workspace.activeIndex
        workspace.newPage(URL(string: "\(server.baseURL)/net.html"))
        guard let session = workspace.active else { return check("a page for the network log", false) }
        defer {
            browser.showConsoleArea(nil)
            if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
            if workspace.pages.indices.contains(shownBefore) { workspace.select(shownBefore) }
        }
        check("the network log is there on this macOS (WebKit's resource-load delegate)", session.network.isAvailable)
        func request(_ path: String, _ method: String = "GET") -> BrowserNetworkLog.Request? {
            session.network.log.requests.first { $0.url.path == path && $0.method == method && $0.isFinished }
        }
        check(
            "the page's document, stylesheet, fetches, 404, 500 and POST are in its log",
            await eventually(8) {
                request("/net.html")?.kind == .document && request("/net.css")?.kind == .stylesheet && request("/status/404")?.status == 404
                    && request("/status/500")?.status == 500 && request("/echo", "POST")?.kind == .fetch
            }, session.network.log.requests.map { "\($0.method) \($0.url.path) \($0.status ?? -1) \($0.kind)" }.joined(separator: ", "))
        guard let post = request("/echo", "POST") else { return }
        check(
            "…the POST with its headers and its body",
            post.requestHeader("Authorization") == "Bearer \(bearer)" && String(decoding: post.body ?? Data(), as: UTF8.self).contains(password),
            "\(post.requestHeaders) \(post.bodySize)")

        browser.showConsoleArea(.network)
        let failed = session.network.log.failedCount
        check(
            "the failed requests are counted on the strip", failed >= 2 && browser.networkButtonTitle.contains("\(failed) failed"),
            "\(failed): \(browser.networkButtonTitle)")
        let panel = browser.networkPanel
        check("the Network tab lists them", await eventually(3) { panel.rows.contains { $0.id == post.id } && !panel.isHidden }, "\(panel.rows.count) rows")
        check(
            "…each row's status and type drawn",
            await eventually(3) {
                let drawn = Self.accessibilityElementTexts(panel)
                return drawn.contains("404") && drawn.contains("500") && drawn.contains("stylesheet")
            }, "\(Self.accessibilityElementTexts(panel).prefix(40))")
        panel.select(id: post.id)
        check(
            "the POST's detail shows its body and headers whole, to the person",
            panel.detailText.contains(password) && panel.detailText.contains("Authorization: Bearer \(bearer)"), String(panel.detailText.prefix(400)))
        panel.setFilter(BrowserNetworkFilter(failedOnly: true))
        check("the Failed chip keeps the failed ones", !panel.rows.isEmpty && panel.rows.allSatisfy(\.isFailed), "\(panel.rows.map(\.status))")
        panel.setFilter(BrowserNetworkFilter(text: "status/5"))
        check("the filter keeps what says it", panel.rows.map(\.url.path) == ["/status/500"], "\(panel.rows.map(\.url.path))")
        panel.setFilter(BrowserNetworkFilter())

        let secrets = [bearer, queryToken, password]
        panel.copyCurl(post, withCredentials: false)
        let plain = ImagePaste.pasteboard.string(forType: .string) ?? ""
        check(
            "Copy as cURL masks the credentials",
            plain.hasPrefix("curl ") && plain.contains("-X 'POST'") && plain.contains("Authorization: ••••••") && !secrets.contains { plain.contains($0) },
            plain)
        let ask = BrowserNetworkPanel.confirmCredentials
        defer { BrowserNetworkPanel.confirmCredentials = ask }
        var asked = 0
        BrowserNetworkPanel.confirmCredentials = { _ in
            asked += 1
            return false
        }
        check("Copy with Credentials asks, and declined copies nothing", !panel.copyCurl(post, withCredentials: true) && asked == 1)
        check("…the clipboard as it was", ImagePaste.pasteboard.string(forType: .string) == plain)
        BrowserNetworkPanel.confirmCredentials = { _ in true }
        panel.copyCurl(post, withCredentials: true)
        let whole = ImagePaste.pasteboard.string(forType: .string) ?? ""
        check("…allowed, the command carries them", secrets.allSatisfy { whole.contains($0) }, whole)

        let list = await tool("browser_network", [:])
        check(
            "browser_network lists the requests, failed first",
            list.contains("Failed (") && list.contains("GET 404") && list.contains("GET 500") && list.contains("POST 200 fetch")
                && list.range(of: "GET 404")!.lowerBound < list.range(of: "POST 200")!.lowerBound, list)
        let detail = await tool("browser_network", ["id": post.id])
        check("…one request's headers by its id, masked", detail.contains("Authorization: ••••••") && detail.contains("(not included)"), detail)
        check(
            "…and no credential or body in either", !(secrets + ["Ada"]).contains { list.contains($0) || detail.contains($0) }, list + "\n" + detail)

        // One request's body: asked once for its host, then masked.
        let bodyAsk = BrowserBodyGate.shared.ask
        var bodyAsked: [WriteConfirmation] = []
        BrowserBodyGate.shared.reset()
        BrowserBodyGate.shared.ask = { question in
            bodyAsked.append(question)
            return ""
        }
        defer {
            BrowserBodyGate.shared.ask = bodyAsk
            BrowserBodyGate.shared.reset()
        }
        let headersOnly = await tool("browser_network_request", ["id": post.id, "body": false])
        check(
            "browser_network_request with body: false gives the headers masked, nothing asked",
            bodyAsked.isEmpty && headersOnly.contains("Authorization: ••••••") && !(secrets + ["Ada"]).contains { headersOnly.contains($0) }, headersOnly)
        let withBody = await tool("browser_network_request", ["id": post.id])
        check(
            "…its body asked once for the host, then given with the password masked",
            bodyAsked.count == 1 && bodyAsked.first?.scope == "127.0.0.1:\(server.port)" && withBody.contains(#""name":"Ada""#)
                && withBody.contains(#""password":"••••••""#) && !secrets.contains { withBody.contains($0) }, "\(bodyAsked.count): \(withBody)")
        let again = await tool("browser_network_request", ["id": post.id])
        check("…not asked again for that host this run", bodyAsked.count == 1 && again.contains(#""name":"Ada""#), again)
        check("…and says response bodies aren't recorded", withBody.contains(BrowserNetworkText.responseBodyLine), withBody)
    }

    /// The fallback where WebKit's resource-load delegate is missing, forced
    /// (`BrowserNetworkRecorder.prefersDelegate` off for one new page): the
    /// same page's requests recorded by the scripts — the `fetch`es and an
    /// `XMLHttpRequest` POST whole, the document and the stylesheet by
    /// resource timing — failed first and masked as the delegate's are.
    func browserNetworkScriptChecks(workspace: BrowserWorkspace, tool: (String, [String: Any]) async -> String) async {
        guard let browser = app.browser else { return check("a browser", false) }
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let bearer = "script-bearer-value-5521"
        let queryToken = "script-query-token-8830"
        let password = "script-password-value-1174"
        let page = """
            <html><head><title>Net by script</title><link rel="stylesheet" href="/net.css"></head><body><h1>Network</h1><script>
            fetch('/status/404'); fetch('/status/500');
            const xhr = new XMLHttpRequest();
            xhr.open('POST', '/echo?access_token=\(queryToken)');
            xhr.setRequestHeader('Authorization', 'Bearer \(bearer)');
            xhr.setRequestHeader('Content-Type', 'application/json');
            xhr.send(JSON.stringify({name: 'Ada', password: '\(password)'}));
            </script></body></html>
            """
        server.serve("/script.html", type: "text/html", body: Data(page.utf8))
        server.serve("/net.css", type: "text/css", body: Data("h1 { color: teal }".utf8))
        let shownBefore = workspace.activeIndex
        BrowserNetworkRecorder.prefersDelegate = false
        workspace.newPage(URL(string: "\(server.baseURL)/script.html"))
        BrowserNetworkRecorder.prefersDelegate = true
        guard let session = workspace.active else { return check("a page for the script's network log", false) }
        defer {
            browser.showConsoleArea(nil)
            if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
            if workspace.pages.indices.contains(shownBefore) { workspace.select(shownBefore) }
        }
        check("without the delegate, the page records by script", session.network.isAvailable && session.network.source == .script)
        func request(_ path: String, _ method: String = "GET") -> BrowserNetworkLog.Request? {
            session.network.log.requests.first { $0.url.path == path && $0.method == method && $0.isFinished }
        }
        check(
            "the script's log has the document, the stylesheet, the 404, the 500 and the POST",
            await eventually(8) {
                request("/script.html")?.kind == .document && request("/script.html")?.mainFrame == true && request("/net.css")?.kind == .stylesheet
                    && request("/status/404")?.status == 404 && request("/status/500")?.status == 500 && request("/echo", "POST")?.kind == .xhr
                    && request("/echo", "POST")?.status == 200
            }, session.network.log.requests.map { "\($0.method) \($0.url.path) \($0.status ?? -1) \($0.kind)" }.joined(separator: ", "))
        guard let post = request("/echo", "POST") else { return }
        check(
            "…the XMLHttpRequest's POST with the headers the page set and its body",
            post.requestHeader("Authorization") == "Bearer \(bearer)" && String(decoding: post.body ?? Data(), as: UTF8.self).contains(password)
                && post.url.query?.contains(queryToken) == true,
            "\(post.requestHeaders) \(post.bodySize)")
        let failed = session.network.log.failedCount
        browser.showConsoleArea(.network)
        check(
            "…its failed requests counted on the strip", failed >= 2 && browser.networkButtonTitle.contains("\(failed) failed"),
            "\(failed): \(browser.networkButtonTitle)")
        let panel = browser.networkPanel
        check(
            "the Network tab says the log is by script", await eventually(3) { panel.summaryText.contains("by script") && panel.rows.contains { $0.id == post.id } },
            panel.summaryText)
        let secrets = [bearer, queryToken, password]
        panel.copyCurl(post, withCredentials: false)
        let plain = ImagePaste.pasteboard.string(forType: .string) ?? ""
        check(
            "…Copy as cURL masks its credentials as the delegate's",
            plain.contains("-X 'POST'") && plain.contains("Authorization: ••••••") && !secrets.contains { plain.contains($0) }, plain)
        let list = await tool("browser_network", [:])
        check(
            "browser_network says it is by script and lists failed first",
            list.hasPrefix(BrowserNetworkRecorder.scriptNote) && list.contains("Failed (") && list.contains("POST 200 xhr")
                && (list.range(of: "GET 404").map { $0.lowerBound < list.range(of: "POST 200")!.lowerBound } ?? false), list)
        let detail = await tool("browser_network", ["id": post.id])
        check(
            "…masked, with no credential or body", detail.contains("Authorization: ••••••") && !(secrets + ["Ada"]).contains { list.contains($0) || detail.contains($0) },
            list + "\n" + detail)
    }
}
#endif
