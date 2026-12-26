import Foundation

/// What an agent can do with a tab's browser — BrowserSession does it; the
/// tests hand in a fake.
@MainActor
package protocol AgentBrowser: AnyObject {
    func navigate(_ url: URL, timeout: TimeInterval) async throws
    func snapshot() async throws -> String
    func click(ref: String) async throws
    func type(ref: String, text: String, submit: Bool) async throws
    func evaluate(_ script: String) async throws -> String
    /// What shows, as a PNG — masked (`ScreenshotMask`) when `masked`,
    /// with the tab's environment's secret values.
    func screenshot(masked: Bool) async throws -> PageScreenshot
    /// Its terminal tab is pinned to production (the tab's red context
    /// badge): an agent's screenshot is asked first.
    var isProductionPinned: Bool { get }
    func consoleText(onlyErrors: Bool, limit: Int) -> String
    func goBack()
    func reload()
    func waitForLoad(timeout: TimeInterval) async throws
    /// The browser's own tabs: `[index] title — url`, `*` on the one
    /// showing, each address as `showing` gives it (P11: an unlisted host's
    /// without its query).
    func tabsDescription(showing: (URL) -> String) -> String
    /// A tab's address, by its index in `tabsDescription`.
    func url(ofTab index: Int) -> URL?
    func openTab(_ url: URL?, timeout: TimeInterval) async throws
    func selectTab(_ index: Int) throws
    func closeTab(_ index: Int) throws
    /// The address of the page the tools act on now (P11: its host checked
    /// before an agent reads it or acts on it).
    var currentURL: URL? { get }
    /// Held while an agent's call runs, on the page it acts on and the
    /// pages that one opens: a main-frame navigation `allows` says no to is
    /// stopped before it is sent, and kept for `takeBlockedNavigation` — a
    /// click, a form, a script, a redirect. A load the person asked for is
    /// never held. Holds nest: concurrent calls keep it until the last ends.
    func holdAgentGuard(_ allows: @escaping (URL) -> Bool)
    /// One hold ends, `after` seconds from now.
    func releaseAgentGuard(after seconds: TimeInterval)
    /// The navigation the guard stopped last, once.
    func takeBlockedNavigation() -> BlockedNavigation?
    /// Loads a stopped GET once allowed, in the page it came from — still
    /// under the guard while held.
    func follow(_ blocked: BlockedNavigation, timeout: TimeInterval) async throws
    /// A page's network log (`browser_network`): the page at `index` of
    /// `tabsDescription`, or the one the tools act on; nil for none.
    func networkLog(ofTab index: Int?) -> BrowserNetworkReading?

    // Stage 9 (`BrowserAgentTools`): on script and delegates, the page's
    // own events — never the system's input. Defaults say "not here".

    /// The JavaScript dialog the page waits on, if one is open.
    var pendingDialog: BrowserAgentTools.Dialog? { get }
    /// Answers it as its OK or Cancel would; throws when none is open.
    func answerDialog(accept: Bool, text: String?) throws
    /// `BrowserAgentTools.scrollArguments`' checked arguments.
    func scroll(_ arguments: [String: Any]) async throws -> BrowserAgentTools.ScrollPlace
    func hover(ref: String) async throws
    /// What the key did besides its events ("typed", "submitted", …).
    func pressKey(_ key: BrowserAgentTools.Key, ref: String?) async throws -> String
    /// The options chosen, by label.
    func select(ref: String, values: [String]) async throws -> [String]
    /// Whether a selector and a text are on the page now (open shadow roots, same-origin frames).
    func probe(selector: String?, text: String?) async throws -> BrowserAgentTools.Probe
    /// Requests of the page not finished yet; nil where the network log isn't kept.
    var requestsInFlight: Int? { get }
    /// The cookies sent to the page's address (values never in them).
    func cookies() async -> [BrowserAgentTools.Cookie]
    /// Every cookie value of the page's address: what a tool's answer is cleaned of.
    func cookieValues() async -> [String]
    /// The page's origin's localStorage and sessionStorage, values read only when `values`.
    func storage(values: Bool) async throws -> [BrowserAgentTools.Storage]
    /// Sets a key, or removes it for a nil value.
    func setStorage(_ kind: BrowserAgentTools.StorageKind, key: String, value: String?) async throws

    // BROW-N5: what agents did, a page at a time. Defaults record nothing.

    /// The page whose Agent tab records a call's action: the one the tools act on now.
    var agentActionLog: BrowserAgentActionLog? { get }
    /// The element `ref` names, as the action's row says it, with the ring
    /// over it when `ring`; nil when the page didn't say.
    func markAgentTarget(ref: String, ring: Bool) async -> BrowserAgentActions.Target?

    /// BROW-N8: the page showing is kept across tabs — no tool but those
    /// that list, open, pick or close this tab's own pages acts now.
    var showsKeptPage: Bool { get }
}

/// One page's network log as `browser_network` reads it.
package struct BrowserNetworkReading {
    package var log: BrowserNetworkLog
    /// False where WebKit's resource-load delegate is missing.
    package var available: Bool
    package var url: URL?
    /// Recorded by the fallback's scripts, not WebKit's delegate.
    package var byScript: Bool

    package init(log: BrowserNetworkLog, available: Bool, url: URL?, byScript: Bool = false) {
        self.log = log
        self.available = available
        self.byScript = byScript
        self.url = url
    }
}

