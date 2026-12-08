import XCTest

@testable import Overterm
@testable import OvertermCore

/// A page for Stage 9's tools: a snapshot, a dialog, cookies, storage —
/// what the bridge hands the agent from them.
@MainActor
private final class ToolsBrowser: AgentBrowser {
    var log: [String] = []
    var url: URL? = URL(string: "http://localhost:3000/app")
    var page = "Page: App\nURL: http://localhost:3000/app\n\nText:\nhello"
    var evaluated = "42"
    var isProductionPinned = false
    var dialog: BrowserAgentTools.Dialog?
    var answered: (Bool, String?)?
    /// What `probe` finds, call by call; the last one repeats.
    var probes: [BrowserAgentTools.Probe] = []
    var probeCalls = 0
    var inFlight: Int? = 0
    var cookieList: [(BrowserAgentTools.Cookie, String)] = []
    var stored: [BrowserAgentTools.StorageKind: [(String, String)]] = [:]
    var storageReads: [Bool] = []

    var currentURL: URL? { url }
    func navigate(_ url: URL, timeout: TimeInterval) async throws { self.url = url }
    func snapshot() async throws -> String { page }
    func click(ref: String) async throws {
        log.append("click \(ref)")
        // A handler that calls confirm(): the page pauses on it.
        if ref == "e9" { dialog = BrowserAgentTools.Dialog(kind: .confirm, message: "Delete everything?", host: "localhost") }
    }
    func type(ref: String, text: String, submit: Bool) async throws {}
    func evaluate(_ script: String) async throws -> String {
        log.append("evaluate")
        return evaluated
    }
    func screenshot(masked: Bool) async throws -> PageScreenshot { PageScreenshot(png: Data()) }
    func consoleText(onlyErrors: Bool, limit: Int) -> String { "" }
    func goBack() {}
    func reload() {}
    func waitForLoad(timeout: TimeInterval) async throws {}
    func tabsDescription(showing: (URL) -> String) -> String { "* [0] App" }
    func url(ofTab index: Int) -> URL? { index == 0 ? url : nil }
    func openTab(_ url: URL?, timeout: TimeInterval) async throws {}
    func selectTab(_ index: Int) throws {}
    func closeTab(_ index: Int) throws {}
    func holdAgentGuard(_ allows: @escaping (URL) -> Bool) {}
    func releaseAgentGuard(after seconds: TimeInterval) {}
    func takeBlockedNavigation() -> BlockedNavigation? { nil }
    func follow(_ blocked: BlockedNavigation, timeout: TimeInterval) async throws {}

    var pendingDialog: BrowserAgentTools.Dialog? { dialog }
    func answerDialog(accept: Bool, text: String?) throws {
        guard dialog != nil else { throw BrowserError.script("No dialog is open on the page.") }
        answered = (accept, text)
        dialog = nil
    }
    func scroll(_ arguments: [String: Any]) async throws -> BrowserAgentTools.ScrollPlace {
        log.append("scroll \(arguments["direction"] as? String ?? "") \(arguments["to"] as? String ?? "")")
        return BrowserAgentTools.ScrollPlace(x: 0, y: 1200, maxX: 0, maxY: 1200)
    }
    func hover(ref: String) async throws {
        guard ref == "e1" else { throw BrowserError.noElement(ref) }
        log.append("hover \(ref)")
    }
    func pressKey(_ key: BrowserAgentTools.Key, ref: String?) async throws -> String {
        log.append("key \(key.key) ctrl=\(key.control) \(ref ?? "-")")
        return key.key == "Enter" ? "submitted" : ""
    }
    func select(ref: String, values: [String]) async throws -> [String] {
        log.append("select \(ref) \(values)")
        return values
    }
    func probe(selector: String?, text: String?) async throws -> BrowserAgentTools.Probe {
        probeCalls += 1
        if selector == "[[" { throw BrowserError.script("\(BrowserAgentTools.badSelector): '[[' is not a valid selector.") }
        guard !probes.isEmpty else { return BrowserAgentTools.Probe(selector: false, text: false, url: url?.absoluteString ?? "") }
        return probes.count > 1 ? probes.removeFirst() : probes[0]
    }
    var requestsInFlight: Int? { inFlight }
    func cookies() async -> [BrowserAgentTools.Cookie] { cookieList.map(\.0) }
    func cookieValues() async -> [String] { cookieList.map(\.1) }
    func storage(values: Bool) async throws -> [BrowserAgentTools.Storage] {
        storageReads.append(values)
        return BrowserAgentTools.StorageKind.allCases.map { kind in
            let items = (stored[kind] ?? []).map { BrowserAgentTools.Storage.Item(key: $0.0, value: values ? $0.1 : nil, length: $0.1.count) }
            return BrowserAgentTools.Storage(kind: kind, items: items, count: items.count)
        }
    }
    func setStorage(_ kind: BrowserAgentTools.StorageKind, key: String, value: String?) async throws {
        log.append("set \(kind.rawValue) \(key) \(value ?? "<removed>")")
    }
}

