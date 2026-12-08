import Foundation

/// What agents did on one page of the browser (BROW-N5): every browser
/// tool a pane's agent called on it, as the console area's Agent tab lists
/// it — when, what (`click e3 “Save”`, `type into e5 “Password”: ‹hidden›`),
/// who asked (`MCPAsker`'s agent and tab) and whether it was done, refused
/// or failed. Recorded where every agent browser call passes
/// (`BrowserMCP.callTool`), so no tool is left out.
///
/// Memory only — never written to disk or a log — and bounded: the newest
/// `limit` rows a page, the older ones dropped and counted. What an agent
/// typed is masked whole in a password or secret field, and every text —
/// typed, a script, an address, a refusal's words — goes through
/// `AgentText.scrub` first. Pure but for the clock.
package struct BrowserAgentActions: Equatable, Sendable {
    /// Rows kept a page; older ones are dropped and counted.
    package static let limit = 500
    /// An evaluate's script at most, once on one line.
    package static let scriptLength = 200
    /// Typed text, an address, a name at most.
    package static let textLength = 80
    /// What a field's typed text shows when it is a secret's.
    package static let hidden = "‹hidden›"

    package enum Outcome: Equatable, Sendable {
        case done
        /// The person declined, nobody answered, or a setting refused it.
        case refused(String)
        /// The tool ran and failed, or the call was malformed.
        case failed(String)

        package var words: String {
            switch self {
            case .done: "done"
            case .refused: "refused"
            case .failed: "failed"
            }
        }

        /// Why, for a refusal or a failure: already scrubbed and cut.
        package var reason: String? {
            switch self {
            case .done: nil
            case .refused(let why), .failed(let why): why.isEmpty ? nil : why
            }
        }
    }

    /// The element an action was on, as the page described it just before.
    package struct Target: Equatable, Sendable {
        package var ref: String
        /// Its accessible name: label, aria-label, text, placeholder…
        package var name: String
        /// A password, a one-time code, a card's number — by its type,
        /// `autocomplete` or name, as the snapshot decides.
        package var secret: Bool

        package init(ref: String, name: String, secret: Bool) {
            self.ref = ref
            self.name = name
            self.secret = secret
        }
    }

    package struct Row: Identifiable, Equatable, Sendable {
        package let id: Int
        package let at: Date
        /// Who asked: "Claude Code in the tab “api”".
        package let asker: String
        package let tool: String
        /// What was done, masked: `click e3 “Save”`.
        package let action: String
        package let outcome: Outcome
        /// An asked tool's question (`AgentToolGate`): "allowed once", "allowed
        /// for this session", "always allowed", a grant made earlier, "denied"
        /// or "unanswered"; nil for a tool that isn't asked.
        package var permission: String? = nil
    }

    /// Oldest first.
    package private(set) var rows: [Row] = []
    /// Rows let go to keep `limit`.
    package private(set) var dropped = 0
    private var next = 0

    package init() {}

    package mutating func append(tool: String, action: String, asker: String, outcome: Outcome, permission: String? = nil, at: Date = Date()) {
        next += 1
        rows.append(Row(id: next, at: at, asker: asker, tool: tool, action: action, outcome: outcome, permission: permission))
        if rows.count > Self.limit {
            let over = rows.count - Self.limit
            rows.removeFirst(over)
            dropped += over
        }
    }

    package mutating func clear() {
        rows = []
        dropped = 0
    }

    // MARK: Words

    /// One line, cut and scrubbed: newlines and tabs as spaces.
    package static func shown(_ text: String, limit: Int = textLength) -> String {
        var line = AgentText.scrub(text).map { $0.isNewline || $0 == "\t" ? " " : $0 }.reduce(into: "") { $0.append($1) }
        line = line.trimmingCharacters(in: .whitespaces)
        if line.count > limit { line = String(line.prefix(limit)) + "…" }
        return VisibleText.displayed(line)
    }

    /// `e3 “Save”`, or the bare ref when the page didn't say.
    package static func element(_ ref: String, _ target: Target?) -> String {
        let ref = ref.isEmpty ? "(no ref)" : shown(ref, limit: 24)
        guard let target, !target.name.isEmpty else { return ref }
        return "\(ref) “\(shown(target.name, limit: 60))”"
    }

    /// A typed text as the row shows it: masked whole when the field or
    /// its name is a secret's, else scrubbed and cut.
    package static func typed(_ text: String, into target: Target?) -> String {
        guard !text.isEmpty else { return "“”" }
        if let target, target.secret || BrowserSession.isSecretField(name: target.name) || Secrets.isSecret(target.name) {
            return hidden
        }
        let scrubbed = AgentText.scrub(text)
        // A token-shaped value scrubbed whole: say hidden rather than a mask's dots.
        if scrubbed == Secrets.credentialMask || scrubbed == Secrets.mask(text) { return hidden }
        return "“\(shown(text))”"
    }

    /// What a call did, as its row says it (pure): its arguments read
    /// for the words a person knows, every text through `shown`.
    package static func describe(tool: String, arguments: [String: Any], target: Target?) -> String {
        func string(_ key: String) -> String { arguments[key] as? String ?? "" }
        func int(_ key: String) -> String { (arguments[key] as? Int).map { String($0) } ?? "?" }
        let ref = string("ref")
        switch tool {
        case "browser_navigate": return "navigate " + shown(string("url"))
        case "browser_snapshot": return "read the page"
        case "browser_click": return "click " + element(ref, target)
        case "browser_type":
            let submit = arguments["submit"] as? Bool == true ? ", then Enter" : ""
            return "type into \(element(ref, target)): \(typed(string("text"), into: target))\(submit)"
        case "browser_screenshot": return "screenshot"
        case "browser_console": return arguments["errors_only"] as? Bool == true ? "read the console's errors" : "read the console"
        case "browser_network":
            if arguments["id"] is Int { return "read request #\(int("id"))'s headers" }
            return "read the network log"
        case "browser_network_request": return "read request #\(int("id"))'s body"
        case "browser_evaluate": return "evaluate " + shown(string("script"), limit: scriptLength)
        case "browser_back": return "go back"
        case "browser_reload": return "reload"
        case "browser_tabs": return "list tabs"
        case "browser_tab_new":
            let url = string("url")
            return url.isEmpty ? "open a tab" : "open a tab: " + shown(url)
        case "browser_tab_select": return "switch to tab \(int("index"))"
        case "browser_tab_close": return "close tab \(int("index"))"
        case "browser_wait":
            var what: [String] = []
            if !string("selector").isEmpty { what.append("selector " + shown(string("selector"))) }
            if !string("text").isEmpty { what.append("text “\(shown(string("text")))”") }
            if !string("url").isEmpty { what.append("address " + shown(string("url"))) }
            if arguments["load"] as? Bool == true { what.append("the load") }
            if arguments["network_idle"] as? Bool == true { what.append("an idle network") }
            let gone = arguments["gone"] as? Bool == true ? " to go" : ""
            return "wait for " + (what.isEmpty ? "nothing" : what.joined(separator: ", ")) + gone
        case "browser_scroll":
            if !ref.isEmpty { return "scroll to " + element(ref, target) }
            let place = arguments.keys.filter { $0 != "ref" }.sorted().map { "\($0) \(shown("\(arguments[$0] ?? "")", limit: 20))" }
            return place.isEmpty ? "scroll" : "scroll " + place.joined(separator: ", ")
        case "browser_hover": return "hover over " + element(ref, target)
        case "browser_press":
            let key = shown(string("key"), limit: 30)
            return ref.isEmpty ? "press \(key)" : "press \(key) in \(element(ref, target))"
        case "browser_select":
            let values = (arguments["values"] as? [String]) ?? (arguments["value"] as? String).map { [$0] } ?? []
            let said = target?.secret == true ? hidden : values.prefix(5).map { "“\(shown($0, limit: 40))”" }.joined(separator: ", ")
            return "choose \(said) in \(element(ref, target))"
        case "browser_dialog":
            guard let accept = arguments["accept"] as? Bool else { return "read the dialog" }
            // A prompt's answer may be a password: never shown.
            return "answer the dialog with " + (accept ? "OK" : "Cancel")
        case "browser_cookies": return "read cookies (names only)"
        case "browser_storage":
            return arguments["values"] as? Bool == true ? "read stored values" : "read stored keys"
        case "browser_storage_set":
            let kind = string("kind") == "session" ? "sessionStorage" : "localStorage"
            let key = shown(string("key"), limit: 40)
            // The value is never shown: a stored value is often a token.
            return arguments["remove"] as? Bool == true ? "remove “\(key)” from \(kind)" : "set “\(key)” in \(kind)"
        default:
            let rest = MCPCallLog.masked(arguments)
            let name = tool.hasPrefix("browser_") ? String(tool.dropFirst("browser_".count)).replacingOccurrences(of: "_", with: " ") : tool
            return rest.isEmpty ? name : name + " " + shown(rest, limit: scriptLength)
        }
    }

    /// The time a row shows.
    nonisolated(unsafe) package static let time: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "HH:mm:ss"
        return formatter
    }()

    /// A row as one line of the tab: `12:03:04  click e3 “Save”  — done · Claude Code in the tab “api”`.
    package static func line(_ row: Row) -> String {
        var line = "\(time.string(from: row.at))  \(row.action)  — \(row.outcome.words)"
        if let reason = row.outcome.reason { line += ": \(reason)" }
        if let permission = row.permission { line += " (\(permission))" }
        return line + " · \(row.asker)"
    }

    /// The tab's lines: what was dropped said first, then the rows oldest first.
    package var lines: [String] {
        (dropped > 0 ? ["(\(dropped) older action\(dropped == 1 ? "" : "s") dropped — the newest \(Self.limit) are kept)"] : [])
            + rows.map(Self.line)
    }

    /// A call's outcome from its reply (pure): refused when the person
    /// declined or didn't answer (`asked`, the call's `MCPCallLog` state),
    /// when a refusal was thrown (`refusal`: a host or a value not
    /// allowed), or the answer says it wasn't allowed; failed when the
    /// reply is an error; else done.
    package static func outcome(of reply: [String: Any], refusal: String?, asked: MCPCallLog.Outcome?) -> Outcome {
        let result = reply["result"] as? [String: Any]
        let error = reply["error"] as? [String: Any]
        let text = ((result?["content"] as? [[String: Any]])?.first { $0["type"] as? String == "text" }?["text"] as? String) ?? error?["message"] as? String ?? ""
        let failed = error != nil || result?["isError"] as? Bool == true
        func why(_ said: String) -> String { shown(said, limit: 120) }
        if asked == .declined { return .refused(why(text.isEmpty ? "declined" : text)) }
        if asked == .timedOut { return .refused(why(text.isEmpty ? "nobody answered" : text)) }
        if let refusal { return .refused(why(refusal)) }
        guard failed else { return .done }
        if text.contains("didn't allow") || text.contains("declined") { return .refused(why(text)) }
        return .failed(why(text))
    }

    // MARK: Recording

    /// What a running call knows of its own action, set by `BrowserMCP`
    /// for the length of a browser tool's call: whether to draw the ring,
    /// and the element the tool marked before it acted.
    @MainActor
    package final class Draft {
        package let ring: Bool
        package var target: Target?

        package init(ring: Bool) { self.ring = ring }
    }

    /// The call running now's draft; nil outside an agent's browser call.
    @TaskLocal package static var draft: Draft?

    /// How long the ring stays over the element, fading at the end.
    @MainActor package static var ringDuration: TimeInterval = 1.2
}

/// A page that keeps what agents did on it (`BrowserSession`; a test's fake).
@MainActor
package protocol BrowserAgentActionLog: AnyObject {
    func recordAgentAction(tool: String, action: String, asker: String, outcome: BrowserAgentActions.Outcome, permission: String?)
}
