import Foundation

/// Stage 9's tools (`BrowserAgentTools`): wait, scroll, hover, keys,
/// select, dialogs, cookies and storage — each on its own tab's pages
/// only (the pane's path and token), each on a host the agent may use
/// (`AgentHostGate`), every write asked (`BrowserStorageGate`).
extension BrowserMCP {
    /// What `call` hands a Stage 9 tool: the browser and its checks.
    struct AgentCall {
        let browser: AgentBrowser
        let hosts: [String]
        let gate: AgentHostGate
        let onAllowedHost: @MainActor (String) async throws -> Void
        let settled: @MainActor (@MainActor () async throws -> Void) async throws -> [String: Any]
    }

    /// A Stage 9 tool's answer; nil for a name that isn't one.
    static func agentTool(_ name: String, _ arguments: [String: Any], _ call: AgentCall) async throws -> [String: Any]? {
        let browser = call.browser
        func string(_ key: String) throws -> String {
            guard let value = arguments[key] as? String, !value.isEmpty else { throw ToolError(message: "\(name) needs “\(key)”.") }
            return value
        }
        switch name {
        case "browser_wait":
            return try await wait(arguments, call)
        case "browser_scroll":
            let checked = try BrowserAgentTools.scrollArguments(arguments)
            try await call.onAllowedHost("scroll the page")
            if let ref = checked["ref"] as? String, !ref.isEmpty { await markTarget(ref, browser, ring: false) }
            var place: BrowserAgentTools.ScrollPlace?
            let snapshot = try await call.settled { place = try await browser.scroll(checked) }
            return prefixed(place?.described, snapshot)
        case "browser_hover":
            let ref = try string("ref")
            try await call.onAllowedHost("move the pointer over the page")
            await markTarget(ref, browser, ring: false)
            return try await call.settled { try await browser.hover(ref: ref) }
        case "browser_press":
            let typed = try string("key")
            guard let key = BrowserAgentTools.key(typed) else {
                throw ToolError(message: "Not a key: “\(typed)”. Give one key as KeyboardEvent.key names it — Enter, Escape, Tab, ArrowDown, a — with + for modifiers (Control+a).")
            }
            let ref = (arguments["ref"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            try await call.onAllowedHost("press a key in the page")
            if let ref { await markTarget(ref, browser) }
            var did = ""
            let snapshot = try await call.settled { did = try await browser.pressKey(key, ref: ref) }
            return prefixed("Pressed \(typed)\(did.isEmpty ? "" : " (\(did))").", snapshot)
        case "browser_select":
            let ref = try string("ref")
            let values = (arguments["values"] as? [String]) ?? (arguments["value"] as? String).map { [$0] } ?? []
            guard !values.isEmpty else { throw ToolError(message: "browser_select needs “values”: the options' values or labels.") }
            try await call.onAllowedHost("choose an option on the page")
            await markTarget(ref, browser)
            var chosen: [String] = []
            let snapshot = try await call.settled { chosen = try await browser.select(ref: ref, values: values) }
            return prefixed("Chose " + chosen.map { "“\($0)”" }.joined(separator: ", ") + ".", snapshot)
        case "browser_dialog":
            guard let dialog = browser.pendingDialog else {
                return textResult("No dialog is open on the page.")
            }
            guard let accept = arguments["accept"] as? Bool else { return textResult(dialog.described) }
            try await call.onAllowedHost("answer the page's dialog")
            let text = arguments["text"] as? String
            let snapshot = try await call.settled { try browser.answerDialog(accept: accept, text: text) }
            return prefixed("Answered the \(dialog.kind.rawValue) with \(accept ? "OK" : "Cancel").", snapshot)
        case "browser_cookies":
            try await call.onAllowedHost("read the page's cookies")
            guard let url = browser.currentURL, url.host != nil else { return textResult("The page has no host: no cookies go with it.") }
            let shown = call.gate.allows(url, list: call.hosts) ? url.absoluteString : AgentHosts.shown(url)
            return textResult(BrowserAgentTools.cookiesText(await browser.cookies(), page: shown))
        case "browser_network_request":
            return textResult(try await networkRequest(arguments, call))
        case "browser_storage":
            return textResult(try await storage(arguments, call))
        case "browser_storage_set":
            guard let kind = (arguments["kind"] as? String).flatMap(BrowserAgentTools.StorageKind.init(rawValue:)) else {
                throw ToolError(message: "browser_storage_set needs “kind”: local or session.")
            }
            let key = try string("key")
            let remove = arguments["remove"] as? Bool ?? false
            let value = remove ? nil : arguments["value"] as? String
            guard remove || value != nil else { throw ToolError(message: "browser_storage_set needs “value”, or remove: true.") }
            try await call.onAllowedHost("change what the page stores")
            guard let origin = BrowserAgentTools.origin(of: browser.currentURL) else {
                throw ToolError.result(message: "The page has no web origin: it has no storage to change.")
            }
            try await BrowserStorageGate.shared.checkWrite(origin, kind: kind, key: key, value: value, production: browser.isProductionPinned)
            try await browser.setStorage(kind, key: key, value: value)
            return textResult(value == nil ? "Removed “\(key)” from \(kind.name) on \(origin)." : "Set “\(key)” in \(kind.name) on \(origin).")
        default:
            return nil
        }
    }

    /// `line` above a result's text.
    private static func prefixed(_ line: String?, _ result: [String: Any]) -> [String: Any] {
        guard let line, var content = result["content"] as? [[String: Any]], let text = content.first?["text"] as? String else { return result }
        content[0]["text"] = line + "\n\n" + text
        var result = result
        result["content"] = content
        return result
    }

    /// `browser_wait`: polls the page until what was asked holds, the
    /// page opens a dialog, or the bounded timeout passes.
    private static func wait(_ arguments: [String: Any], _ call: AgentCall) async throws -> [String: Any] {
        let browser = call.browser
        let selector = (arguments["selector"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        let text = (arguments["text"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        let url = (arguments["url"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        let load = arguments["load"] as? Bool ?? false
        let idle = arguments["network_idle"] as? Bool ?? false
        let gone = arguments["gone"] as? Bool ?? false
        guard selector != nil || text != nil || url != nil || load || idle else {
            throw ToolError(message: "browser_wait needs something to wait for: selector, text, url, load or network_idle.")
        }
        let timeout = BrowserAgentTools.waitTimeout(arguments["timeout"])
        try await call.onAllowedHost("wait on the page")
        let deadline = Date().addingTimeInterval(timeout)
        if let dialog = browser.pendingDialog { return textResult(dialog.described) }
        if load {
            do {
                try await browser.waitForLoad(timeout: timeout)
            } catch {
                if let dialog = browser.pendingDialog { return textResult(dialog.described) }
                return errorResult("The page didn't finish loading within \(Int(timeout)) s.")
            }
        }
        var quietSince: Date?
        var last = BrowserAgentTools.Probe(selector: false, text: false, url: "")
        while true {
            if let dialog = browser.pendingDialog { return textResult(dialog.described) }
            var met = true
            if selector != nil || text != nil {
                do {
                    last = try await browser.probe(selector: selector, text: text)
                } catch {
                    if let dialog = browser.pendingDialog { return textResult(dialog.described) }
                    if case BrowserError.script(let message) = error, message.hasPrefix(BrowserAgentTools.badSelector) { throw ToolError(message: message) }
                    // A page between two loads answers nothing: looked at again.
                    last = BrowserAgentTools.Probe(selector: false, text: false, url: last.url)
                }
                if selector != nil { met = met && (last.selector != gone) }
                if text != nil { met = met && (last.text != gone) }
            }
            if let url { met = met && (browser.currentURL?.absoluteString.contains(url) ?? false) }
            if idle {
                if let inFlight = browser.requestsInFlight {
                    if inFlight == 0 {
                        quietSince = quietSince ?? Date()
                        met = met && Date().timeIntervalSince(quietSince!) >= BrowserAgentTools.networkQuiet
                    } else {
                        quietSince = nil
                        met = false
                    }
                }
            }
            if met { break }
            if Date() >= deadline {
                var missing: [String] = []
                if let selector { missing.append("selector “\(selector)” \(gone ? "still there" : "not found")") }
                if let text { missing.append("text “\(text)” \(gone ? "still there" : "not found")") }
                if let url { missing.append("the address doesn't contain “\(url)”") }
                if idle { missing.append("requests still in flight") }
                return errorResult("Waited \(Int(timeout)) s: " + missing.joined(separator: "; ") + ". The page is as browser_snapshot shows it.")
            }
            try await Task.sleep(nanoseconds: UInt64(BrowserAgentTools.waitPoll * 1_000_000_000))
        }
        try await call.onAllowedHost("read the page")
        if idle, browser.requestsInFlight == nil {
            return prefixed(
                "The network log isn't kept on this macOS, so idle couldn't be checked.",
                textResult(await withoutCookieValues(try await browser.snapshot(), browser)))
        }
        return textResult(await withoutCookieValues(try await browser.snapshot(), browser))
    }

    /// `browser_storage`: keys freely; values asked once an origin (every
    /// time on production), then masked.
    private static func storage(_ arguments: [String: Any], _ call: AgentCall) async throws -> String {
        let browser = call.browser
        try await call.onAllowedHost("read what the page stores")
        guard let origin = BrowserAgentTools.origin(of: browser.currentURL) else { return "The page has no web origin: nothing is stored for it." }
        let kinds: [BrowserAgentTools.StorageKind]
        if let named = arguments["kind"] as? String, !named.isEmpty {
            guard let kind = BrowserAgentTools.StorageKind(rawValue: named) else { throw ToolError(message: "browser_storage's kind is local or session.") }
            kinds = [kind]
        } else {
            kinds = BrowserAgentTools.StorageKind.allCases
        }
        let values = arguments["values"] as? Bool ?? false
        if values {
            try await BrowserStorageGate.shared.checkRead(origin, doing: "read its stored values", production: browser.isProductionPinned)
        }
        let read = try await browser.storage(values: values).filter { kinds.contains($0.kind) }
        let key = (arguments["key"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        let text = BrowserAgentTools.storageText(read, origin: origin, valuesRead: values, only: key)
        // A cookie's value stored again in storage stays a cookie's.
        return values ? BrowserAgentTools.masking(text, values: await browser.cookieValues()).text : text
    }

    /// Text a page's script gave, without a cookie value in it: no tool
    /// hands one to an agent.
    static func withoutCookieValues(_ text: String, _ browser: AgentBrowser) async -> String {
        guard browser.currentURL?.host != nil else { return text }
        return BrowserAgentTools.masking(text, values: await browser.cookieValues()).text
    }

    /// An evaluate's value as the agent reads it: cookie values masked,
    /// stored values too unless the origin's were allowed — whatever way
    /// the script reached them.
    static func evaluatedValue(_ value: String, _ browser: AgentBrowser, origin: String?) async -> String {
        guard let origin else { return value }
        var hidden = await browser.cookieValues()
        if let stored = try? await browser.storage(values: true) {
            // Allowed: what browser_storage would show — a secret-named key's value stays masked.
            let allowed = BrowserStorageGate.shared.mayRead(origin, production: browser.isProductionPinned)
            for item in stored.flatMap(\.items) where !allowed || BrowserAgentTools.isSecretKey(item.key) {
                if let value = item.value { hidden.append(value) }
            }
        }
        let (text, count) = BrowserAgentTools.masking(value, values: hidden)
        return count == 0 ? value : text + BrowserAgentTools.maskedNote(count)
    }
}

extension AgentBrowser {
    package var pendingDialog: BrowserAgentTools.Dialog? { nil }
    package func answerDialog(accept: Bool, text: String?) throws { throw BrowserError.script("No dialog is open on the page.") }
    package func scroll(_ arguments: [String: Any]) async throws -> BrowserAgentTools.ScrollPlace { throw BrowserError.script("Scrolling isn't available here.") }
    package func hover(ref: String) async throws { throw BrowserError.script("Hover isn't available here.") }
    package func pressKey(_ key: BrowserAgentTools.Key, ref: String?) async throws -> String { throw BrowserError.script("Keys aren't available here.") }
    package func select(ref: String, values: [String]) async throws -> [String] { throw BrowserError.script("Select isn't available here.") }
    package func probe(selector: String?, text: String?) async throws -> BrowserAgentTools.Probe { throw BrowserError.script("Waiting isn't available here.") }
    package var requestsInFlight: Int? { nil }
    package func cookies() async -> [BrowserAgentTools.Cookie] { [] }
    package func cookieValues() async -> [String] { [] }
    package func storage(values: Bool) async throws -> [BrowserAgentTools.Storage] { [] }
    package func setStorage(_ kind: BrowserAgentTools.StorageKind, key: String, value: String?) async throws {
        throw BrowserError.script("Storage isn't available here.")
    }
}