@MainActor
final class BrowserAgentToolsTests: XCTestCase {
    private let browser = ToolsBrowser()
    private var asked: [WriteConfirmation] = []
    private var answer: String? = ""

    private let sessionCookie = "sess-cookie-value-8812"
    private let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"

    override func setUp() async throws {
        BrowserStorageGate.shared.reset()
        AgentHostGate.shared.reset()
        asked = []
        answer = ""
        BrowserStorageGate.shared.ask = { [unowned self] confirmation in
            self.asked.append(confirmation)
            return self.answer
        }
        browser.cookieList = [
            (BrowserAgentTools.Cookie(name: "sid", domain: "localhost", path: "/", secure: false, httpOnly: true, sameSite: "Lax", expires: nil), "httponly-secret-4471"),
            (BrowserAgentTools.Cookie(name: "theme", domain: "localhost", path: "/", secure: true, httpOnly: false, sameSite: "Strict", expires: nil), sessionCookie),
        ]
        browser.stored = [
            .local: [("authToken", "local-token-value-5521"), ("cart", "three-apples-and-pears"), ("profile", "{\"jwt\":\"\(jwt)\"}")],
            .session: [("step", "checkout-step-2")],
        ]
    }

    override func tearDown() async throws {
        BrowserStorageGate.shared.reset()
        BrowserStorageGate.shared.ask = { try await MCPApprovals.shared.ask($0) }
    }

