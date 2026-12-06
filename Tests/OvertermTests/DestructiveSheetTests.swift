import AppKit
import XCTest

@testable import Overterm
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermShell

/// P04 (Overcraft-hq/issue-tracker#14), D-1 (b): on a sheet that deletes,
/// Return is Cancel's and the action takes a click; a typed name arms
/// Return once it matches; Escape still cancels.
@MainActor
final class DestructiveSheetTests: XCTestCase {
    private final class Pressed: NSObject {
        var titles: [String] = []
        @objc func press(_ sender: NSButton) { titles.append(sender.title) }
    }

    private func key(_ characters: String, _ code: UInt16, in window: NSWindow) -> NSEvent {
        NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil,
            characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)!
    }

    /// The buttons' own actions stand in for the sheet's answer: which one
    /// a key presses.
    private func record(_ alert: NSAlert) -> Pressed {
        let pressed = Pressed()
        for button in alert.buttons {
            button.target = pressed
            button.action = #selector(Pressed.press(_:))
        }
        return pressed
    }

    func testReturnIsCancelsAndEscapeStillCancels() {
        let (alert, _) = WriteConfirmation(title: "Remove the volume “data”?", detail: "Its data is deleted.", button: "Remove", destroys: true).alert()
        alert.layout()
        XCTAssertEqual(alert.buttons.map(\.title), ["Remove", "Cancel"], "the order every caller's first-button answer reads")
        XCTAssertEqual(alert.buttons[0].keyEquivalent, "", "the action has no key")
        XCTAssertTrue(alert.buttons[0].hasDestructiveAction)
        XCTAssertEqual(alert.buttons[1].keyEquivalent, "\r")
        let pressed = record(alert)
        _ = alert.window.performKeyEquivalent(with: key("\r", 36, in: alert.window))
        _ = alert.window.performKeyEquivalent(with: key("\u{1b}", 53, in: alert.window))
        XCTAssertEqual(pressed.titles, ["Cancel", "Cancel"], "Return and Escape both cancel; nothing removes")
    }

    /// CON-U2: an alert of its own — removing merged worktrees (its
    /// checkbox), deleting a theme (no window) — takes the same keys.
    func testAPlainAlertTakesTheSameKeys() {
        let alert = NSAlert()
        alert.messageText = "Remove 2 merged worktrees?"
        alert.showsSuppressionButton = true
        alert.addButton(withTitle: "Remove")
        alert.addButton(withTitle: "Cancel")
        DestructiveKeys.install(on: alert, field: nil, name: nil)
        alert.layout()
        XCTAssertEqual(alert.buttons[0].keyEquivalent, "", "Remove takes a click")
        XCTAssertTrue(alert.buttons[0].hasDestructiveAction)
        XCTAssertEqual(alert.buttons[1].keyEquivalent, "\r")
        let pressed = record(alert)
        _ = alert.window.performKeyEquivalent(with: key("\r", 36, in: alert.window))
        _ = alert.window.performKeyEquivalent(with: key("\u{1b}", 53, in: alert.window))
        XCTAssertEqual(pressed.titles, ["Cancel", "Cancel"])
    }

    func testANameTypedArmsReturnOnceItMatches() throws {
        let (alert, field) = WriteConfirmation(
            title: "Delete deployment shop/api?", scope: "PRODUCTION · prod · namespace shop", production: true, detail: "Type api to confirm.",
            button: "Delete", typedName: "api", critical: true, destroys: true
        ).alert()
        let typed = try XCTUnwrap(field)
        alert.layout()
        let keys = try XCTUnwrap(typed.delegate as? DestructiveKeys)
        func type(_ text: String) {
            typed.stringValue = text
            keys.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: typed))
        }
        XCTAssertEqual(alert.buttons[1].keyEquivalent, "\r", "nothing typed: Return cancels")
        XCTAssertFalse(alert.buttons[0].isEnabled, "nothing typed: the button is greyed")
        type("ap")
        XCTAssertFalse(alert.buttons[0].isEnabled, "a part of the name greys it still")
        XCTAssertEqual(alert.buttons[0].keyEquivalent, "", "a part of the name arms nothing")
        type(" api ")
        XCTAssertEqual(alert.buttons[0].keyEquivalent, "\r", "matched, as the callers trim it: Return deletes")
        XCTAssertTrue(alert.buttons[0].isEnabled, "matched: the button can be pressed")
        XCTAssertEqual(alert.buttons[1].keyEquivalent, "\u{1b}")
        type("apis")
        XCTAssertEqual(alert.buttons[0].keyEquivalent, "", "no longer the name")
        XCTAssertEqual(alert.buttons[1].keyEquivalent, "\r")
        XCTAssertFalse(alert.buttons[0].isEnabled)
        XCTAssertTrue(DestructiveKeys.arms("api", name: "api") && !DestructiveKeys.arms("api", name: nil) && !DestructiveKeys.arms("API", name: "api"))
        XCTAssertTrue(DestructiveKeys.enables("", name: nil) && !DestructiveKeys.enables("", name: "api"))
    }

    /// What doesn't delete keeps AppKit's own keys: Return on the action.
    func testAWriteThatDoesntDeleteKeepsReturnOnItsButton() {
        let (alert, _) = WriteConfirmation(title: "Scale shop/api to 3?", detail: "Equals: kubectl scale", button: "Scale").alert()
        XCTAssertEqual(alert.buttons.map(\.keyEquivalent), ["\r", "\u{1b}"])
        XCTAssertFalse(alert.buttons[0].hasDestructiveAction)
    }

    // MARK: Which asks delete, and what they say they reach

    func testKubernetesDeletesAreTheDestructiveVerbs() {
        XCTAssertEqual(
            Set(KubeWriteVerb.allCases.filter(\.destroys)), [.delete, .recreate, .forceDelete, .removeFinalizers, .evict],
            "a restart, a scale, a cordon can be set back")
    }

    func testEachAskSaysWhatItReaches() {
        let local = DockerEndpoint(address: .unix("/Users/someone/.orbstack/run/docker.sock"), context: "orbstack", source: "context orbstack")
        XCTAssertEqual(local.confirmationScope(runtime: .orbStack), "OrbStack on this Mac · context orbstack")
        let remote = DockerEndpoint(address: .tcp(host: "build-box", port: 2376), source: "DOCKER_HOST")
        XCTAssertEqual(remote.confirmationScope(runtime: .engine), "Remote engine on build-box · DOCKER_HOST")
        let home = FileManager.default.homeDirectoryForCurrentUser
        XCTAssertEqual(
            TerminalWindowController.gitScope(root: home.appendingPathComponent("src/shop"), branch: "feature/cart"), "~/src/shop · on feature/cart")
        XCTAssertEqual(TerminalWindowController.gitScope(root: URL(fileURLWithPath: "/tmp/repo"), branch: nil), "/tmp/repo")
    }
}
