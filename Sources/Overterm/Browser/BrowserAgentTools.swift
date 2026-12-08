import Foundation
import OvertermCore

/// Stage 9 of the browser plan (docs/design/browser/analysis.md, Section 6):
/// the agents' browser tools at the level of Safari's own MCP server
/// (`safaridriver --mcp`'s 17 tools), on script and delegates only — no
/// automation session (decision 9), no viewport or emulated media
/// (decision 8). What the tools take, their bounds, and what they say:
/// pure, so every rule is a unit test.
@MainActor
package enum BrowserAgentTools {
    // MARK: Bounds

    /// `browser_wait`'s timeout, in seconds: the default, and the most a
    /// call may wait (the bridge's client gives up on a long call).
    package static let defaultWait: TimeInterval = 10
    package static let maxWait: TimeInterval = 30
    /// How often a wait looks again.
    package static let waitPoll: TimeInterval = 0.2
    /// The network is idle once nothing has been in flight for this long.
    package static let networkQuiet: TimeInterval = 0.5
    /// Storage: the most keys read a kind, and a value's length shown.
    package static let storageKeys = 200
    package static let storageValueShown = 500
    /// A value shorter than this isn't looked for in a tool's answer: "1"
    /// or "en" would mask every digit and word.
    package static let shortestMaskedValue = 6

    /// A wait's timeout as given, bounded.
    package static func waitTimeout(_ given: Any?) -> TimeInterval {
        let seconds = (given as? Double) ?? (given as? Int).map(Double.init) ?? defaultWait
        return min(max(seconds, 0.1), maxWait)
    }

    // MARK: The tools

    package static let tools: [[String: Any]] = [
        tool(
            "browser_wait",
            "Wait until the page shows something, then return its snapshot: a CSS selector present (or gone), a text visible (or gone), the address containing a text, the page loaded, or the network idle. Bounded: at most 30 s (default 10). Ends early when the page opens a dialog.",
            [
                "selector": ["type": "string", "description": "A CSS selector; looked for through open shadow roots and same-origin frames."],
                "text": ["type": "string", "description": "Text to find on the page (exact, case-sensitive)."],
                "gone": ["type": "boolean", "description": "Wait for the selector or text to disappear instead."],
                "url": ["type": "string", "description": "Wait until the page's address contains this (a navigation)."],
                "load": ["type": "boolean", "description": "Wait for the page's load to finish."],
                "network_idle": ["type": "boolean", "description": "Wait until no request has been in flight for half a second."],
                "timeout": ["type": "number", "description": "Seconds, at most 30 (default 10)."],
            ]),
        tool(
            "browser_scroll",
            "Scroll the page, or a scrollable element by ref: a direction and amount, to an edge, or an element into view (ref alone). Returns where it is and the snapshot.",
            [
                "ref": ["type": "string", "description": "An element from browser_snapshot: scrolled into view, or scrolled itself with direction/to."],
                "direction": ["type": "string", "enum": ["up", "down", "left", "right"], "description": "Which way."],
                "amount": ["type": "number", "description": "Pixels; most of a screen if left out."],
                "to": ["type": "string", "enum": ["top", "bottom", "left", "right"], "description": "Scroll to an edge."],
            ]),
        tool(
            "browser_hover",
            "Move the pointer over an element by ref, through the page's own pointer and mouse events (mouseover, mouseenter, mousemove), and return the snapshot — menus and tooltips that open on hover. CSS :hover styles don't apply: the events come from script, not the system.",
            ["ref": ["type": "string", "description": "A ref from browser_snapshot."]], required: ["ref"]),
        tool(
            "browser_press",
            "Press a key in the page — Enter, Escape, Tab, ArrowDown, Backspace, a character, or with modifiers like Control+a or Shift+Tab — on the focused element or a ref (focused first). Sent as the page's own keyboard events: Enter submits a field's form, Tab moves focus, a character is typed into a field; the page can tell them from a person's. Returns the snapshot.",
            [
                "key": ["type": "string", "description": "The key, as KeyboardEvent.key names it, with + for modifiers (Control, Shift, Alt, Meta)."],
                "ref": ["type": "string", "description": "An element to focus first; the focused one if left out."],
            ], required: ["key"]),
        tool(
            "browser_select",
            "Choose an option of a <select> by ref, by its value or its label; several for a multiple select. Returns the snapshot.",
            [
                "ref": ["type": "string", "description": "The select's ref from browser_snapshot."],
                "values": ["type": "array", "items": ["type": "string"], "description": "The options' values or labels."],
            ], required: ["ref", "values"]),
        tool(
            "browser_dialog",
            "The page's open alert, confirm or prompt: without arguments, what it says; with accept, answer it (OK or Cancel; text for a prompt) and return the snapshot after.",
            [
                "accept": ["type": "boolean", "description": "true for OK, false for Cancel."],
                "text": ["type": "string", "description": "A prompt's answer (with accept)."],
            ]),
        tool(
            "browser_cookies",
            "The page's cookies: name, domain, path, flags and expiry — never their values. HttpOnly cookies aren't listed (the page's own script can't read them either).",
            [:]),
        tool(
            "browser_storage",
            "The page's localStorage and sessionStorage: their keys, and their sizes. values: true reads the values too — asked once for the page's origin until Overterm quits (every time on a tab pinned to production), and masked where they look secret.",
            [
                "kind": ["type": "string", "enum": ["local", "session"], "description": "One of the two; both if left out."],
                "values": ["type": "boolean", "description": "Read the values too (asked)."],
                "key": ["type": "string", "description": "Only this key."],
            ]),
        tool(
            "browser_network_request",
            "One request of the page's network log by its #id from browser_network: its timing, its headers (credentials masked) and its request body — asked once per host until Overterm quits (every time on a tab pinned to production), then masked where it looks secret. Response bodies aren't recorded.",
            [
                "id": ["type": "integer", "description": "The request's #id from browser_network."],
                "tab": ["type": "integer", "description": "A browser tab's index from browser_tabs; the current one if left out."],
                "body": ["type": "boolean", "description": "Read the request body too (asked; default true). false: headers only, nothing asked."],
            ], required: ["id"]),
        tool(
            "browser_storage_set",
            "Set or remove a key in the page's localStorage or sessionStorage. Always asked first, naming the tab, the agent, the origin and the key.",
            [
                "kind": ["type": "string", "enum": ["local", "session"], "description": "Which storage."],
                "key": ["type": "string", "description": "The key."],
                "value": ["type": "string", "description": "The value to set; leave out with remove."],
                "remove": ["type": "boolean", "description": "Remove the key instead."],
            ], required: ["kind", "key"]),
    ]

    package static func tool(_ name: String, _ description: String, _ properties: [String: Any], required: [String] = []) -> [String: Any] {
        [
            "name": name, "description": description,
            "inputSchema": ["type": "object", "properties": properties, "required": required] as [String: Any],
        ]
    }

    package static var names: Set<String> { Set(tools.compactMap { $0["name"] as? String }) }

    // MARK: Viewport and emulation (decision 8)

    /// What an agent asking for a viewport size, a device or emulated
    /// media is told: there is no such tool, and the person's Device Mode.
    package static let noEmulation =
        "There is no viewport-size, device-emulation, colour-scheme or print-media tool for agents. The person can turn on Device Mode in the browser column (View ▸ Develop ▸ Device Mode, or the toolbar's phone button): a phone or tablet size, pixel ratio, the device's user agent, colour scheme and print media, on this page, signed in. Ask them to, then read the page again."

    /// Whether `name`, a tool nobody has, asks for a viewport or emulation
    /// — Safari's `set_viewport_size`, `set_emulated_media`, a
    /// `browser_resize` an agent guessed.
    package static func asksForEmulation(_ name: String) -> Bool {
        let lowered = name.lowercased()
        guard lowered.hasPrefix("browser_") || lowered.hasPrefix("set_") else { return false }
        return ["viewport", "emulat", "resize", "device", "media", "color_scheme", "colour_scheme", "window_size"].contains { lowered.contains($0) }
    }

    // MARK: Keys

    /// A key as the page's KeyboardEvent says it.
    package struct Key: Equatable, Sendable {
        package var key: String
        package var code: String
        package var keyCode: Int
        package var control = false
        package var shift = false
        package var alt = false
        package var meta = false

        /// A character typed into a field: one character, no Control or Meta.
        package var isPrintable: Bool { key.count == 1 && !control && !meta }

        package var arguments: [String: Any] {
            ["key": key, "code": code, "keyCode": keyCode, "ctrl": control, "shift": shift, "alt": alt, "meta": meta, "printable": isPrintable]
        }
    }

    private static let named: [String: (key: String, code: String, keyCode: Int)] = [
        "enter": ("Enter", "Enter", 13), "return": ("Enter", "Enter", 13), "tab": ("Tab", "Tab", 9), "escape": ("Escape", "Escape", 27),
        "esc": ("Escape", "Escape", 27), "backspace": ("Backspace", "Backspace", 8), "delete": ("Delete", "Delete", 46),
        "space": (" ", "Space", 32), "spacebar": (" ", "Space", 32), "arrowup": ("ArrowUp", "ArrowUp", 38), "up": ("ArrowUp", "ArrowUp", 38),
        "arrowdown": ("ArrowDown", "ArrowDown", 40), "down": ("ArrowDown", "ArrowDown", 40), "arrowleft": ("ArrowLeft", "ArrowLeft", 37),
        "left": ("ArrowLeft", "ArrowLeft", 37), "arrowright": ("ArrowRight", "ArrowRight", 39), "right": ("ArrowRight", "ArrowRight", 39),
        "home": ("Home", "Home", 36), "end": ("End", "End", 35), "pageup": ("PageUp", "PageUp", 33), "pagedown": ("PageDown", "PageDown", 34),
        "insert": ("Insert", "Insert", 45),
    ]

    /// `Enter`, `a`, `Control+a`, `Shift+Tab`, `Meta+Shift+K`, `F5`, `+`:
    /// nil for what isn't one key.
    package static func key(_ text: String) -> Key? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty, trimmed.count <= 40 else { return nil }
        var parts = trimmed == "+" ? ["+"] : trimmed.components(separatedBy: "+")
        // "Control++": the last key is the plus.
        if trimmed.hasSuffix("++") {
            parts = Array(trimmed.dropLast(2).components(separatedBy: "+")) + ["+"]
        }
        guard let last = parts.popLast(), !last.isEmpty else { return nil }
        var control = false
        var shift = false
        var alt = false
        var meta = false
        for modifier in parts {
            switch modifier.lowercased() {
            case "control", "ctrl": control = true
            case "shift": shift = true
            case "alt", "option", "opt": alt = true
            case "meta", "cmd", "command", "super": meta = true
            default: return nil
            }
        }
        var key: Key
        if let known = named[last.lowercased()] {
            key = Key(key: known.key, code: known.code, keyCode: known.keyCode)
        } else if last.count >= 2, last.count <= 3, last.lowercased().hasPrefix("f"), let number = Int(last.dropFirst()), (1...12).contains(number) {
            key = Key(key: "F\(number)", code: "F\(number)", keyCode: 111 + number)
        } else if last.count == 1, let scalar = last.unicodeScalars.first {
            let character = shift ? last.uppercased() : last
            let upper = last.uppercased()
            if CharacterSet.letters.contains(scalar), scalar.isASCII {
                key = Key(key: character, code: "Key\(upper)", keyCode: Int(upper.unicodeScalars.first!.value))
            } else if CharacterSet.decimalDigits.contains(scalar), scalar.isASCII {
                key = Key(key: last, code: "Digit\(last)", keyCode: Int(scalar.value))
            } else {
                key = Key(key: last, code: "", keyCode: 0)
            }
        } else {
            return nil
        }
        key.control = control
        key.shift = shift
        key.alt = alt
        key.meta = meta
        return key
    }

    // MARK: Dialogs

    /// A JavaScript dialog the page waits on.
    package struct Dialog: Equatable, Sendable {
        /// `personOnly`: one of Stage 2's other questions — a password, a
        /// file chooser, a certificate… — which only the person answers;
        /// its `message` is what the agent is told.
        package enum Kind: String, Sendable { case alert, confirm, prompt, personOnly }
        package var kind: Kind
        package var message: String
        package var defaultText: String?
        /// Who asks: the asking frame's host.
        package var host: String

        package init(kind: Kind, message: String, defaultText: String? = nil, host: String = "") {
            self.kind = kind
            self.message = String(message.prefix(1000))
            self.defaultText = defaultText.map { String($0.prefix(500)) }
            self.host = host
        }

        /// What an agent reads of it.
        package var described: String {
            let who = host.isEmpty ? "The page" : "The page (\(host))"
            switch kind {
            case .alert: return "\(who) shows an alert: “\(message)”. Answer it with browser_dialog accept: true."
            case .confirm: return "\(who) asks to confirm: “\(message)”. Answer it with browser_dialog accept: true (OK) or false (Cancel)."
            case .prompt:
                return "\(who) asks with a prompt: “\(message)”"
                    + (defaultText.map { $0.isEmpty ? "" : " (default “\($0)”)" } ?? "")
                    + ". Answer it with browser_dialog accept: true and text, or accept: false."
            case .personOnly: return message
            }
        }

        /// What any other tool says while it is open: the page's script is paused on it.
        package var blocking: String { kind == .personOnly ? message : "The page is paused on a dialog. " + described }
    }

    // MARK: Cookies

    /// A cookie as an agent reads it: everything but its value.
    package struct Cookie: Equatable, Sendable {
        package var name: String
        package var domain: String
        package var path: String
        package var secure: Bool
        package var httpOnly: Bool
        package var sameSite: String?
        package var expires: Date?

        package init(name: String, domain: String, path: String, secure: Bool, httpOnly: Bool, sameSite: String?, expires: Date?) {
            self.name = name
            self.domain = domain
            self.path = path
            self.secure = secure
            self.httpOnly = httpOnly
            self.sameSite = sameSite
            self.expires = expires
        }
    }

    /// Whether a cookie goes with `url`'s requests: its domain and path.
    package static func cookie(_ cookie: Cookie, appliesTo url: URL) -> Bool {
        guard let host = url.host?.lowercased() else { return false }
        var domain = cookie.domain.lowercased()
        let wide = domain.hasPrefix(".")
        if wide { domain.removeFirst() }
        guard host == domain || (wide || !domain.isEmpty) && host.hasSuffix("." + domain) else { return false }
        let path = url.path.isEmpty ? "/" : url.path
        return cookie.path.isEmpty || cookie.path == "/" || path == cookie.path || path.hasPrefix(cookie.path.hasSuffix("/") ? cookie.path : cookie.path + "/")
    }

    /// `browser_cookies`' answer: names, domains, flags, expiry; never a
    /// value; HttpOnly ones counted, not listed.
    package static func cookiesText(_ cookies: [Cookie], page: String, now: Date = Date()) -> String {
        let readable = cookies.filter { !$0.httpOnly }.sorted { ($0.domain, $0.name) < ($1.domain, $1.name) }
        let hidden = cookies.count - readable.count
        var out = "Cookies sent to \(page): \(readable.count)" + (hidden > 0 ? ", and \(hidden) HttpOnly not listed" : "") + ". Values are never shown."
        let formatter = ISO8601DateFormatter()
        for cookie in readable.prefix(200) {
            var flags: [String] = []
            if cookie.secure { flags.append("Secure") }
            if let sameSite = cookie.sameSite, !sameSite.isEmpty { flags.append("SameSite=\(sameSite)") }
            if let expires = cookie.expires {
                flags.append(expires < now ? "expired" : "expires \(formatter.string(from: expires))")
            } else {
                flags.append("session")
            }
            out += "\n- \(cookie.name) — \(cookie.domain)\(cookie.path)" + (flags.isEmpty ? "" : " · " + flags.joined(separator: " · "))
        }
        if readable.count > 200 { out += "\n… \(readable.count - 200) more" }
        if hidden > 0 { out += "\nHttpOnly cookies are the server's: no tool reads them." }
        return out
    }

    // MARK: Storage

    package enum StorageKind: String, Sendable, CaseIterable {
        case local, session

        package var name: String { self == .local ? "localStorage" : "sessionStorage" }
    }

    /// One storage of a page's origin as the page's script read it.
    package struct Storage: Equatable, Sendable {
        package struct Item: Equatable, Sendable {
            package var key: String
            /// Nil when values weren't read.
            package var value: String?
            /// The value's length in characters.
            package var length: Int

            package init(key: String, value: String?, length: Int) {
                self.key = key
                self.value = value
                self.length = length
            }
        }

        package var kind: StorageKind
        package var items: [Item]
        /// How many keys it holds (more than `items` past the bound).
        package var count: Int
        /// Why it couldn't be read (a sandboxed frame, storage off).
        package var error: String?

        package init(kind: StorageKind, items: [Item], count: Int, error: String? = nil) {
            self.kind = kind
            self.items = items
            self.count = count
            self.error = error
        }
    }

    /// A value as an agent reads it: masked whole where its key says it is
    /// secret (`Secrets.isSecret`), credentials in it masked
    /// (`scrubCredentials`), cut to `storageValueShown`. The bridge's gate
    /// masks token shapes on top (`AgentText`).
    package static func shownValue(key: String, value: String) -> String {
        if isSecretKey(key) { return Secrets.mask(value) }
        let scrubbed = Secrets.maskURLs(in: Secrets.scrubCredentials(value))
        return scrubbed.count > storageValueShown ? String(scrubbed.prefix(storageValueShown)) + "… (\(scrubbed.count) characters)" : scrubbed
    }

    /// A stored key whose name says its value is secret.
    package static func isSecretKey(_ key: String) -> Bool { Secrets.isSecret(key) || BrowserSession.isSecretField(name: key) }

    /// `browser_storage`'s answer: each storage's keys and sizes; values
    /// masked by `shownValue` when they were read.
    package static func storageText(_ storages: [Storage], origin: String, valuesRead: Bool, only key: String? = nil) -> String {
        var out = "Storage of \(origin)" + (valuesRead ? "" : " — keys only; values: true reads the values (asked)") + "."
        for storage in storages {
            if let error = storage.error {
                out += "\n\n\(storage.kind.name): couldn't be read (\(error))."
                continue
            }
            let items = key.map { wanted in storage.items.filter { $0.key == wanted } } ?? storage.items
            out += "\n\n\(storage.kind.name): \(key == nil ? "\(storage.count) keys" : items.isEmpty ? "no key “\(key!)”" : "")"
            for item in items {
                var line = "\n- \(item.key) (\(item.length) characters)"
                if valuesRead, let value = item.value { line += ": \(shownValue(key: item.key, value: value))" }
                out += line
            }
            if key == nil, storage.count > storage.items.count { out += "\n… \(storage.count - storage.items.count) more keys" }
        }
        return out
    }

    /// The question before an agent reads an origin's storage values.
    package static func readQuestion(origin: String, doing: String, production: Bool) -> WriteConfirmation {
        WriteConfirmation(
            title: "Let the agent read this site's stored values?", scope: origin, production: production,
            detail: "It wants to \(doing) on \(origin). localStorage and sessionStorage often hold sign-in tokens; values whose key looks secret, and token-shaped text, are masked."
                + (production
                    ? " This tab is pinned to production: asked every time."
                    : " Allowed, it isn't asked again for \(origin) until Overterm quits."),
            button: "Allow Reading", cancel: "Don't Allow")
    }

    /// The question before an agent's storage write: every time.
    package static func writeQuestion(origin: String, kind: StorageKind, key: String, value: String?, production: Bool) -> WriteConfirmation {
        let shown = value.map { shownValue(key: key, value: $0) }
        return WriteConfirmation(
            title: value == nil ? "Let the agent remove a stored key?" : "Let the agent change a stored value?", scope: origin, production: production,
            detail: value == nil
                ? "It wants to remove “\(key)” from \(kind.name) on \(origin)."
                : "It wants to set “\(key)” in \(kind.name) on \(origin) to “\(Secrets.maskTokens(in: shown ?? "").text)”.",
            button: value == nil ? "Remove" : "Set Value", destroys: value == nil)
    }

    package static func storageDeclined(_ origin: String) -> String {
        "The person didn't allow reading the stored values of \(origin) this session: nothing was read. Keys stay readable with browser_storage."
    }

    // MARK: browser_evaluate and stored data

    /// Whether a script names what holds cookies or stored values: such an
    /// `browser_evaluate` is asked as reading the origin's storage is. A
    /// script can reach them without naming them; what it returns is
    /// checked too (`masking`).
    package static func touchesStorage(_ script: String) -> Bool {
        script.range(
            of: #"(?i)\b(cookie|cookieStore|localStorage|sessionStorage|indexedDB|caches|webkitStorageInfo)\b|\bStorage\.prototype"#,
            options: .regularExpression) != nil
    }

    /// `text` with each of `values` found in it masked whole — the cookie
    /// values and, unless the origin's were allowed, the stored values of
    /// the page an `browser_evaluate` ran on. Longest first, so a value
    /// inside another goes with it. `count`: how many were masked.
    package static func masking(_ text: String, values: [String]) -> (text: String, count: Int) {
        var out = text
        var count = 0
        let candidates = Set(values.filter { $0.count >= shortestMaskedValue }).sorted { $0.count > $1.count }
        for value in candidates {
            for form in [value, jsonEscaped(value)] where out.contains(form) {
                count += out.components(separatedBy: form).count - 1
                out = out.replacingOccurrences(of: form, with: Secrets.mask(value))
            }
        }
        return (out, count)
    }

    /// A value as JSON.stringify writes it inside quotes.
    private static func jsonEscaped(_ value: String) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: [value]), let text = String(data: data, encoding: .utf8) else { return value }
        return String(text.dropFirst(2).dropLast(2))
    }

    /// Said under an evaluate's value when something was masked in it.
    package static func maskedNote(_ count: Int) -> String {
        "\n\n(\(count) cookie or stored value\(count == 1 ? "" : "s") masked: cookie values never reach agents; stored values only once browser_storage's question is allowed.)"
    }

    /// An origin as the gate keys it: scheme, host and port.
    package static func origin(of url: URL?) -> String? {
        guard let url, let scheme = url.scheme?.lowercased(), ["http", "https"].contains(scheme), let host = url.host?.lowercased() else {
            return nil
        }
        let port = url.port.map { ":\($0)" } ?? ""
        return "\(scheme)://\(host)\(port)"
    }

    // MARK: Waiting

    /// Whether a selector and a text are on the page, and where it is.
    package struct Probe: Equatable, Sendable {
        package var selector: Bool
        package var text: Bool
        package var url: String

        package init(selector: Bool, text: Bool, url: String) {
            self.selector = selector
            self.text = text
            self.url = url
        }
    }

    /// How a selector the page can't read is said.
    package static let badSelector = "Not a valid CSS selector"

    /// The tools whose script a page paused on a dialog can't run: they
    /// say the dialog instead.
    package static let pausedByDialog: Set<String> = [
        "browser_navigate", "browser_snapshot", "browser_click", "browser_type", "browser_evaluate", "browser_back", "browser_reload",
        "browser_scroll", "browser_hover", "browser_press", "browser_select", "browser_storage", "browser_storage_set",
    ]

    // MARK: Scroll

    /// Where a page or an element is scrolled, as the script read it.
    package struct ScrollPlace: Equatable, Sendable {
        package var x: Double
        package var y: Double
        package var maxX: Double
        package var maxY: Double

        package init(x: Double, y: Double, maxX: Double, maxY: Double) {
            self.x = x
            self.y = y
            self.maxX = maxX
            self.maxY = maxY
        }

        package var described: String {
            var out = "Scrolled to y=\(Int(y)) of \(Int(maxY))"
            if maxX > 0 { out += ", x=\(Int(x)) of \(Int(maxX))" }
            if maxY > 0, y >= maxY - 1 { out += " (the bottom)" } else if y <= 0 { out += " (the top)" }
            return out + "."
        }
    }

    /// `browser_scroll`'s arguments, checked: a direction or an edge, or a ref alone.
    package static func scrollArguments(_ arguments: [String: Any]) throws -> [String: Any] {
        let ref = arguments["ref"] as? String
        let direction = arguments["direction"] as? String
        let to = arguments["to"] as? String
        if let direction, !["up", "down", "left", "right"].contains(direction) {
            throw BrowserMCP.ToolError(message: "browser_scroll's direction is up, down, left or right.")
        }
        if let to, !["top", "bottom", "left", "right"].contains(to) {
            throw BrowserMCP.ToolError(message: "browser_scroll's to is top, bottom, left or right.")
        }
        guard direction != nil || to != nil || (ref?.isEmpty == false) else {
            throw BrowserMCP.ToolError(message: "browser_scroll needs a direction, a “to” edge, or a ref to scroll into view.")
        }
        let amount = (arguments["amount"] as? Double) ?? (arguments["amount"] as? Int).map(Double.init)
        var out: [String: Any] = ["ref": ref ?? "", "direction": direction ?? "", "to": to ?? ""]
        out["amount"] = amount.map { min(max($0, 1), 100_000) } ?? 0
        return out
    }
}