    private func call(_ name: String, _ arguments: [String: Any] = [:]) async -> (text: String, error: Bool, protocolError: Bool) {
        let answer = await BrowserMCP.handle(
            ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]) { self.browser }
        let result = answer?["result"] as? [String: Any]
        let text = (result?["content"] as? [[String: Any]])?.compactMap { $0["text"] as? String }.joined(separator: "\n")
        let failure = (answer?["error"] as? [String: Any])?["message"] as? String
        return (text ?? failure ?? "", result?["isError"] as? Bool ?? (failure != nil), failure != nil)
    }

    /// Nothing secret in an agent's answer: the cookie values, the stored token, the JWT.
    private func assertNoSecret(_ text: String, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        for secret in [sessionCookie, "httponly-secret-4471", "local-token-value-5521", jwt] {
            XCTAssertFalse(text.contains(secret), "\(what) leaked \(secret): \(text)", file: file, line: line)
        }
    }

    // MARK: The list

    func testTheToolsAreListedAndClassed() async {
        let list = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"]) { self.browser }
        let tools = (list?["result"] as? [String: Any])?["tools"] as? [[String: Any]] ?? []
        let names = Set(tools.compactMap { $0["name"] as? String })
        for name in BrowserAgentTools.names {
            XCTAssertTrue(names.contains(name), name)
            XCTAssertNotNil(MCPToolAnnotations.table[name], "\(name) is classed")
        }
        XCTAssertEqual(MCPToolAnnotations.hints(for: "browser_storage_set").readOnly, false)
        XCTAssertEqual(MCPToolAnnotations.hints(for: "browser_cookies").readOnly, true)
    }

    func testViewportAndEmulationAreAnsweredPlainly() async {
        for name in ["set_viewport_size", "set_emulated_media", "browser_resize", "browser_set_viewport", "browser_emulate_device"] {
            let said = await call(name, ["width": 390])
            XCTAssertTrue(said.error && !said.protocolError && said.text.contains("Device Mode") && said.text.contains("no viewport-size"), "\(name): \(said.text)")
        }
        let unknown = await call("browser_fly")
        XCTAssertTrue(unknown.protocolError, "any other unknown name stays a wrong call")
        let instructions = BrowserMCP.instructions(in: .shared)
        XCTAssertTrue(!Settings.shared.browserAgentControl || instructions.contains("no viewport-size"), instructions)
    }

    // MARK: Keys and bounds

    func testKeysAreRead() {
        XCTAssertEqual(BrowserAgentTools.key("Enter"), BrowserAgentTools.Key(key: "Enter", code: "Enter", keyCode: 13))
        XCTAssertEqual(BrowserAgentTools.key("esc")?.key, "Escape")
        XCTAssertEqual(BrowserAgentTools.key("ArrowDown")?.keyCode, 40)
        let selectAll = BrowserAgentTools.key("Control+a")
        XCTAssertEqual(selectAll?.key, "a")
        XCTAssertEqual(selectAll?.code, "KeyA")
        XCTAssertEqual(selectAll?.control, true)
        XCTAssertEqual(selectAll?.isPrintable, false, "Control+a types nothing")
        XCTAssertEqual(BrowserAgentTools.key("Shift+k")?.key, "K")
        XCTAssertEqual(BrowserAgentTools.key("Shift+Tab")?.shift, true)
        XCTAssertEqual(BrowserAgentTools.key("7")?.code, "Digit7")
        XCTAssertEqual(BrowserAgentTools.key("F5")?.keyCode, 116)
        XCTAssertEqual(BrowserAgentTools.key("+")?.key, "+")
        XCTAssertEqual(BrowserAgentTools.key("Control++")?.key, "+")
        XCTAssertEqual(BrowserAgentTools.key("a")?.isPrintable, true)
        for bad in ["", "Hyper+a", "Enterr", "ab", "Control+"] { XCTAssertNil(BrowserAgentTools.key(bad), bad) }
    }

    func testWaitIsBounded() {
        XCTAssertEqual(BrowserAgentTools.waitTimeout(nil), 10)
        XCTAssertEqual(BrowserAgentTools.waitTimeout(600), 30)
        XCTAssertEqual(BrowserAgentTools.waitTimeout(-1), 0.1)
        XCTAssertEqual(BrowserAgentTools.waitTimeout(2), 2)
    }

    // MARK: Input

    func testScrollHoverKeysAndSelect() async {
        let scrolled = await call("browser_scroll", ["direction": "down"])
        XCTAssertTrue(scrolled.text.hasPrefix("Scrolled to y=1200 of 1200 (the bottom).") && scrolled.text.contains("Page: App"), scrolled.text)
        let wrong = await call("browser_scroll", ["direction": "sideways"])
        XCTAssertTrue(wrong.protocolError, wrong.text)
        let nothing = await call("browser_scroll")
        XCTAssertTrue(nothing.protocolError, nothing.text)

        let hovered = await call("browser_hover", ["ref": "e1"])
        XCTAssertFalse(hovered.error, hovered.text)
        let missing = await call("browser_hover", ["ref": "e7"])
        XCTAssertTrue(missing.error && missing.text.contains("e7"))

        let pressed = await call("browser_press", ["key": "Enter", "ref": "e2"])
        XCTAssertTrue(pressed.text.hasPrefix("Pressed Enter (submitted)."), pressed.text)
        let chord = await call("browser_press", ["key": "Control+a"])
        XCTAssertFalse(chord.error)
        let bad = await call("browser_press", ["key": "Hyper+q"])
        XCTAssertTrue(bad.protocolError && bad.text.contains("Not a key"), bad.text)

        let chosen = await call("browser_select", ["ref": "e3", "values": ["Turkey"]])
        XCTAssertTrue(chosen.text.hasPrefix("Chose “Turkey”."), chosen.text)
        let none = await call("browser_select", ["ref": "e3"])
        XCTAssertTrue(none.protocolError)
        XCTAssertEqual(
            browser.log, ["scroll down ", "hover e1", "key Enter ctrl=false e2", "key a ctrl=true -", "select e3 [\"Turkey\"]"])
    }

    // MARK: Waiting

    func testWaitPollsUntilItShows() async {
        browser.probes = [
            BrowserAgentTools.Probe(selector: false, text: false, url: ""), BrowserAgentTools.Probe(selector: false, text: false, url: ""),
            BrowserAgentTools.Probe(selector: true, text: false, url: ""),
        ]
        let shown = await call("browser_wait", ["selector": "#done", "timeout": 5])
        XCTAssertFalse(shown.error, shown.text)
        XCTAssertTrue(shown.text.contains("Page: App"))
        XCTAssertEqual(browser.probeCalls, 3)
    }

    func testWaitForGoneAndItsTimeout() async {
        browser.probes = [BrowserAgentTools.Probe(selector: false, text: true, url: "")]
        let gone = await call("browser_wait", ["text": "Loading…", "gone": true, "timeout": 0.5])
        XCTAssertTrue(gone.error && gone.text.contains("Waited") && gone.text.contains("still there"), gone.text)
        let wrong = await call("browser_wait", ["timeout": 1])
        XCTAssertTrue(wrong.protocolError, "nothing to wait for: a wrong call")
        let bad = await call("browser_wait", ["selector": "[["])
        XCTAssertTrue(bad.protocolError && bad.text.contains("valid CSS selector"), bad.text)
    }

    func testWaitForTheNetworkAndTheAddress() async {
        browser.inFlight = 0
        let idle = await call("browser_wait", ["network_idle": true, "timeout": 3])
        XCTAssertFalse(idle.error, idle.text)
        browser.inFlight = 2
        let busy = await call("browser_wait", ["network_idle": true, "timeout": 0.4])
        XCTAssertTrue(busy.error && busy.text.contains("in flight"), busy.text)
        let address = await call("browser_wait", ["url": "/app", "timeout": 1])
        XCTAssertFalse(address.error, address.text)
    }

    func testWaitEndsAtADialog() async {
        browser.dialog = BrowserAgentTools.Dialog(kind: .alert, message: "Saved!", host: "localhost")
        let said = await call("browser_wait", ["text": "never", "timeout": 10])
        XCTAssertTrue(said.text.contains("alert") && said.text.contains("Saved!"), said.text)
        XCTAssertEqual(browser.probeCalls, 0)
    }

    // MARK: Dialogs

    func testADialogIsReadAndAnswered() async {
        let none = await call("browser_dialog")
        XCTAssertEqual(none.text, "No dialog is open on the page.")
        let clicked = await call("browser_click", ["ref": "e9"])
        XCTAssertTrue(clicked.text.contains("asks to confirm: “Delete everything?”") && clicked.text.contains("browser_dialog"), clicked.text)
        // Paused on it: the page's script runs nothing else meanwhile.
        for tool in ["browser_snapshot", "browser_evaluate", "browser_scroll", "browser_storage"] {
            let blocked = await call(tool, ["script": "1", "direction": "down"])
            XCTAssertTrue(blocked.text.hasPrefix("The page is paused on a dialog."), "\(tool): \(blocked.text)")
        }
        XCTAssertFalse(browser.log.contains("evaluate"))
        let read = await call("browser_dialog")
        XCTAssertTrue(read.text.contains("Delete everything?"))
        let answered = await call("browser_dialog", ["accept": false])
        XCTAssertTrue(answered.text.hasPrefix("Answered the confirm with Cancel.") && answered.text.contains("Page: App"), answered.text)
        XCTAssertEqual(browser.answered?.0, false)
        XCTAssertNil(browser.pendingDialog)
    }

    func testAPromptsAnswerCarriesItsText() async {
        browser.dialog = BrowserAgentTools.Dialog(kind: .prompt, message: "Your name?", defaultText: "Ada")
        let read = await call("browser_dialog")
        XCTAssertTrue(read.text.contains("prompt") && read.text.contains("default “Ada”"), read.text)
        _ = await call("browser_dialog", ["accept": true, "text": "Grace"])
        XCTAssertEqual(browser.answered?.1, "Grace")
    }

    // MARK: Cookies

    func testCookiesNeverCarryAValueNorAnHttpOnlyOne() async {
        let said = await call("browser_cookies")
        XCTAssertTrue(said.text.contains("theme — localhost/") && said.text.contains("Secure") && said.text.contains("SameSite=Strict"), said.text)
        XCTAssertFalse(said.text.contains("sid"), "HttpOnly: not listed")
        XCTAssertTrue(said.text.contains("1 HttpOnly not listed"), said.text)
        assertNoSecret(said.text, "browser_cookies")
        XCTAssertTrue(asked.isEmpty, "names and flags are free")
    }

    func testCookieMatching() {
        let cookie = BrowserAgentTools.Cookie(name: "a", domain: ".example.com", path: "/shop", secure: false, httpOnly: false, sameSite: nil, expires: nil)
        XCTAssertTrue(BrowserAgentTools.cookie(cookie, appliesTo: URL(string: "https://www.example.com/shop/cart")!))
        XCTAssertTrue(BrowserAgentTools.cookie(cookie, appliesTo: URL(string: "https://example.com/shop")!))
        XCTAssertFalse(BrowserAgentTools.cookie(cookie, appliesTo: URL(string: "https://example.com/shopping")!))
        XCTAssertFalse(BrowserAgentTools.cookie(cookie, appliesTo: URL(string: "https://notexample.com/shop")!))
    }

    // MARK: Storage

    func testStorageKeysAreFreeAndValuesAskedOnceAnOrigin() async {
        let keys = await call("browser_storage")
        XCTAssertTrue(keys.text.contains("authToken (22 characters)") && keys.text.contains("step"), keys.text)
        assertNoSecret(keys.text, "keys")
        XCTAssertFalse(keys.text.contains("three-apples"), "values not read")
        XCTAssertTrue(asked.isEmpty)
        XCTAssertEqual(browser.storageReads, [false], "the page's values aren't even read for keys")

        let values = await call("browser_storage", ["values": true])
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(asked.first?.scope, "http://localhost:3000")
        XCTAssertTrue(values.text.contains("three-apples-and-pears") && values.text.contains("checkout-step-2"), values.text)
        XCTAssertTrue(values.text.contains("authToken (22 characters): ••••••"), "a secret-named key's value masked: \(values.text)")
        assertNoSecret(values.text, "values")
        _ = await call("browser_storage", ["values": true, "kind": "local"])
        XCTAssertEqual(asked.count, 1, "allowed: not asked twice for the origin")
    }

    func testDeclinedStorageIsRefusedWithoutAskingAgain() async {
        answer = nil
        let first = await call("browser_storage", ["values": true])
        XCTAssertTrue(first.error && first.text.contains("didn't allow"), first.text)
        assertNoSecret(first.text, "declined")
        XCTAssertFalse(first.text.contains("three-apples"))
        let again = await call("browser_storage", ["values": true])
        XCTAssertTrue(again.error)
        XCTAssertEqual(asked.count, 1)
    }

    func testProductionAsksEveryTime() async {
        browser.isProductionPinned = true
        _ = await call("browser_storage", ["values": true])
        _ = await call("browser_storage", ["values": true])
        XCTAssertEqual(asked.count, 2)
        XCTAssertEqual(asked.first?.production, true)
        _ = await call("browser_evaluate", ["script": "localStorage.cart"])
        _ = await call("browser_evaluate", ["script": "localStorage.cart"])
        XCTAssertEqual(asked.count, 4, "an evaluate that reads storage, asked every time too")
    }

    func testAStorageWriteIsAlwaysAsked() async {
        let set = await call("browser_storage_set", ["kind": "local", "key": "flag", "value": "on"])
        XCTAssertFalse(set.error, set.text)
        _ = await call("browser_storage_set", ["kind": "session", "key": "flag", "remove": true])
        XCTAssertEqual(asked.count, 2)
        XCTAssertEqual(asked.last?.destroys, true, "a removal is marked so")
        answer = nil
        let declined = await call("browser_storage_set", ["kind": "local", "key": "flag", "value": "off"])
        XCTAssertTrue(declined.error && declined.text.contains("nothing was changed"))
        XCTAssertEqual(browser.log, ["set local flag on", "set session flag <removed>"], "declined: nothing written")
        let wrong = await call("browser_storage_set", ["kind": "disk", "key": "x", "value": "y"])
        XCTAssertTrue(wrong.protocolError)
        // The question shows a token-shaped value masked.
        _ = await call("browser_storage_set", ["kind": "local", "key": "profile", "value": jwt])
        XCTAssertFalse(asked.last?.detail.contains(jwt) ?? true)
    }

    // MARK: browser_evaluate

    func testAnEvaluateThatNamesStorageIsAsked() async {
        XCTAssertTrue(BrowserAgentTools.touchesStorage("document.cookie"))
        XCTAssertTrue(BrowserAgentTools.touchesStorage("window.localStorage.getItem('x')"))
        XCTAssertTrue(BrowserAgentTools.touchesStorage("Object.keys(sessionStorage)"))
        XCTAssertTrue(BrowserAgentTools.touchesStorage("indexedDB.databases()"))
        XCTAssertFalse(BrowserAgentTools.touchesStorage("document.title"))
        answer = nil
        let declined = await call("browser_evaluate", ["script": "document.cookie"])
        XCTAssertTrue(declined.error, declined.text)
        XCTAssertFalse(browser.log.contains("evaluate"), "declined: the script never ran")
        let plain = await call("browser_evaluate", ["script": "document.title"])
        XCTAssertEqual(plain.text, "42", "a script about nothing stored is unchanged")
    }

    func testNoSecretLeavesThroughEvaluateUnasked() async {
        // A script that reaches them without naming them: its value is checked.
        browser.evaluated = "{\"c\": \"theme=\(sessionCookie)\", \"t\": \"local-token-value-5521\", \"cart\": \"three-apples-and-pears\"}"
        let sneaky = await call("browser_evaluate", ["script": "window['local' + 'Stor' + 'age']"])
        XCTAssertTrue(asked.isEmpty, "not named: not asked")
        assertNoSecret(sneaky.text, "evaluate")
        XCTAssertFalse(sneaky.text.contains("three-apples"), "stored values masked until allowed: \(sneaky.text)")
        XCTAssertTrue(sneaky.text.contains("3 cookie or stored values masked"), sneaky.text)
        // Allowed for the origin: stored values come through; a cookie's never.
        _ = await call("browser_storage", ["values": true])
        let allowed = await call("browser_evaluate", ["script": "1"])
        XCTAssertTrue(allowed.text.contains("three-apples-and-pears"), allowed.text)
        assertNoSecret(allowed.text, "evaluate after allowing")
    }

    func testASnapshotNeverCarriesACookieValue() async {
        browser.page += "\nYour session: \(sessionCookie)"
        let said = await call("browser_snapshot")
        assertNoSecret(said.text, "browser_snapshot")
        XCTAssertTrue(said.text.contains("Your session: ••••••"), said.text)
    }

    func testMaskingFindsJSONEscapedValues() {
        let value = "a\"quoted\"value"
        let (text, count) = BrowserAgentTools.masking("{\"v\":\"a\\\"quoted\\\"value\"}", values: [value, "ab"])
        XCTAssertEqual(count, 1)
        XCTAssertFalse(text.contains("quoted"), text)
    }

    // MARK: The snapshot

    func testTheSnapshotSaysStatesOptionsAndWhere() {
        let said = BrowserSession.describe([
            "title": "Form", "url": "http://localhost/", "text": "hi",
            "elements": [
                ["ref": "e1", "role": "input[checkbox]", "name": "Remember me", "value": "", "states": ["disabled", "checked"]],
                [
                    "ref": "e2", "role": "select", "name": "Country", "value": "Turkey",
                    "options": [["t": "France", "s": false], ["t": "Turkey", "s": true]], "moreOptions": 0, "states": ["in a component"],
                ],
                ["ref": "e3", "role": "input[password]", "name": "Password", "value": "‹hidden›", "secret": true, "states": ["required", "in a frame"]],
                ["ref": "e4", "role": "button", "name": "Menu", "states": ["collapsed"]],
            ],
            "shadows": 1, "frames": 1, "unread": 1, "unreadHosts": ["ads.example"],
        ])
        XCTAssertTrue(said.contains("- [e1] input[checkbox] “Remember me” (disabled, checked)"), said)
        XCTAssertTrue(said.contains("“Country” value=“Turkey” (in a component) options: “France”, “Turkey” (selected)"), said)
        XCTAssertTrue(said.contains("“Password” value=“‹hidden›” (required, in a frame)"), said)
        XCTAssertTrue(said.contains("“Menu” (collapsed)"), said)
        XCTAssertTrue(said.contains("(read through 1 shadow root and 1 same-origin frame)"), said)
        XCTAssertTrue(said.contains("(1 frames from other sites not read: ads.example)"), said)
        // The script walks shadow roots and frames, and masks secrets as before.
        let script = BrowserSession.snapshotScript
        XCTAssertTrue(script.contains("el.shadowRoot") && script.contains("contentDocument") && script.contains("el.type === 'password'"))
    }

    func testStorageTextMasksSecretKeysAndCredentials() {
        XCTAssertEqual(BrowserAgentTools.shownValue(key: "access_token", value: "abc123"), "••••••")
        XCTAssertEqual(BrowserAgentTools.shownValue(key: "userPassword", value: "hunter2"), "••••••")
        XCTAssertFalse(BrowserAgentTools.shownValue(key: "config", value: "postgres://u:pw-9911@db/app").contains("pw-9911"))
        let long = String(repeating: "x", count: 900)
        XCTAssertTrue(BrowserAgentTools.shownValue(key: "blob", value: long).hasSuffix("(900 characters)"))
    }
}