extension AgentBrowser {
    package func networkLog(ofTab index: Int?) -> BrowserNetworkReading? { nil }
    package var agentActionLog: BrowserAgentActionLog? { nil }
    package func markAgentTarget(ref: String, ring: Bool) async -> BrowserAgentActions.Target? { nil }
    package var showsKeptPage: Bool { false }
}

/// The Model Context Protocol, as Overterm's browser server speaks it:
/// JSON-RPC over HTTP POST (streamable HTTP, answering in JSON; the GET
/// stream carries only `notifications/tools/list_changed`), one server per
/// pane so a call reaches its own tab's browser.
/// Pure of any transport: BrowserBridge carries the bytes.
@MainActor
package enum BrowserMCP {
    package static let protocolVersion = "2025-06-18"
    /// The server's title, as a client shows it (MCP-U8).
    package static let serverTitle = "Overterm"

    /// Where a call says it came from the `overterm` command: `params._meta`'s
    /// `overterm/caller`, `cli` (the command's `CLIBridge.callerKey`).
    package nonisolated static let callerKey = "overterm/caller"

    /// Whether `message` is the `overterm` command's (pure).
    package nonisolated static func isFromCLI(_ message: [String: Any]) -> Bool {
        (((message["params"] as? [String: Any])?["_meta"] as? [String: Any])?[callerKey] as? String) == "cli"
    }

    /// The answer to one JSON-RPC message; nil for a notification. A
    /// pane's call runs with `MCPAsker.pane` set: every confirmation it
    /// asks names that pane's tab and agent — and, for the `overterm`
    /// command's call, says so (`MCPAsker.viaCLI`).
    package static func handle(
        _ message: [String: Any], browser: () -> AgentBrowser?, api: () -> AnyObject? = { nil }, pane: String? = nil, settings: Settings = .shared,
        kubernetes: (any Sendable)? = nil
    ) async -> [String: Any]? {
        guard let pane else { return await answer(message, browser: browser, api: api, pane: nil, settings: settings, kubernetes: kubernetes) }
        return await MCPAsker.$pane.withValue(pane) {
            await MCPAsker.$viaCLI.withValue(isFromCLI(message)) {
                await answer(message, browser: browser, api: api, pane: pane, settings: settings, kubernetes: kubernetes)
            }
        }
    }

    private static func answer(
        _ message: [String: Any], browser: () -> AgentBrowser?, api: () -> AnyObject?, pane: String?, settings: Settings, kubernetes: (any Sendable)?
    ) async -> [String: Any]? {
        let id = message["id"]
        let method = message["method"] as? String ?? ""
        guard let id, !(id is NSNull) else { return nil }
        func reply(_ result: Any) -> [String: Any] { ["jsonrpc": "2.0", "id": id, "result": result] }
        func failure(_ code: Int, _ text: String) -> [String: Any] {
            ["jsonrpc": "2.0", "id": id, "error": ["code": code, "message": text]]
        }
        let params = message["params"] as? [String: Any] ?? [:]
        switch method {
        case "initialize":
            let asked = params["protocolVersion"] as? String
            return reply([
                "protocolVersion": asked ?? protocolVersion,
                // The bridge's GET stream tells a session when its list changes (MCP-N10).
                "capabilities": ["tools": ["listChanged": true]],
                // `title`, the name to show (MCP 2025-06-18): what the server is now. `name` stays
                // overterm-browser — its tools are known by it (MCP-U8).
                "serverInfo": [
                    "name": AgentLaunch.serverName, "title": serverTitle,
                    "version": Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev",
                ],
                "instructions": instructions(in: settings, pane: pane),
            ])
        case "ping":
            return reply([String: Any]())
        case "tools/list":
            let tools = await listedTools(pane: pane, settings: settings, kubernetes: kubernetes)
            // What this pane's agent was given, as of now (MCP-U4): a setting changed after it says so.
            // The overterm command reads the list at every call: it says nothing of an agent's.
            if let pane, !MCPAsker.viaCLI { MCPToolListings.shared.listed(pane: pane) }
            return reply(["tools": tools])
        case "tools/call":
            guard let name = params["name"] as? String else { return failure(-32602, "No tool name.") }
            if let pane, AgentContainerPanes.shared.contains(pane), !AgentContainerTools.allows(name) {
                return reply(errorResult(AgentContainerTools.refusal(name)))
            }
            // Another group's name for the same thing read as this tool's own (MCP-U7).
            let arguments = MCPArgumentAliases.normalized(params["arguments"] as? [String: Any] ?? [:], properties: properties(of: name, in: settings))
            // Every tool's answer leaves through `AgentText` (SEC-N1): one
            // gate, so a tool that forgot `Secrets` hands on nothing more.
            // The pane's call, in its log (MCP-U3): memory only.
            guard let pane else {
                return AgentText.scrubbing(
                    reply: await callTool(name, arguments, reply: reply, failure: failure, browser: browser, api: api, pane: nil, settings: settings, kubernetes: kubernetes))
            }
            let logged = MCPCallLog.shared.begin(pane: pane, tool: name, arguments: arguments, viaCLI: MCPAsker.viaCLI)
            nonisolated(unsafe) let given = arguments
            let answered = AgentText.scrubbing(
                reply: await MCPCallLog.$current.withValue((pane, logged)) {
                    await callTool(name, given, reply: reply, failure: failure, browser: browser, api: api, pane: pane, settings: settings, kubernetes: kubernetes)
                })
            MCPCallLog.shared.end(pane: pane, id: logged, reply: answered)
            return answered
        default:
            return failure(-32601, "Method not found: \(method)")
        }
    }

    /// What `tools/list` answers `pane` now: the bridge compares it with
    /// what a session last read, to tell its agent when it changed
    /// (MCP-N10, `MCPListChanged`).
    package static func listedTools(pane: String?, settings: Settings = .shared, kubernetes: (any Sendable)? = nil) async -> [[String: Any]] {
        var tools = offered(in: settings)
        // Kubernetes' writes while kubernetes.agentWrites names a context —
        // a setting, not the contexts' state now, which changes after the
        // list was read: each call is refused where the context isn't
        // writable for agents.
        for provider in features where provider.enabled(settings) { tools += await provider.listed(settings, kubernetes) }
        // A containerised agent gets the browser's and the API client's alone (`AgentContainerTools`).
        if let pane, AgentContainerPanes.shared.contains(pane) { tools = AgentContainerTools.filtered(tools) }
        // A feature this pane's agent isn't given (`Provider.withheld`).
        let withheld = features.filter { $0.withheld(pane) }
        if !withheld.isEmpty { tools.removeAll { tool in (tool["name"] as? String).map { name in withheld.contains { $0.handles(name) } } ?? false } }
        // Each tool says whether it reads, destroys or reaches outside (MCP-U9): one table for every group.
        return tools.map { MCPToolAnnotations.annotated($0) }
    }

    /// The argument names `name`'s schema lists, of the tools offered now;
    /// none for a tool not offered.
    private static func properties(of name: String, in settings: Settings) -> Set<String> {
        guard let tool = offered(in: settings).first(where: { $0["name"] as? String == name }),
            let properties = (tool["inputSchema"] as? [String: Any])?["properties"] as? [String: Any]
        else { return [] }
        return Set(properties.keys)
    }

    /// One tool's call: a feature's, else the browser's.
    private static func callTool(
        _ name: String, _ arguments: [String: Any], reply: (Any) -> [String: Any], failure: (Int, String) -> [String: Any],
        browser: () -> AgentBrowser?, api: () -> AnyObject?, pane: String?, settings: Settings, kubernetes: (any Sendable)?
    ) async -> [String: Any] {
        if let provider = features.first(where: { $0.handles(name) }) {
            guard provider.enabled(settings) else { return reply(errorResult(provider.unavailable)) }
            // Read by the one call it is handed to, then dropped.
            nonisolated(unsafe) let arguments = arguments
            do {
                // The simulator's acting tools, asked first (AgentToolGate);
                // `disk_trash` asks itself, once its checks say what it is about.
                if !AgentToolGate.asksItself.contains(name) {
                    try await AgentToolGate.shared.check(name, arguments: arguments, pane: pane, settings: settings)
                }
                return reply(try await provider.call(name, arguments, Provider.Context(pane: pane, kubernetes: kubernetes, api: api())))
            } catch let error as ToolError {
                return replying(to: error, reply: reply, failure: failure)
            } catch {
                return reply(errorResult(provider.said(error)))
            }
        }
        // Safari's set_viewport_size or set_emulated_media, or a guess at one:
        // said plainly: no such tool, the person's Device Mode instead (decision 8).
        if BrowserAgentTools.asksForEmulation(name), !tools.contains(where: { $0["name"] as? String == name }) {
            return reply(errorResult(BrowserAgentTools.noEmulation))
        }
        // A name no feature and not the browser has: the call is wrong, not the browser away.
        guard tools.contains(where: { $0["name"] as? String == name }) else { return failure(-32602, "Unknown tool: \(name)") }
        guard settings.browserAgentControl, let browser = browser() else {
            return reply(errorResult(BrowserError.noBrowser.localizedDescription))
        }
        // BROW-N8: a page kept across tabs is no agent's — while it shows,
        // only the tools that list, open, pick or close this tab's own pages run.
        if browser.showsKeptPage, !BrowserKeptPage.allowsWhileShowing(name, arguments: arguments) {
            return reply(errorResult(BrowserKeptPage.agentRefusal))
        }
        // BROW-N5: every browser call an agent makes passes here, so each
        // is a row of its page's Agent tab — the page it began on, else the
        // one it opened. Who asked is read before the call: the pane may close.
        let log = browser.agentActionLog
        let asker = await MCPAsker.actor(ofPane: pane)
        // Browser UX: the page the call is about — an indexed tool's, else
        // the one showing; a locked one never (`agentTarget`) — checked
        // before it runs: held while the person has taken it over, asked
        // first when it asks (`browser.newPageAccess`). Its band shows while
        // the call runs, and on a page the call opens or selects.
        let workspace = browser as? BrowserWorkspace
        let target = workspace?.agentTarget(of: name, arguments: arguments)
        if let refusal = await accessRefusal(target, name: name, arguments: arguments, workspace: workspace, asker: asker, browser: browser) {
            return reply(errorResult(refusal))
        }
        // Its own script in the page's world: that document is never filled.
        if BrowserLoginPolicy.taints(tool: name, arguments: arguments) { (target ?? workspace?.active)?.noteAgentScript() }
        let driving = BrowserDrivingCall(asker: asker)
        if let target { driving.drive(target) }
        workspace?.agentCalls.append(driving)
        let draft = BrowserAgentActions.Draft(ring: settings.browserShowAgentActions)
        nonisolated(unsafe) let given = arguments
        let answer: [String: Any]
        var refused: String?
        // An asked tool's row says how it got through, or that it didn't (AgentToolGate).
        var permission: String?
        var asking = false
        do {
            // A page action asked first, on top of the hosts' guard.
            asking = true
            permission = try await AgentToolGate.shared.check(
                name, arguments: arguments, pane: pane, settings: settings, place: browser.currentURL.map(AgentHosts.shown))?.words
            asking = false
            // Taken over, or the page changed, while the gate asked: held.
            if let target {
                if target.isTakenOver, !BrowserDriving.allowsWhileTakenOver(name) { throw BrowserError.takenOver }
                if target.logins.filled, BrowserLoginPolicy.refusedAfterFill.contains(name) {
                    throw ToolError(message: BrowserLoginPolicy.refusalAfterFill, kind: .result)
                }
                if workspace?.agentTarget(of: name, arguments: arguments) !== target {
                    // Locked meanwhile: said as a call already in the page hears it.
                    throw ToolError(message: target.isKept ? BrowserMove.movedOut : BrowserAccess.pagesChanged, kind: .result)
                }
            }
            let hosts = settings.browserAgentHosts, mask = settings.browserAgentScreenshotMasking
            answer = reply(
                try await driving.run {
                    try await BrowserAgentActions.$draft.withValue(draft) { try await call(name, given, browser, hosts: hosts, maskScreenshots: mask) }
                })
        } catch let error as ToolError {
            // A declined or unanswered question reads as refused below; "not found" stays a failure.
            if asking { permission = error.message == MCPApprovals.timedOutMessage ? "unanswered" : "denied" }
            answer = replying(to: error, reply: reply, failure: failure)
        } catch let error as AgentHostRefused {
            answer = reply(errorResult(error.message))
            refused = error.message
        } catch {
            answer = reply(errorResult(error.localizedDescription))
        }
        let outcome = BrowserAgentActions.outcome(of: answer, refusal: refused, asked: MCPCallLog.current.flatMap { MCPCallLog.shared.outcome(pane: $0.pane, id: $0.id) })
        let action = BrowserAgentActions.describe(tool: name, arguments: arguments, target: draft.target)
        (log ?? browser.agentActionLog)?.recordAgentAction(tool: name, action: action, asker: asker, outcome: outcome, permission: permission)
        workspace?.agentCalls.removeAll { $0 === driving }
        driving.end(action: action)
        // A saved password filled or saved this run is never said to an agent.
        return BrowserLoginSecretsSeen.shared.scrub(json: answer) as? [String: Any] ?? answer
    }

    /// Why an agent's call may not touch `target` now, else nil: the person
    /// has taken it over, or it asks first and the person locked it. The
    /// page is resolved again after the question: another page at that
    /// index is refused, never acted on.
    private static func accessRefusal(
        _ target: BrowserSession?, name: String, arguments: [String: Any], workspace: BrowserWorkspace?, asker: String, browser: AgentBrowser
    ) async -> String? {
        guard let target else { return nil }
        if target.isTakenOver, !BrowserDriving.allowsWhileTakenOver(name) { return BrowserDriving.takenOverRefusal }
        // A saved password filled into it: no agent script reads its fields.
        if target.logins.filled, BrowserLoginPolicy.refusedAfterFill.contains(name) { return BrowserLoginPolicy.refusalAfterFill }
        guard target.needsAgentAsk else { return nil }
        let question = WriteConfirmation(
            title: BrowserAccess.askTitle(), scope: (target.url ?? browser.currentURL).map(AgentHosts.shown), detail: BrowserAccess.askDetail(asker: asker),
            button: "Allow", cancel: "Lock", asker: asker)
        let allowed = ((try? await accessAsk(question)) ?? nil) != nil
        target.needsAgentAsk = false
        guard allowed else {
            workspace?.setKept(target, true)
            return BrowserAccess.lockedAtAsk
        }
        if workspace?.agentTarget(of: name, arguments: arguments) !== target { return BrowserAccess.pagesChanged }
        if target.isTakenOver, !BrowserDriving.allowsWhileTakenOver(name) { return BrowserDriving.takenOverRefusal }
        return nil
    }

    /// BROW-N5: the element a call acts on, read for its row — and ringed
    /// when `ring` and `browser.showAgentActions` say so. Nothing outside
    /// an agent's call.
    static func markTarget(_ ref: String, _ browser: AgentBrowser, ring: Bool = true) async {
        guard let draft = BrowserAgentActions.draft else { return }
        draft.target = await browser.markAgentTarget(ref: ref, ring: ring && draft.ring)
    }

    /// A call that ends without the tool's answer. Two kinds, one rule
    /// (MCP-U6): a call the agent made wrong — a missing or malformed
    /// argument, an unknown tool — is a protocol error (-32602); what the
    /// tool itself decided — the user declined or didn't answer, a setting
    /// refused it, nothing by that name, the server didn't answer — is a
    /// result marked `isError`, its sentence the agent's to read.
    package struct ToolError: Error {
        package enum Kind: Sendable, Equatable {
            /// The call was malformed: a protocol error.
            case arguments
            /// The tool's own answer: an error result.
            case result
        }

        package let message: String
        package let kind: Kind

        package init(message: String, kind: Kind = .arguments) {
            self.message = message
            self.kind = kind
        }

        /// The tool's own answer, read by the agent as a result marked
        /// `isError`: declined, unanswered, refused, not found, failed.
        package static func result(message: String) -> ToolError { ToolError(message: message, kind: .result) }
    }

    /// A `ToolError` as JSON-RPC answers it: a malformed call a protocol
    /// error, the tool's own answer an error result.
    package static func replying(to error: ToolError, reply: (Any) -> [String: Any], failure: (Int, String) -> [String: Any]) -> [String: Any] {
        switch error.kind {
        case .arguments: failure(-32602, error.message)
        case .result: reply(errorResult(error.message))
        }
    }

    private static func call(
        _ name: String, _ arguments: [String: Any], _ browser: AgentBrowser, hosts: [String], maskScreenshots: Bool,
        gate: AgentHostGate = .shared, ask: @MainActor (WriteConfirmation) async throws -> String? = { try await screenshotAsk($0) }
    ) async throws -> [String: Any] {
        func string(_ key: String) throws -> String {
            guard let value = arguments[key] as? String, !value.isEmpty else { throw ToolError(message: "\(name) needs “\(key)”.") }
            return value
        }
        /// An address as the agent reads it in a list: whole on a host it
        /// may use, else without its query, fragment or credentials.
        func shown(_ url: URL) -> String { gate.allows(url, list: hosts) ? url.absoluteString : AgentHosts.shown(url) }
        /// P11: the page's host, before the agent reads it or acts on it.
        func onAllowedHost(_ doing: String) async throws {
            if let url = browser.currentURL { try await gate.check(url, list: hosts, doing: doing) }
        }
        /// `body` with the page's own navigations held to the hosts: one the
        /// agent's step sets off to another host is stopped, then asked;
        /// allowed, a GET is loaded, anything else is the agent's to do again.
        /// Nil when the page is where the step left it; else what the agent reads.
        func holding(_ body: () async throws -> Void) async throws -> String? {
            browser.holdAgentGuard { [weak gate] url in gate?.allows(url, list: hosts) ?? false }
            // Held a moment past the call: a page that sends itself elsewhere
            // just after (a handler that awaits first) is stopped too.
            defer { browser.releaseAgentGuard(after: AgentHosts.guardTail) }
            try await body()
            // Stopped, asked, followed — still held, so where it goes from
            // there (a redirect to a third host) is stopped and asked too.
            for _ in 0..<3 {
                guard let blocked = browser.takeBlockedNavigation() else { return nil }
                try await gate.check(blocked.url, list: hosts, doing: "follow the page where its step sent it")
                guard blocked.method.uppercased() == "GET" else {
                    return AgentHosts.repeatAfterAllowing(AgentHosts.host(of: blocked.url) ?? "", method: blocked.method.uppercased())
                }
                try await browser.follow(blocked, timeout: 20)
            }
            return browser.takeBlockedNavigation() == nil ? nil : "The page kept sending itself to other hosts: stopped after three."
        }
        /// After an action the page may navigate or re-render: what it shows
        /// then — or the dialog it opened, which pauses its script (Stage 9).
        func settledSnapshot(_ action: () async throws -> Void) async throws -> [String: Any] {
            do {
                if let said = try await holding({
                    try await action()
                    if browser.pendingDialog != nil { return }
                    try await Task.sleep(nanoseconds: 250_000_000)
                    try? await browser.waitForLoad(timeout: 10)
                }) {
                    return textResult(said)
                }
            } catch {
                guard let dialog = browser.pendingDialog else { throw error }
                return textResult(dialog.described)
            }
            if let dialog = browser.pendingDialog { return textResult(dialog.described) }
            try await onAllowedHost("read the page")
            return textResult(await withoutCookieValues(try await browser.snapshot(), browser))
        }
        // A page paused on an alert, confirm or prompt runs no script until it is answered.
        if BrowserAgentTools.pausedByDialog.contains(name), let dialog = browser.pendingDialog {
            return textResult(dialog.blocking)
        }
        switch name {
        case "browser_navigate":
            let typed = try string("url")
            guard let url = BrowserLinks.url(fromTyped: typed) else { throw ToolError(message: "Not a URL: \(typed)") }
            try await gate.check(url, list: hosts, doing: "open a page")
            if let said = try await holding({ try await browser.navigate(url, timeout: 20) }) { return textResult(said) }
            try await onAllowedHost("read the page")
            return textResult(await withoutCookieValues(try await browser.snapshot(), browser))
        case "browser_snapshot":
            try await onAllowedHost("read the page")
            return textResult(await withoutCookieValues(try await browser.snapshot(), browser))
        case "browser_click":
            let ref = try string("ref")
            try await onAllowedHost("click on the page")
            await markTarget(ref, browser)
            return try await settledSnapshot { try await browser.click(ref: ref) }
        case "browser_type":
            let submit = arguments["submit"] as? Bool ?? false
            guard let text = arguments["text"] as? String else { throw ToolError(message: "browser_type needs “text”.") }
            let ref = try string("ref")
            try await onAllowedHost(submit ? "type into the page and submit it" : "type into the page")
            await markTarget(ref, browser)
            return try await settledSnapshot { try await browser.type(ref: ref, text: text, submit: submit) }
        case "browser_screenshot":
            try await onAllowedHost("take a screenshot of the page")
            if browser.isProductionPinned {
                let question = WriteConfirmation(
                    title: "Let the agent take a screenshot of the page?", scope: browser.currentURL.map(AgentHosts.shown),
                    production: true,
                    detail:
                        "This tab is pinned to production. The picture goes into the agent's transcript"
                        + (maskScreenshots ? ", with what looks secret boxed out — masking may miss some." : ", unmasked: browser.agentScreenshotMasking is off."),
                    button: "Take Screenshot")
                guard try await ask(question) != nil else { throw ToolError.result(message: "The screenshot was declined in Overterm: this tab is pinned to production.") }
            }
            let shot = try await browser.screenshot(masked: maskScreenshots)
            return [
                "content": [
                    ["type": "image", "data": shot.png.base64EncodedString(), "mimeType": "image/png"],
                    ["type": "text", "text": shot.summary],
                ]
            ]
        case "browser_console":
            try await onAllowedHost("read the page's console")
            let onlyErrors = arguments["errors_only"] as? Bool ?? false
            let text = browser.consoleText(onlyErrors: onlyErrors, limit: 200)
            return textResult(text.isEmpty ? "(nothing logged)" : text)
        case "browser_network":
            return textResult(try await network(arguments, browser, gate: gate, hosts: hosts))
        case "browser_evaluate":
            let script = try string("script")
            try await onAllowedHost("run JavaScript in the page")
            // Script that names cookies or storage reads what the origin
            // keeps: asked as browser_storage's values are (Stage 9).
            let origin = BrowserAgentTools.origin(of: browser.currentURL)
            if let origin, BrowserAgentTools.touchesStorage(script) {
                try await BrowserStorageGate.shared.checkRead(
                    origin, doing: "run script that reads its cookies or stored values", production: browser.isProductionPinned)
            }
            var value = ""
            // Held past the script's return, as a click is: `location.href = …`
            // asks WebKit's policy after the script is done.
            do {
                if let said = try await holding({
                    value = try await browser.evaluate(script)
                    if browser.pendingDialog != nil { return }
                    try await Task.sleep(nanoseconds: 250_000_000)
                    try? await browser.waitForLoad(timeout: 10)
                }) {
                    return textResult(said)
                }
            } catch {
                guard let dialog = browser.pendingDialog else { throw error }
                return textResult(dialog.described)
            }
            if let dialog = browser.pendingDialog { return textResult(dialog.described) }
            // A script that sent the page elsewhere: what it said is that page's no more.
            try await onAllowedHost("read the page")
            return textResult(await evaluatedValue(value, browser, origin: origin))
        case "browser_back":
            // A single-page app's back stays inside it, never asking WebKit's policy: its host first.
            try await onAllowedHost("go back on the page")
            return try await settledSnapshot { browser.goBack() }
        case "browser_reload":
            try await onAllowedHost("reload the page")
            return try await settledSnapshot { browser.reload() }
        case "browser_tabs":
            return textResult(browser.tabsDescription(showing: shown))
        case "browser_tab_new":
            let url = (arguments["url"] as? String).flatMap { $0.isEmpty ? nil : BrowserLinks.url(fromTyped: $0) }
            if let url { try await gate.check(url, list: hosts, doing: "open a page") }
            if let said = try await holding({ try await browser.openTab(url, timeout: 20) }) { return textResult(said) }
            guard url != nil else { return textResult(browser.tabsDescription(showing: shown)) }
            try await onAllowedHost("read the page")
            return textResult(try await browser.snapshot())
        case "browser_tab_select":
            guard let index = arguments["index"] as? Int else { throw ToolError(message: "browser_tab_select needs “index”.") }
            try browser.selectTab(index)
            try await onAllowedHost("read the page")
            return textResult(try await browser.snapshot())
        case "browser_tab_close":
            guard let index = arguments["index"] as? Int else { throw ToolError(message: "browser_tab_close needs “index”.") }
            if let url = browser.url(ofTab: index) { try await gate.check(url, list: hosts, doing: "close a page") }
            try browser.closeTab(index)
            return textResult(browser.tabsDescription(showing: shown))
        default:
            let context = AgentCall(browser: browser, hosts: hosts, gate: gate, onAllowedHost: onAllowedHost, settled: settledSnapshot)
            if let answer = try await agentTool(name, arguments, context) { return answer }
            throw ToolError(message: "Unknown tool: \(name)")
        }
    }

    /// `browser_network`: the page's requests — its own tab's pages only,
    /// on a host the agent may read — credentials masked, bodies never.
    private static func network(_ arguments: [String: Any], _ browser: AgentBrowser, gate: AgentHostGate, hosts: [String]) async throws -> String {
        let index = arguments["tab"] as? Int
        if let index, browser.url(ofTab: index) == nil, browser.networkLog(ofTab: index) == nil { throw BrowserError.noTab(index) }
        guard let reading = browser.networkLog(ofTab: index) else { return "No page open: nothing has been requested." }
        if let url = reading.url { try await gate.check(url, list: hosts, doing: "read the page's network log") }
        guard reading.available else { return BrowserNetworkRecorder.unavailableText }
        func shown(_ url: URL) -> String { gate.allows(url, list: hosts) ? url.absoluteString : AgentHosts.shown(url) }
        let page = reading.url.map { BrowserNetworkText.maskedURL(shown($0)) } ?? "about:blank"
        if let id = arguments["id"] as? Int {
            guard let request = reading.log.requests.first(where: { $0.id == id }) else {
                throw ToolError.result(message: "No request #\(id) in the log of \(page) — browser_network lists them.")
            }
            return BrowserNetworkText.agentDetail(request, shown: shown)
        }
        let filter = BrowserNetworkFilter(text: arguments["filter"] as? String ?? "", failedOnly: arguments["failed_only"] as? Bool ?? false)
        let limit = min(max(arguments["limit"] as? Int ?? 100, 1), 500)
        let list = BrowserNetworkText.agentList(reading.log, page: page, filter: filter, limit: limit, shown: shown)
        return reading.byScript ? BrowserNetworkRecorder.scriptNote + "\n" + list : list
    }

    /// How a production-pinned tab's screenshot is asked: `MCPApprovals`,
    /// the pane's sheet or the Inbox's card naming its tab and agent; a
    /// test's stand-in.
    package static var screenshotAsk: @MainActor (WriteConfirmation) async throws -> String? = { try await MCPApprovals.shared.ask($0) }
    /// How a page that asks first (`browser.newPageAccess`) asks; a scenario's stand-in.
    package static var accessAsk: @MainActor (WriteConfirmation) async throws -> String? = { try await MCPApprovals.shared.ask($0) }

    /// The tools of what Settings gives agents: the browser's, the API client's, the notes', the databases', Docker's, Kubernetes', Terraform's, Activity's.
    package static var offered: [[String: Any]] { offered(in: .shared) }

    package static func offered(in settings: Settings) -> [[String: Any]] {
        var offered: [[String: Any]] = []
        if settings.browserAgentControl { offered += tools }
        for provider in features where provider.enabled(settings) { offered += provider.tools }
        return offered
    }

    package static var instructions: String { instructions(in: .shared) }

    /// `pane`: whose agent reads them — a feature it isn't given goes unsaid.
    package static func instructions(in settings: Settings, pane: String? = nil) -> String {
        var parts: [String] = []
        if settings.browserAgentControl {
            parts.append(
                "The browser beside your terminal in Overterm (the user sees it). Open a page with browser_navigate, read it with browser_snapshot, act with the refs it lists (click, type, select, hover, press, scroll); browser_wait waits for a selector, text, load or idle network; browser_dialog reads and answers an alert, confirm or prompt; browser_console shows the page's errors, browser_network its requests and browser_network_request one request's body (asked); browser_cookies and browser_storage what the site keeps (cookie values never, stored values asked). Input goes through the page's own script events, not the system's. The tools that act on the page (navigate, click, type, press, evaluate, back, reload, scroll, hover, select, dialog, opening and closing tabs) ask the person in Overterm first, unless they allowed that tool for your session or always: a call may wait for the answer, and a denied one says so — then don't call it again for the same thing; say what you wanted instead. There is no viewport-size or emulated-media tool: the person can turn on Device Mode in the browser column (a phone or tablet size, pixel ratio, colour scheme, print media) and you read the page as it is then."
            )
        }
        let given = features.filter { !$0.withheld(pane) }
        for provider in given where provider.enabled(settings) { parts.append(provider.instructionText(settings)) }
        if !parts.isEmpty {
            parts.insert(serverIntroduction(in: settings, without: Set(features.filter { $0.withheld(pane) }.compactMap(\.feature))), at: 0)
            parts.append(MCPArgumentAliases.instructions)
        }
        return parts.joined(separator: " ")
    }

    /// What the server is, first (MCP-U8): its name, `overterm-browser`,
    /// says only the browser — kept, since agents and people's permission
    /// rules know its tools by it (`mcp__overterm-browser__…`) —, so the
    /// instructions name what it carries now, the groups the settings give.
    package static func serverIntroduction(in settings: Settings, without: Set<String> = []) -> String {
        let groups = AgentToolsSummary.rows { settings.value($0) }.filter { $0.state != "off" && !without.contains($0.feature) }.map(\.feature)
        return "This server is Overterm, the terminal you run in — named overterm-browser for history, it carries every tool Overterm gives agents, for this pane: "
            + groups.joined(separator: ", ") + "." + (groups.contains("Activity") ? " Activity's tools are the port_ and proc_ ones." : "")
            + (groups.contains("Disk") ? " Disk's are the disk_ ones." : "")
    }

    /// A feature's agent tools (the databases', Docker's, Kubernetes',
    /// Terraform's, Activity's), in the order they are offered and asked: each its own
    /// prefix, its setting, its words. Set at install (`OvertermFeatures`).
    package struct Provider: Sendable {
        package var handles: @MainActor @Sendable (String) -> Bool
        package var enabled: @MainActor @Sendable (Settings) -> Bool
        /// Said when its setting is off.
        package var unavailable: String
        /// Whether the agent in this pane is given none of it, whatever the
        /// setting: not listed and not spoken of. Its call refuses too.
        package var withheld: @MainActor @Sendable (String?) -> Bool = { _ in false }
        /// Its row in `AgentToolsSummary`, left out where it is withheld.
        package var feature: String?
        @MainActor package var tools: [[String: Any]] { toolList() }
        package var toolList: @MainActor @Sendable () -> [[String: Any]]
        /// What `tools/list` adds now (Kubernetes' writes while a context allows them).
        package var listed: @MainActor @Sendable (Settings, (any Sendable)?) async -> [[String: Any]] = { _, _ in [] }
        package var instructionText: @MainActor @Sendable (Settings) -> String
        /// What a call is handed besides its arguments.
        package struct Context {
            /// The calling pane's tag.
            package var pane: String?
            /// A test's Kubernetes model, else the app's.
            package var kubernetes: (any Sendable)?
            /// The pane's API client (`AgentAPI`), where it has one.
            package var api: AnyObject?
        }

        /// The call: its name, arguments and context.
        package var call: @MainActor @Sendable (String, [String: Any], Context) async throws -> Any
        /// An error as the agent reads it.
        package var said: @MainActor @Sendable (Error) -> String = { $0.localizedDescription }

        package init(
            handles: @escaping @MainActor @Sendable (String) -> Bool, enabled: @escaping @MainActor @Sendable (Settings) -> Bool, unavailable: String,
            tools: @escaping @MainActor @Sendable () -> [[String: Any]], instructions: @escaping @MainActor @Sendable (Settings) -> String,
            listed: @escaping @MainActor @Sendable (Settings, (any Sendable)?) async -> [[String: Any]] = { _, _ in [] },
            call: @escaping @MainActor @Sendable (String, [String: Any], Context) async throws -> Any,
            said: @escaping @MainActor @Sendable (Error) -> String = { $0.localizedDescription },
            withheld: @escaping @MainActor @Sendable (String?) -> Bool = { _ in false }, feature: String? = nil
        ) {
            self.withheld = withheld
            self.feature = feature
            self.handles = handles
            self.enabled = enabled
            self.unavailable = unavailable
            self.toolList = tools
            self.instructionText = instructions
            self.listed = listed
            self.call = call
            self.said = said
        }
    }

    package static var features: [Provider] {
        FeatureHooks.ensure()
        return featuresStorage
    }
    package nonisolated(unsafe) static var featuresStorage: [Provider] = []

    package static func textResult(_ text: String) -> [String: Any] { ["content": [["type": "text", "text": text]]] }
    package static func errorResult(_ text: String) -> [String: Any] { ["content": [["type": "text", "text": text]], "isError": true] }

    package static let tools: [[String: Any]] =
        [
            tool(
                "browser_navigate", "Open a URL (or localhost:3000, :3000) in the browser and return the page's snapshot.",
                ["url": ["type": "string", "description": "The address, as you'd type it in a browser."]], required: ["url"]),
            tool(
                "browser_snapshot",
                "The page now: title, URL, visible text, and the controls you can act on, each with a ref (e1, e2…) and its state (checked, disabled, expanded, selected…) — through open shadow roots and same-origin frames; a password or secret field says only whether it is filled.",
                [:]),
            tool(
                "browser_click", "Click a control by its ref from the latest snapshot; returns the snapshot after.",
                ["ref": ["type": "string", "description": "A ref from browser_snapshot, like e3."]], required: ["ref"]),
            tool(
                "browser_type", "Type into a field (replacing its value) by ref; submit: press Enter / submit its form after.",
                [
                    "ref": ["type": "string", "description": "A ref from browser_snapshot."],
                    "text": ["type": "string", "description": "What to type."],
                    "submit": ["type": "boolean", "description": "Press Enter after typing."],
                ], required: ["ref", "text"]),
            tool(
                "browser_screenshot",
                "A screenshot of what the browser shows (PNG). Password and secret fields, token-shaped text and the tab's secret env values are boxed out; the reply says how many regions.",
                [:]),
            tool(
                "browser_console", "What the page logged: console calls, uncaught errors, failed loads.",
                ["errors_only": ["type": "boolean", "description": "Only errors and warnings."]]),
            tool(
                "browser_network",
                "The page's network requests (memory only, kept since it loaded): method, status, type, time and address, failed ones (errors, 4xx, 5xx) first. Credential headers and values are masked; bodies are never included. Give an id for one request's headers; browser_network_request gives its body (asked).",
                [
                    "failed_only": ["type": "boolean", "description": "Only the requests that failed."],
                    "filter": ["type": "string", "description": "Only requests whose address, method, status or type contains this."],
                    "id": ["type": "integer", "description": "One request's detail, by its #id from the list."],
                    "tab": ["type": "integer", "description": "A browser tab's index from browser_tabs; the current one if left out."],
                    "limit": ["type": "integer", "description": "At most this many of each section, newest kept (default 100)."],
                ]),
            tool(
                "browser_evaluate",
                "Run JavaScript in the page and return its value (await works). Script that names cookies or storage is asked first, once per origin (every time on a production-pinned tab); cookie values are masked in what it returns, and stored values too unless the origin's were allowed.",
                ["script": ["type": "string", "description": "An expression or statements; the last value is returned."]],
                required: ["script"]),
            tool("browser_back", "Go back a page.", [:]),
            tool("browser_reload", "Reload the page.", [:]),
            tool("browser_tabs", "The browser's tabs: index, title and address; * marks the one the other tools act on.", [:]),
            tool(
                "browser_tab_new", "Open a new tab (and a URL in it, if given); it becomes the one the tools act on.",
                ["url": ["type": "string", "description": "What to open, as typed in a browser. Optional."]]),
            tool(
                "browser_tab_select", "Switch to a tab by its index from browser_tabs; returns its snapshot.",
                ["index": ["type": "integer", "description": "The tab's index."]], required: ["index"]),
            tool(
                "browser_tab_close", "Close a tab by its index from browser_tabs.",
                ["index": ["type": "integer", "description": "The tab's index."]], required: ["index"]),
        ] + BrowserAgentTools.tools

    private static func tool(_ name: String, _ description: String, _ properties: [String: Any], required: [String] = []) -> [String: Any] {
        [
            "name": name, "description": description,
            "inputSchema": ["type": "object", "properties": properties, "required": required] as [String: Any],
        ]
    }
}
