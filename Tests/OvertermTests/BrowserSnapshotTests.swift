import Foundation
import XCTest

@testable import Overterm

/// BROW-G7: a snapshot says a control's state and a select's choices, and
/// what it left out; agents can press keys and wait.
@MainActor
final class BrowserSnapshotTests: XCTestCase {
    func testStatesOptionsAndWhatWasLeftOut() {
        let page: [String: Any] = [
            "title": "Settings", "url": "http://localhost:3000/", "text": "Settings", "textCut": 12_000, "more": 7, "unread": 1,
            "elements": [
                ["ref": "e1", "role": "input[checkbox]", "name": "Remember me", "value": "on", "states": ["checked", "disabled"]],
                [
                    "ref": "e2", "role": "select", "name": "Size", "value": "m", "states": [String](),
                    "options": [["t": "Small", "s": false], ["t": "Medium", "s": true]], "moreOptions": 3,
                ],
                ["ref": "e3", "role": "button", "name": "Menu", "states": ["expanded", "in a component"]],
                ["ref": "e4", "role": "select", "name": "PIN", "value": "1234", "options": [["t": "1234", "s": true]]],
            ],
        ]
        let said = BrowserSession.describe(page)
        XCTAssertTrue(said.contains("[e1] input[checkbox] “Remember me” value=“on” (checked, disabled)"), said)
        XCTAssertTrue(said.contains("[e2] select “Size” value=“m” options: “Small”, “Medium” (selected) and 3 more"), said)
        XCTAssertTrue(said.contains("[e3] button “Menu” (expanded, in a component)"), said)
        XCTAssertFalse(said.contains("1234"), "a secret field's value and choices stay out: \(said)")
        XCTAssertTrue(said.contains("(7 more controls not listed)"), said)
        XCTAssertTrue(said.contains("(1 frames from other sites not read)"), said)
        XCTAssertTrue(said.hasSuffix("(text cut at 8000 of 12000 characters)"), said)
    }

    func testTheScriptWalksShadowRootsAndFrames() {
        XCTAssertTrue(BrowserSession.snapshotScript.contains("el.shadowRoot"))
        XCTAssertTrue(BrowserSession.snapshotScript.contains("contentDocument"))
        XCTAssertTrue(BrowserSession.snapshotScript.contains("el.type === 'password'"), "secret fields still masked")
    }

    func testKeys() {
        XCTAssertEqual(BrowserKeys.event(for: "Enter"), BrowserKeys.Event(key: "Enter", code: "Enter", keyCode: 13))
        XCTAssertEqual(BrowserKeys.event(for: "esc")?.key, "Escape")
        XCTAssertEqual(BrowserKeys.event(for: "ARROWDOWN")?.keyCode, 40)
        XCTAssertEqual(BrowserKeys.event(for: "space")?.key, " ")
        XCTAssertEqual(BrowserKeys.event(for: "a"), BrowserKeys.Event(key: "a", code: "KeyA", keyCode: 65))
        XCTAssertEqual(BrowserKeys.event(for: "7"), BrowserKeys.Event(key: "7", code: "Digit7", keyCode: 55))
        XCTAssertNil(BrowserKeys.event(for: "Hyper"))
        XCTAssertTrue(BrowserKeys.unknown("Hyper").contains("Enter, Escape"))
    }

    private func call(_ name: String, _ arguments: [String: Any]) async -> [String: Any]? {
        let workspace = BrowserWorkspace()
        return await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]) {
            workspace
        }
    }

    func testPressAndWaitRefuseWhatTheyCantDo() async throws {
        try XCTSkipUnless(Settings.shared.browserAgentControl, "the browser's tools are off")
        let press = await call("browser_press", ["key": "Hyper"])
        XCTAssertEqual((press?["error"] as? [String: Any])?["code"] as? Int, -32602, "an unknown key is the call's mistake")
        let wait = await call("browser_wait", [:])
        XCTAssertTrue(((wait?["error"] as? [String: Any])?["message"] as? String)?.contains("“text” or “selector”") == true, "\(wait ?? [:])")
    }
}
